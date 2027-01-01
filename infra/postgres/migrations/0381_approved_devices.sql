-- Moss harness B2 phase 1: approved devices (JS-823).
--
-- One row is one browser for one person. RLS classification: owner-only. An admin gets no
-- exception; the Everyone list comes from one definer function that returns four columns.
-- Only rust-spike/safety-core/src/devices.rs writes this table. The device cookie is never
-- stored, only its SHA-256.

CREATE TABLE app.approved_devices (
  id                    uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_user_id         uuid NOT NULL REFERENCES app.users (id) ON DELETE CASCADE,
  label                 text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 64),
  device_kind           text NOT NULL
                        CHECK (device_kind IN ('browser', 'phone_app', 'desktop_app')),
  token_hash            bytea NOT NULL CHECK (octet_length(token_hash) = 32),
  -- The browser sign-in this row is tied to. No foreign key: sign-ins come and go.
  session_id            uuid,
  state                 text NOT NULL CHECK (state IN ('pending', 'approved', 'revoked')),
  code                  text CHECK (code ~ '^[0-9]{6}$'),
  expires_at            timestamptz,
  approved_via          text
                        CHECK (approved_via IN ('bootstrap', 'approved_device', 'server_command')),
  approved_by_device_id uuid,
  created_at            timestamptz NOT NULL DEFAULT now(),
  approved_at           timestamptz,
  last_seen_at          timestamptz,
  revoked_at            timestamptz,

  CONSTRAINT approved_devices_approved_has_session
    CHECK (state <> 'approved' OR session_id IS NOT NULL),
  CONSTRAINT approved_devices_code_while_pending
    CHECK ((state = 'pending') = (code IS NOT NULL)),
  CONSTRAINT approved_devices_expiry_while_pending
    CHECK ((state = 'pending') = (expires_at IS NOT NULL)),
  CONSTRAINT approved_devices_approval_recorded
    CHECK (state <> 'approved' OR (approved_at IS NOT NULL AND approved_via IS NOT NULL)),
  CONSTRAINT approved_devices_pending_unapproved
    CHECK (state <> 'pending' OR (approved_at IS NULL AND approved_via IS NULL)),
  CONSTRAINT approved_devices_revoked_recorded
    CHECK ((state = 'revoked') = (revoked_at IS NOT NULL))
);

-- Two people may share a browser, and each needs their own approval.
CREATE UNIQUE INDEX approved_devices_live_token
  ON app.approved_devices (owner_user_id, token_hash) WHERE state <> 'revoked';

-- Two waiting browsers never show the same code.
CREATE UNIQUE INDEX approved_devices_pending_code
  ON app.approved_devices (owner_user_id, code) WHERE state = 'pending';

-- The first-device path runs once per account, ever. The row outlives removal.
CREATE UNIQUE INDEX approved_devices_one_bootstrap
  ON app.approved_devices (owner_user_id) WHERE approved_via = 'bootstrap';

CREATE INDEX approved_devices_session ON app.approved_devices (owner_user_id, session_id);

CREATE FUNCTION app.approved_devices_keep_revoked()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
  RAISE EXCEPTION 'a revoked device cannot be changed' USING ERRCODE = '42501';
END;
$$;

CREATE TRIGGER approved_devices_revoked_is_final
BEFORE UPDATE ON app.approved_devices
FOR EACH ROW
WHEN (OLD.state = 'revoked')
EXECUTE FUNCTION app.approved_devices_keep_revoked();

ALTER TABLE app.approved_devices ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.approved_devices FORCE ROW LEVEL SECURITY;

CREATE POLICY approved_devices_app
ON app.approved_devices
FOR ALL
TO jarvis_app_runtime
USING (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
)
WITH CHECK (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
);

-- Account export only. The column grant leaves out token_hash, session_id and code.
CREATE POLICY approved_devices_worker
ON app.approved_devices
FOR SELECT
TO jarvis_worker_runtime
USING (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
);

-- Forced RLS applies to the definer function below as well.
CREATE POLICY approved_devices_admin_list
ON app.approved_devices
FOR SELECT
TO jarvis_migration_owner
USING (true);

GRANT SELECT, INSERT, UPDATE ON app.approved_devices TO jarvis_app_runtime;
GRANT SELECT (
  id, owner_user_id, label, device_kind, state, approved_via, approved_by_device_id,
  created_at, approved_at, last_seen_at, revoked_at, expires_at
) ON app.approved_devices TO jarvis_worker_runtime;

-- The admin Everyone list takes owner names from app.list_all_users().
SET LOCAL ROLE jarvis_auth_runtime;
GRANT EXECUTE ON FUNCTION app.list_all_users() TO jarvis_migration_owner;
RESET ROLE;

-- The admin Everyone list. It answers nothing unless the actor is an admin.
CREATE FUNCTION app.list_approved_devices_for_admin()
RETURNS TABLE (owner_name text, label text, device_kind text, last_seen_at timestamptz)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = app, pg_temp
AS $$
  SELECT u.name, d.label, d.device_kind, d.last_seen_at
    FROM app.approved_devices d
    JOIN app.list_all_users() u ON u.id = d.owner_user_id
   WHERE app.current_actor_is_admin()
     AND d.state = 'approved'
   ORDER BY u.name, d.label, d.id;
$$;

REVOKE ALL ON FUNCTION app.list_approved_devices_for_admin() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app.list_approved_devices_for_admin() TO jarvis_app_runtime;
