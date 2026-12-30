-- Phase 3: accounts, sessions, two-step login, admin roles, products, photos,
-- and the database's own second lock for admins (row-level security, design D11).

-- ---------- accounts and sessions (design §9) ----------

CREATE TABLE accounts (
  id                 uuid PRIMARY KEY,
  email              text NOT NULL UNIQUE
                       CHECK (length(email) <= 254 AND email = lower(email) AND email ~ '^[^@\s]+@[^@\s]+\.[a-z]{2,}$'),
  password_hash      text NOT NULL CHECK (password_hash LIKE '$argon2id$%'),
  -- may be empty: until they click the confirm link
  email_verified_at  timestamptz,
  -- may be empty: linked once a player record with this email exists
  person_id          uuid REFERENCES people ON DELETE RESTRICT,
  created_at         timestamptz NOT NULL DEFAULT now(),
  updated_at         timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER accounts_updated BEFORE UPDATE ON accounts
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TYPE admin_role AS ENUM ('team_admin', 'league_admin');

CREATE TABLE account_roles (
  id          uuid PRIMARY KEY,
  account_id  uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  role        admin_role NOT NULL,
  -- may be empty: only team admins belong to a team
  team_id     uuid REFERENCES teams ON DELETE RESTRICT,
  granted_by  text NOT NULL CHECK (length(granted_by) BETWEEN 1 AND 80),
  created_at  timestamptz NOT NULL DEFAULT now(),
  CHECK ((role = 'team_admin') = (team_id IS NOT NULL)),
  UNIQUE NULLS NOT DISTINCT (account_id, role, team_id)
);
CREATE INDEX account_roles_account ON account_roles (account_id);

-- Only the fingerprint of the session ID is stored.
CREATE TABLE sessions (
  id_sha256        bytea PRIMARY KEY CHECK (length(id_sha256) = 32),
  account_id       uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  csrf_token       text NOT NULL CHECK (length(csrf_token) = 43),
  -- may be empty: until the two-step check is passed in this session
  mfa_verified_at  timestamptz,
  created_at       timestamptz NOT NULL DEFAULT now(),
  last_seen_at     timestamptz NOT NULL DEFAULT now(),
  expires_at       timestamptz NOT NULL,
  ip               inet NOT NULL,
  user_agent       text NOT NULL CHECK (length(user_agent) <= 400)
);
CREATE INDEX sessions_account ON sessions (account_id);
CREATE INDEX sessions_expires ON sessions (expires_at);

-- Authenticator-app secrets, encrypted with a key only the server holds.
CREATE TABLE mfa_totp (
  account_id         uuid PRIMARY KEY REFERENCES accounts ON DELETE RESTRICT,
  secret_ciphertext  bytea NOT NULL CHECK (length(secret_ciphertext) BETWEEN 20 AND 200),
  secret_nonce       bytea NOT NULL CHECK (length(secret_nonce) = 12),
  -- may be empty: set up but not yet confirmed with a first code
  enabled_at         timestamptz,
  last_used_step     bigint NOT NULL DEFAULT 0 CHECK (last_used_step >= 0),
  created_at         timestamptz NOT NULL DEFAULT now(),
  updated_at         timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER mfa_totp_updated BEFORE UPDATE ON mfa_totp
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();

CREATE TABLE recovery_codes (
  id           uuid PRIMARY KEY,
  account_id   uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  code_sha256  bytea NOT NULL UNIQUE CHECK (length(code_sha256) = 32),
  -- may be empty: not used yet
  used_at      timestamptz,
  created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX recovery_codes_account ON recovery_codes (account_id);

CREATE TYPE account_link_purpose AS ENUM ('verify_account', 'reset_password');

CREATE TABLE account_links (
  id            uuid PRIMARY KEY,
  purpose       account_link_purpose NOT NULL,
  token_sha256  bytea NOT NULL UNIQUE CHECK (length(token_sha256) = 32),
  account_id    uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  expires_at    timestamptz NOT NULL,
  -- may be empty: not used yet
  used_at       timestamptz,
  created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX account_links_account ON account_links (account_id);

ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check
  CHECK (kind IN ('send_confirm_link', 'send_guardian_link', 'notify_contact', 'send_account_link'));

-- ---------- shop products (prices set here; Stripe comes in Phase 4) ----------

CREATE TABLE products (
  id           uuid PRIMARY KEY,
  slug         text NOT NULL UNIQUE
                 CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND length(slug) <= 60),
  name         text NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
  description  text NOT NULL CHECK (length(description) <= 1000),
  price_cents  bigint NOT NULL CHECK (price_cents >= 0),
  active       boolean NOT NULL DEFAULT false,
  -- may be empty: no stock limit
  stock        integer CHECK (stock >= 0),
  created_at   timestamptz NOT NULL DEFAULT now(),
  updated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER products_updated BEFORE UPDATE ON products
  FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- ---------- team photos (files live in storage; only facts about them here) ----------

CREATE TABLE photos (
  id           uuid PRIMARY KEY,
  team_id      uuid NOT NULL REFERENCES teams ON DELETE RESTRICT,
  storage_key  text NOT NULL UNIQUE CHECK (storage_key ~ '^[0-9a-f]{32}\.jpg$'),
  width        integer NOT NULL CHECK (width BETWEEN 1 AND 4000),
  height       integer NOT NULL CHECK (height BETWEEN 1 AND 4000),
  bytes        integer NOT NULL CHECK (bytes BETWEEN 1 AND 10485760),
  alt_text     text NOT NULL CHECK (length(alt_text) BETWEEN 1 AND 200),
  uploaded_by  uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX photos_team ON photos (team_id, created_at DESC);

-- ---------- the database's second lock for admins (design D11) ----------
-- The server sets lba.role, lba.team_ids and lba.mfa for each admin transaction
-- with set_config(..., true). With nothing set, no admin write is allowed.

CREATE FUNCTION lba_is_league_admin() RETURNS boolean LANGUAGE sql STABLE AS $$
  SELECT coalesce(current_setting('lba.mfa', true), '') = 'true'
     AND coalesce(current_setting('lba.role', true), '') = 'league_admin'
$$;

CREATE FUNCTION lba_is_admin_for(team uuid) RETURNS boolean LANGUAGE sql STABLE AS $$
  SELECT coalesce(current_setting('lba.mfa', true), '') = 'true'
     AND team IS NOT NULL
     AND (coalesce(current_setting('lba.role', true), '') = 'league_admin'
          OR (coalesce(current_setting('lba.role', true), '') = 'team_admin'
              AND team::text = ANY (string_to_array(coalesce(current_setting('lba.team_ids', true), ''), ','))))
$$;

ALTER TABLE teams ENABLE ROW LEVEL SECURITY;
CREATE POLICY teams_read   ON teams FOR SELECT USING (true);
CREATE POLICY teams_add    ON teams FOR INSERT WITH CHECK (lba_is_league_admin());
CREATE POLICY teams_change ON teams FOR UPDATE USING (lba_is_admin_for(id)) WITH CHECK (lba_is_admin_for(id));

ALTER TABLE games ENABLE ROW LEVEL SECURITY;
CREATE POLICY games_read   ON games FOR SELECT USING (true);
CREATE POLICY games_add    ON games FOR INSERT WITH CHECK (lba_is_admin_for(home_team_id));
CREATE POLICY games_change ON games FOR UPDATE
  USING (lba_is_admin_for(home_team_id) OR lba_is_admin_for(away_team_id))
  WITH CHECK (lba_is_admin_for(home_team_id) OR lba_is_admin_for(away_team_id));

ALTER TABLE ticket_inventory ENABLE ROW LEVEL SECURITY;
CREATE POLICY tickets_read ON ticket_inventory FOR SELECT USING (true);
CREATE POLICY tickets_add ON ticket_inventory FOR INSERT WITH CHECK (EXISTS (
  SELECT 1 FROM games g WHERE g.id = game_id AND (lba_is_admin_for(g.home_team_id) OR lba_is_admin_for(g.away_team_id))));
CREATE POLICY tickets_change ON ticket_inventory FOR UPDATE USING (EXISTS (
  SELECT 1 FROM games g WHERE g.id = game_id AND (lba_is_admin_for(g.home_team_id) OR lba_is_admin_for(g.away_team_id))));

ALTER TABLE roster_entries ENABLE ROW LEVEL SECURITY;
CREATE POLICY roster_read   ON roster_entries FOR SELECT USING (true);
CREATE POLICY roster_add    ON roster_entries FOR INSERT WITH CHECK (lba_is_admin_for(team_id));
CREATE POLICY roster_change ON roster_entries FOR UPDATE USING (lba_is_admin_for(team_id)) WITH CHECK (lba_is_admin_for(team_id));
CREATE POLICY roster_remove ON roster_entries FOR DELETE USING (lba_is_admin_for(team_id));

ALTER TABLE photos ENABLE ROW LEVEL SECURITY;
CREATE POLICY photos_read   ON photos FOR SELECT USING (true);
CREATE POLICY photos_add    ON photos FOR INSERT WITH CHECK (lba_is_admin_for(team_id));
CREATE POLICY photos_remove ON photos FOR DELETE USING (lba_is_admin_for(team_id));

ALTER TABLE products ENABLE ROW LEVEL SECURITY;
CREATE POLICY products_read   ON products FOR SELECT USING (true);
CREATE POLICY products_add    ON products FOR INSERT WITH CHECK (lba_is_league_admin());
CREATE POLICY products_change ON products FOR UPDATE USING (lba_is_league_admin()) WITH CHECK (lba_is_league_admin());

ALTER TABLE account_roles ENABLE ROW LEVEL SECURITY;
CREATE POLICY roles_read   ON account_roles FOR SELECT USING (true);
CREATE POLICY roles_add    ON account_roles FOR INSERT WITH CHECK (lba_is_league_admin());
CREATE POLICY roles_remove ON account_roles FOR DELETE USING (lba_is_league_admin());

ALTER TABLE documents ENABLE ROW LEVEL SECURITY;
CREATE POLICY documents_read ON documents FOR SELECT USING (true);
CREATE POLICY documents_add  ON documents FOR INSERT WITH CHECK (lba_is_league_admin());

ALTER TABLE program_required_documents ENABLE ROW LEVEL SECURITY;
CREATE POLICY prd_read   ON program_required_documents FOR SELECT USING (true);
CREATE POLICY prd_add    ON program_required_documents FOR INSERT WITH CHECK (lba_is_league_admin());
CREATE POLICY prd_remove ON program_required_documents FOR DELETE USING (lba_is_league_admin());

-- ---------- who may do what (design D2) ----------

REVOKE ALL ON accounts, account_roles, sessions, mfa_totp, recovery_codes, account_links, products, photos FROM PUBLIC;

GRANT SELECT, INSERT, UPDATE ON accounts, mfa_totp, recovery_codes, account_links, products TO lba_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON sessions TO lba_app;
GRANT SELECT, INSERT, DELETE ON account_roles, photos TO lba_app;
GRANT DELETE ON roster_entries TO lba_app;
GRANT INSERT ON documents TO lba_app;
GRANT INSERT, DELETE ON program_required_documents TO lba_app;
GRANT SELECT ON products, photos, roster_entries TO lba_read;
