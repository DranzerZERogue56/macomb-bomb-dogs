-- Sample game-day data for building and testing only. Never run against the live database.
-- Load after seed-dev.sql: two rosters, a finished game, a live game and upcoming games.
-- Players whose email matches an account (player@example.com) see the team version.

SELECT setseed(0.42);

-- An account for the sample baskets' "who scored it" column. It can't log in.
INSERT INTO accounts (id, email, password_hash, email_verified_at)
VALUES ('01940000-0000-7000-8000-0000000000f0', 'sample-scorer@example.invalid', '$argon2id$sample-only-cannot-log-in', now())
ON CONFLICT (email) DO NOTHING;

CREATE TEMP TABLE sample_players (email text, full_name text, team uuid, jersey smallint, pos player_position, dob date);
INSERT INTO sample_players VALUES
  ('player@example.com',       'Jordan Michael Rivers', '01940000-0000-7000-8000-000000000001', 23, 'point_guard',    '1996-05-01'),
  ('marcus.bell@example.com',  'Marcus Bell',           '01940000-0000-7000-8000-000000000001', 3,  'shooting_guard', '1998-02-11'),
  ('devon.carter@example.com', 'Devon Carter',          '01940000-0000-7000-8000-000000000001', 11, 'small_forward',  '2000-07-19'),
  ('andre.hollis@example.com', 'Andre Hollis',          '01940000-0000-7000-8000-000000000001', 34, 'power_forward',  '1994-10-02'),
  ('tyrell.grant@example.com', 'Tyrell Grant',          '01940000-0000-7000-8000-000000000001', 50, 'center',         '1997-12-24'),
  ('casey.lane@example.com',   'Casey Lane',            '01940000-0000-7000-8000-000000000001', 7,  'shooting_guard', '2010-03-30'),
  ('sam.okafor@example.com',   'Sam Okafor',            '01940000-0000-7000-8000-000000000002', 7,  'point_guard',    '1995-01-15'),
  ('luis.ortega@example.com',  'Luis Ortega',           '01940000-0000-7000-8000-000000000002', 12, 'shooting_guard', '1999-06-06'),
  ('brandon.lee@example.com',  'Brandon Lee',           '01940000-0000-7000-8000-000000000002', 22, 'small_forward',  '2001-09-09'),
  ('kevin.shaw@example.com',   'Kevin Shaw',            '01940000-0000-7000-8000-000000000002', 30, 'power_forward',  '1993-04-04'),
  ('malik.price@example.com',  'Malik Price',           '01940000-0000-7000-8000-000000000002', 44, 'center',         '1998-11-21');

INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
SELECT gen_random_uuid(), email, full_name, '+15865550100', dob, now() FROM sample_players
ON CONFLICT (email) DO NOTHING;

INSERT INTO roster_entries (id, team_id, program_id, person_id, jersey_number, position)
SELECT gen_random_uuid(), s.team, '01940000-0000-7000-8000-000000000010', p.id, s.jersey, s.pos
FROM sample_players s JOIN people p ON p.email = s.email
ON CONFLICT DO NOTHING;

-- Games: finished last week, live now (3rd quarter), tomorrow, and next week.
INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue, status, period) VALUES
  ('01940000-0000-7000-8000-0000000000a1', '01940000-0000-7000-8000-000000000010',
   '01940000-0000-7000-8000-000000000002', '01940000-0000-7000-8000-000000000001',
   date_trunc('hour', now()) - interval '7 days', 'Falcons Fieldhouse', 'final', 4),
  ('01940000-0000-7000-8000-0000000000a2', '01940000-0000-7000-8000-000000000010',
   '01940000-0000-7000-8000-000000000001', '01940000-0000-7000-8000-000000000002',
   date_trunc('hour', now()) - interval '1 hour', 'Macomb Sports Center', 'live', 3),
  ('01940000-0000-7000-8000-0000000000a3', '01940000-0000-7000-8000-000000000010',
   '01940000-0000-7000-8000-000000000001', '01940000-0000-7000-8000-000000000003',
   date_trunc('hour', now()) + interval '1 day 2 hours', 'Macomb Sports Center', 'scheduled', NULL),
  ('01940000-0000-7000-8000-0000000000a4', '01940000-0000-7000-8000-000000000010',
   '01940000-0000-7000-8000-000000000004', '01940000-0000-7000-8000-000000000001',
   date_trunc('hour', now()) + interval '8 days', 'Quad City Arena', 'scheduled', NULL)
ON CONFLICT (id) DO NOTHING;

-- Baskets for the finished and live games. The rule check (live games only) is
-- paused just for this load; the scoreboard total trigger still runs.
ALTER TABLE score_events DISABLE TRIGGER score_events_check;
INSERT INTO score_events (id, game_id, team_id, person_id, points, period, created_by, created_at)
SELECT gen_random_uuid(), g.id, r.team_id, r.person_id,
       (ARRAY[1, 2, 2, 2, 3])[1 + floor(random() * 5)::int],
       n.q, '01940000-0000-7000-8000-0000000000f0', g.starts_at + (n.q * interval '12 minutes')
FROM games g
JOIN LATERAL (SELECT q FROM generate_series(1, CASE WHEN g.status = 'final' THEN 4 ELSE 3 END) q) n ON true
JOIN roster_entries r ON r.team_id IN (g.home_team_id, g.away_team_id) AND r.program_id = g.program_id
JOIN LATERAL generate_series(1, 1 + floor(random() * 4)::int) k ON true
WHERE g.id IN ('01940000-0000-7000-8000-0000000000a1', '01940000-0000-7000-8000-0000000000a2')
  AND NOT EXISTS (SELECT 1 FROM score_events e WHERE e.game_id = g.id);
ALTER TABLE score_events ENABLE TRIGGER score_events_check;

-- A volunteer scorekeeper for the live and next games, if that account exists.
INSERT INTO game_scorekeepers (game_id, account_id, added_by)
SELECT g.id, a.id, a.id FROM accounts a
CROSS JOIN (VALUES ('01940000-0000-7000-8000-0000000000a2'::uuid), ('01940000-0000-7000-8000-0000000000a3'::uuid)) g(id)
WHERE a.email = 'scorer@example.com'
ON CONFLICT DO NOTHING;

-- A note from the manager.
INSERT INTO team_notes (id, team_id, game_id, body, created_by)
SELECT gen_random_uuid(), '01940000-0000-7000-8000-000000000001', '01940000-0000-7000-8000-0000000000a3',
       'Arrive 30 minutes early for warm-ups. Wear the black home jerseys.', '01940000-0000-7000-8000-0000000000f0'
WHERE NOT EXISTS (SELECT 1 FROM team_notes);
