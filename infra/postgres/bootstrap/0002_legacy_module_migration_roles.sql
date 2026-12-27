-- An update must let the ordinary migration login repair tables adopted before
-- runtime grants were reconciled. These are the fixed external-module owners in
-- the Rust release inventory, not names supplied by a downloaded package.
-- Bootstrap runs under the supervisor's existing cluster DDL lock. No runtime
-- receives these roles; the migration login must explicitly SET ROLE to use them.
DO $$
DECLARE
  legacy_owner text;
  flags record;
BEGIN
  FOREACH legacy_owner IN ARRAY ARRAY[
    'jarvis_mod_finance_install',
    'jarvis_mod_meals_install',
    'jarvis_mod_job_search_install'
  ] LOOP
    SELECT rolsuper, rolbypassrls, rolcreaterole, rolcreatedb, rolreplication
      INTO flags FROM pg_roles WHERE rolname = legacy_owner;
    IF FOUND THEN
      IF flags.rolsuper OR flags.rolbypassrls OR flags.rolcreaterole
          OR flags.rolcreatedb OR flags.rolreplication THEN
        RAISE EXCEPTION 'A legacy module owner has elevated database privileges';
      END IF;
      EXECUTE format(
        'GRANT %I TO jarvis_migration_owner WITH ADMIN FALSE, INHERIT FALSE, SET TRUE',
        legacy_owner
      );
    END IF;
  END LOOP;
END
$$;
