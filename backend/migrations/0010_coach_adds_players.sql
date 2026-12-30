-- Coaches add players by hand (Ben, 2026-12-24; design §13k).
-- 1. A signed-up free agent: an adult joins at once; a player under 18 joins
--    once their parent or guardian on record approves (same approval as offers).
-- 2. A walk-on: just a name, for someone who never signed up. The coach confirms
--    they are 18 or older (under-18s must sign up with a parent). Walk-ons have no
--    email, phone, birth date or account, so they get no emails and can't log in.

ALTER TABLE people ADD COLUMN walk_on boolean NOT NULL DEFAULT false;
-- may be empty: only walk-ons record which team added them
ALTER TABLE people ADD COLUMN added_by_team uuid REFERENCES teams ON DELETE RESTRICT;
-- may be empty for walk-ons only (checked below)
ALTER TABLE people ALTER COLUMN email DROP NOT NULL;
-- may be empty for walk-ons only (checked below)
ALTER TABLE people ALTER COLUMN phone DROP NOT NULL;
-- may be empty for walk-ons only (checked below)
ALTER TABLE people ALTER COLUMN date_of_birth DROP NOT NULL;
-- may be empty for walk-ons only (checked below)
ALTER TABLE people ALTER COLUMN email_verified_at DROP NOT NULL;
ALTER TABLE people ADD CONSTRAINT people_signed_up_have_details CHECK (
  walk_on OR (email IS NOT NULL AND phone IS NOT NULL AND date_of_birth IS NOT NULL
              AND email_verified_at IS NOT NULL AND added_by_team IS NULL));
ALTER TABLE people ADD CONSTRAINT people_walk_ons_have_none CHECK (
  NOT walk_on OR (email IS NULL AND phone IS NULL AND date_of_birth IS NULL
                  AND email_verified_at IS NULL AND added_by_team IS NOT NULL));

-- The coach adds a signed-up free agent. Goes through an offer so the record
-- is kept and the player's other open offers are closed. Returns 'added', or
-- 'waiting_for_guardian' for a player under 18.
-- Errors: 42501 not this team's admin; P0002 no finished sign-up;
-- 23514 already on a team this season; 23505 that number is taken.
CREATE FUNCTION lba_coach_add(p_team uuid, p_registration uuid, p_offer uuid, p_entry uuid,
                              p_number smallint, p_position player_position, p_by uuid)
RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  who uuid;
  prog uuid;
BEGIN
  IF NOT lba_is_admin_for(p_team) THEN
    RAISE EXCEPTION 'not your team' USING ERRCODE = 'insufficient_privilege';
  END IF;
  SELECT r.person_id, r.program_id INTO who, prog
    FROM registrations r WHERE r.id = p_registration AND r.status = 'confirmed' AND r.person_id IS NOT NULL;
  IF who IS NULL THEN
    RAISE EXCEPTION 'that player has not finished signing up' USING ERRCODE = 'no_data_found';
  END IF;
  -- One coach-add at a time per player.
  PERFORM 1 FROM people WHERE id = who FOR UPDATE;
  IF EXISTS (SELECT 1 FROM roster_entries e WHERE e.program_id = prog AND e.person_id = who) THEN
    RAISE EXCEPTION 'that player is already on a team this season' USING ERRCODE = 'check_violation';
  END IF;
  IF p_number IS NOT NULL AND EXISTS (SELECT 1 FROM roster_entries e
       WHERE e.team_id = p_team AND e.program_id = prog AND e.jersey_number = p_number) THEN
    RAISE EXCEPTION 'that number is taken' USING ERRCODE = 'unique_violation';
  END IF;
  -- This team's own open offer is replaced by the add.
  UPDATE team_offers SET status = 'withdrawn', answered_at = now()
   WHERE team_id = p_team AND program_id = prog AND person_id = who AND status = 'pending';
  INSERT INTO team_offers (id, program_id, team_id, person_id, jersey_number, position, note, offered_by)
  VALUES (p_offer, prog, p_team, who, p_number, p_position, 'Added by the coach.', p_by);
  IF lba_is_minor(who) THEN
    UPDATE team_offers SET player_ok_at = now() WHERE id = p_offer;
    RETURN 'waiting_for_guardian';
  END IF;
  PERFORM lba_join_from_offer(p_offer, p_entry);
  RETURN 'added';
END $$;

-- The coach adds a walk-on by name. Errors: 42501 not this team's admin;
-- P0002 no such program; 23505 that number is taken.
CREATE FUNCTION lba_add_walk_on(p_team uuid, p_program uuid, p_person uuid, p_entry uuid,
                                p_name text, p_number smallint, p_position player_position)
RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
BEGIN
  IF NOT lba_is_admin_for(p_team) THEN
    RAISE EXCEPTION 'not your team' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF NOT EXISTS (SELECT 1 FROM programs WHERE id = p_program) THEN
    RAISE EXCEPTION 'no such season' USING ERRCODE = 'no_data_found';
  END IF;
  IF p_number IS NOT NULL AND EXISTS (SELECT 1 FROM roster_entries e
       WHERE e.team_id = p_team AND e.program_id = p_program AND e.jersey_number = p_number) THEN
    RAISE EXCEPTION 'that number is taken' USING ERRCODE = 'unique_violation';
  END IF;
  INSERT INTO people (id, full_name, walk_on, added_by_team) VALUES (p_person, p_name, true, p_team);
  INSERT INTO roster_entries (id, team_id, program_id, person_id, jersey_number, position)
  VALUES (p_entry, p_team, p_program, p_person, p_number, p_position);
  RETURN p_entry;
END $$;

REVOKE ALL ON FUNCTION lba_coach_add(uuid, uuid, uuid, uuid, smallint, player_position, uuid),
  lba_add_walk_on(uuid, uuid, uuid, uuid, text, smallint, player_position) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION lba_coach_add(uuid, uuid, uuid, uuid, smallint, player_position, uuid),
  lba_add_walk_on(uuid, uuid, uuid, uuid, text, smallint, player_position) TO lba_app;

ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check
  CHECK (kind IN ('send_confirm_link', 'send_guardian_link', 'notify_contact', 'send_account_link',
                  'send_receipt', 'notify_league', 'refund_order',
                  'notify_game_change', 'refund_game_tickets', 'notify_offer', 'notify_offer_guardian',
                  'notify_move', 'notify_added'));
