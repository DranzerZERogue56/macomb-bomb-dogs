-- Indexes for the queries that grow with the league's history (design §19).

-- Gallery: the newest photos across every team, without sorting them all.
CREATE INDEX photos_newest ON photos (created_at DESC, id);

-- Season totals and leaders: the counted baskets of a game, with everything
-- the sum needs inside the index, so the table itself isn't read.
CREATE INDEX score_events_totals ON score_events (game_id)
  INCLUDE (team_id, person_id, points, created_at)
  WHERE voided_at IS NULL AND person_id IS NOT NULL;

-- One player's baskets, newest first (player ID, then time).
CREATE INDEX score_events_person_recent ON score_events (person_id, created_at DESC)
  INCLUDE (game_id, points)
  WHERE voided_at IS NULL AND person_id IS NOT NULL;

-- What one person uploaded, newest first.
CREATE INDEX photos_uploader ON photos (uploaded_by, created_at DESC);
CREATE INDEX uploads_uploader ON uploads (uploaded_by, created_at DESC);
