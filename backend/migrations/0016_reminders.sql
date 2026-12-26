-- Day-before game reminders, one-tap In / Out from the email, a short note
-- with the answer, and email settings (design §13r).

-- "Running 10 minutes late": one line, up to 80 characters.
ALTER TABLE player_availability ADD COLUMN note text
  CHECK (note IS NULL OR (length(btrim(note)) BETWEEN 1 AND 80 AND note !~ '[[:cntrl:]]'));

-- A game is reminded once. The row is written in the same step that queues
-- the email, so two servers can never both send it.
CREATE TABLE game_reminders (
  game_id    uuid PRIMARY KEY REFERENCES games ON DELETE RESTRICT,
  queued_at  timestamptz NOT NULL DEFAULT now()
);

-- The In / Out links in a reminder. Only a fingerprint is kept. Each works
-- for one player and one game, until tip-off.
CREATE TABLE answer_tokens (
  token_hash  bytea PRIMARY KEY CHECK (length(token_hash) = 32),
  game_id     uuid NOT NULL REFERENCES games ON DELETE RESTRICT,
  person_id   uuid NOT NULL REFERENCES people ON DELETE RESTRICT,
  expires_at  timestamptz NOT NULL,
  created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX answer_tokens_expires ON answer_tokens (expires_at);

-- Which optional emails a player gets. No row means both on. Schedule
-- changes and order emails always go out.
CREATE TABLE email_prefs (
  person_id      uuid PRIMARY KEY REFERENCES people ON DELETE RESTRICT,
  reminders      boolean NOT NULL DEFAULT true,
  announcements  boolean NOT NULL DEFAULT true,
  updated_at     timestamptz NOT NULL DEFAULT now()
);

-- "Stop these emails" links, one in each email, used without logging in.
-- Pressing one again changes nothing.
CREATE TABLE unsubscribe_tokens (
  token_hash  bytea PRIMARY KEY CHECK (length(token_hash) = 32),
  person_id   uuid NOT NULL REFERENCES people ON DELETE RESTRICT,
  kind        text NOT NULL CHECK (kind IN ('reminders', 'announcements')),
  created_at  timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX unsubscribe_tokens_person ON unsubscribe_tokens (person_id, kind);

ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check
  CHECK (kind IN ('send_confirm_link', 'send_guardian_link', 'notify_contact', 'send_account_link',
                  'send_receipt', 'notify_league', 'refund_order',
                  'notify_game_change', 'refund_game_tickets', 'notify_offer', 'notify_offer_guardian',
                  'notify_move', 'notify_added', 'notify_admins',
                  'send_game_reminder', 'send_announcement'));

REVOKE ALL ON game_reminders, answer_tokens, email_prefs, unsubscribe_tokens FROM PUBLIC;
GRANT SELECT, INSERT ON game_reminders TO lba_app;
GRANT SELECT, INSERT, DELETE ON answer_tokens TO lba_app;
GRANT SELECT, INSERT, UPDATE ON email_prefs TO lba_app;
GRANT SELECT, INSERT, DELETE ON unsubscribe_tokens TO lba_app;
