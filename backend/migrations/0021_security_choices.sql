-- Ben's choices from the security review (design §22).

-- Only the home team's coach (or a league admin) sets a game's tickets.
DROP POLICY tickets_add ON ticket_inventory;
DROP POLICY tickets_change ON ticket_inventory;
CREATE POLICY tickets_add ON ticket_inventory FOR INSERT WITH CHECK (EXISTS (
  SELECT 1 FROM games g WHERE g.id = game_id AND lba_is_admin_for(g.home_team_id)));
CREATE POLICY tickets_change ON ticket_inventory FOR UPDATE USING (EXISTS (
  SELECT 1 FROM games g WHERE g.id = game_id AND lba_is_admin_for(g.home_team_id)));

-- Sign-ups that were never finished lose their personal details.
ALTER TABLE registrations ADD COLUMN erased_at timestamptz;

-- Signatures stay frozen, except for that one erasure. The website's own login
-- has no right to change them, so only the function below can use this.
CREATE FUNCTION signatures_frozen_unless_erasing() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'UPDATE' AND current_setting('lba.erasing', true) = 'on' THEN
    RETURN NEW;
  END IF;
  RAISE EXCEPTION '% rows can never be changed or deleted', TG_TABLE_NAME
    USING ERRCODE = 'insufficient_privilege';
END $$;
DROP TRIGGER signatures_frozen ON signatures;
CREATE TRIGGER signatures_frozen BEFORE UPDATE OR DELETE ON signatures
  FOR EACH ROW EXECUTE FUNCTION signatures_frozen_unless_erasing();

CREATE FUNCTION lba_erase_unfinished(days integer) RETURNS bigint
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  ids uuid[];
  players uuid[];
  player uuid;
  nobody constant text := 'erased@erased.invalid';
  nophone constant text := '+12002000000';
BEGIN
  SELECT coalesce(array_agg(id), '{}'),
         coalesce(array_agg(DISTINCT person_id) FILTER (WHERE person_id IS NOT NULL), '{}')
    INTO ids, players
    FROM registrations
   WHERE status = 'expired' AND erased_at IS NULL
     AND updated_at < now() - make_interval(days => greatest(days, 1));

  UPDATE registrations SET email = nobody, full_name = 'Erased', phone = nophone,
         date_of_birth = DATE '1900-01-02', emergency_name = 'Erased',
         emergency_phone = nophone, person_id = NULL, erased_at = now()
   WHERE id = ANY(ids);
  UPDATE registration_guardians SET full_name = 'Erased', email = nobody, phone = nophone
   WHERE registration_id = ANY(ids);
  PERFORM set_config('lba.erasing', 'on', true);
  UPDATE signatures SET typed_name = 'Erased', signer_email = nobody,
         ip = '0.0.0.0', user_agent = ''
   WHERE registration_id = ANY(ids);
  PERFORM set_config('lba.erasing', 'off', true);

  -- The player record too, unless anything else still refers to it.
  FOREACH player IN ARRAY players LOOP
    BEGIN
      DELETE FROM people WHERE id = player;
    EXCEPTION WHEN foreign_key_violation THEN
      NULL;
    END;
  END LOOP;
  RETURN cardinality(ids);
END $$;
REVOKE ALL ON FUNCTION lba_erase_unfinished(integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION lba_erase_unfinished(integer) TO lba_app;
