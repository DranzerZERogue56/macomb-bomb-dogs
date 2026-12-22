-- Height and weight, the free agent pool, and team offers.
-- Ben's rules (2026-12-22): nobody joins a team until the player accepts an offer;
-- the pool is everyone with a confirmed sign-up who isn't on a team; height and
-- weight are public only for players 18 and over; players and admins can set them.
-- Design: .plans/backend-design-spec.md §13f. Every column is NOT NULL unless a comment says why.

-- ---------- height and weight ----------

-- may be empty: not everyone gives these. Inches (4 ft to 8 ft) and pounds.
ALTER TABLE people ADD COLUMN height_in smallint CHECK (height_in BETWEEN 48 AND 96);
ALTER TABLE people ADD COLUMN weight_lb smallint CHECK (weight_lb BETWEEN 60 AND 450);

-- Guests see height and weight only for adults. New columns go at the end of the view.
CREATE OR REPLACE VIEW public_roster AS
  SELECT r.id, r.team_id, r.program_id, r.person_id, r.jersey_number, r.position::text AS position,
         lba_public_name(p.full_name) AS public_name,
         CASE WHEN p.date_of_birth <= current_date - interval '18 years' THEN p.height_in END AS height_in,
         CASE WHEN p.date_of_birth <= current_date - interval '18 years' THEN p.weight_lb END AS weight_lb
  FROM roster_entries r JOIN people p ON p.id = r.person_id;

-- ---------- joining a team: only by accepting an offer ----------

-- Admins can no longer put a player on a roster directly; lba_answer_offer does it.
DROP POLICY roster_add ON roster_entries;

CREATE TYPE offer_status AS ENUM ('pending', 'accepted', 'declined', 'withdrawn');

CREATE TABLE team_offers (
  id             uuid PRIMARY KEY,
  program_id     uuid NOT NULL REFERENCES programs ON DELETE RESTRICT,
  team_id        uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  person_id      uuid NOT NULL REFERENCES people ON DELETE RESTRICT,
  -- may be empty: the team may leave the number for later
  jersey_number  smallint CHECK (jersey_number BETWEEN 0 AND 99),
  -- may be empty: the team may leave the position for later
  position       player_position,
  -- may be empty: a short word from the team
  note           text CHECK (length(btrim(note)) BETWEEN 1 AND 300),
  offered_by     uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  status         offer_status NOT NULL DEFAULT 'pending',
  -- may be empty: set once, when the offer is answered or withdrawn
  answered_at    timestamptz,
  created_at     timestamptz NOT NULL DEFAULT now(),
  CHECK ((status = 'pending') = (answered_at IS NULL))
);
CREATE INDEX team_offers_person ON team_offers (person_id, created_at DESC);
CREATE INDEX team_offers_team ON team_offers (team_id, created_at DESC);
-- One open offer per team per player per season.
CREATE UNIQUE INDEX team_offers_one_open ON team_offers (team_id, program_id, person_id) WHERE status = 'pending';

CREATE FUNCTION team_offers_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'offers are kept' USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF TG_OP = 'INSERT' THEN
    IF NEW.status <> 'pending' THEN
      RAISE EXCEPTION 'a new offer starts out waiting' USING ERRCODE = 'check_violation';
    END IF;
    -- Only free agents: a confirmed sign-up for this season, and on no team in it.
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
  IF (NEW.id, NEW.program_id, NEW.team_id, NEW.person_id, NEW.jersey_number, NEW.position, NEW.note, NEW.offered_by, NEW.created_at)
     IS DISTINCT FROM
     (OLD.id, OLD.program_id, OLD.team_id, OLD.person_id, OLD.jersey_number, OLD.position, OLD.note, OLD.offered_by, OLD.created_at) THEN
    RAISE EXCEPTION 'only the answer can change' USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER team_offers_check BEFORE INSERT OR UPDATE OR DELETE ON team_offers
  FOR EACH ROW EXECUTE FUNCTION team_offers_check();

ALTER TABLE team_offers ENABLE ROW LEVEL SECURITY;
CREATE POLICY offers_read     ON team_offers FOR SELECT USING (lba_is_admin_for(team_id));
CREATE POLICY offers_add      ON team_offers FOR INSERT WITH CHECK (lba_is_admin_for(team_id));
-- Admins can only withdraw; accepting and declining go through lba_answer_offer.
CREATE POLICY offers_withdraw ON team_offers FOR UPDATE
  USING (lba_is_admin_for(team_id)) WITH CHECK (lba_is_admin_for(team_id) AND status = 'withdrawn');

-- The player behind a login: a confirmed account whose email matches the person.
CREATE FUNCTION lba_person_for(p_account uuid) RETURNS uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT p.id FROM accounts a JOIN people p ON p.email = a.email
  WHERE a.id = p_account AND a.email_verified_at IS NOT NULL
$$;

-- A player's own offers, newest first. Only ever their own.
CREATE FUNCTION lba_my_offers(p_account uuid)
RETURNS TABLE (id uuid, team_id uuid, team_name text, team_slug text, program_name text,
               jersey_number smallint, "position" text, note text, status text, created_at timestamptz)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = public, pg_temp AS $$
  SELECT o.id, o.team_id, t.name, t.slug, pr.name, o.jersey_number, o.position::text, o.note, o.status::text, o.created_at
  FROM team_offers o JOIN teams t ON t.id = o.team_id JOIN programs pr ON pr.id = o.program_id
  WHERE o.person_id = lba_person_for(p_account)
  ORDER BY (o.status = 'pending') DESC, o.created_at DESC
  LIMIT 50
$$;

-- The player says yes or no. Yes puts them on the team (keeping the offered number
-- if it's still free), and withdraws their other open offers for that season.
-- Returns the new roster entry for a yes, null for a no, and raises if the offer
-- isn't theirs or isn't open.
CREATE FUNCTION lba_answer_offer(p_offer uuid, p_account uuid, p_accept boolean, p_entry uuid)
RETURNS uuid
LANGUAGE plpgsql SECURITY DEFINER SET search_path = public, pg_temp AS $$
DECLARE
  o team_offers%ROWTYPE;
  me uuid;
  num smallint;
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

-- One player per season: a second team can't add someone already on a team.
CREATE UNIQUE INDEX roster_entries_one_team ON roster_entries (program_id, person_id);

-- ---------- jobs ----------

ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check
  CHECK (kind IN ('send_confirm_link', 'send_guardian_link', 'notify_contact', 'send_account_link',
                  'send_receipt', 'notify_league', 'refund_order',
                  'notify_game_change', 'refund_game_tickets', 'notify_offer'));

-- ---------- who may do what (design D2) ----------

REVOKE ALL ON team_offers FROM PUBLIC;
REVOKE ALL ON FUNCTION lba_person_for(uuid), lba_my_offers(uuid), lba_answer_offer(uuid, uuid, boolean, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION lba_person_for(uuid), lba_my_offers(uuid), lba_answer_offer(uuid, uuid, boolean, uuid) TO lba_app;
GRANT SELECT, INSERT, UPDATE ON team_offers TO lba_app;
GRANT SELECT ON public_roster TO lba_app, lba_read;
