-- Coaches propose games and ask for score fixes; teams add YouTube videos (design §13m).
-- Ben's rules:
-- - A team's coaches propose a new game (opponent, time, place). It goes on the
--   schedule only when a league admin approves. The other team's coaches are told.
-- - A coach asks for an exact score fix (this basket, the right player or points).
--   A league admin approves and the fix is made for them, with the coach's reason.
-- - Videos are YouTube links. Coaches add them for their own team and its
--   finished games; league admins for any team. Game film is a video tied to a
--   finished game.

-- ---------- who to tell ----------

-- The emails of the coaches (team admins) of these teams. Used by the worker,
-- which isn't signed in as anyone, so it runs with the owner's rights.
CREATE FUNCTION lba_team_manager_emails(p_teams uuid[])
RETURNS TABLE (email text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT DISTINCT a.email
  FROM account_roles r JOIN accounts a ON a.id = r.account_id
  WHERE r.role = 'team_admin' AND r.team_id = ANY (p_teams)
$$;

-- ---------- game proposals ----------

CREATE TABLE game_proposals (
  id                uuid PRIMARY KEY,
  program_id        uuid NOT NULL REFERENCES programs ON DELETE RESTRICT,
  -- the team whose coach proposed it
  team_id           uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  opponent_team_id  uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  proposer_home     boolean NOT NULL,
  starts_at         timestamptz NOT NULL,
  venue             text NOT NULL CHECK (length(btrim(venue)) BETWEEN 1 AND 120),
  -- may be empty: a note to the league is optional
  note              text CHECK (length(btrim(note)) BETWEEN 3 AND 500),
  requested_by      uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  status            request_status NOT NULL DEFAULT 'pending',
  -- may be empty: set once, when a league admin decides
  decided_by        uuid REFERENCES accounts ON DELETE RESTRICT,
  -- may be empty: set together with decided_by
  decided_at        timestamptz,
  -- may be empty: the league may say why, or not
  answer            text CHECK (length(answer) BETWEEN 1 AND 500),
  -- may be empty: the game made when it was approved
  game_id           uuid UNIQUE REFERENCES games ON DELETE RESTRICT,
  created_at        timestamptz NOT NULL DEFAULT now(),
  CHECK (team_id <> opponent_team_id),
  CHECK ((status = 'pending') = (decided_by IS NULL)),
  CHECK ((decided_by IS NULL) = (decided_at IS NULL)),
  CHECK ((status = 'approved') = (game_id IS NOT NULL))
);
CREATE INDEX game_proposals_pending ON game_proposals (created_at) WHERE status = 'pending';
CREATE INDEX game_proposals_team ON game_proposals (team_id, created_at DESC);
CREATE INDEX game_proposals_opponent ON game_proposals (opponent_team_id, created_at DESC);
-- The same game can't be waiting twice.
CREATE UNIQUE INDEX game_proposals_one_open ON game_proposals (team_id, opponent_team_id, starts_at)
  WHERE status = 'pending';

CREATE FUNCTION game_proposals_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF NEW.status <> 'pending' OR NEW.game_id IS NOT NULL THEN
      RAISE EXCEPTION 'a new proposal starts out waiting' USING ERRCODE = 'check_violation';
    END IF;
    IF NEW.starts_at <= now() THEN
      RAISE EXCEPTION 'propose games in the future' USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
  END IF;
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'proposals are kept' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF OLD.status <> 'pending' THEN
    RAISE EXCEPTION 'this proposal was already answered' USING ERRCODE = 'check_violation';
  END IF;
  IF (NEW.id, NEW.program_id, NEW.team_id, NEW.opponent_team_id, NEW.proposer_home, NEW.starts_at,
      NEW.venue, NEW.note, NEW.requested_by, NEW.created_at)
     IS DISTINCT FROM
     (OLD.id, OLD.program_id, OLD.team_id, OLD.opponent_team_id, OLD.proposer_home, OLD.starts_at,
      OLD.venue, OLD.note, OLD.requested_by, OLD.created_at) THEN
    RAISE EXCEPTION 'only the answer can change' USING ERRCODE = 'check_violation';
  END IF;
  IF NEW.game_id IS NOT NULL AND NOT EXISTS (
       SELECT 1 FROM games g WHERE g.id = NEW.game_id AND g.program_id = NEW.program_id
         AND g.starts_at = NEW.starts_at AND g.venue = NEW.venue
         AND ((NEW.proposer_home AND g.home_team_id = NEW.team_id AND g.away_team_id = NEW.opponent_team_id)
           OR (NOT NEW.proposer_home AND g.home_team_id = NEW.opponent_team_id AND g.away_team_id = NEW.team_id))) THEN
    RAISE EXCEPTION 'the approved game must be the one proposed' USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER game_proposals_check BEFORE INSERT OR UPDATE OR DELETE ON game_proposals
  FOR EACH ROW EXECUTE FUNCTION game_proposals_check();

ALTER TABLE game_proposals ENABLE ROW LEVEL SECURITY;
-- Both teams' coaches can see it; only the proposing team can add it.
CREATE POLICY proposals_read   ON game_proposals FOR SELECT
  USING (lba_is_admin_for(team_id) OR lba_is_admin_for(opponent_team_id));
CREATE POLICY proposals_add    ON game_proposals FOR INSERT WITH CHECK (lba_is_admin_for(team_id));
CREATE POLICY proposals_answer ON game_proposals FOR UPDATE
  USING (lba_is_league_admin()) WITH CHECK (lba_is_league_admin());

-- ---------- score fix requests ----------

CREATE TABLE score_fix_requests (
  id             uuid PRIMARY KEY,
  game_id        uuid NOT NULL REFERENCES games ON DELETE RESTRICT,
  -- the coach's team, which played in the game
  team_id        uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  requested_by   uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  -- may be empty: no basket when asking to add a missed one
  old_event      uuid REFERENCES score_events ON DELETE RESTRICT,
  -- take the basket away with nothing in its place
  remove         boolean NOT NULL,
  -- may be empty (all four): empty when the basket is only taken away
  new_team_id    uuid REFERENCES teams ON DELETE RESTRICT,
  -- may be empty: points not credited to one player ("Team")
  new_person_id  uuid REFERENCES people ON DELETE RESTRICT,
  -- may be empty: see new_team_id
  new_points     smallint CHECK (new_points BETWEEN 1 AND 3),
  -- may be empty: see new_team_id
  new_period     smallint CHECK (new_period BETWEEN 1 AND 8),
  reason         text NOT NULL CHECK (length(btrim(reason)) BETWEEN 3 AND 300),
  status         request_status NOT NULL DEFAULT 'pending',
  -- may be empty: set once, when a league admin decides
  decided_by     uuid REFERENCES accounts ON DELETE RESTRICT,
  -- may be empty: set together with decided_by
  decided_at     timestamptz,
  -- may be empty: the league may say why, or not
  answer         text CHECK (length(answer) BETWEEN 1 AND 500),
  -- may be empty: the fix made when it was approved
  correction_id  uuid UNIQUE REFERENCES score_corrections ON DELETE RESTRICT,
  created_at     timestamptz NOT NULL DEFAULT now(),
  CHECK (remove = (new_team_id IS NULL)),
  CHECK ((new_team_id IS NULL) = (new_points IS NULL) AND (new_points IS NULL) = (new_period IS NULL)),
  CHECK (new_person_id IS NULL OR new_team_id IS NOT NULL),
  CHECK (old_event IS NOT NULL OR NOT remove),
  CHECK ((status = 'pending') = (decided_by IS NULL)),
  CHECK ((decided_by IS NULL) = (decided_at IS NULL)),
  CHECK ((status = 'approved') = (correction_id IS NOT NULL))
);
CREATE INDEX score_fix_requests_pending ON score_fix_requests (created_at) WHERE status = 'pending';
CREATE INDEX score_fix_requests_game ON score_fix_requests (game_id, created_at DESC);
-- One open request per basket.
CREATE UNIQUE INDEX score_fix_requests_one_open ON score_fix_requests (old_event)
  WHERE status = 'pending' AND old_event IS NOT NULL;

CREATE FUNCTION score_fix_requests_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'INSERT' THEN
    IF NOT EXISTS (SELECT 1 FROM games g WHERE g.id = NEW.game_id
                     AND NEW.team_id IN (g.home_team_id, g.away_team_id)
                     AND g.status IN ('live', 'final')
                     AND (NEW.new_team_id IS NULL OR NEW.new_team_id IN (g.home_team_id, g.away_team_id))) THEN
      RAISE EXCEPTION 'teams can only ask to fix their own live or finished games' USING ERRCODE = 'check_violation';
    END IF;
    IF NEW.old_event IS NOT NULL AND NOT EXISTS (
         SELECT 1 FROM score_events e WHERE e.id = NEW.old_event AND e.game_id = NEW.game_id AND e.voided_at IS NULL) THEN
      RAISE EXCEPTION 'that basket is not on this game''s score' USING ERRCODE = 'check_violation';
    END IF;
    IF NEW.status <> 'pending' OR NEW.correction_id IS NOT NULL THEN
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
  IF (NEW.id, NEW.game_id, NEW.team_id, NEW.requested_by, NEW.old_event, NEW.remove, NEW.new_team_id,
      NEW.new_person_id, NEW.new_points, NEW.new_period, NEW.reason, NEW.created_at)
     IS DISTINCT FROM
     (OLD.id, OLD.game_id, OLD.team_id, OLD.requested_by, OLD.old_event, OLD.remove, OLD.new_team_id,
      OLD.new_person_id, OLD.new_points, OLD.new_period, OLD.reason, OLD.created_at) THEN
    RAISE EXCEPTION 'only the answer can change' USING ERRCODE = 'check_violation';
  END IF;
  IF NEW.correction_id IS NOT NULL AND NOT EXISTS (
       SELECT 1 FROM score_corrections c WHERE c.id = NEW.correction_id AND c.game_id = NEW.game_id
         AND c.old_event IS NOT DISTINCT FROM NEW.old_event) THEN
    RAISE EXCEPTION 'the fix must be the one asked for' USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER score_fix_requests_check BEFORE INSERT OR UPDATE OR DELETE ON score_fix_requests
  FOR EACH ROW EXECUTE FUNCTION score_fix_requests_check();

ALTER TABLE score_fix_requests ENABLE ROW LEVEL SECURITY;
-- Coaches of either team in the game can see it; only a playing team can ask.
CREATE POLICY fix_requests_read ON score_fix_requests FOR SELECT
  USING (lba_is_admin_for(team_id) OR EXISTS (
    SELECT 1 FROM games g WHERE g.id = game_id
      AND (lba_is_admin_for(g.home_team_id) OR lba_is_admin_for(g.away_team_id))));
CREATE POLICY fix_requests_add    ON score_fix_requests FOR INSERT WITH CHECK (lba_is_admin_for(team_id));
CREATE POLICY fix_requests_answer ON score_fix_requests FOR UPDATE
  USING (lba_is_league_admin()) WITH CHECK (lba_is_league_admin());

-- ---------- videos ----------

CREATE TYPE video_kind AS ENUM ('clip', 'game_film');

CREATE TABLE videos (
  id          uuid PRIMARY KEY,
  team_id     uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  -- may be empty: only game film belongs to a game
  game_id     uuid REFERENCES games ON DELETE RESTRICT,
  kind        video_kind NOT NULL,
  -- only the video's ID is kept, never the link as typed
  youtube_id  text NOT NULL CHECK (youtube_id ~ '^[A-Za-z0-9_-]{11}$'),
  title       text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 120),
  added_by    uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  created_at  timestamptz NOT NULL DEFAULT now(),
  CHECK ((kind = 'game_film') = (game_id IS NOT NULL)),
  UNIQUE (team_id, youtube_id)
);
CREATE INDEX videos_new ON videos (created_at DESC, id);
CREATE INDEX videos_game ON videos (game_id) WHERE game_id IS NOT NULL;

CREATE FUNCTION videos_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' THEN
    RAISE EXCEPTION 'videos are removed and added again, not changed' USING ERRCODE = 'check_violation';
  END IF;
  IF NEW.game_id IS NOT NULL AND NOT EXISTS (
       SELECT 1 FROM games g WHERE g.id = NEW.game_id AND g.status = 'final'
         AND NEW.team_id IN (g.home_team_id, g.away_team_id)) THEN
    RAISE EXCEPTION 'game film is for this team''s finished games' USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER videos_check BEFORE INSERT OR UPDATE ON videos
  FOR EACH ROW EXECUTE FUNCTION videos_check();

ALTER TABLE videos ENABLE ROW LEVEL SECURITY;
CREATE POLICY videos_read   ON videos FOR SELECT USING (true);
CREATE POLICY videos_add    ON videos FOR INSERT WITH CHECK (lba_is_admin_for(team_id));
CREATE POLICY videos_remove ON videos FOR DELETE USING (lba_is_admin_for(team_id));

-- ---------- emails ----------

ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check
  CHECK (kind IN ('send_confirm_link', 'send_guardian_link', 'notify_contact', 'send_account_link',
                  'send_receipt', 'notify_league', 'refund_order',
                  'notify_game_change', 'refund_game_tickets', 'notify_offer', 'notify_offer_guardian',
                  'notify_move', 'notify_added', 'notify_admins'));

-- ---------- who may do what (design D2) ----------

REVOKE ALL ON game_proposals, score_fix_requests, videos FROM PUBLIC;
REVOKE ALL ON FUNCTION lba_team_manager_emails(uuid[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION lba_team_manager_emails(uuid[]) TO lba_app;
GRANT SELECT, INSERT, UPDATE ON game_proposals, score_fix_requests TO lba_app;
GRANT SELECT, INSERT, DELETE ON videos TO lba_app;
GRANT SELECT ON videos TO lba_read;
