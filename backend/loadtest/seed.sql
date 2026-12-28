-- A live game with full rosters and a busy play-by-play, plus finished games,
-- so the pages being tested do real work.
INSERT INTO people (id, full_name, walk_on, added_by_team)
  SELECT md5('lp'||n)::uuid, 'Load Player'||n, true,
         CASE WHEN n <= 12 THEN '01940000-0000-7000-8000-000000000001' ELSE '01940000-0000-7000-8000-000000000002' END::uuid
  FROM generate_series(1, 24) n;
INSERT INTO roster_entries (id, team_id, program_id, person_id, jersey_number)
  SELECT md5('lr'||n)::uuid,
         CASE WHEN n <= 12 THEN '01940000-0000-7000-8000-000000000001' ELSE '01940000-0000-7000-8000-000000000002' END::uuid,
         '01940000-0000-7000-8000-000000000010', md5('lp'||n)::uuid, n
  FROM generate_series(1, 24) n;
INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue, status, home_score, away_score, period)
  SELECT md5('lg'||n)::uuid, '01940000-0000-7000-8000-000000000010',
         '01940000-0000-7000-8000-000000000001', '01940000-0000-7000-8000-000000000002',
         now() - n * interval '7 days', 'Macomb Sports Center', 'final', 0, 0, 4
  FROM generate_series(1, 20) n;
INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue, status, home_score, away_score, period)
  VALUES ('01999999-0000-7000-8000-000000000001', '01940000-0000-7000-8000-000000000010',
          '01940000-0000-7000-8000-000000000001', '01940000-0000-7000-8000-000000000002',
          now(), 'Macomb Sports Center', 'live', 0, 0, 3);
-- About 150 baskets a finished game and 90 in the live one.
INSERT INTO accounts (id, email, password_hash)
  VALUES ('01999999-0000-7000-8000-0000000000aa', 'load@example.com', '$argon2id$v=19$m=19456,t=2,p=1$' || repeat('a', 60));
ALTER TABLE score_events DISABLE TRIGGER USER;
INSERT INTO score_events (id, game_id, team_id, person_id, points, period, created_by, created_at)
  SELECT md5('s'||g.id||'-'||b)::uuid, g.id, CASE WHEN b % 2 = 0 THEN g.home_team_id ELSE g.away_team_id END,
         md5('lp'||(CASE WHEN b % 2 = 0 THEN 0 ELSE 12 END + 1 + (b / 2) % 12))::uuid,
         1 + b % 3, 1 + b % 3, '01999999-0000-7000-8000-0000000000aa', g.starts_at + b * interval '10 seconds'
  FROM games g, generate_series(1, 150) b
  WHERE g.venue = 'Macomb Sports Center' AND (g.status = 'final' OR b <= 90);
ALTER TABLE score_events ENABLE TRIGGER USER;
ALTER TABLE games DISABLE TRIGGER USER;
UPDATE games g SET
  home_score = (SELECT coalesce(sum(points), 0) FROM score_events s WHERE s.game_id = g.id AND s.team_id = g.home_team_id),
  away_score = (SELECT coalesce(sum(points), 0) FROM score_events s WHERE s.game_id = g.id AND s.team_id = g.away_team_id)
  WHERE g.venue = 'Macomb Sports Center';
ALTER TABLE games ENABLE TRIGGER USER;
ANALYZE;
