-- League and team announcements (design §13s). Public. League-wide posts
-- (no team) are the league's; team posts are that team's admins'. Taking a
-- post down hides it; nothing is ever deleted.
CREATE TABLE announcements (
  id          uuid PRIMARY KEY,
  -- may be empty: a league-wide post
  team_id     uuid REFERENCES teams ON DELETE RESTRICT,
  title       text NOT NULL CHECK (length(btrim(title)) BETWEEN 1 AND 120 AND title !~ '[[:cntrl:]]'),
  body        text NOT NULL CHECK (length(btrim(body)) BETWEEN 1 AND 2000),
  email       boolean NOT NULL,
  posted_by   uuid NOT NULL REFERENCES accounts ON DELETE RESTRICT,
  created_at  timestamptz NOT NULL DEFAULT now(),
  -- may be empty: set once, when the post is taken down
  removed_at  timestamptz,
  -- may be empty: set together with removed_at
  removed_by  uuid REFERENCES accounts ON DELETE RESTRICT,
  CHECK ((removed_at IS NULL) = (removed_by IS NULL))
);
CREATE INDEX announcements_recent ON announcements (created_at DESC) WHERE removed_at IS NULL;

-- Whose post it is: the league's, or that team's admins (and the league).
CREATE FUNCTION lba_can_post(p_team uuid) RETURNS boolean LANGUAGE sql STABLE AS $$
  SELECT CASE WHEN p_team IS NULL THEN lba_is_league_admin() ELSE lba_is_admin_for(p_team) END
$$;

-- Only taking a post down may change it, and only once.
CREATE FUNCTION announcements_check() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' THEN
    RAISE EXCEPTION 'announcements are never deleted; take them down instead'
      USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF OLD.removed_at IS NOT NULL OR NEW.removed_at IS NULL
     OR (NEW.id, NEW.team_id, NEW.title, NEW.body, NEW.email, NEW.posted_by, NEW.created_at)
        IS DISTINCT FROM
        (OLD.id, OLD.team_id, OLD.title, OLD.body, OLD.email, OLD.posted_by, OLD.created_at) THEN
    RAISE EXCEPTION 'a post can only be taken down, once' USING ERRCODE = 'check_violation';
  END IF;
  RETURN NEW;
END $$;
CREATE TRIGGER announcements_check BEFORE UPDATE OR DELETE ON announcements
  FOR EACH ROW EXECUTE FUNCTION announcements_check();

ALTER TABLE announcements ENABLE ROW LEVEL SECURITY;
CREATE POLICY announcements_read   ON announcements FOR SELECT USING (true);
CREATE POLICY announcements_add    ON announcements FOR INSERT WITH CHECK (lba_can_post(team_id));
CREATE POLICY announcements_remove ON announcements FOR UPDATE USING (lba_can_post(team_id))
                                                     WITH CHECK (lba_can_post(team_id));

REVOKE ALL ON announcements FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE ON announcements TO lba_app;
GRANT SELECT ON announcements TO lba_read;
