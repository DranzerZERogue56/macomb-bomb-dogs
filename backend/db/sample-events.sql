-- Sample tryout, camp and clinic for the Events page, for a developer's
-- computer only. Never run against the live database. Real events are added
-- by league admins on the admin page.
INSERT INTO programs (id, kind, slug, name, status, starts_on,
                      registration_opens_at, registration_closes_at, fee_cents, capacity, spots_left,
                      venue, details)
VALUES
  ('01940000-0000-7000-8000-000000000011', 'tryout', 'spring-2027-tryouts', 'Spring 2027 tryouts', 'open',
   DATE '2027-03-13', now() - interval '1 day', now() + interval '45 days', 2500, 60, 60,
   'To be announced',
   'Show coaches what you can do. Bring court shoes and water. Every player is placed on a team or the wait list.'),
  ('01940000-0000-7000-8000-000000000012', 'camp', 'summer-skills-camp-2027', 'Summer skills camp', 'open',
   DATE '2027-06-21', now() - interval '1 day', now() + interval '120 days', 7500, 40, 40,
   'To be announced',
   'Three mornings of drills, scrimmages and film with league coaches. Open to ages 13 and up.'),
  ('01940000-0000-7000-8000-000000000013', 'clinic', 'shooting-clinic-2027', 'Shooting clinic', 'open',
   DATE '2027-02-20', now() - interval '1 day', now() + interval '30 days', 1500, 24, 24,
   NULL,
   'One afternoon on form, footwork and free throws. Small groups so everyone gets reps.')
ON CONFLICT (id) DO NOTHING;

INSERT INTO program_required_documents (program_id, document_kind) VALUES
  ('01940000-0000-7000-8000-000000000011', 'waiver'),
  ('01940000-0000-7000-8000-000000000011', 'code_of_conduct'),
  ('01940000-0000-7000-8000-000000000012', 'waiver'),
  ('01940000-0000-7000-8000-000000000012', 'code_of_conduct'),
  ('01940000-0000-7000-8000-000000000013', 'waiver'),
  ('01940000-0000-7000-8000-000000000013', 'code_of_conduct')
ON CONFLICT DO NOTHING;
