-- LBA Phase 2 tables. Design rules: .plans/backend-design-spec.md §4 (D1-D10).
-- Every column is NOT NULL unless a comment says why it may be empty.
-- Emails are stored lowercase as text with a CHECK (the server lowercases them).

-- ---------- helpers ----------

CREATE FUNCTION set_updated_at() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  NEW.updated_at := now();
  RETURN NEW;
END $$;

CREATE FUNCTION refuse_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  RAISE EXCEPTION '% rows can never be changed or deleted', TG_TABLE_NAME
    USING ERRCODE = 'insufficient_privilege';
END $$;

-- ---------- programs: seasons, tryouts, camps and clinics share one shape ----------
-- (one tested sign-up path for all of them; design §6 and §13)

CREATE TYPE program_kind AS ENUM ('season', 'tryout', 'camp', 'clinic');
CREATE TYPE program_status AS ENUM ('draft', 'open', 'closed', 'archived');

CREATE TABLE programs (
  id                      uuid PRIMARY KEY,
  kind                    program_kind NOT NULL,
  slug                    text NOT NULL UNIQUE
                            CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND length(slug) <= 60),
  name                    text NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
  status                  program_status NOT NULL DEFAULT 'draft',
  starts_on               date NOT NULL,
  registration_opens_at   timestamptz NOT NULL,
  registration_closes_at  timestamptz NOT NULL,
  fee_cents               bigint NOT NULL CHECK (fee_cents >= 0),
  -- may be empty: a program without a cap has no spot count
  capacity                integer CHECK (capacity >= 1),
  spots_left              integer CHECK (spots_left >= 0),
  created_at              timestamptz NOT NULL DEFAULT now(),
  updated_at              timestamptz NOT NULL DEFAULT now(),
  CHECK (registration_closes_at > registration_opens_at),
  CHECK ((capacity IS NULL) = (spots_left IS NULL)),
  CHECK (spots_left <= capacity)
);
CREATE TRIGGER programs_updated BEFORE UPDATE ON programs
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ---------- teams, rosters, games, tickets ----------

CREATE TABLE teams (
  id          uuid PRIMARY KEY,
  slug        text NOT NULL UNIQUE
                CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND length(slug) <= 60),
  name        text NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
  -- may be empty: a team's own colour is optional (Bomb Dogs colours are pending)
  accent_hex  text CHECK (accent_hex ~ '^#[0-9A-F]{6}$'),
  created_at  timestamptz NOT NULL DEFAULT now(),
  updated_at  timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER teams_updated BEFORE UPDATE ON teams
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE people (
  id                 uuid PRIMARY KEY,
  email              text NOT NULL UNIQUE
                       CHECK (length(email) <= 254 AND email = lower(email) AND email ~ '^[^@\s]+@[^@\s]+\.[a-z]{2,}$'),
  full_name          text NOT NULL CHECK (length(full_name) BETWEEN 1 AND 80),
  phone              text NOT NULL CHECK (phone ~ '^\+1[2-9][0-9]{2}[2-9][0-9]{6}$'),
  date_of_birth      date NOT NULL CHECK (date_of_birth > DATE '1900-01-01'),
  email_verified_at  timestamptz NOT NULL,
  created_at         timestamptz NOT NULL DEFAULT now(),
  updated_at         timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER people_updated BEFORE UPDATE ON people
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE roster_entries (
  id             uuid PRIMARY KEY,
  team_id        uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  program_id     uuid NOT NULL REFERENCES programs ON DELETE RESTRICT,
  person_id      uuid NOT NULL REFERENCES people ON DELETE RESTRICT,
  -- may be empty: a player may not have a number yet
  jersey_number  smallint CHECK (jersey_number BETWEEN 0 AND 99),
  created_at     timestamptz NOT NULL DEFAULT now(),
  UNIQUE (team_id, program_id, person_id),
  UNIQUE (team_id, program_id, jersey_number)
);
CREATE INDEX roster_entries_person ON roster_entries (person_id);
CREATE INDEX roster_entries_program ON roster_entries (program_id);

CREATE TYPE game_status AS ENUM ('scheduled', 'live', 'final', 'postponed', 'cancelled');

CREATE TABLE games (
  id            uuid PRIMARY KEY,
  program_id    uuid NOT NULL REFERENCES programs ON DELETE RESTRICT,
  home_team_id  uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  -- may be empty: the opponent can be "to be announced"
  away_team_id  uuid REFERENCES teams ON DELETE RESTRICT,
  starts_at     timestamptz NOT NULL,
  venue         text NOT NULL CHECK (length(venue) BETWEEN 1 AND 120),
  status        game_status NOT NULL DEFAULT 'scheduled',
  -- may be empty: no score until the game starts
  home_score    integer CHECK (home_score >= 0),
  away_score    integer CHECK (away_score >= 0),
  created_at    timestamptz NOT NULL DEFAULT now(),
  updated_at    timestamptz NOT NULL DEFAULT now(),
  CHECK (home_team_id <> away_team_id)
);
CREATE TRIGGER games_updated BEFORE UPDATE ON games
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE INDEX games_starts ON games (starts_at, id);
CREATE INDEX games_program ON games (program_id, starts_at);
CREATE INDEX games_home ON games (home_team_id);
CREATE INDEX games_away ON games (away_team_id);

-- Ticket caps are set per game by its admins (design P1a). No row = tickets not on sale.
CREATE TABLE ticket_inventory (
  game_id        uuid PRIMARY KEY REFERENCES games ON DELETE RESTRICT,
  capacity       integer NOT NULL CHECK (capacity >= 1),
  available      integer NOT NULL CHECK (available >= 0),
  max_per_order  integer NOT NULL CHECK (max_per_order >= 1),
  price_cents    bigint NOT NULL CHECK (price_cents >= 0),
  created_at     timestamptz NOT NULL DEFAULT now(),
  updated_at     timestamptz NOT NULL DEFAULT now(),
  CHECK (available <= capacity),
  CHECK (max_per_order <= capacity)
);
CREATE TRIGGER ticket_inventory_updated BEFORE UPDATE ON ticket_inventory
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ---------- signed forms (design §6a) ----------

CREATE TYPE document_kind AS ENUM ('waiver', 'code_of_conduct', 'photo_release', 'guardian_consent');

CREATE TABLE documents (
  id            uuid PRIMARY KEY,
  kind          document_kind NOT NULL,
  version       integer NOT NULL CHECK (version >= 1),
  title         text NOT NULL CHECK (length(title) BETWEEN 1 AND 120),
  body_text     text NOT NULL CHECK (length(body_text) BETWEEN 1 AND 50000),
  body_sha256   bytea NOT NULL CHECK (length(body_sha256) = 32),
  published_at  timestamptz NOT NULL DEFAULT now(),
  created_at    timestamptz NOT NULL DEFAULT now(),
  UNIQUE (kind, version)
);
-- The fingerprint is always computed by the database from the exact text.
CREATE FUNCTION documents_fingerprint() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  NEW.body_sha256 := sha256(convert_to(NEW.body_text, 'UTF8'));
  RETURN NEW;
END $$;
CREATE TRIGGER documents_fingerprint BEFORE INSERT ON documents
  FOR EACH ROW EXECUTE FUNCTION documents_fingerprint();
CREATE TRIGGER documents_frozen BEFORE UPDATE OR DELETE ON documents
  FOR EACH ROW EXECUTE FUNCTION refuse_change();

CREATE TABLE program_required_documents (
  program_id     uuid NOT NULL REFERENCES programs ON DELETE RESTRICT,
  document_kind  document_kind NOT NULL CHECK (document_kind <> 'guardian_consent'),
  PRIMARY KEY (program_id, document_kind)
);

-- ---------- registrations (design §6, §6b) ----------

CREATE TYPE registration_status AS ENUM
  ('unconfirmed', 'awaiting_guardian', 'pending_payment', 'confirmed', 'expired', 'cancelled');

-- The details typed in are kept on the registration itself. A person record is only
-- created or updated once the email owner clicks the confirm link (design §6 step 3).
CREATE TABLE registrations (
  id               uuid PRIMARY KEY,
  program_id       uuid NOT NULL REFERENCES programs ON DELETE RESTRICT,
  -- may be empty: linked to a person only after the email is confirmed
  person_id        uuid REFERENCES people ON DELETE RESTRICT,
  status           registration_status NOT NULL DEFAULT 'unconfirmed',
  email            text NOT NULL
                     CHECK (length(email) <= 254 AND email = lower(email) AND email ~ '^[^@\s]+@[^@\s]+\.[a-z]{2,}$'),
  full_name        text NOT NULL CHECK (length(full_name) BETWEEN 1 AND 80),
  phone            text NOT NULL CHECK (phone ~ '^\+1[2-9][0-9]{2}[2-9][0-9]{6}$'),
  date_of_birth    date NOT NULL CHECK (date_of_birth > DATE '1900-01-01'),
  is_minor         boolean NOT NULL,
  emergency_name   text NOT NULL CHECK (length(emergency_name) BETWEEN 1 AND 80),
  emergency_phone  text NOT NULL CHECK (emergency_phone ~ '^\+1[2-9][0-9]{2}[2-9][0-9]{6}$'),
  fee_cents        bigint NOT NULL CHECK (fee_cents >= 0),
  took_spot        boolean NOT NULL DEFAULT false,
  -- may be empty: only waiting registrations expire
  expires_at       timestamptz,
  created_at       timestamptz NOT NULL DEFAULT now(),
  updated_at       timestamptz NOT NULL DEFAULT now(),
  CHECK ((status IN ('unconfirmed', 'awaiting_guardian')) = (expires_at IS NOT NULL)),
  CHECK (status IN ('unconfirmed', 'expired', 'cancelled') OR person_id IS NOT NULL)
);
CREATE TRIGGER registrations_updated BEFORE UPDATE ON registrations
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();
-- One active registration per person per program (design C7b).
CREATE UNIQUE INDEX registrations_one_active ON registrations (program_id, email)
  WHERE status IN ('unconfirmed', 'awaiting_guardian', 'pending_payment', 'confirmed');
CREATE INDEX registrations_expiring ON registrations (expires_at)
  WHERE status IN ('unconfirmed', 'awaiting_guardian');
CREATE INDEX registrations_person ON registrations (person_id);

-- Status only moves forward (design C9). Mirrors domain::status::can_move.
CREATE FUNCTION registrations_check_move() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.status = OLD.status THEN
    RETURN NEW;
  END IF;
  IF NOT (
       (OLD.status = 'unconfirmed'       AND NEW.status IN ('awaiting_guardian', 'pending_payment', 'confirmed', 'expired', 'cancelled'))
    OR (OLD.status = 'awaiting_guardian' AND NEW.status IN ('pending_payment', 'confirmed', 'expired', 'cancelled'))
    OR (OLD.status = 'pending_payment'   AND NEW.status IN ('confirmed', 'expired', 'cancelled'))
    OR (OLD.status = 'confirmed'         AND NEW.status = 'cancelled')
  ) THEN
    RAISE EXCEPTION 'registration status cannot move from % to %', OLD.status, NEW.status
      USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER registrations_move BEFORE UPDATE OF status ON registrations
  FOR EACH ROW EXECUTE FUNCTION registrations_check_move();

CREATE TYPE guardian_relationship AS ENUM ('parent', 'legal_guardian');

CREATE TABLE registration_guardians (
  registration_id  uuid PRIMARY KEY REFERENCES registrations ON DELETE RESTRICT,
  full_name        text NOT NULL CHECK (length(full_name) BETWEEN 1 AND 80),
  email            text NOT NULL
                     CHECK (length(email) <= 254 AND email = lower(email) AND email ~ '^[^@\s]+@[^@\s]+\.[a-z]{2,}$'),
  phone            text NOT NULL CHECK (phone ~ '^\+1[2-9][0-9]{2}[2-9][0-9]{6}$'),
  relationship     guardian_relationship NOT NULL,
  -- may be empty: filled in when the guardian gives consent
  consented_at     timestamptz,
  created_at       timestamptz NOT NULL DEFAULT now(),
  updated_at       timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER registration_guardians_updated BEFORE UPDATE ON registration_guardians
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TYPE signer_role AS ENUM ('self', 'guardian');

-- Proof of each signature (design F2). Add-only.
CREATE TABLE signatures (
  id                uuid PRIMARY KEY,
  registration_id   uuid NOT NULL REFERENCES registrations ON DELETE RESTRICT,
  document_id       uuid NOT NULL REFERENCES documents ON DELETE RESTRICT,
  document_sha256   bytea NOT NULL CHECK (length(document_sha256) = 32),
  signer_role       signer_role NOT NULL,
  typed_name        text NOT NULL CHECK (length(typed_name) BETWEEN 1 AND 80),
  signer_email      text NOT NULL CHECK (length(signer_email) <= 254 AND signer_email = lower(signer_email)),
  consent_to_esign  boolean NOT NULL CHECK (consent_to_esign),
  ip                inet NOT NULL,
  user_agent        text NOT NULL CHECK (length(user_agent) <= 400),
  signed_at         timestamptz NOT NULL DEFAULT now(),
  UNIQUE (registration_id, document_id, signer_role)
);
CREATE INDEX signatures_document ON signatures (document_id);
CREATE TRIGGER signatures_frozen BEFORE UPDATE OR DELETE ON signatures
  FOR EACH ROW EXECUTE FUNCTION refuse_change();

-- ---------- single-use email links (design U6) ----------

CREATE TYPE link_purpose AS ENUM ('confirm_registration', 'guardian_consent');

CREATE TABLE email_links (
  id               uuid PRIMARY KEY,
  purpose          link_purpose NOT NULL,
  token_sha256     bytea NOT NULL UNIQUE CHECK (length(token_sha256) = 32),
  registration_id  uuid NOT NULL REFERENCES registrations ON DELETE RESTRICT,
  expires_at       timestamptz NOT NULL,
  -- may be empty: not used yet
  used_at          timestamptz,
  created_at       timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX email_links_registration ON email_links (registration_id);

-- ---------- contact form ----------

CREATE TABLE contact_messages (
  id          uuid PRIMARY KEY,
  full_name   text NOT NULL CHECK (length(full_name) BETWEEN 1 AND 80),
  email       text NOT NULL
                CHECK (length(email) <= 254 AND email = lower(email) AND email ~ '^[^@\s]+@[^@\s]+\.[a-z]{2,}$'),
  subject     text NOT NULL CHECK (length(subject) BETWEEN 1 AND 120),
  body        text NOT NULL CHECK (length(body) BETWEEN 1 AND 2000),
  ip          inet NOT NULL,
  -- may be empty: not handled yet
  handled_at  timestamptz,
  created_at  timestamptz NOT NULL DEFAULT now()
);

-- ---------- plumbing: idempotency, rate limits, jobs, audit ----------

CREATE TABLE idempotency_keys (
  owner           text NOT NULL CHECK (length(owner) BETWEEN 1 AND 100),
  route           text NOT NULL CHECK (length(route) BETWEEN 1 AND 100),
  key             uuid NOT NULL,
  request_sha256  bytea NOT NULL CHECK (length(request_sha256) = 32),
  status          text NOT NULL CHECK (status IN ('in_progress', 'done')),
  -- may be empty: filled in when the work finishes
  response_status smallint CHECK (response_status BETWEEN 200 AND 599),
  response_body   jsonb,
  created_at      timestamptz NOT NULL DEFAULT now(),
  updated_at      timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (owner, route, key),
  CHECK ((status = 'done') = (response_status IS NOT NULL AND response_body IS NOT NULL))
);
CREATE TRIGGER idempotency_keys_updated BEFORE UPDATE ON idempotency_keys
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE INDEX idempotency_keys_created ON idempotency_keys (created_at);

-- Subjects are stored as fingerprints, never raw emails or IP addresses.
CREATE TABLE rate_limit_hits (
  bucket        text NOT NULL CHECK (length(bucket) BETWEEN 1 AND 40),
  subject_hash  bytea NOT NULL CHECK (length(subject_hash) = 32),
  window_start  timestamptz NOT NULL,
  hits          integer NOT NULL CHECK (hits >= 1),
  PRIMARY KEY (bucket, subject_hash, window_start)
);
CREATE INDEX rate_limit_hits_window ON rate_limit_hits (window_start);

CREATE TYPE job_status AS ENUM ('queued', 'running', 'done', 'failed');

CREATE TABLE jobs (
  id            uuid PRIMARY KEY,
  kind          text NOT NULL CHECK (kind IN ('send_confirm_link', 'send_guardian_link', 'notify_contact')),
  payload       jsonb NOT NULL,
  status        job_status NOT NULL DEFAULT 'queued',
  attempts      integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
  max_attempts  integer NOT NULL DEFAULT 5 CHECK (max_attempts >= 1),
  run_after     timestamptz NOT NULL DEFAULT now(),
  -- may be empty: only set while a worker holds the job
  locked_at     timestamptz,
  -- may be empty: only set after a failure
  last_error    text CHECK (length(last_error) <= 500),
  created_at    timestamptz NOT NULL DEFAULT now(),
  updated_at    timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER jobs_updated BEFORE UPDATE ON jobs
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE INDEX jobs_ready ON jobs (run_after) WHERE status = 'queued';
CREATE INDEX jobs_running ON jobs (locked_at) WHERE status = 'running';

-- Who did what (design D10). IDs and field names only, never personal values. Add-only.
CREATE TABLE audit_events (
  id          uuid PRIMARY KEY,
  actor       text NOT NULL CHECK (length(actor) BETWEEN 1 AND 60),
  action      text NOT NULL CHECK (length(action) BETWEEN 1 AND 60),
  entity      text NOT NULL CHECK (length(entity) BETWEEN 1 AND 40),
  entity_id   uuid NOT NULL,
  fields      text[] NOT NULL DEFAULT '{}',
  request_id  text NOT NULL CHECK (length(request_id) <= 64),
  created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX audit_events_entity ON audit_events (entity, entity_id);
CREATE TRIGGER audit_events_frozen BEFORE UPDATE OR DELETE ON audit_events
  FOR EACH ROW EXECUTE FUNCTION refuse_change();

-- ---------- who may do what (design D2) ----------

REVOKE ALL ON ALL TABLES IN SCHEMA public FROM PUBLIC;

GRANT SELECT, INSERT, UPDATE ON
  programs, teams, people, roster_entries, games, ticket_inventory,
  registrations, registration_guardians, email_links, contact_messages,
  idempotency_keys, rate_limit_hits, jobs
TO lba_app;
GRANT DELETE ON idempotency_keys, rate_limit_hits, jobs TO lba_app;
GRANT SELECT ON documents, program_required_documents TO lba_app;
GRANT SELECT, INSERT ON signatures, audit_events TO lba_app;

GRANT SELECT ON programs, teams, games, documents, program_required_documents TO lba_read;
