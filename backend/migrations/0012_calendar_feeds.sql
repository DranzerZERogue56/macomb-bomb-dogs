-- Calendar feeds (design §13n). Public feeds per team and for the league need
-- nothing stored. A player's private "my games" feed is found by a secret link:
-- only a fingerprint of it is kept, and making a new link replaces the old one.

CREATE TABLE calendar_tokens (
  account_id  uuid PRIMARY KEY REFERENCES accounts ON DELETE RESTRICT,
  token_hash  bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
  created_at  timestamptz NOT NULL DEFAULT now()
);

REVOKE ALL ON calendar_tokens FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE ON calendar_tokens TO lba_app;
