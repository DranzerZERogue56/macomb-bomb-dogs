-- Who can do what, set in stone (design §13o).
--   IT admin     the site's builder. Everything a league admin can do, and
--                nobody using the website can take that away. Only made or
--                removed from the server command line (the table owner).
--   League admin the league owner. Everything in the website.
--   Team admin   their own team only (row security, from 0002 onwards).

CREATE TABLE it_admins (
  account_id uuid PRIMARY KEY REFERENCES accounts(id) ON DELETE RESTRICT,
  added_at   timestamptz NOT NULL DEFAULT now()
);
REVOKE ALL ON it_admins FROM PUBLIC;
-- The website may only read who the IT admins are. Adding or removing one
-- needs the owner login, which the web server never has.
GRANT SELECT ON it_admins TO lba_app;

-- An IT admin always keeps their league admin role. The website's login
-- can't remove or change it, whoever is asking.
CREATE FUNCTION lba_protect_it_admin() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
  IF OLD.role = 'league_admin'
     AND EXISTS (SELECT 1 FROM it_admins WHERE account_id = OLD.account_id)
     AND current_user <> (SELECT r.rolname FROM pg_class c JOIN pg_roles r ON r.oid = c.relowner
                          WHERE c.oid = 'account_roles'::regclass) THEN
    RAISE EXCEPTION 'the IT admin keeps league admin access'
      USING ERRCODE = 'insufficient_privilege';
  END IF;
  IF TG_OP = 'DELETE' THEN
    RETURN OLD;
  END IF;
  RETURN NEW;
END $$;

CREATE TRIGGER account_roles_protect_it_admin
  BEFORE UPDATE OR DELETE ON account_roles
  FOR EACH ROW EXECUTE FUNCTION lba_protect_it_admin();
