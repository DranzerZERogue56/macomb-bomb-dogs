-- Database logins with least power (design D2, C5).
-- Runs once when the local Docker database is first created.
-- On a real host, run the same statements with real passwords from the host's secret store.
CREATE ROLE lba_migrate LOGIN PASSWORD 'dev_only_migrate';
CREATE ROLE lba_app     LOGIN PASSWORD 'dev_only_app';
CREATE ROLE lba_read    LOGIN PASSWORD 'dev_only_read';

-- Time limits live on the login itself, so a connection pooler can't lose them (C5).
ALTER ROLE lba_app  SET statement_timeout = '5s';
ALTER ROLE lba_app  SET lock_timeout = '2s';
ALTER ROLE lba_app  SET idle_in_transaction_session_timeout = '10s';
ALTER ROLE lba_read SET statement_timeout = '5s';
ALTER ROLE lba_read SET default_transaction_read_only = on;

CREATE DATABASE lba OWNER lba_migrate;
