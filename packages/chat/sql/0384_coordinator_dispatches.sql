-- Moss harness Phase C1: per-space dispatch mode and owner-only coordinator
-- dispatch / relay state tables (`app.coordinator_dispatches`,
-- `app.coordinator_task_state`, `app.coordinator_space_state`).
--
-- None of these tables store message text or secrets.

ALTER TABLE app.agent_spaces
  ADD COLUMN dispatch_mode text NOT NULL DEFAULT 'off'
  CHECK (dispatch_mode IN ('off', 'ask_first', 'on'));

CREATE TABLE app.coordinator_dispatches (
  id uuid PRIMARY KEY,
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  main_thread_id uuid NOT NULL REFERENCES app.chat_threads(id) ON DELETE CASCADE,
  main_turn_id uuid NOT NULL,
  space_id text NOT NULL,
  target_chat_key text,
  task_ref text,
  dispatch_kind text NOT NULL
    CHECK (dispatch_kind IN ('message', 'task_add', 'triage', 'stop')),
  status text NOT NULL
    CHECK (status IN ('sending', 'sent', 'waiting', 'refused', 'uncertain')),
  created_at timestamptz NOT NULL DEFAULT now(),
  resolved_at timestamptz
);

CREATE INDEX coordinator_dispatches_owner_created
  ON app.coordinator_dispatches (owner_user_id, created_at DESC);

CREATE TABLE app.coordinator_task_state (
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  space_id text NOT NULL,
  task_ref text NOT NULL,
  last_status text NOT NULL,
  last_activity_at timestamptz NOT NULL,
  activity_hash text NOT NULL,
  notice text NOT NULL DEFAULT 'none'
    CHECK (notice IN ('none', 'held', 'posted')),
  stall_notice text NOT NULL DEFAULT 'none'
    CHECK (stall_notice IN ('none', 'held', 'posted')),
  PRIMARY KEY (owner_user_id, space_id, task_ref)
);

CREATE TABLE app.coordinator_space_state (
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  space_id text NOT NULL,
  offline_since timestamptz,
  offline_notice text NOT NULL DEFAULT 'none'
    CHECK (offline_notice IN ('none', 'held', 'posted')),
  PRIMARY KEY (owner_user_id, space_id)
);

ALTER TABLE app.coordinator_dispatches ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.coordinator_dispatches FORCE ROW LEVEL SECURITY;
ALTER TABLE app.coordinator_task_state ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.coordinator_task_state FORCE ROW LEVEL SECURITY;
ALTER TABLE app.coordinator_space_state ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.coordinator_space_state FORCE ROW LEVEL SECURITY;

-- Owner-only policies: one per runtime role on each table.
CREATE POLICY coordinator_dispatches_app
ON app.coordinator_dispatches
FOR ALL
TO jarvis_app_runtime
USING (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
)
WITH CHECK (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
  AND EXISTS (
    SELECT 1
    FROM app.chat_threads t
    WHERE t.id = coordinator_dispatches.main_thread_id
      AND t.owner_user_id = app.current_actor_user_id()
  )
);

CREATE POLICY coordinator_dispatches_worker
ON app.coordinator_dispatches
FOR ALL
TO jarvis_worker_runtime
USING (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
)
WITH CHECK (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
  AND EXISTS (
    SELECT 1
    FROM app.chat_threads t
    WHERE t.id = coordinator_dispatches.main_thread_id
      AND t.owner_user_id = app.current_actor_user_id()
  )
);

GRANT SELECT, INSERT, UPDATE ON app.coordinator_dispatches
  TO jarvis_app_runtime, jarvis_worker_runtime;

CREATE POLICY coordinator_task_state_app
ON app.coordinator_task_state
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

CREATE POLICY coordinator_task_state_worker
ON app.coordinator_task_state
FOR ALL
TO jarvis_worker_runtime
USING (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
)
WITH CHECK (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
);

GRANT SELECT, INSERT, UPDATE, DELETE ON app.coordinator_task_state
  TO jarvis_app_runtime, jarvis_worker_runtime;

CREATE POLICY coordinator_space_state_app
ON app.coordinator_space_state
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

CREATE POLICY coordinator_space_state_worker
ON app.coordinator_space_state
FOR ALL
TO jarvis_worker_runtime
USING (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
)
WITH CHECK (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
);

GRANT SELECT, INSERT, UPDATE, DELETE ON app.coordinator_space_state
  TO jarvis_app_runtime, jarvis_worker_runtime;
