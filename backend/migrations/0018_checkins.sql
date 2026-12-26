-- Phase F: players tap "I'm here" at the gym (design §13t).
-- Open from 60 minutes before tip-off until the game ends (or, if nobody
-- marks it finished, 3 hours after the start time). Players on either
-- roster only. A check-in can't be changed or removed.

CREATE FUNCTION lba_checkin_open(p_game uuid, p_person uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
  SELECT EXISTS (
    SELECT 1 FROM games g
    JOIN roster_entries r
      ON r.program_id = g.program_id AND r.team_id IN (g.home_team_id, g.away_team_id)
    WHERE g.id = p_game AND r.person_id = p_person
      AND g.away_team_id IS NOT NULL
      AND now() >= g.starts_at - interval '60 minutes'
      AND (g.status = 'live'
           OR (g.status = 'scheduled' AND now() < g.starts_at + interval '3 hours')))
$$;

CREATE TABLE game_checkins (
  game_id        uuid NOT NULL REFERENCES games ON DELETE RESTRICT,
  person_id      uuid NOT NULL REFERENCES people ON DELETE RESTRICT,
  checked_in_at  timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (game_id, person_id)
);

CREATE FUNCTION game_checkins_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP <> 'INSERT' THEN
    RAISE EXCEPTION 'check-ins can''t be changed or removed' USING ERRCODE = 'check_violation';
  END IF;
  IF NOT lba_checkin_open(NEW.game_id, NEW.person_id) THEN
    RAISE EXCEPTION 'check-in is closed for this player and game' USING ERRCODE = 'check_violation';
  END IF;
  NEW.checked_in_at := now();
  RETURN NEW;
END $$;
CREATE TRIGGER game_checkins_check BEFORE INSERT OR UPDATE OR DELETE ON game_checkins
  FOR EACH ROW EXECUTE FUNCTION game_checkins_check();

REVOKE ALL ON game_checkins FROM PUBLIC;
GRANT SELECT, INSERT ON game_checkins TO lba_app;
