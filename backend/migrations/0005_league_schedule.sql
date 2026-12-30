-- League schedule tools: only league admins build and change the schedule, teams ask
-- for changes, league admins fix scores after a game with a reason, and moved,
-- postponed or cancelled games tell the people involved.
-- Design: .plans/backend-design-spec.md §13e. Every column is NOT NULL unless a comment says why.

-- ---------- only league admins add, move or cancel games ----------

DROP POLICY games_add ON games;
DROP POLICY games_change ON games;
CREATE POLICY games_add    ON games FOR INSERT WITH CHECK (lba_is_league_admin());
CREATE POLICY games_change ON games FOR UPDATE USING (lba_is_league_admin()) WITH CHECK (lba_is_league_admin());

-- A cancelled game is final: its tickets are refunded, so it can't come back.
-- Make a new game instead.
CREATE FUNCTION games_check_status() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.status = 'cancelled' AND NEW.status <> 'cancelled' THEN
    RAISE EXCEPTION 'a cancelled game stays cancelled; add a new game instead'
      USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER games_check_status BEFORE UPDATE OF status ON games
  FOR EACH ROW EXECUTE FUNCTION games_check_status();

-- Whether an account is a league admin (the server also requires two-step login).
CREATE FUNCTION lba_account_is_league_admin(p_account uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM account_roles WHERE account_id = p_account AND role = 'league_admin')
$$;

-- ---------- reopening a finished game: league admins only ----------

CREATE OR REPLACE FUNCTION lba_game_clock(p_game uuid, p_account uuid, p_action text) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  done integer;
BEGIN
  IF NOT lba_can_score(p_game, p_account) THEN
    RAISE EXCEPTION 'not a scorekeeper for this game' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF p_action = 'start' THEN
    UPDATE games SET status = 'live', period = 1,
                     home_score = coalesce(home_score, 0), away_score = coalesce(away_score, 0)
     WHERE id = p_game AND status IN ('scheduled', 'postponed') AND away_team_id IS NOT NULL;
  ELSIF p_action = 'next_period' THEN
    UPDATE games SET period = period + 1 WHERE id = p_game AND status = 'live' AND period < 8;
  ELSIF p_action = 'previous_period' THEN
    UPDATE games SET period = period - 1 WHERE id = p_game AND status = 'live' AND period > 1
       AND NOT EXISTS (SELECT 1 FROM score_events s
                       WHERE s.game_id = p_game AND s.period = games.period AND s.voided_at IS NULL);
  ELSIF p_action = 'end' THEN
    UPDATE games SET status = 'final' WHERE id = p_game AND status = 'live';
  ELSIF p_action = 'reopen' THEN
    IF NOT lba_account_is_league_admin(p_account) THEN
      RAISE EXCEPTION 'only league admins can reopen a finished game' USING ERRCODE = 'insufficient_privilege';
    END IF;
    UPDATE games SET status = 'live' WHERE id = p_game AND status = 'final';
  ELSE
    RAISE EXCEPTION 'unknown clock action' USING ERRCODE = 'check_violation';
  END IF;
  GET DIAGNOSTICS done = ROW_COUNT;
  RETURN done = 1;
END $$;

-- ---------- fixing points after a game: league admins, with a reason ----------
-- Points stay add-only. A fix marks the wrong basket void and adds the right one,
-- and saves who, when and why in score_corrections. The checks below let a
-- finished game change only inside a fix made by a league admin.

CREATE OR REPLACE FUNCTION score_events_check() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  g games%ROWTYPE;
  who uuid;
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'points are never deleted; mark them void' USING ERRCODE = 'insufficient_privilege';
  END IF;
  who := coalesce(NEW.voided_by, NEW.created_by);
  SELECT * INTO g FROM lba_lock_game(NEW.game_id);
  IF g.status = 'final' THEN
    IF coalesce(current_setting('lba.correcting', true), '') <> 'true'
       OR NOT lba_account_is_league_admin(who) THEN
      RAISE EXCEPTION 'only league admins can fix points after a game' USING ERRCODE = 'insufficient_privilege';
    END IF;
  ELSIF g.status IS DISTINCT FROM 'live' THEN
    RAISE EXCEPTION 'points can only change while the game is live' USING ERRCODE = 'check_violation';
  END IF;
  IF NOT lba_can_score(NEW.game_id, who) THEN
    RAISE EXCEPTION 'not a scorekeeper for this game' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF TG_OP = 'UPDATE' THEN
    IF OLD.voided_at IS NOT NULL OR NEW.voided_at IS NULL
       OR (NEW.id, NEW.game_id, NEW.team_id, NEW.person_id, NEW.points, NEW.period, NEW.created_by, NEW.created_at)
          IS DISTINCT FROM
          (OLD.id, OLD.game_id, OLD.team_id, OLD.person_id, OLD.points, OLD.period, OLD.created_by, OLD.created_at) THEN
      RAISE EXCEPTION 'points can only be marked void, once' USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
  END IF;
  IF NEW.voided_at IS NOT NULL THEN
    RAISE EXCEPTION 'new points cannot start void' USING ERRCODE = 'check_violation';
  END IF;
  IF NEW.team_id IS DISTINCT FROM g.home_team_id AND NEW.team_id IS DISTINCT FROM g.away_team_id THEN
    RAISE EXCEPTION 'that team is not in this game' USING ERRCODE = 'check_violation';
  END IF;
  IF NEW.period > g.period THEN
    RAISE EXCEPTION 'that quarter has not started' USING ERRCODE = 'check_violation';
  END IF;
  IF NEW.person_id IS NOT NULL AND NOT EXISTS (
       SELECT 1 FROM roster_entries r
       WHERE r.team_id = NEW.team_id AND r.program_id = g.program_id AND r.person_id = NEW.person_id) THEN
    RAISE EXCEPTION 'that player is not on this team' USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;

CREATE TABLE score_corrections (
  id          uuid PRIMARY KEY,
  game_id     uuid NOT NULL REFERENCES games ON DELETE RESTRICT,
  -- may be empty: a missed basket being added has no old basket
  old_event   uuid UNIQUE REFERENCES score_events ON DELETE RESTRICT,
  -- may be empty: a basket that never happened is taken away with no new one
  new_event   uuid UNIQUE REFERENCES score_events ON DELETE RESTRICT,
  reason      text NOT NULL CHECK (length(btrim(reason)) BETWEEN 3 AND 300),
  made_by     uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  created_at  timestamptz NOT NULL DEFAULT now(),
  CHECK (old_event IS NOT NULL OR new_event IS NOT NULL)
);
CREATE INDEX score_corrections_game ON score_corrections (game_id, created_at);
CREATE TRIGGER score_corrections_frozen BEFORE UPDATE OR DELETE ON score_corrections
  FOR EACH ROW EXECUTE FUNCTION refuse_change();

-- One fix, all or nothing: void the old basket (if any), add the new one (if any),
-- save the reason. Only league admins, only on live or finished games.
CREATE FUNCTION lba_correct_basket(
  p_correction uuid, p_game uuid, p_account uuid, p_old uuid,
  p_new uuid, p_team uuid, p_person uuid, p_points smallint, p_period smallint, p_reason text
) RETURNS boolean
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  g games%ROWTYPE;
  done integer;
BEGIN
  IF NOT lba_account_is_league_admin(p_account) THEN
    RAISE EXCEPTION 'only league admins can fix points' USING ERRCODE = 'insufficient_privilege';
  END IF;
  SELECT * INTO g FROM lba_lock_game(p_game);
  IF g.status IS NULL OR g.status NOT IN ('live', 'final') THEN
    RETURN false;
  END IF;
  PERFORM set_config('lba.correcting', 'true', true);
  IF p_old IS NOT NULL THEN
    UPDATE score_events SET voided_at = now(), voided_by = p_account
     WHERE id = p_old AND game_id = p_game AND voided_at IS NULL;
    GET DIAGNOSTICS done = ROW_COUNT;
    IF done <> 1 THEN
      PERFORM set_config('lba.correcting', '', true);
      RETURN false;
    END IF;
  END IF;
  IF p_new IS NOT NULL THEN
    INSERT INTO score_events (id, game_id, team_id, person_id, points, period, created_by)
    VALUES (p_new, p_game, p_team, p_person, p_points, p_period, p_account);
  END IF;
  INSERT INTO score_corrections (id, game_id, old_event, new_event, reason, made_by)
  VALUES (p_correction, p_game, p_old, p_new, btrim(p_reason), p_account);
  PERFORM set_config('lba.correcting', '', true);
  RETURN true;
END $$;

-- ---------- teams ask, the league decides ----------

CREATE TYPE change_kind AS ENUM ('move', 'postpone', 'cancel');
CREATE TYPE request_status AS ENUM ('pending', 'approved', 'declined');

CREATE TABLE schedule_requests (
  id             uuid PRIMARY KEY,
  game_id        uuid NOT NULL REFERENCES games ON DELETE RESTRICT,
  team_id        uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  requested_by   uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  kind           change_kind NOT NULL,
  -- may be empty: only a move asks for a new time
  new_starts_at  timestamptz,
  -- may be empty: a move may keep the same gym
  new_venue      text CHECK (length(new_venue) BETWEEN 1 AND 120),
  note           text NOT NULL CHECK (length(btrim(note)) BETWEEN 3 AND 500),
  status         request_status NOT NULL DEFAULT 'pending',
  -- may be empty: set once, when a league admin decides
  decided_by     uuid REFERENCES accounts ON DELETE RESTRICT,
  -- may be empty: set together with decided_by
  decided_at     timestamptz,
  -- may be empty: the league may say why, or not
  answer         text CHECK (length(answer) BETWEEN 1 AND 500),
  created_at     timestamptz NOT NULL DEFAULT now(),
  CHECK ((kind = 'move') = (new_starts_at IS NOT NULL)),
  CHECK (kind = 'move' OR new_venue IS NULL),
  CHECK ((status = 'pending') = (decided_by IS NULL)),
  CHECK ((decided_by IS NULL) = (decided_at IS NULL))
);
CREATE INDEX schedule_requests_pending ON schedule_requests (created_at) WHERE status = 'pending';
CREATE INDEX schedule_requests_team ON schedule_requests (team_id, created_at DESC);
-- One open request per team per game.
CREATE UNIQUE INDEX schedule_requests_one_open ON schedule_requests (game_id, team_id) WHERE status = 'pending';

CREATE FUNCTION schedule_requests_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF NOT EXISTS (SELECT 1 FROM games g WHERE g.id = NEW.game_id
                     AND NEW.team_id IN (g.home_team_id, g.away_team_id)
                     AND g.status IN ('scheduled', 'postponed')) THEN
      RAISE EXCEPTION 'teams can only ask to change their own upcoming games' USING ERRCODE = 'check_violation';
    END IF;
    IF NEW.status <> 'pending' THEN
      RAISE EXCEPTION 'a new request starts out waiting' USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
  END IF;
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'requests are kept' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF OLD.status <> 'pending' THEN
    RAISE EXCEPTION 'this request was already answered' USING ERRCODE = 'check_violation';
  END IF;
  IF (NEW.id, NEW.game_id, NEW.team_id, NEW.requested_by, NEW.kind, NEW.new_starts_at, NEW.new_venue, NEW.note, NEW.created_at)
     IS DISTINCT FROM
     (OLD.id, OLD.game_id, OLD.team_id, OLD.requested_by, OLD.kind, OLD.new_starts_at, OLD.new_venue, OLD.note, OLD.created_at) THEN
    RAISE EXCEPTION 'only the answer can change' USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER schedule_requests_check BEFORE INSERT OR UPDATE OR DELETE ON schedule_requests
  FOR EACH ROW EXECUTE FUNCTION schedule_requests_check();

ALTER TABLE schedule_requests ENABLE ROW LEVEL SECURITY;
CREATE POLICY requests_read   ON schedule_requests FOR SELECT USING (lba_is_admin_for(team_id));
CREATE POLICY requests_add    ON schedule_requests FOR INSERT WITH CHECK (lba_is_admin_for(team_id));
CREATE POLICY requests_answer ON schedule_requests FOR UPDATE
  USING (lba_is_league_admin()) WITH CHECK (lba_is_league_admin());

-- ---------- telling people, and refunding tickets for cancelled games ----------

ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check
  CHECK (kind IN ('send_confirm_link', 'send_guardian_link', 'notify_contact', 'send_account_link',
                  'send_receipt', 'notify_league', 'refund_order',
                  'notify_game_change', 'refund_game_tickets'));

-- What each order is owed back for a cancelled game. Written once, before Stripe is
-- asked, so a retry asks Stripe for the very same refund and Stripe refunds it once.
-- The money itself is recorded in payment_ledger when Stripe confirms (Stripe is the
-- source of truth).
CREATE TABLE game_refunds (
  game_id       uuid NOT NULL REFERENCES games ON DELETE RESTRICT,
  order_id      uuid NOT NULL REFERENCES orders ON DELETE RESTRICT,
  amount_cents  bigint NOT NULL CHECK (amount_cents BETWEEN 1 AND 99999999),
  created_at    timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (game_id, order_id)
);
CREATE TRIGGER game_refunds_frozen BEFORE UPDATE OR DELETE ON game_refunds
  FOR EACH ROW EXECUTE FUNCTION refuse_change();

-- ---------- who may do what (design D2) ----------

REVOKE ALL ON score_corrections, schedule_requests, game_refunds FROM PUBLIC;
REVOKE ALL ON FUNCTION lba_account_is_league_admin(uuid),
                       lba_correct_basket(uuid, uuid, uuid, uuid, uuid, uuid, uuid, smallint, smallint, text)
  FROM PUBLIC;
GRANT EXECUTE ON FUNCTION lba_account_is_league_admin(uuid),
                          lba_correct_basket(uuid, uuid, uuid, uuid, uuid, uuid, uuid, smallint, smallint, text)
  TO lba_app;
GRANT SELECT ON score_corrections TO lba_app;
GRANT SELECT, INSERT, UPDATE ON schedule_requests TO lba_app;
GRANT SELECT, INSERT ON game_refunds TO lba_app;
