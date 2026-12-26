-- Moss harness stage 1 P4: owner-only history import runs and imported note records.

CREATE TABLE app.agent_import_runs (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  state text NOT NULL CHECK (state IN ('running', 'paused', 'done', 'failed')),
  import_notes boolean NOT NULL,
  counts jsonb NOT NULL DEFAULT '{}',
  started_at timestamptz NOT NULL DEFAULT now(),
  finished_at timestamptz
);
CREATE INDEX agent_import_runs_owner_started_idx
  ON app.agent_import_runs (owner_user_id, started_at DESC, id DESC);
CREATE UNIQUE INDEX agent_import_runs_one_active
  ON app.agent_import_runs (owner_user_id)
  WHERE state IN ('running', 'paused');

CREATE TABLE app.agent_imported_notes (
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  space_id text NOT NULL,
  note_id text NOT NULL,
  vault_path text NOT NULL,
  PRIMARY KEY (owner_user_id, space_id, note_id)
);

ALTER TABLE app.agent_import_runs ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.agent_import_runs FORCE ROW LEVEL SECURITY;
ALTER TABLE app.agent_imported_notes ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.agent_imported_notes FORCE ROW LEVEL SECURITY;

-- Owner-only policies: one per runtime role on each table.
CREATE POLICY agent_import_runs_app
ON app.agent_import_runs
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

CREATE POLICY agent_import_runs_worker
ON app.agent_import_runs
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

GRANT SELECT, INSERT, UPDATE ON app.agent_import_runs
  TO jarvis_app_runtime, jarvis_worker_runtime;

CREATE POLICY agent_imported_notes_app
ON app.agent_imported_notes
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

CREATE POLICY agent_imported_notes_worker
ON app.agent_imported_notes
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

GRANT SELECT, INSERT ON app.agent_imported_notes
  TO jarvis_app_runtime, jarvis_worker_runtime;
