-- Players asking to leave their team or move to another one (Ben, 2026-12-23).
-- Design: §13i. The player asks; their current team's manager approves; for a
-- move, the new team's manager approves too; a parent or guardian approves for
-- a player under 18. When every approval is in, the player moves in one step.
-- Points already scored stay with the old team (they're stored by team).

CREATE TYPE move_status AS ENUM ('pending', 'approved', 'declined', 'cancelled');

CREATE TABLE team_moves (
  id              uuid PRIMARY KEY,
  program_id      uuid NOT NULL REFERENCES programs ON DELETE RESTRICT,
  person_id       uuid NOT NULL REFERENCES people ON DELETE RESTRICT,
  from_team_id    uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  -- may be empty: leaving the team without joining another (back to free agent)
  to_team_id      uuid REFERENCES teams ON DELETE RESTRICT,
  -- may be empty: the player's reason is optional
  note            text CHECK (length(note) BETWEEN 1 AND 300),
  status          move_status NOT NULL DEFAULT 'pending',
  -- may be empty: set once, when the current team's manager approves
  from_ok_at      timestamptz,
  -- may be empty: set once, when the new team's manager approves
  to_ok_at        timestamptz,
  -- may be empty: set once, when the guardian approves (players under 18)
  guardian_ok_at  timestamptz,
  -- may be empty: which side said no
  declined_by     text CHECK (declined_by IN ('from_team', 'to_team', 'guardian')),
  created_at      timestamptz NOT NULL DEFAULT now(),
  -- may be empty: set when it's approved, declined or cancelled
  answered_at     timestamptz,
  CHECK (to_team_id IS DISTINCT FROM from_team_id),
  CHECK (to_team_id IS NOT NULL OR to_ok_at IS NULL),
  CHECK ((status = 'pending') = (answered_at IS NULL)),
  CHECK ((status = 'declined') = (declined_by IS NOT NULL))
);
-- One open request per player per season.
CREATE UNIQUE INDEX team_moves_one_open ON team_moves (program_id, person_id) WHERE status = 'pending';
CREATE INDEX team_moves_from ON team_moves (from_team_id, created_at);
CREATE INDEX team_moves_to ON team_moves (to_team_id, created_at) WHERE to_team_id IS NOT NULL;

-- Kept forever; once answered, frozen; approvals are set once and never undone.
CREATE FUNCTION team_moves_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'move requests are kept' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF TG_OP = 'INSERT' THEN
    IF NEW.status <> 'pending' OR NEW.from_ok_at IS NOT NULL OR NEW.to_ok_at IS NOT NULL
       OR NEW.guardian_ok_at IS NOT NULL THEN
      RAISE EXCEPTION 'a new request starts out waiting' USING ERRCODE = 'check_violation';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM roster_entries e
                   WHERE e.program_id = NEW.program_id AND e.person_id = NEW.person_id
                     AND e.team_id = NEW.from_team_id) THEN
      RAISE EXCEPTION 'the player is not on that team' USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.status <> 'pending' THEN
    RAISE EXCEPTION 'this request was already answered' USING ERRCODE = 'check_violation';
  END IF;
  IF (OLD.from_ok_at IS NOT NULL AND NEW.from_ok_at IS DISTINCT FROM OLD.from_ok_at)
     OR (OLD.to_ok_at IS NOT NULL AND NEW.to_ok_at IS DISTINCT FROM OLD.to_ok_at)
     OR (OLD.guardian_ok_at IS NOT NULL AND NEW.guardian_ok_at IS DISTINCT FROM OLD.guardian_ok_at) THEN
    RAISE EXCEPTION 'an approval was already given' USING ERRCODE = 'check_violation';
  END IF;
  IF (NEW.id, NEW.program_id, NEW.person_id, NEW.from_team_id, NEW.to_team_id, NEW.note, NEW.created_at)
     IS DISTINCT FROM
     (OLD.id, OLD.program_id, OLD.person_id, OLD.from_team_id, OLD.to_team_id, OLD.note, OLD.created_at) THEN
    RAISE EXCEPTION 'only the answers can change' USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER team_moves_check BEFORE INSERT OR UPDATE OR DELETE ON team_moves
  FOR EACH ROW EXECUTE FUNCTION team_moves_check();

-- Nobody reads or writes the table directly: everything goes through the
-- functions below, which check who's asking.
ALTER TABLE team_moves ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON team_moves FROM PUBLIC;

-- Does this move have every approval it needs?
CREATE FUNCTION lba_move_ready(m team_moves) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT m.from_ok_at IS NOT NULL
     AND (m.to_team_id IS NULL OR m.to_ok_at IS NOT NULL)
     AND (NOT lba_is_minor(m.person_id) OR m.guardian_ok_at IS NOT NULL)
$$;

-- Carries out an approved move: off the old team, onto the new one (keeping
-- the number and position if the number is free). Internal only. Returns the
-- new roster entry, or null when the player left without joining a team.
CREATE FUNCTION lba_finish_move(p_move uuid, p_entry uuid) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  m team_moves%ROWTYPE;
  old roster_entries%ROWTYPE;
  num smallint;
BEGIN
  SELECT * INTO m FROM team_moves WHERE id = p_move;
  SELECT * INTO old FROM roster_entries
   WHERE program_id = m.program_id AND person_id = m.person_id AND team_id = m.from_team_id
   FOR UPDATE;
  IF old.id IS NULL THEN
    RAISE EXCEPTION 'the player is no longer on that team' USING ERRCODE = 'check_violation';
  END IF;
  DELETE FROM roster_entries WHERE id = old.id;
  UPDATE team_moves SET status = 'approved', answered_at = now() WHERE id = p_move;
  IF m.to_team_id IS NULL THEN
    RETURN NULL;
  END IF;
  num := old.jersey_number;
  IF num IS NOT NULL AND EXISTS (SELECT 1 FROM roster_entries e
                                 WHERE e.team_id = m.to_team_id AND e.program_id = m.program_id
                                   AND e.jersey_number = num) THEN
    num := NULL;
  END IF;
  INSERT INTO roster_entries (id, team_id, program_id, person_id, jersey_number, position)
  VALUES (p_entry, m.to_team_id, m.program_id, m.person_id, num, old.position);
  RETURN p_entry;
END $$;

-- The player asks. Their team is the one they're on in the latest season.
-- p_to empty means "leave the team".
CREATE FUNCTION lba_request_move(p_account uuid, p_id uuid, p_to uuid, p_note text) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  me uuid;
  e roster_entries%ROWTYPE;
BEGIN
  me := lba_person_for(p_account);
  SELECT r.* INTO e FROM roster_entries r JOIN programs pr ON pr.id = r.program_id
   WHERE r.person_id = me AND pr.status <> 'draft'
   ORDER BY pr.starts_on DESC, pr.id LIMIT 1;
  IF me IS NULL OR e.id IS NULL THEN
    RAISE EXCEPTION 'you are not on a team' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF p_to IS NOT NULL AND NOT EXISTS (SELECT 1 FROM teams WHERE id = p_to) THEN
    RAISE EXCEPTION 'no such team' USING ERRCODE = 'insufficient_privilege';
  END IF;
  INSERT INTO team_moves (id, program_id, person_id, from_team_id, to_team_id, note)
  VALUES (p_id, e.program_id, me, e.team_id, p_to, p_note);
  RETURN p_id;
END $$;

-- The player takes back their own open request.
CREATE FUNCTION lba_cancel_move(p_account uuid, p_move uuid) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  m team_moves%ROWTYPE;
BEGIN
  SELECT * INTO m FROM team_moves WHERE id = p_move FOR UPDATE;
  IF m.id IS NULL OR m.person_id IS DISTINCT FROM lba_person_for(p_account) THEN
    RAISE EXCEPTION 'not your request' USING ERRCODE = 'insufficient_privilege';
  END IF;
  UPDATE team_moves SET status = 'cancelled', answered_at = now() WHERE id = p_move;
  RETURN true;
END $$;

-- A manager answers for one side. Uses the admin scope set for the
-- transaction (lba_is_admin_for), so a team admin can only answer for their
-- own team. Returns 'approved' when the move happened, 'waiting' when other
-- approvals are still needed, 'declined' for a no.
CREATE FUNCTION lba_manager_answer_move(p_move uuid, p_team uuid, p_approve boolean, p_entry uuid) RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  m team_moves%ROWTYPE;
BEGIN
  SELECT * INTO m FROM team_moves WHERE id = p_move FOR UPDATE;
  IF m.id IS NULL OR NOT lba_is_admin_for(p_team)
     OR p_team NOT IN (m.from_team_id, coalesce(m.to_team_id, m.from_team_id)) THEN
    RAISE EXCEPTION 'not your team''s request' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF m.status <> 'pending' THEN
    RAISE EXCEPTION 'this request was already answered' USING ERRCODE = 'check_violation';
  END IF;
  IF NOT p_approve THEN
    UPDATE team_moves SET status = 'declined', answered_at = now(),
           declined_by = CASE WHEN p_team = m.from_team_id THEN 'from_team' ELSE 'to_team' END
     WHERE id = p_move;
    RETURN 'declined';
  END IF;
  IF p_team = m.from_team_id THEN
    IF m.from_ok_at IS NOT NULL THEN
      RAISE EXCEPTION 'an approval was already given' USING ERRCODE = 'check_violation';
    END IF;
    UPDATE team_moves SET from_ok_at = now() WHERE id = p_move RETURNING * INTO m;
  ELSE
    IF m.to_ok_at IS NOT NULL THEN
      RAISE EXCEPTION 'an approval was already given' USING ERRCODE = 'check_violation';
    END IF;
    UPDATE team_moves SET to_ok_at = now() WHERE id = p_move RETURNING * INTO m;
  END IF;
  IF lba_move_ready(m) THEN
    PERFORM lba_finish_move(p_move, p_entry);
    RETURN 'approved';
  END IF;
  RETURN 'waiting';
END $$;

-- The parent or guardian on record answers for a player under 18.
CREATE FUNCTION lba_guardian_answer_move(p_account uuid, p_move uuid, p_approve boolean, p_entry uuid) RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  m team_moves%ROWTYPE;
BEGIN
  SELECT * INTO m FROM team_moves WHERE id = p_move FOR UPDATE;
  IF m.id IS NULL OR NOT lba_is_minor(m.person_id)
     OR NOT lba_is_guardian_for(p_account, m.person_id, m.program_id) THEN
    RAISE EXCEPTION 'not your child''s request' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF m.status <> 'pending' THEN
    RAISE EXCEPTION 'this request was already answered' USING ERRCODE = 'check_violation';
  END IF;
  IF NOT p_approve THEN
    UPDATE team_moves SET status = 'declined', answered_at = now(), declined_by = 'guardian' WHERE id = p_move;
    RETURN 'declined';
  END IF;
  IF m.guardian_ok_at IS NOT NULL THEN
    RAISE EXCEPTION 'an approval was already given' USING ERRCODE = 'check_violation';
  END IF;
  UPDATE team_moves SET guardian_ok_at = now() WHERE id = p_move RETURNING * INTO m;
  IF lba_move_ready(m) THEN
    PERFORM lba_finish_move(p_move, p_entry);
    RETURN 'approved';
  END IF;
  RETURN 'waiting';
END $$;

-- The player's own requests, open ones first.
CREATE FUNCTION lba_my_moves(p_account uuid)
RETURNS TABLE (id uuid, from_team text, from_slug text, to_team text, to_slug text, program_name text,
               note text, status text, needs_guardian boolean, from_ok boolean, to_ok boolean,
               guardian_ok boolean, declined_by text, created_at timestamptz)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT m.id, f.name, f.slug, t.name, t.slug, pr.name, m.note, m.status::text, lba_is_minor(m.person_id),
         m.from_ok_at IS NOT NULL, m.to_ok_at IS NOT NULL, m.guardian_ok_at IS NOT NULL, m.declined_by, m.created_at
  FROM team_moves m JOIN teams f ON f.id = m.from_team_id LEFT JOIN teams t ON t.id = m.to_team_id
  JOIN programs pr ON pr.id = m.program_id
  WHERE m.person_id = lba_person_for(p_account)
  ORDER BY (m.status = 'pending') DESC, m.created_at DESC
  LIMIT 50
$$;

-- Requests touching a team (leaving it or joining it), for its managers.
-- Uses the admin scope, so other teams' requests never show.
CREATE FUNCTION lba_team_moves(p_team uuid)
RETURNS TABLE (id uuid, player_name text, from_team text, to_team text, note text, status text,
               leaving boolean, needs_guardian boolean, from_ok boolean, to_ok boolean, guardian_ok boolean,
               declined_by text, created_at timestamptz)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT m.id, p.full_name, f.name, t.name, m.note, m.status::text, m.from_team_id = p_team,
         lba_is_minor(m.person_id), m.from_ok_at IS NOT NULL, m.to_ok_at IS NOT NULL,
         m.guardian_ok_at IS NOT NULL, m.declined_by, m.created_at
  FROM team_moves m JOIN people p ON p.id = m.person_id
  JOIN teams f ON f.id = m.from_team_id LEFT JOIN teams t ON t.id = m.to_team_id
  WHERE lba_is_admin_for(p_team) AND p_team IN (m.from_team_id, m.to_team_id)
  ORDER BY (m.status = 'pending') DESC, m.created_at DESC
  LIMIT 50
$$;

-- Requests from the children this login is guardian for.
CREATE FUNCTION lba_guardian_moves(p_account uuid)
RETURNS TABLE (id uuid, player_name text, from_team text, to_team text, note text, status text,
               guardian_ok boolean, created_at timestamptz)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT m.id, p.full_name, f.name, t.name, m.note, m.status::text, m.guardian_ok_at IS NOT NULL, m.created_at
  FROM team_moves m JOIN people p ON p.id = m.person_id
  JOIN teams f ON f.id = m.from_team_id LEFT JOIN teams t ON t.id = m.to_team_id
  WHERE lba_is_minor(m.person_id) AND lba_is_guardian_for(p_account, m.person_id, m.program_id)
  ORDER BY (m.status = 'pending') DESC, m.created_at DESC
  LIMIT 50
$$;

-- Who to email about a request: the player, both teams' managers (league
-- admins when a team has none) and, for players under 18, the guardian.
CREATE FUNCTION lba_move_people(p_move uuid)
RETURNS TABLE (email text, who text, player_name text, from_team text, to_team text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  WITH m AS (SELECT * FROM team_moves WHERE id = p_move),
  names AS (SELECT p.full_name, p.email, f.name AS from_team, t.name AS to_team
            FROM m JOIN people p ON p.id = m.person_id JOIN teams f ON f.id = m.from_team_id
            LEFT JOIN teams t ON t.id = m.to_team_id),
  managers AS (
    SELECT a.email, CASE WHEN r.team_id = m.from_team_id THEN 'from_team' ELSE 'to_team' END AS who
    FROM m JOIN account_roles r ON r.role = 'team_admin' AND r.team_id IN (m.from_team_id, m.to_team_id)
    JOIN accounts a ON a.id = r.account_id
    UNION
    SELECT a.email, 'league'
    FROM account_roles r JOIN accounts a ON a.id = r.account_id
    WHERE r.role = 'league_admin'
      AND EXISTS (SELECT 1 FROM m WHERE NOT EXISTS (
            SELECT 1 FROM account_roles x WHERE x.role = 'team_admin' AND x.team_id = m.from_team_id)
         OR (m.to_team_id IS NOT NULL AND NOT EXISTS (
            SELECT 1 FROM account_roles x WHERE x.role = 'team_admin' AND x.team_id = m.to_team_id))))
  SELECT n.email, 'player', n.full_name, n.from_team, n.to_team FROM names n
  UNION
  SELECT g.email, g.who, n.full_name, n.from_team, n.to_team FROM managers g, names n
  UNION
  SELECT rg.email, 'guardian', n.full_name, n.from_team, n.to_team
  FROM m JOIN registrations r ON r.person_id = m.person_id AND r.program_id = m.program_id AND r.status = 'confirmed'
  JOIN registration_guardians rg ON rg.registration_id = r.id AND rg.consented_at IS NOT NULL, names n
  WHERE lba_is_minor(m.person_id)
$$;

ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check
  CHECK (kind IN ('send_confirm_link', 'send_guardian_link', 'notify_contact', 'send_account_link',
                  'send_receipt', 'notify_league', 'refund_order',
                  'notify_game_change', 'refund_game_tickets', 'notify_offer', 'notify_offer_guardian',
                  'notify_move'));

REVOKE ALL ON FUNCTION lba_move_ready(team_moves), lba_finish_move(uuid, uuid),
  lba_request_move(uuid, uuid, uuid, text), lba_cancel_move(uuid, uuid),
  lba_manager_answer_move(uuid, uuid, boolean, uuid), lba_guardian_answer_move(uuid, uuid, boolean, uuid),
  lba_my_moves(uuid), lba_team_moves(uuid), lba_guardian_moves(uuid), lba_move_people(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION lba_request_move(uuid, uuid, uuid, text), lba_cancel_move(uuid, uuid),
  lba_manager_answer_move(uuid, uuid, boolean, uuid), lba_guardian_answer_move(uuid, uuid, boolean, uuid),
  lba_my_moves(uuid), lba_team_moves(uuid), lba_guardian_moves(uuid), lba_move_people(uuid) TO lba_app;
