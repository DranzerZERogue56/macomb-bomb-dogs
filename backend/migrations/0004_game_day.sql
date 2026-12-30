-- Game day: positions, live scoring per player, scorekeepers, availability and team notes.
-- Design: .plans/backend-design-spec.md §13d. Every column is NOT NULL unless a comment says why.

-- ---------- positions and the current quarter ----------

CREATE TYPE player_position AS ENUM ('point_guard', 'shooting_guard', 'small_forward', 'power_forward', 'center');
-- may be empty: a player may not have a position yet
ALTER TABLE roster_entries ADD COLUMN position player_position;

-- may be empty: no quarter until the game starts. 1-4 are quarters, 5-8 overtimes.
ALTER TABLE games ADD COLUMN period smallint CHECK (period BETWEEN 1 AND 8);
UPDATE games SET period = 4 WHERE status IN ('live', 'final') AND period IS NULL;
ALTER TABLE games ADD CONSTRAINT games_period_when_live
  CHECK (status NOT IN ('live', 'final') OR period IS NOT NULL);

-- Locks one game row so a basket and "end game" can't cross. Runs as the table
-- owner because row security hides games from non-admins for locking reads.
CREATE FUNCTION lba_lock_game(p_game uuid) RETURNS SETOF games
LANGUAGE sql SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT * FROM games WHERE id = p_game FOR UPDATE
$$;

-- ---------- what guests may see of a roster ----------
-- "Jordan M." from "Jordan Michael Smith": first word, then the first letter of the last word.
-- Guests never get full names (Ben's choice: some players are under 18).
CREATE FUNCTION lba_public_name(full_name text) RETURNS text
LANGUAGE sql IMMUTABLE AS $$
  SELECT CASE
    WHEN position(' ' IN btrim(full_name)) = 0 THEN btrim(full_name)
    ELSE split_part(btrim(full_name), ' ', 1) || ' '
         || upper(left(regexp_replace(btrim(full_name), '^.*\s', ''), 1)) || '.'
  END
$$;

-- The read login can see this view but not the people table behind it.
CREATE VIEW public_roster AS
  SELECT r.id, r.team_id, r.program_id, r.person_id, r.jersey_number, r.position::text AS position,
         lba_public_name(p.full_name) AS public_name
  FROM roster_entries r JOIN people p ON p.id = r.person_id;

-- ---------- scorekeepers: people handed one game's scorebook ----------

CREATE TABLE game_scorekeepers (
  game_id     uuid NOT NULL REFERENCES games ON DELETE RESTRICT,
  account_id  uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  added_by    uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  created_at  timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (game_id, account_id)
);
CREATE INDEX game_scorekeepers_account ON game_scorekeepers (account_id);

ALTER TABLE game_scorekeepers ENABLE ROW LEVEL SECURITY;
CREATE POLICY scorekeepers_read ON game_scorekeepers FOR SELECT USING (true);
CREATE POLICY scorekeepers_add ON game_scorekeepers FOR INSERT WITH CHECK (EXISTS (
  SELECT 1 FROM games g WHERE g.id = game_id AND (lba_is_admin_for(g.home_team_id) OR lba_is_admin_for(g.away_team_id))));
CREATE POLICY scorekeepers_remove ON game_scorekeepers FOR DELETE USING (EXISTS (
  SELECT 1 FROM games g WHERE g.id = game_id AND (lba_is_admin_for(g.home_team_id) OR lba_is_admin_for(g.away_team_id))));

-- Who may keep score: a scorekeeper for this game, an admin of either team, or a league admin.
-- (The server also requires admins to have passed two-step login.)
CREATE FUNCTION lba_can_score(p_game uuid, p_account uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM game_scorekeepers s WHERE s.game_id = p_game AND s.account_id = p_account)
      OR EXISTS (SELECT 1 FROM account_roles r JOIN games g ON g.id = p_game
                 WHERE r.account_id = p_account
                   AND (r.role = 'league_admin' OR r.team_id IN (g.home_team_id, g.away_team_id)))
$$;

CREATE FUNCTION lba_is_game_admin(p_game uuid, p_account uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT EXISTS (SELECT 1 FROM account_roles r JOIN games g ON g.id = p_game
                 WHERE r.account_id = p_account
                   AND (r.role = 'league_admin' OR r.team_id IN (g.home_team_id, g.away_team_id)))
$$;

-- ---------- points, one row per basket ----------
-- Add-only. A mistake is undone by marking the row void (once), never by editing or deleting it,
-- so two scorekeepers tapping at the same moment both count and the history stays whole.

CREATE TABLE score_events (
  id          uuid PRIMARY KEY,
  game_id     uuid NOT NULL REFERENCES games ON DELETE RESTRICT,
  team_id     uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  -- may be empty: points the scorekeeper couldn't credit to a player ("Team")
  person_id   uuid REFERENCES people ON DELETE RESTRICT,
  points      smallint NOT NULL CHECK (points BETWEEN 1 AND 3),
  period      smallint NOT NULL CHECK (period BETWEEN 1 AND 8),
  created_by  uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  created_at  timestamptz NOT NULL DEFAULT now(),
  -- may be empty: set once, when the basket is undone
  voided_at   timestamptz,
  -- may be empty: set together with voided_at
  voided_by   uuid REFERENCES accounts ON DELETE RESTRICT,
  CHECK ((voided_at IS NULL) = (voided_by IS NULL))
);
CREATE INDEX score_events_game ON score_events (game_id, created_at);
CREATE INDEX score_events_person ON score_events (person_id) WHERE person_id IS NOT NULL;

CREATE FUNCTION score_events_check() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
  g games%ROWTYPE;
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'points are never deleted; mark them void' USING ERRCODE = 'insufficient_privilege';
  END IF;
  SELECT * INTO g FROM lba_lock_game(NEW.game_id);
  IF g.status IS DISTINCT FROM 'live' THEN
    RAISE EXCEPTION 'points can only change while the game is live' USING ERRCODE = 'check_violation';
  END IF;
  IF NOT lba_can_score(NEW.game_id, coalesce(NEW.voided_by, NEW.created_by)) THEN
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
CREATE TRIGGER score_events_check BEFORE INSERT OR UPDATE OR DELETE ON score_events
  FOR EACH ROW EXECUTE FUNCTION score_events_check();

-- The game's score is always the sum of its points that aren't void. Runs as the
-- table owner so scorekeepers (who can't edit games) still move the scoreboard.
CREATE FUNCTION score_events_total() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
  PERFORM set_config('lba.scoring', 'true', true);
  UPDATE games g
     SET home_score = (SELECT coalesce(sum(points), 0) FROM score_events s
                       WHERE s.game_id = g.id AND s.team_id = g.home_team_id AND s.voided_at IS NULL),
         away_score = (SELECT coalesce(sum(points), 0) FROM score_events s
                       WHERE s.game_id = g.id AND s.team_id = g.away_team_id AND s.voided_at IS NULL)
   WHERE g.id = NEW.game_id;
  PERFORM set_config('lba.scoring', '', true);
  RETURN NULL;
END $$;
CREATE TRIGGER score_events_total AFTER INSERT OR UPDATE ON score_events
  FOR EACH ROW EXECUTE FUNCTION score_events_total();

-- Once a game is scored basket by basket, nobody can type a different score over it.
CREATE FUNCTION games_check_score() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF (NEW.home_score, NEW.away_score) IS DISTINCT FROM (OLD.home_score, OLD.away_score)
     AND coalesce(current_setting('lba.scoring', true), '') <> 'true'
     AND EXISTS (SELECT 1 FROM score_events WHERE game_id = NEW.id) THEN
    RAISE EXCEPTION 'this game is scored basket by basket; fix it in the scorebook'
      USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER games_check_score BEFORE UPDATE ON games
  FOR EACH ROW EXECUTE FUNCTION games_check_score();

-- ---------- the game clock: start, quarters, end, reopen ----------
-- Scorekeepers can't edit games directly; this is their only way to move one.
-- Returns false when the move isn't allowed from the game's current state.
CREATE FUNCTION lba_game_clock(p_game uuid, p_account uuid, p_action text) RETURNS boolean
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
    IF NOT lba_is_game_admin(p_game, p_account) THEN
      RAISE EXCEPTION 'only team or league admins can reopen a game' USING ERRCODE = 'insufficient_privilege';
    END IF;
    UPDATE games SET status = 'live' WHERE id = p_game AND status = 'final';
  ELSE
    RAISE EXCEPTION 'unknown clock action' USING ERRCODE = 'check_violation';
  END IF;
  GET DIAGNOSTICS done = ROW_COUNT;
  RETURN done = 1;
END $$;

-- ---------- availability: players say if they'll make a game ----------

CREATE TYPE availability AS ENUM ('in', 'out');

CREATE TABLE player_availability (
  game_id     uuid NOT NULL REFERENCES games ON DELETE RESTRICT,
  person_id   uuid NOT NULL REFERENCES people ON DELETE RESTRICT,
  status      availability NOT NULL,
  updated_at  timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (game_id, person_id)
);
CREATE TRIGGER player_availability_updated BEFORE UPDATE ON player_availability
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE FUNCTION player_availability_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NOT EXISTS (
       SELECT 1 FROM games g JOIN roster_entries r
         ON r.program_id = g.program_id AND r.team_id IN (g.home_team_id, g.away_team_id)
       WHERE g.id = NEW.game_id AND r.person_id = NEW.person_id
         AND g.status IN ('scheduled', 'postponed') AND g.starts_at > now()) THEN
    RAISE EXCEPTION 'only players in an upcoming game can answer for it' USING ERRCODE = 'check_violation';
  END IF;
  IF TG_OP = 'UPDATE' AND (NEW.game_id, NEW.person_id) IS DISTINCT FROM (OLD.game_id, OLD.person_id) THEN
    RAISE EXCEPTION 'only the answer can change' USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER player_availability_check BEFORE INSERT OR UPDATE ON player_availability
  FOR EACH ROW EXECUTE FUNCTION player_availability_check();

-- ---------- team notes from the manager ----------

CREATE TABLE team_notes (
  id          uuid PRIMARY KEY,
  team_id     uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  -- may be empty: a note for the whole team rather than one game
  game_id     uuid REFERENCES games ON DELETE RESTRICT,
  body        text NOT NULL CHECK (length(body) BETWEEN 1 AND 1000),
  created_by  uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX team_notes_team ON team_notes (team_id, created_at DESC);
CREATE TRIGGER team_notes_frozen BEFORE UPDATE ON team_notes
  FOR EACH ROW EXECUTE FUNCTION refuse_change();

CREATE FUNCTION team_notes_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.game_id IS NOT NULL AND NOT EXISTS (
       SELECT 1 FROM games g WHERE g.id = NEW.game_id AND NEW.team_id IN (g.home_team_id, g.away_team_id)) THEN
    RAISE EXCEPTION 'that team is not in this game' USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER team_notes_check BEFORE INSERT ON team_notes
  FOR EACH ROW EXECUTE FUNCTION team_notes_check();

ALTER TABLE team_notes ENABLE ROW LEVEL SECURITY;
CREATE POLICY team_notes_read   ON team_notes FOR SELECT USING (true);
CREATE POLICY team_notes_add    ON team_notes FOR INSERT WITH CHECK (lba_is_admin_for(team_id));
CREATE POLICY team_notes_remove ON team_notes FOR DELETE USING (lba_is_admin_for(team_id));

-- ---------- who may do what (design D2) ----------

REVOKE ALL ON game_scorekeepers, score_events, player_availability, team_notes, public_roster FROM PUBLIC;
REVOKE ALL ON FUNCTION lba_lock_game(uuid), lba_can_score(uuid, uuid), lba_is_game_admin(uuid, uuid),
                       lba_game_clock(uuid, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION lba_lock_game(uuid), lba_can_score(uuid, uuid), lba_is_game_admin(uuid, uuid),
                          lba_game_clock(uuid, uuid, text) TO lba_app;
GRANT SELECT, INSERT, DELETE ON game_scorekeepers, team_notes TO lba_app;
GRANT SELECT, INSERT, UPDATE ON score_events, player_availability TO lba_app;
GRANT SELECT ON public_roster TO lba_app, lba_read;
GRANT SELECT ON score_events TO lba_read;
