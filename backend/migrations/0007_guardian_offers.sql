-- A parent or guardian must approve before a player under 18 joins a team.
-- Ben's rule (2026-12-23). The player says yes first; the offer then waits for
-- the guardian on record (the one on the player's sign-up for that season), who
-- approves or turns it down from their own account. Design: §13f.

-- may be empty: set when a player under 18 says yes and the offer waits for their guardian
ALTER TABLE team_offers ADD COLUMN player_ok_at timestamptz;

-- Only the answer changes, once; and "the player said yes" can be set once while open.
CREATE OR REPLACE FUNCTION team_offers_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'offers are kept' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF TG_OP = 'INSERT' THEN
    IF NEW.status <> 'pending' OR NEW.player_ok_at IS NOT NULL THEN
      RAISE EXCEPTION 'a new offer starts out waiting' USING ERRCODE = 'check_violation';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM registrations r
                   WHERE r.program_id = NEW.program_id AND r.person_id = NEW.person_id AND r.status = 'confirmed')
       OR EXISTS (SELECT 1 FROM roster_entries e
                  WHERE e.program_id = NEW.program_id AND e.person_id = NEW.person_id) THEN
      RAISE EXCEPTION 'that player is not a free agent this season' USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
  END IF;
  IF OLD.status <> 'pending' THEN
    RAISE EXCEPTION 'this offer was already answered' USING ERRCODE = 'check_violation';
  END IF;
  IF OLD.player_ok_at IS NOT NULL AND NEW.player_ok_at IS DISTINCT FROM OLD.player_ok_at THEN
    RAISE EXCEPTION 'the player already said yes' USING ERRCODE = 'check_violation';
  END IF;
  IF (NEW.id, NEW.program_id, NEW.team_id, NEW.person_id, NEW.jersey_number, NEW.position, NEW.note, NEW.offered_by, NEW.created_at)
     IS DISTINCT FROM
     (OLD.id, OLD.program_id, OLD.team_id, OLD.person_id, OLD.jersey_number, OLD.position, OLD.note, OLD.offered_by, OLD.created_at) THEN
    RAISE EXCEPTION 'only the answer can change' USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;

-- Admins still may only withdraw; they can't mark "the player said yes".
DROP POLICY offers_withdraw ON team_offers;
CREATE POLICY offers_withdraw ON team_offers FOR UPDATE
  USING (lba_is_admin_for(team_id)) WITH CHECK (lba_is_admin_for(team_id) AND status = 'withdrawn');

-- Under 18 today.
CREATE FUNCTION lba_is_minor(p_person uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT p.date_of_birth > current_date - interval '18 years' FROM people p WHERE p.id = p_person
$$;

-- Is this login the guardian on record for the player's sign-up this season?
CREATE FUNCTION lba_is_guardian_for(p_account uuid, p_person uuid, p_program uuid) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT EXISTS (
    SELECT 1 FROM accounts a
    JOIN registration_guardians g ON g.email = a.email AND g.consented_at IS NOT NULL
    JOIN registrations r ON r.id = g.registration_id
    WHERE a.id = p_account AND a.email_verified_at IS NOT NULL
      AND r.person_id = p_person AND r.program_id = p_program AND r.status = 'confirmed')
$$;

-- Puts the player on the team from an open offer (keeping the number if it's
-- free) and withdraws their other open offers that season. Internal only.
CREATE FUNCTION lba_join_from_offer(p_offer uuid, p_entry uuid) RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  o team_offers%ROWTYPE;
  num smallint;
BEGIN
  SELECT * INTO o FROM team_offers WHERE id = p_offer;
  num := o.jersey_number;
  IF num IS NOT NULL AND EXISTS (SELECT 1 FROM roster_entries e
                                 WHERE e.team_id = o.team_id AND e.program_id = o.program_id AND e.jersey_number = num) THEN
    num := NULL;
  END IF;
  -- Fails (unique rule) if they joined another team in the meantime.
  INSERT INTO roster_entries (id, team_id, program_id, person_id, jersey_number, position)
  VALUES (p_entry, o.team_id, o.program_id, o.person_id, num, o.position);
  UPDATE team_offers SET status = 'accepted', answered_at = now() WHERE id = p_offer;
  UPDATE team_offers SET status = 'withdrawn', answered_at = now()
   WHERE person_id = o.person_id AND program_id = o.program_id AND status = 'pending' AND id <> p_offer;
  RETURN p_entry;
END $$;

-- The player says yes or no. An adult's yes joins the team at once. A yes from
-- a player under 18 marks the offer and waits for their guardian (returns null).
DROP FUNCTION lba_answer_offer(uuid, uuid, boolean, uuid);
CREATE FUNCTION lba_answer_offer(p_offer uuid, p_account uuid, p_accept boolean, p_entry uuid)
RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  o team_offers%ROWTYPE;
  me uuid;
BEGIN
  me := lba_person_for(p_account);
  SELECT * INTO o FROM team_offers WHERE id = p_offer FOR UPDATE;
  IF o.id IS NULL OR me IS NULL OR o.person_id <> me THEN
    RAISE EXCEPTION 'not your offer' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF o.status <> 'pending' THEN
    RAISE EXCEPTION 'this offer was already answered' USING ERRCODE = 'check_violation';
  END IF;
  IF NOT p_accept THEN
    UPDATE team_offers SET status = 'declined', answered_at = now() WHERE id = p_offer;
    RETURN NULL;
  END IF;
  IF o.player_ok_at IS NOT NULL THEN
    RAISE EXCEPTION 'the player already said yes' USING ERRCODE = 'check_violation';
  END IF;
  IF lba_is_minor(o.person_id) THEN
    UPDATE team_offers SET player_ok_at = now() WHERE id = p_offer;
    RETURN NULL;
  END IF;
  RETURN lba_join_from_offer(p_offer, p_entry);
END $$;

-- The guardian approves (the player joins) or turns it down. Only after the
-- player said yes, and only the guardian on record for that season's sign-up.
CREATE FUNCTION lba_guardian_answer(p_offer uuid, p_account uuid, p_approve boolean, p_entry uuid)
RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  o team_offers%ROWTYPE;
BEGIN
  SELECT * INTO o FROM team_offers WHERE id = p_offer FOR UPDATE;
  IF o.id IS NULL OR NOT lba_is_guardian_for(p_account, o.person_id, o.program_id) THEN
    RAISE EXCEPTION 'not your child''s offer' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF o.status <> 'pending' OR o.player_ok_at IS NULL THEN
    RAISE EXCEPTION 'this offer is not waiting for you' USING ERRCODE = 'check_violation';
  END IF;
  IF NOT p_approve THEN
    UPDATE team_offers SET status = 'declined', answered_at = now() WHERE id = p_offer;
    RETURN NULL;
  END IF;
  RETURN lba_join_from_offer(p_offer, p_entry);
END $$;

-- A player's own offers; now says when one is waiting for their guardian.
DROP FUNCTION lba_my_offers(uuid);
CREATE FUNCTION lba_my_offers(p_account uuid)
RETURNS TABLE (id uuid, team_id uuid, team_name text, team_slug text, program_name text,
               jersey_number smallint, "position" text, note text, status text, created_at timestamptz,
               needs_guardian boolean, waiting_for_guardian boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT o.id, o.team_id, t.name, t.slug, pr.name, o.jersey_number, o.position::text, o.note, o.status::text, o.created_at,
         lba_is_minor(o.person_id), (o.status = 'pending' AND o.player_ok_at IS NOT NULL)
  FROM team_offers o JOIN teams t ON t.id = o.team_id JOIN programs pr ON pr.id = o.program_id
  WHERE o.person_id = lba_person_for(p_account)
  ORDER BY (o.status = 'pending') DESC, o.created_at DESC
  LIMIT 50
$$;

-- Offers for the children this login is guardian for: ones waiting for an
-- answer, plus recent answered ones.
CREATE FUNCTION lba_guardian_offers(p_account uuid)
RETURNS TABLE (id uuid, player_name text, team_name text, team_slug text, program_name text,
               jersey_number smallint, "position" text, note text, status text, created_at timestamptz,
               player_said_yes boolean)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT o.id, p.full_name, t.name, t.slug, pr.name, o.jersey_number, o.position::text, o.note, o.status::text, o.created_at,
         o.player_ok_at IS NOT NULL
  FROM team_offers o JOIN people p ON p.id = o.person_id
  JOIN teams t ON t.id = o.team_id JOIN programs pr ON pr.id = o.program_id
  WHERE lba_is_minor(o.person_id) AND lba_is_guardian_for(p_account, o.person_id, o.program_id)
  ORDER BY (o.status = 'pending' AND o.player_ok_at IS NOT NULL) DESC, o.created_at DESC
  LIMIT 50
$$;

-- Who to email when a player under 18 says yes.
CREATE FUNCTION lba_offer_guardians(p_offer uuid)
RETURNS TABLE (email text, guardian_name text, player_name text, team_name text, program_name text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT DISTINCT g.email, g.full_name, p.full_name, t.name, pr.name
  FROM team_offers o
  JOIN registrations r ON r.person_id = o.person_id AND r.program_id = o.program_id AND r.status = 'confirmed'
  JOIN registration_guardians g ON g.registration_id = r.id AND g.consented_at IS NOT NULL
  JOIN people p ON p.id = o.person_id JOIN teams t ON t.id = o.team_id JOIN programs pr ON pr.id = o.program_id
  WHERE o.id = p_offer
$$;

ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check
  CHECK (kind IN ('send_confirm_link', 'send_guardian_link', 'notify_contact', 'send_account_link',
                  'send_receipt', 'notify_league', 'refund_order',
                  'notify_game_change', 'refund_game_tickets', 'notify_offer', 'notify_offer_guardian'));

REVOKE ALL ON FUNCTION lba_is_minor(uuid), lba_is_guardian_for(uuid, uuid, uuid), lba_join_from_offer(uuid, uuid),
  lba_answer_offer(uuid, uuid, boolean, uuid), lba_guardian_answer(uuid, uuid, boolean, uuid),
  lba_my_offers(uuid), lba_guardian_offers(uuid), lba_offer_guardians(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION lba_answer_offer(uuid, uuid, boolean, uuid), lba_guardian_answer(uuid, uuid, boolean, uuid),
  lba_my_offers(uuid), lba_guardian_offers(uuid), lba_offer_guardians(uuid) TO lba_app;
