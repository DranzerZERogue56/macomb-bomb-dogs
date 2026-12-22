-- Sample data for building and testing only. Never run against the live database.
-- The form texts below are placeholders: the league's real waiver wording comes from Ben.

INSERT INTO teams (id, slug, name, accent_hex) VALUES
  ('01940000-0000-7000-8000-000000000001', 'macomb-bomb-dogs', 'Macomb Bomb Dogs', '#1E6FD9'),
  ('01940000-0000-7000-8000-000000000002', 'midwest-falcons', 'Midwest Falcons', '#1F4FD1'),
  ('01940000-0000-7000-8000-000000000003', 'gary-bulldogs', 'Gary Bulldogs', '#D7261E'),
  ('01940000-0000-7000-8000-000000000004', 'quad-city-showtime', 'Quad City Showtime', '#1565D8'),
  ('01940000-0000-7000-8000-000000000005', 'remember-the-game', 'Remember The Game', '#A9ADB3'),
  ('01940000-0000-7000-8000-000000000006', 'illinois-gold-bulls', 'Illinois Gold Bulls', '#D4A017');

INSERT INTO programs (id, kind, slug, name, status, starts_on,
                      registration_opens_at, registration_closes_at, fee_cents, capacity, spots_left)
VALUES
  ('01940000-0000-7000-8000-000000000010', 'season', 'spring-2027', 'Spring 2027 season', 'open',
   DATE '2027-04-05', now() - interval '1 day', now() + interval '60 days', 0, 120, 120);

INSERT INTO documents (id, kind, version, title, body_text, body_sha256) VALUES
  ('01940000-0000-7000-8000-000000000020', 'waiver', 1, 'Liability waiver',
   'PLACEHOLDER WAIVER TEXT. The league''s real waiver wording goes here before launch.', '\x00'),
  ('01940000-0000-7000-8000-000000000021', 'code_of_conduct', 1, 'Code of conduct',
   'PLACEHOLDER CODE OF CONDUCT. Respect players, officials and fans.', '\x00'),
  ('01940000-0000-7000-8000-000000000022', 'guardian_consent', 1, 'Parent or guardian consent',
   'PLACEHOLDER CONSENT TEXT. I am the parent or legal guardian of this player and I consent to them taking part.', '\x00');

INSERT INTO program_required_documents (program_id, document_kind) VALUES
  ('01940000-0000-7000-8000-000000000010', 'waiver'),
  ('01940000-0000-7000-8000-000000000010', 'code_of_conduct');

INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue) VALUES
  ('01940000-0000-7000-8000-000000000030', '01940000-0000-7000-8000-000000000010',
   '01940000-0000-7000-8000-000000000001', NULL, TIMESTAMPTZ '2027-04-10 19:00 America/Detroit', 'To be announced'),
  ('01940000-0000-7000-8000-000000000031', '01940000-0000-7000-8000-000000000010',
   '01940000-0000-7000-8000-000000000001', NULL, TIMESTAMPTZ '2027-04-17 19:00 America/Detroit', 'To be announced');
