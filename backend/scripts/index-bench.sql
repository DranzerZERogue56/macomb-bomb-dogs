-- Times the heavy queries with a lot of made-up data, before and after the
-- indexes of migration 0020. Run it with scripts/index-bench.sh, which uses a
-- throwaway database and deletes it afterwards.
\set ON_ERROR_STOP on
\timing off
SET session_replication_role = replica;  -- skip triggers while filling

INSERT INTO accounts (id, email, password_hash)
  VALUES ('00000000-0000-7000-8000-0000000000aa', 'bench@example.com', '$argon2id$v=19$m=19456,t=2,p=1$' || repeat('a', 60));
INSERT INTO teams (id, slug, name)
  SELECT md5('t'||n)::uuid, 'bench-'||n, 'Bench '||n FROM generate_series(1, 40) n;
INSERT INTO programs (id, kind, slug, name, status, starts_on, registration_opens_at, registration_closes_at, fee_cents)
  SELECT md5('p'||n)::uuid, 'season', 'bench-'||n, 'Season '||n, 'closed', date '2015-01-01' + n * 180, now() - interval '2 years', now() - interval '1 year', 0
  FROM generate_series(1, 20) n;
INSERT INTO people (id, full_name, walk_on, added_by_team)
  SELECT md5('h'||n)::uuid, 'Player Number'||n, true, md5('t'||(n % 40 + 1))::uuid FROM generate_series(1, 4000) n;
INSERT INTO roster_entries (id, team_id, program_id, person_id)
  SELECT md5('r'||s||'-'||n)::uuid, md5('t'||(n % 40 + 1))::uuid, md5('p'||s)::uuid, md5('h'||n)::uuid
  FROM generate_series(1, 20) s, generate_series(1, 600) n;
-- 20 seasons of 400 finished games.
INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue, status, home_score, away_score, period)
  SELECT md5('g'||s||'-'||n)::uuid, md5('p'||s)::uuid, md5('t'||(n % 40 + 1))::uuid, md5('t'||((n + 7) % 40 + 1))::uuid,
         now() - (20 - s) * interval '180 days' - n * interval '1 hour', 'Gym', 'final', 80, 75, 4
  FROM generate_series(1, 20) s, generate_series(1, 400) n;
-- About 1.2 million baskets (150 a game).
INSERT INTO score_events (id, game_id, team_id, person_id, points, period, created_by, created_at)
  SELECT gen_random_uuid(), g.id, CASE WHEN b % 2 = 0 THEN g.home_team_id ELSE g.away_team_id END,
         md5('h'||(((CASE WHEN b % 2 = 0 THEN substr(t.slug, 7)::int ELSE substr(a.slug, 7)::int END) - 1) + 40 * (b % 15)))::uuid,
         1 + b % 3, 1 + b % 4, '00000000-0000-7000-8000-0000000000aa', g.starts_at + b * interval '10 seconds'
  FROM games g JOIN teams t ON t.id = g.home_team_id JOIN teams a ON a.id = g.away_team_id, generate_series(1, 150) b;
-- 200,000 photos.
INSERT INTO photos (id, team_id, storage_key, width, height, bytes, alt_text, uploaded_by, created_at)
  SELECT gen_random_uuid(), md5('t'||(n % 40 + 1))::uuid, lpad(to_hex(n), 32, '0') || '.jpg', 800, 600, 1000, 'bench',
         '00000000-0000-7000-8000-0000000000aa', now() - n * interval '1 minute'
  FROM generate_series(1, 200000) n;
SET session_replication_role = origin;
VACUUM ANALYZE;
