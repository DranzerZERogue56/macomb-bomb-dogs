\set ON_ERROR_STOP on
\echo '== Gallery: newest 200 photos of all teams'
EXPLAIN (ANALYZE, BUFFERS, COSTS OFF)
SELECT p.id, p.storage_key, p.created_at, t.slug FROM photos p JOIN teams t ON t.id = p.team_id
ORDER BY p.created_at DESC, p.id LIMIT 200;

\echo '== Top 10 scorers this season'
EXPLAIN (ANALYZE, BUFFERS, COSTS OFF)
SELECT s.person_id, sum(s.points) AS points, max(s.created_at) AS latest
FROM score_events s JOIN games g ON g.id = s.game_id
WHERE g.program_id = md5('p20')::uuid AND g.status = 'final' AND s.voided_at IS NULL AND s.person_id IS NOT NULL
GROUP BY s.person_id ORDER BY points DESC LIMIT 10;

\echo '== One player: their 50 latest baskets'
EXPLAIN (ANALYZE, BUFFERS, COSTS OFF)
SELECT game_id, points, created_at FROM score_events
WHERE person_id = md5('h41')::uuid AND voided_at IS NULL
ORDER BY created_at DESC LIMIT 50;
