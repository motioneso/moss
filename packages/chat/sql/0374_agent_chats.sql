-- Moss harness stage 1 P3: owner-only agent backend link, spaces, threads,
-- message source mappings, worker insert policies for agent chats, startup
-- link-owner lookup, and a trigger preventing shares on agent threads.

CREATE TABLE app.agent_links (
  owner_user_id uuid PRIMARY KEY REFERENCES app.users(id) ON DELETE CASCADE,
  backend text NOT NULL CHECK (backend IN ('herdr-service')),
  backend_version text NOT NULL,
  linked_at timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX agent_links_single ON app.agent_links ((true));

CREATE TABLE app.agent_spaces (
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  space_id text NOT NULL,
  name text NOT NULL,
  learn_facts boolean NOT NULL DEFAULT false,
  PRIMARY KEY (owner_user_id, space_id)
);

CREATE TABLE app.agent_threads (
  thread_id uuid PRIMARY KEY REFERENCES app.chat_threads(id) ON DELETE CASCADE,
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  chat_key text NOT NULL,
  space_id text NOT NULL,
  task_ref text,
  kind text NOT NULL CHECK (kind IN ('coordinator', 'task', 'export')),
  UNIQUE (owner_user_id, kind, chat_key)
);

CREATE TABLE app.agent_message_sources (
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  thread_id uuid NOT NULL REFERENCES app.agent_threads(thread_id) ON DELETE CASCADE,
  source text NOT NULL CHECK (source IN ('service', 'export')),
  source_id text NOT NULL,
  message_id uuid NOT NULL REFERENCES app.chat_messages(id) ON DELETE CASCADE,
  PRIMARY KEY (thread_id, source, source_id)
);

ALTER TABLE app.agent_links ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.agent_links FORCE ROW LEVEL SECURITY;
ALTER TABLE app.agent_spaces ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.agent_spaces FORCE ROW LEVEL SECURITY;
ALTER TABLE app.agent_threads ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.agent_threads FORCE ROW LEVEL SECURITY;
ALTER TABLE app.agent_message_sources ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.agent_message_sources FORCE ROW LEVEL SECURITY;

-- Owner-only policies: one per runtime role on each table.
CREATE POLICY agent_links_app
ON app.agent_links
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

CREATE POLICY agent_links_worker
ON app.agent_links
FOR SELECT
TO jarvis_worker_runtime
USING (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
);

-- Forced RLS applies to the table/function owner too; without this policy
-- app.agent_link_owner() would return NULL for every caller.
CREATE POLICY agent_links_owner_lookup
ON app.agent_links
FOR SELECT
TO jarvis_migration_owner
USING (true);

GRANT SELECT, INSERT, DELETE ON app.agent_links TO jarvis_app_runtime;
GRANT SELECT ON app.agent_links TO jarvis_worker_runtime;

CREATE POLICY agent_spaces_app
ON app.agent_spaces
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

CREATE POLICY agent_spaces_worker
ON app.agent_spaces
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

GRANT SELECT, INSERT, UPDATE ON app.agent_spaces
  TO jarvis_app_runtime, jarvis_worker_runtime;

CREATE POLICY agent_threads_app
ON app.agent_threads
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
    WHERE t.id = agent_threads.thread_id
      AND t.owner_user_id = app.current_actor_user_id()
      AND t.surface = 'agent'
      AND NOT t.is_main
      AND NOT t.incognito
  )
);

CREATE POLICY agent_threads_worker
ON app.agent_threads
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
    WHERE t.id = agent_threads.thread_id
      AND t.owner_user_id = app.current_actor_user_id()
      AND t.surface = 'agent'
      AND NOT t.is_main
      AND NOT t.incognito
  )
);

GRANT SELECT, INSERT ON app.agent_threads
  TO jarvis_app_runtime, jarvis_worker_runtime;

CREATE POLICY agent_message_sources_app
ON app.agent_message_sources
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
    FROM app.agent_threads t
    WHERE t.thread_id = agent_message_sources.thread_id
      AND t.owner_user_id = app.current_actor_user_id()
  )
  AND EXISTS (
    SELECT 1
    FROM app.chat_messages m
    WHERE m.id = agent_message_sources.message_id
      AND m.thread_id = agent_message_sources.thread_id
      AND m.owner_user_id = app.current_actor_user_id()
  )
);

CREATE POLICY agent_message_sources_worker
ON app.agent_message_sources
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
    FROM app.agent_threads t
    WHERE t.thread_id = agent_message_sources.thread_id
      AND t.owner_user_id = app.current_actor_user_id()
  )
  AND EXISTS (
    SELECT 1
    FROM app.chat_messages m
    WHERE m.id = agent_message_sources.message_id
      AND m.thread_id = agent_message_sources.thread_id
      AND m.owner_user_id = app.current_actor_user_id()
  )
);

GRANT SELECT, INSERT ON app.agent_message_sources
  TO jarvis_app_runtime, jarvis_worker_runtime;

-- Startup and link-status lookup: returns the linked owner UUID (or NULL).
CREATE FUNCTION app.agent_link_owner()
RETURNS uuid
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = app, pg_temp
AS $$
  SELECT owner_user_id FROM app.agent_links LIMIT 1;
$$;

REVOKE ALL ON FUNCTION app.agent_link_owner() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app.agent_link_owner() TO jarvis_app_runtime;

-- Worker inserts for agent threads and messages. The worker never updates
-- app.chat_threads (it holds UPDATE(id) only).
CREATE POLICY chat_threads_insert_agent
ON app.chat_threads
FOR INSERT
TO jarvis_worker_runtime
WITH CHECK (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
  AND surface = 'agent'
  AND NOT is_main
  AND NOT incognito
);

CREATE POLICY chat_messages_insert_agent
ON app.chat_messages
FOR INSERT
TO jarvis_worker_runtime
WITH CHECK (
  app.current_actor_user_id() IS NOT NULL
  AND owner_user_id = app.current_actor_user_id()
  AND status = 'stored'
  AND (model_metadata -> 'origin' ->> 'version') = '1'
  AND (model_metadata -> 'origin' ->> 'kind') IN (
    'person',
    'agent',
    'coordinator',
    'moss',
    'schedule',
    'unmarked'
  )
  AND EXISTS (
    SELECT 1
    FROM app.chat_threads t
    WHERE t.id = chat_messages.thread_id
      AND t.owner_user_id = app.current_actor_user_id()
      AND t.surface = 'agent'
      AND NOT t.is_main
      AND NOT t.incognito
  )
);

-- Agent threads can never be shared. Forced RLS on app.chat_threads requires a
-- narrow read policy so the SECURITY DEFINER trigger sees every agent thread.
CREATE POLICY chat_threads_agent_share_guard_select
ON app.chat_threads
FOR SELECT
TO jarvis_migration_owner
USING (surface = 'agent');

CREATE FUNCTION app.prevent_agent_thread_share()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = app, pg_temp
AS $$
BEGIN
  IF NEW.resource_type = 'chat_thread' AND EXISTS (
    SELECT 1
    FROM app.chat_threads t
    WHERE t.id = NEW.resource_id
      AND t.surface = 'agent'
  ) THEN
    RAISE EXCEPTION 'agent chat threads cannot be shared'
      USING ERRCODE = '42501';
  END IF;
  RETURN NEW;
END;
$$;

REVOKE ALL ON FUNCTION app.prevent_agent_thread_share() FROM PUBLIC;

CREATE TRIGGER shares_prevent_agent_thread
BEFORE INSERT OR UPDATE OF resource_type, resource_id ON app.shares
FOR EACH ROW
EXECUTE FUNCTION app.prevent_agent_thread_share();
