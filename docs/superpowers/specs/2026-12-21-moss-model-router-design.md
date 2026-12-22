# Moss Model Router (LLM Picker v2 Integration) — Design Spec

- **Status:** **Questions settled by Ben on 2026-12-21 (§7).** Building starts only after Ben accepts this updated spec. Phase 3 UI still needs approved mockups (§5). Design only; no product code, migrations, or UI are written here.
- **Task:** JS-733
- **Date:** 2026-12-21
- **Repo:** `~/Jarv1s` (code references verified against `main` at `7b967c9c9`)
- **Aligns with:**
  - 2026-12-20 Moss model router design note (`JS-733`)
  - `docs/superpowers/plans/2026-12-21-moss-daily-work-cutover-plan.md` (§6, Phase D)
  - `docs/superpowers/specs/2026-12-18-moss-harness-stage1-spec.md`
  - `docs/superpowers/specs/2026-12-21-harness-one-voice-suggested-tasks.md`
- **Scope:** Rust Moss (`rust-spike/platform/routing`, `rust-spike/platform/adapters`, `rust-spike/shell/app`, `rust-spike/agents`, `rust-spike/agent-backend`), `packages/ai/sql`, `packages/shared/src/app-map-rust-*.ts`, and verification gates.

Every runtime or security claim carries a verification mark: **read in code** (verified in `~/Jarv1s` at `7b967c9c9`), **stated** (from specs or design notes), **searched, not found** (confirmed absent in `rust-spike/`), **assumed**, or **proposed**.

---

## 1. Goal, Requirements & Scope

Moss already routes AI calls by capability rather than hardcoding provider/model names (`CLAUDE.md` invariant; `rust-spike/platform/routing/src/lib.rs`, **read in code**). Today, however, selection is static: it picks one configured model per provider/tier without knowing provider allowances, reset windows, token spend, privacy class, per-space pins, or measured task outcomes.

This spec bakes the **LLM picker v2** architecture into Moss as a first-class model router across four requirements:

1. **First-class multi-provider inference:** Subscriptions, API keys, local models (e.g., Ollama), free deals, and enclave inference (e.g., Tinfoil) are modeled explicitly as distinct **payment/transport routes**, not collapsed into a single configured model.
2. **Per-space and per-task-type pinning with fail-closed privacy bounds:** Users can pin provider, model, and effort for specific spaces or task types. A space pinned to a provider uses only that provider. Privacy bounds (`local_only`, `enclave`) and provider pins are enforced as hard filters that **fail closed** — never silently falling back to another route.
3. **Unified usage-, cost-, and outcome-aware routing for both Moss AI and spawned tasks:** Whenever Moss serves chat, runs module AI jobs, or creates/spawns agent and coding/build tasks (via `moss-agents` and `agent-backend`), it consults remaining allowance, all active reset windows, cost/budget caps, and rolling report cards.
4. **Picker v2 contracts reused cleanly:** Model-vs-payment-route separation, single multi-window `availability()` logic, immutable decision receipts, append-only spend ledger (trial budget vs safety cap), scoped retry exclusion, shadow mode, and blind A/B bake-offs.

### Out of scope for this task

- Writing product code, SQL migrations, or UI changes (separate build tasks after Ben accepts this spec; UI phases also wait for approved `@moss/ui` mockups).
- Forking `herdr-core` (`moss-harness`, Stage 4) or modifying applied SQL migrations.
- Changing `AccessContext` (`actorUserId` and `requestId` stay fixed per `CLAUDE.md`) or weakening RLS / credential confinement.

---

## 2. Existing Rust Seams Audit

Audited directly against `~/Jarv1s` at `7b967c9c9` (**read in code** unless marked otherwise):

| Seam | Current implementation | Gaps for the model router |
| --- | --- | --- |
| **Capability router**<br>`rust-spike/platform/routing/src/lib.rs` | `Capability` (7 variants, `:9-17`), `Tier` (`Economy`/`Interactive`/`Reasoning`, `:20-24`), `Model` (`:27-46`), `Provider` (`:59-64`), `Configuration` (`:67-79`), `Resolution { model, reason }` (`:82-85`), static `resolve()` (`:268-373`), `Router::generate_traced` (`:191-216`). `Usage` (`:98-101`) tracks only `input_tokens` and `output_tokens`. | `Model` fuses logical model identity with one `provider_id`. No `Effort`, no coding/agent task types, no per-space/per-task pins, no privacy class, no allowance/window/cost/report-card inputs, no trial/safety caps, no retry exclusions, no decision receipt, no shadow/A-B state. `Usage` omits `cached_input_tokens` and `reasoning_tokens`. |
| **Protocol adapters**<br>`rust-spike/platform/adapters/src/lib.rs` | `Protocol::{OpenaiCompatible, Anthropic, AnthropicSubscription, Google, Ollama}` (`:23-29`); `Endpoint { protocol, base_url, credential: Secret }` (`:30-34`); `HttpAdapters` (`:40-54`, `rustls-tls`, `redirect::Policy::none()`, 120s timeout); `Secret(Zeroizing<String>)` (`:15`); sensitive auth headers; `guarded_reply` (`:255-262`) refuses credential echoes. `usage_of` (`:192-210`) extracts input/output tokens only. | No `privacy_class` on `Endpoint`. `usage_of()` does not capture cached read tokens or reasoning tokens (needed for accurate cash spend and trial-budget accounting). `valid_endpoint_url` (`rust-spike/module-host/src/ai.rs:245-257`) already enforces HTTPS remotely and HTTP loopback-only locally. |
| **Server AI store & module AI**<br>`rust-spike/shell/app/src/module_ai.rs` | `AiStore` reads `app.ai_provider_configs`, `app.ai_configured_models`, and `app.preferences` via actor-scoped `DataContext`. `protocol()` (`:30-38`) maps only `openai-compatible`, `anthropic`, `google`, `ollama` -> `Some(...)`; all else returns `None`. `EndpointStore::for_model` (`:178-206`) separately special-cases `("anthropic", "cli") => Protocol::AnthropicSubscription`. `JobModel` (`:285-444`) logs calls to `app.moss_model_activity_log`. | **Drift bug in current seam:** `ConfigurationStore::for_actor` (`:65, :131`) reads `provider_kind::text` without reading `auth_method`, `acp_agent_id`, or `execution_mode`. Thus `protocol()` skips `AnthropicSubscription` by name, yet `anthropic`/`cli` and CLI-only `codex-acp` (`openai-compatible`/`cli`) and `antigravity-acp` (`google`/`cli`) still receive `automatic_eligible = true` in `for_actor()` even though Codex has no HTTP path (`ai_settings.rs:366`). Needs explicit route kind + `RouteEligibility` bitmask instead of `protocol().is_some()`. |
| **Chat runner selection & relay**<br>`rust-spike/shell/app/src/runner_config.rs`, `runner_credential.rs`, `runner_relay.rs`, `ai_settings.rs` | `runner_config::read_choice` (`:83-138`) runs a separate SQL query against `app.ai_provider_configs`/`app.ai_configured_models`/`app.preferences` to pick the chat agent/model. `runner_credential.rs` opens owner secrets over a private socket; for shared providers, `runner_relay.rs` issues a 15-minute model-scoped loopback bearer (`Grant`, `:31-56`) and re-checks RLS per request so owner secrets never enter a member's agent process. | **Duplicate routing logic:** `runner_config::read_choice` bypasses `moss_platform_routing::resolve()` completely. Unifying it onto the model router eliminates pin/privacy drift while keeping `runner_relay.rs` intact for shared-provider credential confinement. `ai_settings.rs:263-342` currently adds only `openai-compatible` endpoints. |
| **Agent drivers & runner**<br>`rust-spike/agents/src/driver.rs`, `runner.rs`, `claude.rs`, `codex.rs`, `acp.rs`, `credential.rs` | `AgentKind::{Claude, Codex, OpenCode}` (`driver.rs:15-19`). `LaunchSpec` (`driver.rs:50-62`) carries `model: Option<String>` and an explicit zero-inheritance `env`. `claude.rs:47-49`, `codex.rs:73-75`, and `acp.rs:78-95` forward `model`. `TurnUsage` (`driver.rs:128-131`) tracks `input_tokens`/`output_tokens` (`claude.rs:313-315` notes cached tokens are excluded). `credential::Credential` zeroizes on drop and `scrub()` (`credential.rs:64-79`) redacts echoes. | `LaunchSpec` has no `effort` field and no `decision_id` receipt link (**searched, not found**). Drivers do not yet pass effort flags/settings or capture cached/reasoning tokens in `TurnUsage`. |
| **External agent backend & routes**<br>`rust-spike/agent-backend/src/lib.rs`, `herdr/mod.rs`, `herdr/actions.rs`, `shell/app/src/agents_routes.rs` | `SEAM_VERSION = 1` (`agent-backend/src/lib.rs:10`); 7 methods (`health`, `overview`, `chat`, `watch`, `changes`, `send`, `accept`). `Task` (`:67-79`) carries status, summary, progress, chat key. `agents_routes.rs:99-143` merges per-space Postgres metadata (`app.agent_spaces.learn_facts`) onto live `Overview.spaces`. | No `task_add` / `spawn_agent` method in v1 (**searched, not found**; arrives in Stage 2A-1 `SEAM_VERSION = 2` per `2026-12-21-moss-daily-work-cutover-plan.md`). Ready for an additive `SpawnRoutingPlan` parameter and per-space policy merge in `overview_payload`. |
| **SQL schema & activity log**<br>`packages/ai/sql/0013..0356`, `packages/chat/sql/0374` | `app.ai_provider_configs` (`0013` + `0033` `auth_method`, `0117`/`0172` `execution_mode`, `0147` `is_instance_default`, `0150` `purpose`, `0241` `system-one`, `0246` `acp_agent_id`, `0250` `created_by_admin`); `app.ai_configured_models` (`0013` + `0048` `tier`, `0091` `allow_user_override`, `0214` `released_at`, `0250` `created_by_admin`); append-only `app.moss_model_activity_log` (`0254`, `0258`); owner-only `app.agent_spaces` (`0374`). All under `FORCE RLS`. | Missing tables/columns for: logical model catalog, route privacy/enclave/budget metadata, per-space/per-task routing policies, multi-window allowances, decision receipts, cash spend ledger, task outcomes/report cards, and shadow/A-B experiment state. |

---

## 3. Hard Invariants & Security Model

Every invariant below is a blocker if violated and ships with a falsifiable negative-control test (observed failing when the guard is removed, per `CLAUDE.md` → Claims About Security Properties):

1. **Fail-closed privacy bounds — policy AND transport enforced (proposed):**
   - Privacy classes form a strict order: `LocalOnly (0) < Enclave (1) < Cloud (2)`.
   - The effective ceiling for any request is `min(admin_ceiling, space_policy, task_policy, request_ceiling)` — inner scopes may **tighten** privacy, never loosen a stricter parent bound.
   - Candidate routes with `route.privacy_class > effective_max_privacy` are removed **before** scoring, fallback, or pin resolution. If a pin violates the bound, or zero routes remain (including when local Ollama is down), the router returns `Err(RoutingError::PrivacyBoundUnsatisfied)` — **never** falls back to cloud.
   - **Transport-level `LocalOnly` verification (no fake labels):** A stored `local_only` label is never trusted blindly at send time. Before connecting or sending bytes on any route marked `LocalOnly`, `moss-platform-adapters` and `runner_relay.rs` must verify both that the URL host is loopback (`localhost`, `127.0.0.1`, `::1`) **and** that every resolved peer IP address satisfies `IpAddr::is_loopback()` (defeating remote URL mislabelling and DNS rebinding). Any non-loopback URL or resolved address fails closed with zero bytes transmitted.
   - **Spawned-agent privacy enforcement (no label-only spawns):** CLI-subscription agent routes (`claude-acp`, `codex-acp`, `antigravity-acp`) connect directly to cloud vendor endpoints and are **always** classified `PrivacyClass::Cloud`; any `LocalOnly` or `Enclave` space/task refuses to spawn them fail-closed (`PrivacyBoundUnsatisfied`). Compatible/local/enclave spawned agents (e.g., OpenCode) under `LocalOnly` or `Enclave` must route through Moss's server-side loopback relay (`runner_relay.rs`), which forwards only to the chosen route's configured endpoint. For `LocalOnly` the relay also enforces the loopback resolved-IP check before forwarding. `agents/src/credential.rs` keeps rejecting non-loopback relay addresses as defense-in-depth. Any agent/backend that cannot be forced through the relay is refused fail-closed under `LocalOnly`/`Enclave`. *(Honesty note: the relay enforces Moss's configured inference endpoint; blocking arbitrary subprocess network egress outside inference requires OS network-namespace confinement and is not claimed as solved by `credential.rs`.)*
   - **Always enforced during shadow mode:** Hard guards (fail-closed privacy bounds, transport loopback checks, safety caps, and explicit pins) are **always enforced on live calls and spawned tasks from Phase 1 onward**. Shadow mode shadows *only* the candidate-ranking algorithm among already-eligible routes.
2. **`Enclave` is the user's label, unchecked by Moss (ruled 2026-12-21, §7; mechanism proposed):**
   - A route is `Enclave` when its owner marks it so. Moss does not check the provider's privacy claims. That trust decision belongs to the user.
   - A remote route defaults to `Cloud` until its owner marks it. Moss never infers `Enclave` from a vendor name or a URL.
   - UI copy, app-map text, errors, and receipts call it a label the route's owner set. None of them may say or imply that Moss verified it.
   - The label still filters. An `Enclave` bound refuses every route labelled `Cloud`.
   - `LocalOnly` keeps its transport check (invariant 1), because Moss can prove a loopback address itself.
3. **Credentials never escape (read in code + extended):**
   - Provider secrets stay AES-256-GCM sealed in `app.ai_provider_configs.encrypted_credential` (`ai_settings.rs:173-175`), opened only inside actor-scoped `DataContext` via `SecretCipher`, held in `Zeroizing<String>` (`adapters/src/lib.rs:15`), sent only in `set_sensitive(true)` headers or over the private runner socket, and scrubbed on reply (`adapters/src/lib.rs:255-262`, `agents/src/credential.rs:64-79`).
   - `SpawnRoutingPlan`, `DecisionReceipt`, `app.ai_decision_receipts`, `app.ai_spend_ledger`, `app.ai_task_outcomes`, pg-boss payloads, server logs, and account exports hold **IDs, enums, counts, and fixed codes only** — never credentials, prompt text, tool arguments, or private user content.
   - Shared providers used by non-owner members continue routing through the server-side local relay (`runner_relay.rs`), scoped to `(actor, route_id, provider_model_id)` with per-request RLS re-check.
4. **RLS everywhere & no admin private-data bypass (read in code + extended):**
   - Every new table in `packages/ai/sql/` enables and forces RLS (`ENABLE` + `FORCE ROW LEVEL SECURITY`) with explicit policies for `jarvis_app_runtime` and `jarvis_worker_runtime`, zero `BYPASSRLS`.
   - RLS classification of new tables (**proposed** — no mixed-visibility tables):
     - *Admin-managed instance config, readable by authorized actors (matching `0091`/`0250`):* `app.ai_logical_models`, `app.ai_instance_routing_defaults` (global privacy ceilings, default task policies, admin pins), and `app.ai_router_experiments` — `INSERT`/`UPDATE`/`DELETE` restricted to `app.current_actor_is_admin()`; `SELECT` open to authenticated actors (`jarvis_app_runtime`, `jarvis_worker_runtime`).
     - *Route telemetry (`app.ai_route_allowances`, `app.ai_route_spend_totals`):*
       - `SELECT` follows the parent `app.ai_provider_configs` visibility (`owner_user_id = current_actor` or `owner_is_active_admin` / `created_by_admin`).
       - `app.ai_route_allowances`: direct `INSERT`/`UPDATE` from `jarvis_app_runtime` is restricted to the route's owner (`owner_user_id = current_actor`) or an active admin (`current_actor_is_admin()`), preventing non-owner members from poisoning shared-route readings to `NoData`/`Exhausted`. Non-owner member response-header observations and scheduled probes write via `jarvis_worker_runtime` (or a server-only `SECURITY DEFINER` observation function invoked strictly after a real upstream reply).
       - `app.ai_route_spend_totals`: totals-only per-`(route_id, window_kind, window_start)` rollup table containing **zero user IDs or per-user breakdowns** (`total_usd`, token sums, `updated_at`), maintained automatically by an `AFTER INSERT` `SECURITY DEFINER` trigger on `app.ai_spend_ledger` (pinned `search_path = app, pg_temp`) and worker bridge syncs — no direct `INSERT`/`UPDATE` from `jarvis_app_runtime`. This lets shared-route `trial_cap_usd`, `safety_cap_usd`, and `local_ledger` allowance checks enforce combined spend across all members without exposing any member's private spend rows.
     - *Strictly owner-only (matching `0258`/`0374`):* `app.ai_routing_policies` (per-user space and task-type pins/privacy bounds), `app.ai_decision_receipts`, `app.ai_spend_ledger`, `app.ai_task_outcomes` — `owner_user_id = app.current_actor_user_id()` for both `jarvis_app_runtime` and `jarvis_worker_runtime`. Admins cannot read another user's private space policies, receipts, per-user spend rows, or outcomes.
   - `AccessContext` remains `(actorUserId, requestId)` only. Applied migrations are never edited; new files in `packages/ai/sql/` take the next free global sequence number across `packages/*/sql/` (currently at `0376_connector_account_delete.sql` on `main` at `7b967c9c9`, so `0377+`), verified collision-free before landing.
5. **Single multi-window `availability()` & conservative `nodata` (proposed, from picker v2):**
   - One pure function evaluates **all** active windows on a route (`5h`, `daily`, `weekly`, `monthly`, `credits`) and returns `AvailabilityStatus::{Available, NearCap, Exhausted, Expired, HeldBack, NoData}`.
   - `NoData` (stale, missing, or errored subscription reading) is never treated as abundant and never unlocks `backs_up` fallback routes. Explicitly distinct states (`UnusedQuota` for unused pace-based plans, `FreeDeal` for unmetered/promo routes) return `Available`.
6. **Trial budget vs safety cap separation (proposed, from picker v2):**
   - `trial_cap_usd` enables an otherwise opt-in API/enclave route to participate in automatic daily-driver ranking while `cumulative_spend_usd < trial_cap_usd`; once reached, automatic ranking skips it cleanly with reason `trial_budget_exhausted` (explicit user pins still work if under `safety_cap_usd`).
   - `safety_cap_usd` is a hard spending ceiling across rolling/monthly spend: once reached, **all** automatic and spawned-task dispatches on that route are blocked (`safety_cap_reached`).
7. **Deterministic pure core & prompt-cache discipline (proposed):**
   - Selection in `moss-platform-routing` is pure and deterministic given `(RoutingRequest, RoutingCatalog, TelemetrySnapshot, DateTime<Utc>)`. No hidden I/O, randomness (A/B assignment uses keyed deterministic hashing of `(experiment_id, assignment_key)`), or wall-clock calls inside `resolve()`.
   - Routing metadata (`decision_id`, allowance snapshots, receipt IDs) is **never** injected into persona files or static system prompt prefixes (`docs/DEVELOPMENT_STANDARDS.md` → Prompt-Cache Discipline).
8. **Cross-provider review without weakening privacy (proposed):**
   - When `request.exclude_provider_family` is set (e.g., cross-model read-only code review), routes sharing the builder's provider family are demoted/excluded **within** the already-filtered candidate set. Privacy bounds and provider pins always outrank provider diversity.
9. **Never break prod / additive standalone defaults (read in code + proposed):**
   - New columns carry safe DDL defaults (`privacy_class = 'cloud'` except loopback `ollama` -> `'local_only'`; `route_kind` derived additively from `auth_method`/`provider_kind`). Standalone Moss installs with zero picker v2 bridge and zero policies resolve cleanly using existing models.
10. **Strict provider pins (ruled 2026-12-21, §7; mechanism proposed):**
    - A space pinned to a provider runs every call and spawned task in that space on that provider.
    - When the pinned provider is down, exhausted, over its safety cap, or lacks the capability, the router returns `Err(RoutingError::PinnedProviderUnavailable)` with the reason. It never picks another provider.
    - Retry exclusion, `backs_up_route_id`, and A/B arms work only inside the pinned provider. When they leave no route, the router refuses.
    - `exclude_provider_family` is a preference and never causes a refusal. A review in a pinned space runs on the pinned provider, and the receipt records that no different provider was allowed.

---

## 4. Core Architecture & Data Model

### 4.1 Model Identity vs Payment Route Separation

Today `Model` (`rust-spike/platform/routing/src/lib.rs:27-46`) binds capabilities and provider together. The router splits this into three explicit concepts:

```
LogicalModel (what the model is: capabilities, efforts, quality/report card)
     ▲
     │ many-to-many via RouteModelBinding (app.ai_configured_models)
     ▼
PaymentRoute (how we reach & pay for it: provider_config, protocol, route_kind,
              privacy_class, eligibility, pricing, budgets, windows)
```

- **`LogicalModel` (`app.ai_logical_models`, proposed):**
  - `id` (stable slug, e.g., canonical model identifier), `family` (for cross-provider review separation), `capabilities: Vec<Capability>`, `supported_efforts: Vec<EffortLevel>`, `score_anchor_effort: EffortLevel`, `effort_score_delta: BTreeMap<EffortLevel, f32>` (re-centered as `delta[eff] - delta[anchor]` so benchmarks anchored at `high` vs `xhigh` never drift), `benchmark_scores` (`coding_agent_index`, `intelligence_index`, plus provenance `{ source, effort, harness, observed_at }`).
- **`PaymentRoute` (additive columns on `app.ai_provider_configs` + route metadata, proposed):**
  - `route_kind`: `subscription | api_key | local | enclave | free_deal`.
  - `privacy_class`: `local_only | enclave | cloud` (loopback `ollama` defaults to `local_only`; every remote route defaults to `cloud`; `enclave` is set only by the route's owner and is not verified).
  - `eligibility` (bitmask / text array): `interactive_chat`, `background_module`, `agent_spawn`, `transcription`. Replaces the hardcoded `module_ai.rs:30-38` `protocol()` allowlist so `AnthropicSubscription`, `Codex` CLI, local Ollama, API keys, and enclave endpoints each declare exactly which call classes they may serve.
    - `background_module` defaults to **on** for every login subscription, existing and newly added. Briefings and summaries use them without an opt-in.
    - Eligibility never overrides a missing call path. A route with no working background path is skipped with reason `no_background_path`. `codex-acp` and `antigravity-acp` are in that state today. Phase 2c closes the gap for Codex.
  - `pricing` (per-1M-token rates: `fresh_in_usd`, `cached_in_usd`, `out_usd`, `reasoning_usd`, plus `price_locked: bool` so automated price overlays never overwrite locked enclave/deal pricing).
  - `trial_cap_usd: Option<f64>`, `safety_cap_usd: Option<f64>`, `priority: i32`, `backs_up_route_id: Option<Uuid>`.
- **`RouteModelBinding` (`app.ai_configured_models`, additive columns):**
  - Adds nullable `logical_model_id` (falling back to `(provider_config_id, provider_model_id)` for custom/local models without a catalog entry), optional `route_pricing_override`, and `min_effort`.

### 4.2 Request Context, Task Taxonomy & Resolution Order

`Capability` stays backward-compatible for all module/host callers, while `RoutingRequest` adds optional task-type and space context:

```rust
pub enum TaskType {
    // Existing Moss capabilities
    Chat, Summarization, Json, Vision, Transcription, WebSearch, ToolUse,
    // Agent & coding task types (aligned with picker v2)
    Plan, BuildQuick, Build, BuildHard, Debug, Review, ReviewFinal, Bulk,
}

pub enum EffortLevel { Low, Medium, High, XHigh, Max }
pub enum PrivacyClass { LocalOnly, Enclave, Cloud } // LocalOnly < Enclave < Cloud
pub enum InvocationMode { Interactive, Background, AgentSpawn, PreviewNoLog }
```

**Deterministic resolution pipeline (pure function in `moss-platform-routing`):**

1. **Compute effective constraints:**
   - `effective_max_privacy = min(global_ceiling, space_policy.max_privacy, task_policy.max_privacy, request.max_privacy)`.
   - `effective_min_effort = max(task_policy.min_effort, request.min_effort)`.
2. **Apply hard filters (recording every rejection reason for the receipt):**
   - Active route + active model + required capability + matching `eligibility` for `invocation_mode`.
   - **Privacy filter:** reject `route.privacy_class > effective_max_privacy` (`privacy_bound`). The filter reads the stored class; `Enclave` carries no attestation check.
   - **Space provider pin:** when the space pins a provider, reject every route from another provider (`outside_space_pin`).
   - **Scoped retry exclusion** (when `parent_decision_id` + `retry_reason` are present):
     - `model_failed` excludes prior `(logical_model_id, effort)` in the same retry chain;
     - `provider_error | rate_limited | timeout` excludes prior `route_id` in the same retry chain;
     - chain depth informs step-up `min_failed` tier thresholds (reset when task hash changes).
   - **Availability & budget filter:** run single multi-window `availability()` (`Available` / `NearCap` / `Exhausted` / `Expired` / `HeldBack` / `NoData`) and check `safety_cap_usd` (hard block) + `trial_cap_usd` (gating automatic inclusion of pay-per-use/enclave trial routes).
3. **Check explicit pins (strict precedence, still subject to Step 2):**
   - Precedence: `(space + task_type)` pin -> `space` pin -> everywhere `task_type` pin -> `admin` global pin -> user personal override (`override_enabled && allow_user_override`). Space settings override everywhere settings.
   - A `(space + task_type)` pin picks among the routes of the space's pinned provider. Saving one that names another provider is refused.
   - A pinned route/model that fails the privacy filter fails closed (`PrivacyBoundUnsatisfied`). One that fails any other Step 2 check returns `PinnedProviderUnavailable`. Neither falls through to unpinned candidates.
   - If a pinned model is paired with an effort below `effective_min_effort`, clamp effort up to `effective_min_effort` and record `effort_clamped` in the receipt.
4. **Score remaining candidates (picker v2 ranking):**
   - Apply cross-provider diversity filter (`exclude_provider_family`) if non-empty candidates remain.
   - Rank by: confirmed `Available` ahead of `NoData`/`NearCap` -> task-tier eligibility -> rolling report-card quality (falling back to benchmark score + re-centered `effort_score_delta`, with strict measured score required on `ReviewFinal` best-mode) -> pace reserve (`reserve_pct = elapsed_pct - used_pct`, preferring abundant subscriptions before cash APIs unless inside an active trial budget) -> estimated cost -> deterministic UUID tie-break.
5. **Shadow mode & blind A/B hook:**
   - **Shadow mode:** When a candidate policy/router version is in shadow mode, hard guards (Step 2 privacy bounds and space provider pin, transport loopback checks, safety cap, and Step 3 explicit pins) are **always enforced live**; only Step 4 ranking runs in parallel against the incumbent selector, executing the incumbent pick among eligible routes and logging both in the `DecisionReceipt`.
   - **Blind A/B bake-off:** When an active experiment matches `(task_type, space_id)` and both arms pass Step 2 (privacy + space provider pin + availability + safety cap), assign an arm deterministically, record `ab_experiment_id` + `ab_arm` on the receipt, and mask route/model identity in the UI until the outcome is recorded.

### 4.3 Telemetry, Receipts, Spend Ledger & Report Cards

Defined behind `trait RoutingTelemetryStore: Send + Sync` in `rust-spike/platform/routing`:

- **Decision Receipts (`app.ai_decision_receipts`, append-only, owner-only RLS):**
  - Stores `decision_id` (UUID), `parent_decision_id`, `retry_reason`, `owner_user_id`, `space_id`, `task_type`, `invocation_mode`, `policy_version`, `effective_privacy_class`, `chosen_route_id`, `chosen_logical_model_id`, `chosen_provider_model_id`, `chosen_effort`, `shadow_choice_json`, `ab_experiment_id`, `ab_arm`, compact `usage_snapshot_json` (per-route `{ used_pct, reserve_pct, tightest_window, stale_secs }`), top `candidates_json`, `rejected_counts_json`, `created_at`.
  - Requests with `InvocationMode::PreviewNoLog` (settings/UI previews) return the full in-memory receipt without writing to Postgres, preventing preview pollution.
- **Allowance Snapshots (`app.ai_route_allowances`) — standalone first, bridge optional:**
  - Per `(route_id, window_kind)` row storing `used_pct`, `elapsed_pct`, `reserve_pct`, `reset_at`, `observed_at`, `stale_after_secs`, `source` (`direct_probe` | `local_ledger` | `picker_v2_bridge`).
  - Stale snapshots (`now - observed_at > stale_after_secs`) degrade cleanly to `NoData`.
  - **Three allowance producers (so standalone Moss satisfies Requirement 3 without picker v2):**
    1. `direct_probe`: `moss-platform-adapters` parses provider rate-limit and reset headers (`anthropic-ratelimit-*`, `x-ratelimit-*`, `retry-after`) on live responses and updates `app.ai_route_allowances` in-process; optional worker probes refresh supported providers on a schedule.
    2. `local_ledger`: For routes with configured rolling/monthly budgets or request/token quotas (API keys, enclaves, self-configured caps), computes `used_pct`, `reserve_pct`, and `reset_at` from the totals-only `app.ai_route_spend_totals` rollup + route window config (accurate across all members on shared admin routes).
    3. `picker_v2_bridge` *(optional)*: On hosts running picker v2, hydrates richer multi-window subscription readings (e.g., 5h/weekly/monthly subscription windows) and `catalog_overlay.json` (respecting `price_locked`) into Postgres.
- **Append-Only Spend Ledger (`app.ai_spend_ledger`, owner-only RLS) + Route Totals Rollup (`app.ai_route_spend_totals`):**
  - One per-actor row in `app.ai_spend_ledger` per completed call/turn linked by `decision_id`: `route_id`, `logical_model_id`, `tokens_in_fresh`, `tokens_in_cached`, `tokens_out`, `tokens_reasoning`, `estimated_usd`, `source` (`http_adapter` | `agent_runner` | `agent_backend` | `picker_v2_bridge`), deduplicated by `(source, external_call_id)` so bridged data never double-counts.
  - An `AFTER INSERT` `SECURITY DEFINER` trigger increments `app.ai_route_spend_totals` (`route_id`, `window_kind`, `window_start`, `total_usd`, token sums — zero user IDs). `cumulative_spend(route_id, window)` for `trial_cap_usd`, `safety_cap_usd`, and `local_ledger` allowances reads from `app.ai_route_spend_totals` so shared admin routes enforce combined spend across members while keeping individual spend rows owner-only.
- **Rolling Report Cards (`app.ai_task_outcomes` + rolling aggregate query/view, owner-only RLS):**
  - Linked by `decision_id` -> `(logical_model_id, route_id, task_type, effort)`.
  - **Coding/build outcomes:** Recorded at authoritative lifecycle boundaries (`Accept` -> `accepted` or `accepted_with_fixes` based on review rounds/retries; retry/escalation -> `escalated`; failure/cancel -> `failed` / `abandoned`), capturing `review_rounds`, `gate_passed`, `duration_ms`, and real token counts (`None` when unavailable — never synthetic `0, 0` on self-reported `ready`).
  - **Non-coding outcomes:** Recorded from `module_ai` / chat turns and scored per `task_type`, so chat summaries never distort coding report cards.
    - Objective signals: valid format (HTTP/JSON schema), errors (`failure_code`), speed (latency), and retries.
    - User signals: thumbs up, thumbs down, and Rewrite clicks.
  - **Optional picker v2 bridge:** A pluggable `PickerV2Bridge` adapter can import/sync `catalog_overlay.json` (respecting `price_locked`), allowance snapshots, and historical report cards into Postgres on a timer so Ben's existing picker v2 data feeds Moss immediately while standalone Moss works with zero external files.

### 4.4 Seams Updated in Rust

1. **`rust-spike/platform/routing/src/lib.rs`:** Add `LogicalModel`, `PaymentRoute`, `PrivacyClass`, `EffortLevel`, `TaskType`, `Availability`, `RoutingPolicy`, `RoutingRequest`, `DecisionReceipt`, `RoutingTelemetryStore`, and pure `resolve_v2(...)`. Keep existing `resolve()` / `chat_model()` as thin adapters over `resolve_v2` until all callers migrate. Extend `Usage` with `cached_input_tokens: Option<u32>` and `reasoning_tokens: Option<u32>`.
2. **`rust-spike/platform/adapters/src/lib.rs`:** Add `privacy_class` to `Endpoint`; enforce transport-level loopback host + resolved peer IP verification (`IpAddr::is_loopback()`) before connecting for `PrivacyClass::LocalOnly` (failing closed with zero bytes sent); parse provider rate-limit/reset headers into allowance updates; extract cached and reasoning token counts in `usage_of()` across OpenAI-compatible, Anthropic, Google, and Ollama responses.
3. **`rust-spike/shell/app/src/module_ai.rs` & `runner_config.rs`:**
   - Replace `protocol()` (`module_ai.rs:30-38`) eligibility check with explicit `RouteEligibility` + `auth_method` + `acp_agent_id` loading in `AiStore::for_actor`.
   - Route both `JobModel` / `RouterIntelligence` and `runner_config::read_choice` through the single model router, eliminating duplicate SQL selection logic while preserving `runner_relay.rs` for shared-provider members.
   - Persist decision receipts, spend ledger rows, and outcome rows via actor-scoped `DataContext`.
4. **`rust-spike/agents/src/driver.rs`, `claude.rs`, `codex.rs`, `acp.rs`, `runner.rs`:**
   - Add `effort: Option<EffortLevel>` and `decision_id: Option<Uuid>` to `LaunchSpec` and `AccountSetup`.
   - Forward effort to Claude (`--effort`), Codex (`reasoning_effort` / protocol param), and OpenCode ACP (`session/set_config_option` when supported; fail or note cleanly if unsupported).
   - Capture `cached_input_tokens` and `reasoning_tokens` in `TurnUsage`.
5. **`rust-spike/agent-backend/src/lib.rs` (Phase 2b — blocked on Stage 2A-1 `SEAM_VERSION = 2` PR landing):**
   - Introduce `SpawnRoutingPlan { agent_kind, route_id, provider_model_id, effort, privacy_class, receipt_id }` passed to `task_add` / `spawn_agent` (never carrying credentials).
   - Wire `AgentBackend::accept` (and future reject/escalate hooks) to record authoritative `app.ai_task_outcomes` tied to `receipt_id`.
   - Extend `agents_routes.rs` (`GET /api/agents/overview`, `PUT /api/agents/spaces/{id}`) to read/write per-space pins and privacy bounds.
6. **Account export (`rust-spike/host-jobs/tools/gen_export_sql.py`):**
   - Register new owner-scoped metadata tables (`app.ai_routing_policies`, `app.ai_decision_receipts`, `app.ai_spend_ledger`, `app.ai_task_outcomes`) and regenerate `export_sql.rs` — never exporting credentials or secret material.

---

## 5. App Map Truthfulness & Design System Gate

Per `CLAUDE.md` and `docs/DEVELOPMENT_STANDARDS.md`, **every** product PR that changes user-visible behavior, requirements, errors, or remediations must update Moss's app map **in the same PR** (not deferred to Phase 3), and UI screens must be designed before building UI:

### App map files to update per phase (in the same PR as each change)

- **Phase 1 — `packages/shared/src/app-map-rust-ai.ts` (`RUST_AI_SCREENS`, `RUST_AI_SETTINGS`):**
  - Update `rust-ai-model-choice` when route eligibility, automatic background use of login subscriptions, fail-closed privacy and pinned-provider refusal errors and remediations, and safety-cap blocking take effect on live server paths.
- **Phase 2b — `packages/shared/src/app-map-rust-agents.ts` (`RUST_AGENTS_SCREENS`):**
  - Update `rust-agents` when per-space routing policies (`PUT /api/agents/spaces/{id}`), privacy refusals on spawned tasks, and authoritative outcome recording land on agent routes/backend.
- **Phase 2c — `packages/shared/src/app-map-rust-ai.ts`:**
  - Update `rust-ai-model-choice` when Codex logins start running background briefings and summaries.
- **Phase 3 — `packages/shared/src/app-map-rust-ai.ts`, `app-map-rust-agents.ts`, `app-map-core.ts`, and `tests/unit/app-map-integrity.test.ts`:**
  - Update both files for the full UI surfaces (multi-provider route cards, trial vs safety cap controls, everywhere defaults and per-space overrides, task-type pins, shadow/active switches, blind A/B bake-offs, rolling report cards, and space privacy badges). If any new Rust page route is introduced (instead of staying inside `/settings/ai` and `/agents`), declare it in `RUST_APP_SCREENS` and add it to the expected Rust route list in `tests/unit/app-map-integrity.test.ts` ("builds a separate Rust map"). Every phase PR touching app-map files rebuilds `dist/app-map.json` and runs `tests/unit/app-map-integrity.test.ts`.

### Design system & mockup gate (before Phase 3 UI code)

- Before any Settings (`/settings/ai`) or Spaces (`/agents`) UI code begins, author static HTML mockups in `docs/superpowers/specs/2026-12-21-moss-model-router-mockups/` using `@moss/ui` `jds-*` primitives and `tokens.css` (covering empty, loading, error, privacy-bound refused, pinned-provider unavailable, trial-exhausted, safety-cap-blocked, and blind A/B voting states) for Ben's explicit approval.
- UI PRs must pass `pnpm check:design-tokens` and `pnpm check:ui-classes`.

---

## 6. Phased Build & Verification Plan

Each phase is shippable behind additive defaults, uses an isolated task-owned `CARGO_TARGET_DIR` and explicit `RUSTUP_HOME`, formats only touched Rust files with `cargo +1.95.0 fmt`, and runs cargo with `-j 1 --test-threads=1` on memory-constrained hosts (`AGENTS.md` Rust Gate Notes).

| Phase | Scope | Deliverables | Verification & Falsifiable Negative Controls |
| --- | --- | --- | --- |
| **Phase 0**<br>Core Router & Schema | `rust-spike/platform/routing`, `packages/ai/sql/`, `gen_export_sql.py` | Split `LogicalModel`/`PaymentRoute`; single multi-window `availability()`; privacy lattice + fail-closed filter; strict space provider pin; trial vs safety cap; scoped retry exclusion; `DecisionReceipt` + `RoutingTelemetryStore` trait; additive migrations (`0377+`, collision-checked) with `FORCE RLS` (separate `ai_instance_routing_defaults`, owner-only `ai_routing_policies`, owner-only `ai_spend_ledger` + `SECURITY DEFINER` trigger updating `ai_route_spend_totals`); regenerated `export_sql.rs`. | Pure invariant suite (`routing`): (1) `LocalOnly`/`Enclave` refuses cloud fallback (observed failing with privacy filter removed); (2) expired/exhausted/over-safety-cap never picked; (3) `nodata` never treated as abundant or unlocking backups; (4) more reserve / lower cost monotonicity; (5) effort clamping + `score_anchor_effort` re-centering; (6) determinism & `PreviewNoLog` non-mutation; (7) a space pinned to a provider that is down, exhausted, or over its safety cap refuses instead of picking another provider, including on retry and `backs_up_route_id` (observed failing with the pin filter removed); (8) a space pin beats an everywhere task-type pin. Disposable Postgres RLS tests: (a) non-owner and admin cannot read another user's receipts/policies/ledger; (b) **shared-cap rollup proof:** two members spend on one admin-shared route, neither sees the other's ledger rows, and `ai_route_spend_totals` trips the route's combined cap; (c) non-owner member cannot directly write `ai_route_allowances` for a shared admin route. |
| **Phase 1**<br>Server Wiring, Adapters & Shadow Ranking | `rust-spike/platform/adapters`, `rust-spike/shell/app/src/{module_ai,runner_config,runner_relay,ai_settings}.rs`, `packages/shared/src/app-map-rust-ai.ts` | Replace `protocol()` allowlist with `RouteEligibility`, with `background_module` on for every login subscription and routes without a background path skipped; unify `runner_config::read_choice` onto router; enforce transport-level `LocalOnly` loopback host+IP check on `Endpoint` and `runner_relay.rs`; parse provider rate-limit/reset headers (`direct_probe`) + `local_ledger` window computation from `ai_route_spend_totals`; capture `cached_input_tokens` + `reasoning_tokens`; persist receipts + spend ledger; enforce privacy bounds + safety caps + pins **live** while shadowing ranking; update `app-map-rust-ai.ts` in the same PR. | Unit + integration tests: (1) an existing and a newly added `AnthropicSubscription` both serve background calls with no opt-in, CLI-only `codex-acp` never sent to HTTP adapter; (2) **transport loopback negative control:** a `LocalOnly` route with a remote URL or non-loopback resolved IP is refused with zero bytes sent (observed sending when guard is removed); (3) **label negative control:** an `Enclave` bound refuses a route labelled `Cloud` with zero bytes sent (observed sending when the filter is removed), and no string on this path says Moss verified the label; (4) hard privacy bound + safety cap remain enforced while shadow ranking is on; (5) member shared-route call stays on `runner_relay` without exposing owner secret; (6) shadow receipts contain zero secrets/prompts; (7) `pnpm build:app-map` + `tests/unit/app-map-integrity.test.ts` green. |
| **Phase 2a**<br>Agent Drivers, Relay Enforcement & Standalone Allowances *(unblocked)* | `rust-spike/agents`, `rust-spike/shell/app/src/{runner_config,runner_relay}.rs` | Add `effort` + `decision_id` to `LaunchSpec` & Claude/Codex/OpenCode drivers; classify CLI-subscription agents strictly `Cloud`; force `LocalOnly`/`Enclave` compatible agent spawns through `runner_relay.rs` (where the loopback IP check runs for `LocalOnly`) with loopback check in `agents/src/credential.rs` as defense-in-depth; wire standalone `direct_probe` + `local_ledger` allowance updates and optional `PickerV2Bridge` (respecting `price_locked` & deduping spend). | Unit + integration tests: (1) **spawned-agent privacy negative control:** a `LocalOnly` space refuses to spawn a CLI-subscription agent (`PrivacyBoundUnsatisfied`), and a `LocalOnly` OpenCode spawn pointing at a remote URL is refused by `runner_relay.rs` with zero upstream bytes sent; (2) **standalone allowance proof:** with zero picker v2 bridge, response headers + `ai_route_spend_totals` populate `ai_route_allowances` and influence routing/reset-window selection; (3) `LaunchSpec` carries `effort` + `decision_id` without leaking credentials in argv/logs. |
| **Phase 2b**<br>Backend Task Spawning & Outcome Loop *(blocked on Stage 2A-1 `SEAM_VERSION = 2` PR)* | `rust-spike/agent-backend`, `rust-spike/shell/app/src/agents_routes.rs`, `packages/shared/src/app-map-rust-agents.ts` | Pass `SpawnRoutingPlan` into `AgentBackend` v2 `task_add`/`spawn_agent` with live privacy + safety-cap enforcement; expose per-space routing policy in `agents_routes.rs`; record authoritative outcomes on Accept/Reject/Escalate + module AI calls; wire cross-provider review routing; update `app-map-rust-agents.ts` in the same PR. | Contract & integration tests: (1) spawned task carries `SpawnRoutingPlan` (no credentials in plan/argv/task text) and writes receipt; (2) `Accept` records `accepted`/`accepted_with_fixes` linked to `receipt_id` while `ready` never writes synthetic `0,0` ok; (3) retry with `parent_decision_id` excludes failed `(model, effort)` or errored `route_id`; (4) cross-provider review picks distinct family without violating privacy bound or space provider pin, and in a pinned space runs on the pinned provider with the skipped preference on the receipt; (5) `pnpm build:app-map` + `tests/unit/app-map-integrity.test.ts` green. |
| **Phase 2c**<br>Background Path for Codex Logins | `rust-spike/agents`, `rust-spike/shell/app/src/{module_ai,ai_settings}.rs`, `packages/shared/src/app-map-rust-ai.ts` | Unbuilt work that Q3 requires. Codex logins have no HTTP path (`module_ai.rs:178-206`, `ai_settings.rs:366`), so briefings and summaries need a one-shot, tool-less run through the agent driver (**proposed**, needs its own short design). `no_background_path` stops applying to `codex-acp`; update `app-map-rust-ai.ts` in the same PR. Until this ships, Moss uses another active background route or shows "configure a background model". | Integration tests: (1) with only a Codex login connected, a briefing and a summary both complete with no opt-in; (2) the background run is offered no tools (observed offering them with the guard removed); (3) a `LocalOnly` or `Enclave` bound still refuses it. |
| **Phase 3**<br>Mockups, Settings/Space UI, Active Routing & Blind A/B | `rust-spike/shell/ui`, `ai_settings.rs`, `agents_routes.rs`, `packages/shared/src/app-map-rust-{ai,agents}.ts` | Ben-approved `@moss/ui` mockups first -> `/settings/ai` everywhere defaults and route cards (subscriptions/API/local/enclave, trial vs safety caps, report cards, shadow/active switch, blind A/B) + `/agents` per-space override, pin & privacy bound controls + blind A/B reveal on Accept -> truthful App Map updates -> flip shadow mode to active routing. | `pnpm check:design-tokens`, `pnpm check:ui-classes`, `pnpm build:app-map` + `tests/unit/app-map-integrity.test.ts`; **Live-Path Gate** via `herdr-browser` on disposable dev instance proving: adding local + enclave + cloud routes, setting space to `LocalOnly`, stopping Ollama -> visible privacy refusal (no cloud fallback), pinning a space to one provider and disabling it -> visible refusal (no other provider used), setting a trial cap -> skipped when exhausted, and blind A/B reveal updating report card. |

---

## 7. Decisions (resolved 2026-12-21)

Ben settled the open questions on 2026-12-21:

1. **Q1 — Picker v2 data:** Policies, receipts, spend, allowances, and report cards live in **Postgres**. The `PickerV2Bridge` sync is **optional**, so standalone Moss needs no outside files.
2. **Q2 — Space locked to a provider:**
   - The pin is **strict**. That provider is the only one the space may use, with no fallback.
   - Moss **does not verify** a provider's enclave or privacy claims. Trusting the provider is the user's call.
3. **Q3 — Login subscriptions:** **All** of them run background briefings and summaries automatically, with no opt-in.
4. **Q4 — Report cards:** Moss scores each task type on valid format, errors, speed, and retries, plus thumbs up, thumbs down, and Rewrite clicks. Moss never guesses satisfaction from reply text.
5. **Q5 — Settings:** "Everywhere" defaults live in `/settings/ai`. Each space can override them, as Herdr spaces do.

These follow from the decisions above and are this spec's choices, not separate rulings:

- `Enclave` stays as a middle privacy class that the route's owner sets by hand (§3, invariant 2).
- A pin on a task type or by an admin is as strict as a pin on a space.
- A space pin beats an everywhere task-type pin (§4.2, Step 3).
- Per-space overrides sit in each space's settings inside `/agents`. The space header shows a privacy badge only when access is limited.
- A space override may tighten a privacy bound and never loosen it (§3, invariant 1).
- Codex logins need new work before Q3 holds for them. Phase 2c is this spec's proposal for it (§6).
- A review in a pinned space runs on the pinned provider, because the pin allows no other.

### Not settled by the record

- **Antigravity logins.** Q3 covers every login subscription, but the Rust app has no Antigravity agent at all today (`runner_config.rs:366`, `:517`). The 2026-12-21 answers do not say whether to add one. Until it exists, Moss cannot use that login in chat or in the background.
- **The `Enclave` class itself.** The ruling removes the check. It does not say whether the middle class should stay once a strict provider pin exists.
- **Two accounts at one provider.** The record does not say whether a pin may move between a subscription and an API key for the same provider. Until ruled, a pin that names one route stays on that route.
