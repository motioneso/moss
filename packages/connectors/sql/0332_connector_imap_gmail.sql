-- 0332: add Gmail app-password IMAP preset ('imap-gmail') and worker-scoped
-- IMAP account enumeration for the host-side IMAP IDLE watcher (F146).
--
-- connector_definitions has FORCE ROW LEVEL SECURITY; seed under a transient
-- migration-owner policy (same convention as 0131 and 0331).
CREATE POLICY connector_definitions_imap_gmail_seed ON app.connector_definitions
  TO jarvis_migration_owner USING (true) WITH CHECK (true);

INSERT INTO app.connector_definitions (provider_id, provider_type, display_name, status, default_scopes)
VALUES ('imap-gmail', 'imap', 'Gmail', 'available', ARRAY['email.read']::text[])
ON CONFLICT (provider_id) DO UPDATE SET
  provider_type = EXCLUDED.provider_type,
  display_name = EXCLUDED.display_name,
  status = EXCLUDED.status,
  default_scopes = EXCLUDED.default_scopes;

DROP POLICY connector_definitions_imap_gmail_seed ON app.connector_definitions;

-- Mirrors app.list_connected_google_calendar_accounts() (0144): a bounded,
-- no-actor-gate SECURITY DEFINER function returning only the narrow metadata
-- columns the host-side IMAP IDLE watcher needs to reconcile per-account
-- watchers — never scopes, tokens, or encrypted secrets. Each watcher opens an
-- owner-scoped DataContext as owner_user_id to read its own sealed login.
CREATE FUNCTION app.list_connected_imap_accounts()
RETURNS TABLE(id uuid, "ownerUserId" uuid, "providerId" text, "updatedAt" timestamptz)
LANGUAGE sql
SECURITY DEFINER
SET search_path = app, pg_temp
AS $$
  SELECT id, owner_user_id AS "ownerUserId", provider_id AS "providerId", updated_at AS "updatedAt"
  FROM app.connector_accounts
  WHERE provider_id LIKE 'imap-%'
    AND status <> 'revoked'
    AND encrypted_secret IS NOT NULL
  ORDER BY id ASC
  LIMIT 500;
$$;

REVOKE ALL ON FUNCTION app.list_connected_imap_accounts() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app.list_connected_imap_accounts()
  TO jarvis_worker_runtime;
