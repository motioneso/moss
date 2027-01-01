-- JS-820: model router, phase 2b. Additive only.
--
-- One row links an agent task to the routing decision it was started with, so a later accept or
-- send back can be credited to the model that did the work.

CREATE TABLE app.ai_task_routes (
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  task_ref text NOT NULL CHECK (length(task_ref) BETWEEN 1 AND 200),
  space_id text NOT NULL,
  -- No foreign keys: a reference check would reveal whether another user's receipt exists.
  decision_id uuid NOT NULL,
  reviewer_decision_id uuid,
  send_backs integer NOT NULL DEFAULT 0 CHECK (send_backs >= 0),
  created_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (owner_user_id, task_ref)
);

ALTER TABLE app.ai_task_routes ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_task_routes FORCE ROW LEVEL SECURITY;

CREATE POLICY ai_task_routes_app ON app.ai_task_routes
FOR ALL TO jarvis_app_runtime
USING (owner_user_id = app.current_actor_user_id())
WITH CHECK (owner_user_id = app.current_actor_user_id());

-- The data export runs as the worker.
CREATE POLICY ai_task_routes_worker ON app.ai_task_routes
FOR SELECT TO jarvis_worker_runtime
USING (owner_user_id = app.current_actor_user_id());

GRANT SELECT ON app.ai_task_routes TO jarvis_worker_runtime;
GRANT SELECT, INSERT ON app.ai_task_routes TO jarvis_app_runtime;
GRANT UPDATE (space_id, decision_id, reviewer_decision_id, send_backs, created_at)
  ON app.ai_task_routes TO jarvis_app_runtime;

-- A task's decision is judged once, so a repeated accept cannot count twice.
CREATE UNIQUE INDEX ai_task_outcomes_one_verdict
  ON app.ai_task_outcomes (owner_user_id, decision_id)
  WHERE outcome IN ('accepted', 'accepted_with_fixes', 'escalated', 'failed', 'abandoned');
