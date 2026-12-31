-- Agents as data: what is installed on the server, and each person's own state for an agent.
-- ai_agents names secret settings and never holds their values. The sealed columns of
-- ai_agent_users hold AES-256-GCM envelopes under the AI keyring.

CREATE TABLE app.ai_agents (
  id text PRIMARY KEY CHECK (id ~ '^[a-z0-9_-]{1,64}$'),
  name text NOT NULL CHECK (length(btrim(name)) > 0),
  source text NOT NULL CHECK (source IN ('registry', 'own_command', 'built_in')),
  program text NOT NULL CHECK (length(btrim(program)) > 0),
  args jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(args) = 'array'),
  env jsonb NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(env) = 'array'),
  readable_folders jsonb NOT NULL DEFAULT '[]'::jsonb
    CHECK (jsonb_typeof(readable_folders) = 'array'),
  version text,
  checksum_state text NOT NULL DEFAULT 'not_checked'
    CHECK (checksum_state IN ('not_checked', 'matched', 'unpublished')),
  secret_setting_names text[] NOT NULL DEFAULT '{}',
  installed_by_user_id uuid REFERENCES app.users(id) ON DELETE SET NULL,
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

-- No foreign key to ai_agents: Claude, Codex and OpenCode keep state here without a row there.
CREATE TABLE app.ai_agent_users (
  agent_id text NOT NULL CHECK (agent_id ~ '^[a-z0-9_-]{1,64}$'),
  user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  chosen_model text,
  test_result text CHECK (test_result IN ('works', 'chat_only', 'not_working')),
  test_version text,
  tested_at timestamptz,
  agreed jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(agreed) = 'object'),
  sealed_sign_in jsonb CHECK (jsonb_typeof(sealed_sign_in) = 'object'),
  sealed_settings jsonb CHECK (jsonb_typeof(sealed_settings) = 'object'),
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, agent_id)
);

GRANT SELECT, INSERT, UPDATE, DELETE ON app.ai_agents TO jarvis_app_runtime;
GRANT SELECT, INSERT, UPDATE, DELETE ON app.ai_agent_users TO jarvis_app_runtime;
-- The data export job reads a person's own rows.
GRANT SELECT ON app.ai_agent_users TO jarvis_worker_runtime;

ALTER TABLE app.ai_agents ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_agents FORCE ROW LEVEL SECURITY;
ALTER TABLE app.ai_agent_users ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_agent_users FORCE ROW LEVEL SECURITY;

CREATE POLICY ai_agents_select ON app.ai_agents
FOR SELECT TO jarvis_app_runtime
USING (
  EXISTS (
    SELECT 1 FROM app.users u
    WHERE u.id = app.current_actor_user_id() AND u.status = 'active'
  )
);

CREATE POLICY ai_agents_insert ON app.ai_agents
FOR INSERT TO jarvis_app_runtime
WITH CHECK (app.current_actor_is_admin());

CREATE POLICY ai_agents_update ON app.ai_agents
FOR UPDATE TO jarvis_app_runtime
USING (app.current_actor_is_admin())
WITH CHECK (app.current_actor_is_admin());

CREATE POLICY ai_agents_delete ON app.ai_agents
FOR DELETE TO jarvis_app_runtime
USING (app.current_actor_is_admin());

CREATE POLICY ai_agent_users_owner ON app.ai_agent_users
FOR ALL TO jarvis_app_runtime, jarvis_worker_runtime
USING (user_id = app.current_actor_user_id())
WITH CHECK (user_id = app.current_actor_user_id());
