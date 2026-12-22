-- JS-763: model router, phase 0 schema. Additive only.
--
-- A route is one way of reaching and paying for a model. route_source says which table holds it:
-- 'provider' is app.ai_provider_configs; 'agent_user' is one person's own agent row. That table
-- arrives with agent support, so agent_user telemetry carries its owner and is owner-only.
--
-- privacy_class is a label. 'enclave' is set by the route's owner and nothing here verifies it.

-- Model catalogue

CREATE TABLE app.ai_logical_models (
  id text PRIMARY KEY CHECK (length(btrim(id)) > 0),
  family text NOT NULL CHECK (length(btrim(family)) > 0),
  capabilities text[] NOT NULL DEFAULT '{}',
  supported_efforts text[] NOT NULL DEFAULT '{}'
    CHECK (supported_efforts <@ ARRAY['low', 'medium', 'high', 'xhigh', 'max']),
  score_anchor_effort text
    CHECK (score_anchor_effort IN ('low', 'medium', 'high', 'xhigh', 'max')),
  effort_score_delta jsonb NOT NULL DEFAULT '{}'::jsonb
    CHECK (jsonb_typeof(effort_score_delta) = 'object'),
  benchmarks jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(benchmarks) = 'object'),
  created_at timestamptz NOT NULL DEFAULT now(),
  updated_at timestamptz NOT NULL DEFAULT now()
);

-- Route and model-binding columns

ALTER TABLE app.ai_provider_configs
  ADD COLUMN route_kind text
    CHECK (route_kind IN ('subscription', 'api_key', 'local', 'enclave', 'free_deal')),
  ADD COLUMN privacy_class text CHECK (privacy_class IN ('local_only', 'enclave', 'cloud')),
  ADD COLUMN eligibility text[] NOT NULL
    DEFAULT ARRAY['interactive_chat', 'background_module', 'agent_spawn', 'transcription']
    CHECK (
      eligibility <@ ARRAY['interactive_chat', 'background_module', 'agent_spawn', 'transcription']
    ),
  ADD COLUMN pricing jsonb CHECK (jsonb_typeof(pricing) = 'object'),
  ADD COLUMN price_locked boolean NOT NULL DEFAULT false,
  ADD COLUMN trial_cap_usd numeric CHECK (trial_cap_usd >= 0 AND trial_cap_usd < 'Infinity'),
  ADD COLUMN safety_cap_usd numeric CHECK (safety_cap_usd >= 0 AND safety_cap_usd < 'Infinity'),
  ADD COLUMN priority integer NOT NULL DEFAULT 0,
  ADD COLUMN backs_up_route_id uuid REFERENCES app.ai_provider_configs(id) ON DELETE SET NULL
    CHECK (backs_up_route_id <> id);

ALTER TABLE app.ai_configured_models
  ADD COLUMN logical_model_id text REFERENCES app.ai_logical_models(id) ON DELETE SET NULL,
  ADD COLUMN route_pricing_override jsonb CHECK (jsonb_typeof(route_pricing_override) = 'object'),
  ADD COLUMN min_effort text CHECK (min_effort IN ('low', 'medium', 'high', 'xhigh', 'max')),
  ADD COLUMN min_failed integer NOT NULL DEFAULT 0 CHECK (min_failed >= 0);

-- Only a self-hosted model on a loopback address starts as local_only. A command-line login
-- cannot be confined, so it is always cloud. A changed endpoint drops the old label.
CREATE FUNCTION app.set_ai_route_defaults()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
  endpoint_changed boolean := false;
BEGIN
  IF TG_OP = 'UPDATE' THEN
    endpoint_changed := NEW.base_url IS DISTINCT FROM OLD.base_url
      OR NEW.auth_method IS DISTINCT FROM OLD.auth_method
      OR NEW.provider_kind IS DISTINCT FROM OLD.provider_kind;
    IF endpoint_changed AND NEW.privacy_class IS NOT DISTINCT FROM OLD.privacy_class THEN
      NEW.privacy_class := NULL;
    END IF;
    IF (NEW.auth_method IS DISTINCT FROM OLD.auth_method
        OR NEW.provider_kind IS DISTINCT FROM OLD.provider_kind)
       AND NEW.route_kind IS NOT DISTINCT FROM OLD.route_kind THEN
      NEW.route_kind := NULL;
    END IF;
  END IF;

  IF NEW.route_kind IS NULL THEN
    NEW.route_kind := CASE
      WHEN NEW.auth_method = 'cli' THEN 'subscription'
      WHEN NEW.provider_kind::text = 'ollama' THEN 'local'
      ELSE 'api_key'
    END;
  END IF;

  IF NEW.auth_method = 'cli' THEN
    NEW.privacy_class := 'cloud';
  ELSIF NEW.privacy_class IS NULL THEN
    NEW.privacy_class := CASE
      WHEN NEW.provider_kind::text = 'ollama'
        AND NEW.base_url ~* '^https?://(localhost|127(\.[0-9]{1,3}){3}|\[::1\])(:[0-9]+)?(/.*)?$'
      THEN 'local_only'
      ELSE 'cloud'
    END;
  END IF;

  RETURN NEW;
END;
$$;

-- The migration role does not bypass RLS, so the backfill lifts it for this transaction.
ALTER TABLE app.ai_provider_configs DISABLE ROW LEVEL SECURITY;

UPDATE app.ai_provider_configs
SET route_kind = CASE
      WHEN auth_method = 'cli' THEN 'subscription'
      WHEN provider_kind::text = 'ollama' THEN 'local'
      ELSE 'api_key'
    END,
    privacy_class = CASE
      WHEN auth_method <> 'cli'
        AND provider_kind::text = 'ollama'
        AND base_url ~* '^https?://(localhost|127(\.[0-9]{1,3}){3}|\[::1\])(:[0-9]+)?(/.*)?$'
      THEN 'local_only'
      ELSE 'cloud'
    END;

ALTER TABLE app.ai_provider_configs ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_provider_configs FORCE ROW LEVEL SECURITY;

ALTER TABLE app.ai_provider_configs
  ALTER COLUMN route_kind SET NOT NULL,
  ALTER COLUMN privacy_class SET NOT NULL;

CREATE TRIGGER ai_provider_configs_set_route_defaults
BEFORE INSERT OR UPDATE ON app.ai_provider_configs
FOR EACH ROW
EXECUTE FUNCTION app.set_ai_route_defaults();

-- Instance-wide defaults and experiments: admins write, every signed-in actor reads

CREATE TABLE app.ai_instance_routing_defaults (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  task_type text,
  max_privacy text CHECK (max_privacy IN ('local_only', 'enclave', 'cloud')),
  min_effort text CHECK (min_effort IN ('low', 'medium', 'high', 'xhigh', 'max')),
  pin_provider text,
  pin_route_source text CHECK (pin_route_source IN ('provider', 'agent_user')),
  pin_route_id uuid,
  pin_logical_model_id text,
  pin_effort text CHECK (pin_effort IN ('low', 'medium', 'high', 'xhigh', 'max')),
  updated_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE NULLS NOT DISTINCT (task_type),
  CHECK ((pin_route_source IS NULL) = (pin_route_id IS NULL))
);

CREATE TABLE app.ai_router_experiments (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  task_type text,
  space_id text,
  arm_a jsonb NOT NULL CHECK (jsonb_typeof(arm_a) = 'object'),
  arm_b jsonb NOT NULL CHECK (jsonb_typeof(arm_b) = 'object'),
  state text NOT NULL DEFAULT 'shadow' CHECK (state IN ('shadow', 'running', 'ended')),
  created_at timestamptz NOT NULL DEFAULT now()
);

DO $$
DECLARE
  name text;
BEGIN
  FOREACH name IN ARRAY ARRAY[
    'ai_logical_models', 'ai_instance_routing_defaults', 'ai_router_experiments'
  ]
  LOOP
    EXECUTE format('ALTER TABLE app.%I ENABLE ROW LEVEL SECURITY', name);
    EXECUTE format('ALTER TABLE app.%I FORCE ROW LEVEL SECURITY', name);
    EXECUTE format(
      'CREATE POLICY %I ON app.%I FOR SELECT TO jarvis_app_runtime, jarvis_worker_runtime '
      'USING (app.current_actor_user_id() IS NOT NULL)',
      name || '_select', name
    );
    EXECUTE format(
      'CREATE POLICY %I ON app.%I FOR ALL TO jarvis_app_runtime '
      'USING (app.current_actor_is_admin()) WITH CHECK (app.current_actor_is_admin())',
      name || '_admin', name
    );
    EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE ON app.%I TO jarvis_app_runtime', name);
    EXECUTE format('GRANT SELECT ON app.%I TO jarvis_worker_runtime', name);
  END LOOP;
END;
$$;

-- Allowance readings. A provider route's rows follow the route: the EXISTS subqueries run under
-- the caller's own RLS on app.ai_provider_configs. An agent_user row belongs to one person, and the
-- owner is part of the key so nobody else can claim or alter it.

CREATE TABLE app.ai_route_allowances (
  route_source text NOT NULL CHECK (route_source IN ('provider', 'agent_user')),
  route_id uuid NOT NULL,
  owner_user_id uuid REFERENCES app.users(id) ON DELETE CASCADE,
  window_kind text NOT NULL
    CHECK (window_kind IN ('five_hour', 'daily', 'weekly', 'monthly', 'credits')),
  used_pct real CHECK (used_pct >= 0 AND used_pct < 'Infinity'),
  elapsed_pct real CHECK (elapsed_pct >= 0 AND elapsed_pct <= 100),
  reserve_pct real CHECK (reserve_pct > '-Infinity' AND reserve_pct < 'Infinity'),
  reset_at timestamptz,
  observed_at timestamptz NOT NULL,
  stale_after_secs integer NOT NULL CHECK (stale_after_secs > 0),
  source text NOT NULL CHECK (source IN ('direct_probe', 'local_ledger', 'picker_v2_bridge')),
  UNIQUE NULLS NOT DISTINCT (route_source, route_id, owner_user_id, window_kind),
  CHECK ((route_source = 'agent_user') = (owner_user_id IS NOT NULL))
);

ALTER TABLE app.ai_route_allowances ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_route_allowances FORCE ROW LEVEL SECURITY;

CREATE POLICY ai_route_allowances_select ON app.ai_route_allowances
FOR SELECT TO jarvis_app_runtime, jarvis_worker_runtime
USING (
  (route_source = 'provider' AND EXISTS (SELECT 1 FROM app.ai_provider_configs p WHERE p.id = route_id))
  OR (route_source = 'agent_user' AND owner_user_id = app.current_actor_user_id())
);

-- A member cannot mark a shared route exhausted: app writes need the route's owner or an admin.
CREATE POLICY ai_route_allowances_app_insert ON app.ai_route_allowances
FOR INSERT TO jarvis_app_runtime
WITH CHECK (
  (
    route_source = 'provider'
    AND EXISTS (
      SELECT 1 FROM app.ai_provider_configs p
      WHERE p.id = route_id
        AND (p.owner_user_id = app.current_actor_user_id() OR app.current_actor_is_admin())
    )
  )
  OR (route_source = 'agent_user' AND owner_user_id = app.current_actor_user_id())
);

CREATE POLICY ai_route_allowances_app_update ON app.ai_route_allowances
FOR UPDATE TO jarvis_app_runtime
USING (
  (
    route_source = 'provider'
    AND EXISTS (
      SELECT 1 FROM app.ai_provider_configs p
      WHERE p.id = route_id
        AND (p.owner_user_id = app.current_actor_user_id() OR app.current_actor_is_admin())
    )
  )
  OR (route_source = 'agent_user' AND owner_user_id = app.current_actor_user_id())
)
WITH CHECK (
  (
    route_source = 'provider'
    AND EXISTS (
      SELECT 1 FROM app.ai_provider_configs p
      WHERE p.id = route_id
        AND (p.owner_user_id = app.current_actor_user_id() OR app.current_actor_is_admin())
    )
  )
  OR (route_source = 'agent_user' AND owner_user_id = app.current_actor_user_id())
);

CREATE POLICY ai_route_allowances_worker_insert ON app.ai_route_allowances
FOR INSERT TO jarvis_worker_runtime
WITH CHECK (
  (route_source = 'provider' AND EXISTS (SELECT 1 FROM app.ai_provider_configs p WHERE p.id = route_id))
  OR (route_source = 'agent_user' AND owner_user_id = app.current_actor_user_id())
);

CREATE POLICY ai_route_allowances_worker_update ON app.ai_route_allowances
FOR UPDATE TO jarvis_worker_runtime
USING (
  (route_source = 'provider' AND EXISTS (SELECT 1 FROM app.ai_provider_configs p WHERE p.id = route_id))
  OR (route_source = 'agent_user' AND owner_user_id = app.current_actor_user_id())
)
WITH CHECK (
  (route_source = 'provider' AND EXISTS (SELECT 1 FROM app.ai_provider_configs p WHERE p.id = route_id))
  OR (route_source = 'agent_user' AND owner_user_id = app.current_actor_user_id())
);

GRANT SELECT, INSERT, UPDATE ON app.ai_route_allowances
  TO jarvis_app_runtime, jarvis_worker_runtime;

-- Spend ledger (owner-only, append-only) and the per-route totals it feeds

CREATE TABLE app.ai_spend_ledger (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  decision_id uuid,
  route_source text NOT NULL CHECK (route_source IN ('provider', 'agent_user')),
  route_id uuid NOT NULL,
  logical_model_id text,
  tokens_in_fresh bigint CHECK (tokens_in_fresh >= 0),
  tokens_in_cached bigint CHECK (tokens_in_cached >= 0),
  tokens_out bigint CHECK (tokens_out >= 0),
  tokens_reasoning bigint CHECK (tokens_reasoning >= 0),
  -- NaN sorts above Infinity, so the upper bound rejects both.
  estimated_usd numeric NOT NULL CHECK (estimated_usd >= 0 AND estimated_usd < 'Infinity'),
  source text NOT NULL
    CHECK (source IN ('http_adapter', 'agent_runner', 'agent_backend', 'picker_v2_bridge')),
  external_call_id text CHECK (length(external_call_id) <= 200),
  occurred_at timestamptz NOT NULL DEFAULT now(),
  -- Scoped to the owner so a duplicate never reveals that another user holds the id.
  UNIQUE (owner_user_id, source, external_call_id)
);

CREATE INDEX ai_spend_ledger_owner_time ON app.ai_spend_ledger (owner_user_id, occurred_at DESC);

ALTER TABLE app.ai_spend_ledger ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_spend_ledger FORCE ROW LEVEL SECURITY;

CREATE POLICY ai_spend_ledger_select ON app.ai_spend_ledger
FOR SELECT TO jarvis_app_runtime, jarvis_worker_runtime
USING (owner_user_id = app.current_actor_user_id());

CREATE POLICY ai_spend_ledger_insert ON app.ai_spend_ledger
FOR INSERT TO jarvis_app_runtime, jarvis_worker_runtime
WITH CHECK (
  owner_user_id = app.current_actor_user_id()
  AND (
    route_source = 'agent_user'
    OR EXISTS (SELECT 1 FROM app.ai_provider_configs p WHERE p.id = route_id)
  )
  AND occurred_at <= now() + interval '5 minutes'
);

GRANT SELECT, INSERT ON app.ai_spend_ledger TO jarvis_app_runtime, jarvis_worker_runtime;

-- A provider route's totals carry no user id, so a shared cap counts every member's spend.
-- agent_user totals are kept per owner.
CREATE TABLE app.ai_route_spend_totals (
  route_source text NOT NULL CHECK (route_source IN ('provider', 'agent_user')),
  route_id uuid NOT NULL,
  owner_user_id uuid REFERENCES app.users(id) ON DELETE CASCADE,
  window_kind text NOT NULL CHECK (window_kind IN ('daily', 'weekly', 'monthly', 'total')),
  window_start timestamptz NOT NULL,
  total_usd numeric NOT NULL DEFAULT 0,
  tokens_in_fresh bigint NOT NULL DEFAULT 0,
  tokens_in_cached bigint NOT NULL DEFAULT 0,
  tokens_out bigint NOT NULL DEFAULT 0,
  tokens_reasoning bigint NOT NULL DEFAULT 0,
  updated_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE NULLS NOT DISTINCT (route_source, route_id, owner_user_id, window_kind, window_start),
  CHECK ((route_source = 'agent_user') = (owner_user_id IS NOT NULL))
);

ALTER TABLE app.ai_route_spend_totals ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_route_spend_totals FORCE ROW LEVEL SECURITY;

CREATE POLICY ai_route_spend_totals_select ON app.ai_route_spend_totals
FOR SELECT TO jarvis_app_runtime, jarvis_worker_runtime
USING (
  (route_source = 'provider' AND EXISTS (SELECT 1 FROM app.ai_provider_configs p WHERE p.id = route_id))
  OR (route_source = 'agent_user' AND owner_user_id = app.current_actor_user_id())
);

-- Forced RLS binds the table owner, which the rollup function runs as.
CREATE POLICY ai_route_spend_totals_rollup ON app.ai_route_spend_totals
FOR ALL TO jarvis_migration_owner
USING (true) WITH CHECK (true);

GRANT SELECT ON app.ai_route_spend_totals TO jarvis_app_runtime, jarvis_worker_runtime;

CREATE FUNCTION app.roll_up_ai_spend()
RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = app, pg_temp
AS $$
BEGIN
  INSERT INTO app.ai_route_spend_totals AS t (
    route_source, route_id, owner_user_id, window_kind, window_start, total_usd,
    tokens_in_fresh, tokens_in_cached, tokens_out, tokens_reasoning
  )
  SELECT
    NEW.route_source, NEW.route_id,
    CASE WHEN NEW.route_source = 'agent_user' THEN NEW.owner_user_id END,
    w.kind, w.starts, NEW.estimated_usd,
    COALESCE(NEW.tokens_in_fresh, 0), COALESCE(NEW.tokens_in_cached, 0),
    COALESCE(NEW.tokens_out, 0), COALESCE(NEW.tokens_reasoning, 0)
  FROM (
    VALUES
      ('daily', date_trunc('day', NEW.occurred_at, 'UTC')),
      ('weekly', date_trunc('week', NEW.occurred_at, 'UTC')),
      ('monthly', date_trunc('month', NEW.occurred_at, 'UTC')),
      ('total', 'epoch'::timestamptz)
  ) AS w(kind, starts)
  ON CONFLICT (route_source, route_id, owner_user_id, window_kind, window_start) DO UPDATE SET
    total_usd = t.total_usd + EXCLUDED.total_usd,
    tokens_in_fresh = t.tokens_in_fresh + EXCLUDED.tokens_in_fresh,
    tokens_in_cached = t.tokens_in_cached + EXCLUDED.tokens_in_cached,
    tokens_out = t.tokens_out + EXCLUDED.tokens_out,
    tokens_reasoning = t.tokens_reasoning + EXCLUDED.tokens_reasoning,
    updated_at = now();
  RETURN NULL;
END;
$$;

REVOKE ALL ON FUNCTION app.roll_up_ai_spend() FROM PUBLIC;

CREATE TRIGGER ai_spend_ledger_roll_up
AFTER INSERT ON app.ai_spend_ledger
FOR EACH ROW
EXECUTE FUNCTION app.roll_up_ai_spend();

-- Owner-only policies, receipts and outcomes

CREATE TABLE app.ai_routing_policies (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  space_id text,
  task_type text,
  max_privacy text CHECK (max_privacy IN ('local_only', 'enclave', 'cloud')),
  min_effort text CHECK (min_effort IN ('low', 'medium', 'high', 'xhigh', 'max')),
  pin_provider text,
  pin_route_source text CHECK (pin_route_source IN ('provider', 'agent_user')),
  pin_route_id uuid,
  pin_logical_model_id text,
  pin_effort text CHECK (pin_effort IN ('low', 'medium', 'high', 'xhigh', 'max')),
  updated_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE NULLS NOT DISTINCT (owner_user_id, space_id, task_type),
  CHECK ((pin_route_source IS NULL) = (pin_route_id IS NULL))
);

CREATE TABLE app.ai_decision_receipts (
  decision_id uuid PRIMARY KEY,
  parent_decision_id uuid,
  retry_reason text
    CHECK (retry_reason IN ('model_failed', 'provider_error', 'rate_limited', 'timeout')),
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  space_id text,
  task_type text NOT NULL,
  invocation_mode text NOT NULL
    CHECK (invocation_mode IN ('interactive', 'background', 'agent_spawn')),
  policy_version integer NOT NULL CHECK (policy_version >= 0),
  effective_privacy_class text NOT NULL
    CHECK (effective_privacy_class IN ('local_only', 'enclave', 'cloud')),
  chosen_route_source text NOT NULL CHECK (chosen_route_source IN ('provider', 'agent_user')),
  chosen_route_id uuid NOT NULL,
  chosen_logical_model_id text,
  chosen_provider_model_id text NOT NULL,
  chosen_effort text CHECK (chosen_effort IN ('low', 'medium', 'high', 'xhigh', 'max')),
  effort_clamped boolean NOT NULL DEFAULT false,
  diversity_skipped boolean NOT NULL DEFAULT false,
  shadow_choice_json jsonb CHECK (octet_length(shadow_choice_json::text) <= 8192),
  ab_experiment_id uuid,
  ab_arm text CHECK (ab_arm IN ('a', 'b')),
  usage_snapshot_json jsonb NOT NULL DEFAULT '{}'::jsonb
    CHECK (octet_length(usage_snapshot_json::text) <= 32768),
  candidates_json jsonb NOT NULL DEFAULT '[]'::jsonb
    CHECK (octet_length(candidates_json::text) <= 16384),
  rejected_counts_json jsonb NOT NULL DEFAULT '{}'::jsonb
    CHECK (octet_length(rejected_counts_json::text) <= 4096),
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX ai_decision_receipts_owner_time
  ON app.ai_decision_receipts (owner_user_id, created_at DESC);

CREATE TABLE app.ai_task_outcomes (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  -- No foreign key: a reference check would reveal whether another user's receipt exists.
  decision_id uuid NOT NULL,
  logical_model_id text,
  route_source text NOT NULL CHECK (route_source IN ('provider', 'agent_user')),
  route_id uuid NOT NULL,
  task_type text NOT NULL,
  effort text CHECK (effort IN ('low', 'medium', 'high', 'xhigh', 'max')),
  outcome text NOT NULL CHECK (
    outcome IN ('accepted', 'accepted_with_fixes', 'escalated', 'failed', 'abandoned', 'ok', 'error')
  ),
  failure_code text CHECK (failure_code ~ '^[a-z0-9_]{1,64}$'),
  duration_ms bigint CHECK (duration_ms >= 0),
  review_rounds integer CHECK (review_rounds >= 0),
  gate_passed boolean,
  tokens bigint CHECK (tokens >= 0),
  user_signal text CHECK (user_signal IN ('up', 'down', 'rewrite')),
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX ai_task_outcomes_owner_time ON app.ai_task_outcomes (owner_user_id, created_at DESC);

ALTER TABLE app.ai_routing_policies ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_routing_policies FORCE ROW LEVEL SECURITY;
ALTER TABLE app.ai_decision_receipts ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_decision_receipts FORCE ROW LEVEL SECURITY;
ALTER TABLE app.ai_task_outcomes ENABLE ROW LEVEL SECURITY;
ALTER TABLE app.ai_task_outcomes FORCE ROW LEVEL SECURITY;

CREATE POLICY ai_routing_policies_app ON app.ai_routing_policies
FOR ALL TO jarvis_app_runtime
USING (owner_user_id = app.current_actor_user_id())
WITH CHECK (owner_user_id = app.current_actor_user_id());

CREATE POLICY ai_routing_policies_worker ON app.ai_routing_policies
FOR SELECT TO jarvis_worker_runtime
USING (owner_user_id = app.current_actor_user_id());

CREATE POLICY ai_decision_receipts_select ON app.ai_decision_receipts
FOR SELECT TO jarvis_app_runtime, jarvis_worker_runtime
USING (owner_user_id = app.current_actor_user_id());

CREATE POLICY ai_decision_receipts_insert ON app.ai_decision_receipts
FOR INSERT TO jarvis_app_runtime, jarvis_worker_runtime
WITH CHECK (owner_user_id = app.current_actor_user_id());

CREATE POLICY ai_task_outcomes_select ON app.ai_task_outcomes
FOR SELECT TO jarvis_app_runtime, jarvis_worker_runtime
USING (owner_user_id = app.current_actor_user_id());

CREATE POLICY ai_task_outcomes_insert ON app.ai_task_outcomes
FOR INSERT TO jarvis_app_runtime, jarvis_worker_runtime
WITH CHECK (owner_user_id = app.current_actor_user_id());

CREATE POLICY ai_task_outcomes_signal ON app.ai_task_outcomes
FOR UPDATE TO jarvis_app_runtime
USING (owner_user_id = app.current_actor_user_id())
WITH CHECK (owner_user_id = app.current_actor_user_id());

GRANT SELECT, INSERT, UPDATE, DELETE ON app.ai_routing_policies TO jarvis_app_runtime;
GRANT SELECT ON app.ai_routing_policies TO jarvis_worker_runtime;
GRANT SELECT, INSERT ON app.ai_decision_receipts TO jarvis_app_runtime, jarvis_worker_runtime;
GRANT SELECT, INSERT ON app.ai_task_outcomes TO jarvis_app_runtime, jarvis_worker_runtime;
GRANT UPDATE (user_signal) ON app.ai_task_outcomes TO jarvis_app_runtime;
