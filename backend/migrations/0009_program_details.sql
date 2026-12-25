-- Where an event happens and a short description, for the Events page
-- (tryouts, camps and clinics; design §13j). Both optional.
-- may be empty: not every program has a single place
ALTER TABLE programs ADD COLUMN venue text CHECK (length(venue) BETWEEN 1 AND 120);
-- may be empty: a description is optional
ALTER TABLE programs ADD COLUMN details text CHECK (length(details) BETWEEN 1 AND 1000);
