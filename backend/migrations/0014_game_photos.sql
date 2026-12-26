-- Photos can belong to a game (design §13p). Only a game that team played.
ALTER TABLE photos ADD COLUMN game_id uuid REFERENCES games ON DELETE RESTRICT;
CREATE INDEX photos_game ON photos (game_id, created_at) WHERE game_id IS NOT NULL;

CREATE FUNCTION photos_game_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.game_id IS NOT NULL AND NOT EXISTS (
       SELECT 1 FROM games g WHERE g.id = NEW.game_id
         AND NEW.team_id IN (g.home_team_id, g.away_team_id)) THEN
    RAISE EXCEPTION 'that game is not one of this team''s games'
      USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;

CREATE TRIGGER photos_game_check BEFORE INSERT OR UPDATE OF game_id, team_id ON photos
  FOR EACH ROW EXECUTE FUNCTION photos_game_check();
