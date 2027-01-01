-- Moss harness B2 phase 1: the owner's list of agent actions (JS-823).
--
-- Owner-only. It records what, which session target, which device and when. No column can hold
-- a message, a comment or a title, and nothing is ever deleted by the app.

CREATE TABLE app.agent_action_log (
  id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_user_id uuid NOT NULL REFERENCES app.users (id) ON DELETE CASCADE,
  at            timestamptz NOT NULL DEFAULT now(),
  action        text NOT NULL CHECK (action IN (
                  'send', 'stop', 'answer_ask',
                  'task_add', 'task_accept', 'task_send_back', 'task_change', 'task_delete',
                  'artifact_reply', 'artifact_delete',
                  'space_settings', 'autopilot', 'link',
                  'import_start', 'import_pause', 'import_resume',
                  'device_approve', 'device_deny', 'device_remove', 'device_rename'
                )),
  target_kind   text CHECK (target_kind IN ('chat', 'task', 'artifact', 'space', 'device', 'card')),
  -- An id only. Refusing white space keeps sentences out.
  target_ref    text CHECK (target_ref ~ '^[^[:space:]]{1,200}$'),
  -- Empty only when the server command approved a device.
  device_id     uuid,
  outcome       text NOT NULL DEFAULT 'started'
                CHECK (outcome IN ('started', 'done', 'failed', 'unknown')),
  CONSTRAINT agent_action_log_target CHECK ((target_kind IS NULL) = (target_ref IS NULL))
);

CREATE INDEX agent_action_log_owner_at ON app.agent_action_log (owner_user_id, at DESC);

ALTER TABLE app.agent_action_log ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.agent_action_log FORCE ROW LEVEL SECURITY;

CREATE POLICY agent_action_log_app
ON app.agent_action_log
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

CREATE POLICY agent_action_log_worker
ON app.agent_action_log
FOR SELECT
TO jarvis_worker_runtime
USING (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
);

GRANT SELECT, INSERT ON app.agent_action_log TO jarvis_app_runtime;
GRANT UPDATE (outcome) ON app.agent_action_log TO jarvis_app_runtime;
GRANT SELECT ON app.agent_action_log TO jarvis_worker_runtime;

-- The entry point for code outside chat. It adds one finished row for the current actor, and
-- the policy above still applies to the caller.
CREATE FUNCTION app.record_agent_action(
  p_action text, p_target_kind text, p_target_ref text, p_device_id uuid
)
RETURNS void
LANGUAGE sql
SECURITY INVOKER
SET search_path = pg_catalog
AS $$
  INSERT INTO app.agent_action_log
    (owner_user_id, action, target_kind, target_ref, device_id, outcome)
  VALUES (app.current_actor_user_id(), p_action, p_target_kind, p_target_ref, p_device_id, 'done')
$$;

REVOKE ALL ON FUNCTION app.record_agent_action(text, text, text, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app.record_agent_action(text, text, text, uuid) TO jarvis_app_runtime;
