-- Upload queue and public PDF documents (design §18).
--
-- An upload is saved here as-is and answered straight away; a worker checks
-- and converts it, then clears the raw bytes.

CREATE FUNCTION lba_can_upload(team uuid) RETURNS boolean LANGUAGE sql STABLE AS $$
  SELECT CASE WHEN team IS NULL THEN lba_is_league_admin() ELSE lba_is_admin_for(team) END
$$;

CREATE TABLE uploads (
  id           uuid PRIMARY KEY,
  -- empty: a league-wide document
  team_id      uuid REFERENCES teams ON DELETE CASCADE,
  kind         text NOT NULL CHECK (kind IN ('photo', 'pdf')),
  status       text NOT NULL DEFAULT 'queued' CHECK (status IN ('queued', 'ready', 'failed')),
  error        text CHECK (length(error) <= 300),
  data         bytea CHECK (octet_length(data) BETWEEN 1 AND 10485760),
  content_type text NOT NULL,
  -- the photo's description, or the document's title
  label        text NOT NULL CHECK (length(label) BETWEEN 1 AND 200),
  game_id      uuid REFERENCES games ON DELETE SET NULL,
  uploaded_by  uuid NOT NULL REFERENCES accounts ON DELETE CASCADE,
  result_id    uuid,
  created_at   timestamptz NOT NULL DEFAULT now(),
  CHECK ((data IS NOT NULL) = (status = 'queued')),
  CHECK (kind = 'pdf' OR team_id IS NOT NULL)
);
CREATE INDEX uploads_team ON uploads (team_id, created_at DESC);

CREATE TABLE team_files (
  id           uuid PRIMARY KEY,
  team_id      uuid REFERENCES teams ON DELETE RESTRICT,
  title        text NOT NULL CHECK (length(title) BETWEEN 1 AND 120),
  storage_key  text NOT NULL UNIQUE CHECK (storage_key ~ '^[0-9a-f]{32}\.pdf$'),
  bytes        integer NOT NULL CHECK (bytes BETWEEN 1 AND 10485760),
  uploaded_by  uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX team_files_team ON team_files (team_id, created_at DESC);

-- The database's second lock: adding needs the right admin. Tidying up old
-- upload rows is the worker's job and needs no admin.
ALTER TABLE uploads ENABLE ROW LEVEL SECURITY;
CREATE POLICY uploads_read ON uploads FOR SELECT USING (true);
CREATE POLICY uploads_add ON uploads FOR INSERT WITH CHECK (lba_can_upload(team_id));
CREATE POLICY uploads_change ON uploads FOR UPDATE USING (true) WITH CHECK (true);
CREATE POLICY uploads_tidy ON uploads FOR DELETE USING (true);

ALTER TABLE team_files ENABLE ROW LEVEL SECURITY;
CREATE POLICY team_files_read ON team_files FOR SELECT USING (true);
CREATE POLICY team_files_add ON team_files FOR INSERT WITH CHECK (lba_can_upload(team_id));
CREATE POLICY team_files_remove ON team_files FOR DELETE USING (lba_can_upload(team_id));

ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check
  CHECK (kind IN ('send_confirm_link', 'send_guardian_link', 'notify_contact', 'send_account_link',
                  'send_receipt', 'notify_league', 'refund_order',
                  'notify_game_change', 'refund_game_tickets', 'notify_offer', 'notify_offer_guardian',
                  'notify_move', 'notify_added', 'notify_admins',
                  'send_game_reminder', 'send_announcement', 'process_upload'));

REVOKE ALL ON uploads, team_files FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE, DELETE ON uploads TO lba_app;
GRANT SELECT, INSERT, DELETE ON team_files TO lba_app;
GRANT SELECT ON team_files TO lba_read;
