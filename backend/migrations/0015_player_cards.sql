-- Player cards, league leaders and highlight clips (design §13q).

-- Whether the player is 18 or over today (walk-ons are added only as adults).
-- Only adults get a public card.
CREATE OR REPLACE VIEW public_roster AS
  SELECT r.id, r.team_id, r.program_id, r.person_id, r.jersey_number, r.position::text AS position,
         lba_public_name(p.full_name) AS public_name,
         CASE WHEN p.date_of_birth <= current_date - interval '18 years' THEN p.height_in END AS height_in,
         CASE WHEN p.date_of_birth <= current_date - interval '18 years' THEN p.weight_lb END AS weight_lb,
         (p.walk_on OR coalesce(p.date_of_birth <= current_date - interval '18 years', false)) AS adult
  FROM roster_entries r JOIN people p ON p.id = r.person_id;
GRANT SELECT ON public_roster TO lba_app, lba_read;

-- One highlight clip per player per season, set by their team's admins or
-- the league. Only the YouTube video ID is kept.
CREATE TABLE player_highlights (
  person_id   uuid NOT NULL REFERENCES people ON DELETE RESTRICT,
  program_id  uuid NOT NULL REFERENCES programs ON DELETE RESTRICT,
  youtube_id  text NOT NULL CHECK (youtube_id ~ '^[A-Za-z0-9_-]{11}$'),
  title       text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 120),
  set_by      uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  created_at  timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (person_id, program_id)
);

-- Second lock: only an admin of a team the player is on that season.
CREATE FUNCTION lba_can_set_highlight(p_person uuid, p_program uuid) RETURNS boolean
LANGUAGE sql STABLE AS $$
  SELECT EXISTS (SELECT 1 FROM roster_entries r
                 WHERE r.person_id = p_person AND r.program_id = p_program
                   AND lba_is_admin_for(r.team_id))
$$;

ALTER TABLE player_highlights ENABLE ROW LEVEL SECURITY;
CREATE POLICY highlights_read   ON player_highlights FOR SELECT USING (true);
CREATE POLICY highlights_add    ON player_highlights FOR INSERT WITH CHECK (lba_can_set_highlight(person_id, program_id));
CREATE POLICY highlights_change ON player_highlights FOR UPDATE USING (lba_can_set_highlight(person_id, program_id))
                                                       WITH CHECK (lba_can_set_highlight(person_id, program_id));
CREATE POLICY highlights_remove ON player_highlights FOR DELETE USING (lba_can_set_highlight(person_id, program_id));

REVOKE ALL ON player_highlights FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE, DELETE ON player_highlights TO lba_app;
GRANT SELECT ON player_highlights TO lba_read;
