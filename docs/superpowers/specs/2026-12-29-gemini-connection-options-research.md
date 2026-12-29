# Connecting Gemini and Scaling the Provider Catalog in Moss — Research Report

- **Task:** JS-802
- **Date:** 2026-12-29
- **Repo:** `~/Jarv1s` (code read at `380cc59a6`)
- **Aligns with:** `docs/superpowers/specs/2026-12-21-moss-model-router-design.md` (JS-763), `docs/superpowers/specs/2026-12-22-any-agent-support-design.md` (JS-770)
- **Scope:** Research and documentation only. No product code, migrations, or UI changed.

Every claim below is tagged by how it was checked: **read** (read in local code/configs), **ran** (observed on this Linux machine on 2026-12-29), or **docs** (fetched from official live documentation on 2026-12-29).

---

## Executive Summary (Main Point First)

1. **Moss running Antigravity (`agy acp`) shares the exact same quota pool as Herdr** when signed in with the same Google account (**docs**, **read**). Antigravity's rolling 5-hour and weekly quotas are account-wide across every Antigravity surface (`agy` CLI, `agy acp`, Desktop App, IDE extensions, Web, Mobile). Good news: Google's live Antigravity FAQ explicitly **permits** running unmodified `agy acp` inside a third-party UI like Moss (**docs**), and `agy acp` (v1.6.5) now starts cleanly and advertises SSH/phone-friendly `terminal-login` (**ran**).
2. **Gemini CLI (`gemini`) OAuth is no longer a separate personal quota pool.** On June 18, 2026, Google replaced personal/unpaid and Google One (AI Pro / AI Ultra) Gemini CLI access with Antigravity CLI (`agy`), and `gemini` is not optimized for Gemini 4 Neon (**docs**). Gemini CLI OAuth remains a separate daily-request quota pool **only** for organizational **Gemini Code Assist Standard/Enterprise** (or Workspace AI Ultra) licenses tied to a Google Cloud project (**docs**).
3. **To get a truly separate Gemini usage pool from Herdr, use a Direct Gemini API key (Google AI Studio) or Vertex AI — or the temporary Google AI Ultra third-party app pilot (through Jan 9, 2027).** Paid Google AI Pro and Ultra subscriptions also include **$10/month (Pro)** or **$40–$100/month (Ultra)** in claimable Google Developer Program API credits that fund a paid Gemini API key in a completely separate quota pool (**docs**).
4. **Moss's existing `Protocol::Google` HTTP adapter works for basic unary `generateContent` calls, but cannot be configured through Rust Moss Settings yet** (**read**). It is missing a provider-creation path, native `/v1beta/models` discovery, cached/reasoning token counts (`cachedContentTokenCount`, `thoughtsTokenCount`), multi-part/thought-part filtering, streaming, thinking effort, Vertex AI auth, and chat/relay support. Even Google's OpenAI-compatible URL (`/v1beta/openai`) fails in Moss today because Moss unconditionally appends `/v1/models` and `/v1/chat/completions` (**read**).
5. **Clean-room takeaway from Herdr + `llm-usage-panel`:** To support many providers cleanly in `JS-763` and `JS-770`, Moss should keep four layers separate — visual/maker identity, CLI launch metadata, normalized multi-pool usage snapshots, and task-level utility ranking — and explicitly model **multi-pool accounts** (such as Antigravity's separate `Gemini` vs `Claude & GPT` pools under one login).

---

## 1. One-Table Comparison of Every Gemini Connection Path

| Connection path | Quota / billing pool | Separate from Herdr's `agy` pool? | Auth method | Moss readiness today | Pros | Cons / caveats |
| --- | --- | --- | --- | --- | --- | --- |
| **1. Antigravity via ACP (`agy acp`)** | Antigravity account pool: rolling 5h + weekly **Gemini** pool, plus separate 5h + weekly **Claude & GPT** pool (AI Pro/Ultra/Team); optional AI credit overages | **No** (same Google account = same pool). Separate only if using a different account, `GEMINI_API_KEY`, or Vertex ADC | Google OAuth (`oauth-personal`, or `terminal-login` via `agy acp --login`), `gemini-api-key`, or `agent-platform` (Vertex ADC) | **Not wired yet.** `antigravity-acp` is in the official ACP Registry (v1.6.2, SHA-256 checksums) and `agy acp` v1.6.5 passed live `initialize` (**ran**). Needs `JS-770` Phases 1–3 | Full Gemini 4 Neon/Carbon/Helium/Hydrogen access; explicitly permitted by Antigravity ToS over ACP; supports `terminal-login` (works headless/from phone); reports `turnUsage` | Shares quota with Herdr on the same Google account; chat/agent only (no background HTTP summaries); per-user only (ToS forbids sharing one personal login across users) |
| **2. Gemini CLI (`gemini --acp`) — Personal OAuth** | Replaced by Antigravity on June 18, 2026 for unpaid & Google One accounts (**docs**) | **No / Deprecated** for personal Google One accounts | Google OAuth (`oauth-personal`, paste-code or localhost callback) | **Blocked today.** Moss hardcodes `acp` instead of `--acp` (`acp.rs:30`); needs `JS-770` Phases 1–3 + Node runtime + npm-tree sandbox read | Open-source Apache-2.0 CLI; listed in ACP Registry (`@google/gemini-cli@0.74.1`) | Deprecated for personal/Google One users; not optimized for Gemini 4 Neon; harvesting its OAuth token for raw HTTP violates ToS (`403 TOS_VIOLATION`, two-strike ban) |
| **3. Gemini CLI (`gemini --acp`) — Workspace / Code Assist Standard or Enterprise** | Organizational Gemini Code Assist daily quota (1,500 RPD Standard; 2,000 RPD Enterprise / Workspace AI Ultra) | **Yes** (separate from personal Antigravity quota) | Google Workspace OAuth + `GOOGLE_CLOUD_PROJECT` | **Blocked today.** Same `JS-770` generic ACP + Node runtime needs as above | Separate org-managed daily quota; official Apache-2.0 ACP agent | Requires paid Workspace / Code Assist org license + GCP project; still not optimized for Gemini 4 Neon; self-update must be disabled in `.gemini/settings.json`; no HTTP background path |
| **4. Direct Gemini API Key — Free Tier (Google AI Studio)** | Per-GCP-project free RPM / TPM / RPD (resets midnight Pacific; ~250 RPD in Gemini CLI docs) | **Yes** | API key (`x-goog-api-key` or Bearer on `/v1beta/openai`) | **Partial.** `Protocol::Google` handles basic unary `generateContent` (`adapters/src/lib.rs:126-141`); no Rust UI to add it, no `/v1beta/models` discovery, no chat/relay | Zero cost; separate from Antigravity; works for background jobs (`module_ai`) once configurable | **Unpaid Services terms:** prompts/responses may be reviewed and used to improve Google models; low RPM/RPD; limited frontier model / caching access |
| **5. Direct Gemini API Key — Paid Tier 1–3 (Google AI Studio)** | Per-GCP-project paid RPM / TPM + rolling 10-min spend cap ($10 T1; $200 T2/T3) + monthly tier cap ($250 / $2k / $20k+). Can draw from monthly Pro ($10) / Ultra ($40–$100) Developer Program credits | **Yes** (separate billing & quota from Antigravity) | API key (`x-goog-api-key` or Bearer on `/v1beta/openai`) | **Partial.** Same `Protocol::Google` gaps as Free Tier; OpenAI-compat URL also broken by Moss's hardcoded `/v1/` suffix | Separate quota; **Paid Services terms** (not used for training); works for both background jobs (`module_ai`) and shared member chat (via OpenCode + relay in `JS-770` Phase 5); covers all Gemini 4 models & thinking levels | Pay-per-token cash cost (unless covered by claimed monthly Developer Program credits); thinking tokens (`thoughtsTokenCount`) billed as output |
| **6. Vertex AI (Gemini Enterprise Agent Platform)** | Per-GCP-project Vertex AI PayGo quotas (RPM/TPM by spend tier) or Provisioned Throughput; Express Mode has a 90-day free trial | **Yes** (separate GCP project billing & quotas) | Production: GCP OAuth2 / ADC / Service Account + `project` & `location`. Express Mode: Vertex API key | **Not built.** `Protocol::Google` lacks Vertex regional/project URLs and OAuth2/ADC token refresh; Express Mode keys also need Vertex path support | Enterprise Google Cloud ToS, IAM, VPC-SC, regional residency (`us`/`eu`/`global`), 4xx/5xx not billed; supports native REST and OpenAI-compat `/endpoints/openapi`; also reachable via `agy acp` `agent-platform` | Heavier GCP setup (project, billing, IAM `roles/aiplatform.user`, token refresh); Express Mode is prototyping-only with tighter limits |
| **7. Google AI Ultra in Eligible 3rd-Party Apps Pilot (via OpenCode)** | Separate monthly third-party allowance for personal AI Ultra subscribers (fixed 30-day pilot through **Jan 9, 2027**) | **Yes** ("zero impact" on Antigravity, Gemini app, or AI Studio limits, **docs**) | Sign in with Google inside an officially listed app (OpenCode is listed) | **Indirect only.** OpenCode is already supported in Moss, but personal OAuth inside OpenCode needs `JS-770` Phase 2 sign-in window | Extra monthly Gemini 4 quota with zero impact on Antigravity; OpenCode is an officially listed eligible app | **Short-lived pilot** (ends Jan 9, 2027); **AI Ultra individual/manager only** (not AI Pro, not Workspace); **Unpaid Services terms** (prompts may train Google models); no search grounding/image/TTS |

---

## 2. Detailed Findings by Question

### 2.1 Antigravity (`agy` / `antigravity-acp`)

#### How Herdr launches `agy` on this machine today
- **Command & flags (`read`):** Both Herdr's UI (`~/.config/herdr-app/core/agents.js:334-339`) and task runner (`~/.config/herdr-app/mods/tasks/bin/herdr_task/settings.py:17, 145-150`) launch the local `agy` binary directly in interactive mode:
  `["agy", "--model", <model>, "--effort", <effort>]` (with no `acp` subcommand).
- **Credentials & state (`read`):** `agy` uses the host user's cached login under `~/.gemini/antigravity-cli/`.
- **Quota & subscription on this machine (`read`, `docs`):**
  - `~/llm-usage-panel/usage_panel/readers/google.py:133` reads Antigravity usage by running `agy -p /usage --output-format text` and parsing tab-separated rows into **two independent pool groups** (`Gemini` and `Claude & GPT`), each with a **5-hour** and a **weekly** window.
  - On a personal **Paid Google AI Pro** plan (and **Google AI Ultra**), Gemini models (`gemini-4-neon`, `gemini-4-carbon`, `gemini-helium`, `gemini-4-hydrogen`) share the **Gemini** 5-hour + weekly pool, while Antigravity-hosted third-party models (Claude Opus/Sonnet) draw from the separate **Claude & GPT** 5-hour + weekly pool (`~/llm-usage-panel/README.md:22`, `https://antigravity.google/docs/plans.md`).
  - On **Google Workspace / Gemini Team** plans (`Team Standard` / `Team Premium`), base per-user 5-hour and weekly quotas cover Gemini models only; third-party models require organization pay-as-you-go prepaid credits managed in `gemini.admin.google.com` (**docs**).

#### Does Moss launching `agy` via `JS-770` share Herdr's quota pool?
- **Yes — exact same quota pool (`docs`).** Antigravity's live documentation (`https://antigravity.google/docs/plans.md` and `https://antigravity.google/docs/ide/extensions/acp.md`) confirms that baseline 5-hour/weekly quotas and AI credit overages are **account-wide and shared across all personal Antigravity surfaces**: Desktop App, `agy` CLI, `agy acp`, `agy -p` headless, IDE extensions, Web, and Mobile.
- Putting `agy` inside Moss's isolated per-account folder (`runner/accounts/<account>/agents/<agent>/home/`) isolates **local files**, not **server-side quota**. Logging into Moss's `agy acp` with the same Google account consumes the exact same 5-hour and weekly bucket as Herdr.
- **How to avoid sharing Herdr's quota while still using `agy acp`:**
  1. Sign into `agy acp` using `gemini-api-key` (`GEMINI_API_KEY` from AI Studio) — bills against your Gemini API project instead of Antigravity quota (**docs**, **ran**).
  2. Sign into `agy acp` using `agent-platform` (Vertex AI / GCP project with ADC) — bills against Cloud Billing (**docs**, **ran**).
  3. Sign in with a separate Google account holding its own subscription.

#### Live probe update on `JS-770` (`agy acp` now works and supports terminal login)
- `docs/superpowers/specs/2026-12-22-any-agent-support-design.md` (§3.1, §8) noted that Antigravity previously crashed on startup ("system group lookup") and listed its ACP sign-in methods as unknown.
- On 2026-12-29, probing local `agy` **v1.6.5** (`agy acp`) in an empty temp `HOME` with `NO_BROWSER=true` succeeded cleanly (exit 0) (**ran**):
  - **Without** terminal auth advertised: returned `authMethods`: `oauth-personal`, `gemini-api-key`, `agent-platform`.
  - **With** `clientCapabilities.auth.terminal = true` / `_meta["terminal-auth"] = true`: also returned:
    `{ "id": "terminal-login", "type": "terminal", "args": ["--login"], "description": "Log in with your Google account by pasting a code in a terminal; works over SSH" }` (**ran**).
  - `agentCapabilities` also advertises `loadSession`, `sessionCapabilities` (`resume`, `close`, `load`, `list`, `additionalDirectories`, `fork`), `promptCapabilities` (`image`, `audio`, `embeddedContext`), `mcpCapabilities` (`http`), `auth.logout`, and `_meta.antigravity.turnUsage: true` (**ran**).
- **ACP Registry status (`docs`, fetched 2026-12-29):** `antigravity-acp` (v1.6.2) is published in `https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json` with binary tarballs, SHA-256 checksums for Linux (`x86_64`, `aarch64`), macOS (`x86_64`, `aarch64`), and Windows (`x86_64`), command `./antigravity`, and launch args `["acp", "--process-per-session"]`.
- **Note on the earlier crash:** Because our probe ran outside `moss-confine` Landlock with `/etc` readable, `JS-770` Phase 1 should explicitly re-test `agy acp` *inside* `moss-confine` (with Landlock + closed local sockets) to verify whether the earlier system-group-lookup crash was fixed in v1.6.5 or triggered by confinement.

#### Antigravity Terms of Service check (`docs`)
- Live `https://antigravity.google/docs/faq.md` explicitly **permits** running the unmodified Antigravity harness through **ACP (`agy acp`)** or **headless mode (`agy -p`)** — including wrapping it in a third-party UI or invoking it as a subagent.
- It explicitly **prohibits**:
  1. Extracting OAuth tokens to call backends outside the official Antigravity runtime.
  2. Repurposing Antigravity as a raw model proxy for an external agent loop or inference backend (so Moss must **not** try to route background `module_ai` summarization jobs through Antigravity's subscription OAuth).
  3. Sharing, pooling, or reselling one personal entitlement across multiple users (matching `JS-770` §4.10: keep `agy` sign-ins strictly per-user in `ai_agent_users`, never shared across Moss members).

---

### 2.2 Gemini CLI (`gemini`) / Gemini Code Assist

#### Quota separation status
- **Personal / Unpaid / Google One (AI Pro & Ultra):** The live banner on `https://geminicli.com/docs/get-started/authentication/` (fetched 2026-12-29) states directly:
  > *"Unpaid tier and Google One users: Gemini CLI was replaced by Antigravity CLI on June 18th, 2026. To learn more, visit Antigravity. Gemini CLI has not been optimized for Gemini 4 Neon. To use Gemini 4 Neon, please use Antigravity."*
  - Consequently, Gemini CLI OAuth personal is **not** a reliable separate quota pool for personal Google AI Pro/Ultra users anymore.
- **Enterprise / Workspace Code Assist (`GOOGLE_CLOUD_PROJECT`):** Still supported on `gemini` CLI with separate daily-request quotas (**docs**, `https://geminicli.com/docs/resources/quota-and-pricing`):
  - Code Assist Standard: **1,500 requests/user/day**
  - Code Assist Enterprise / Workspace AI Ultra: **2,000 requests/user/day**
  - These pools are separate from personal Antigravity quotas.
- **API Key / Vertex AI inside Gemini CLI:** `gemini --acp` also accepts `gemini-api-key` (250 RPD free Flash-only, or paid AI Studio tiers), `vertex-ai`, and `gateway` — each drawing from its own API/GCP quota pool (**docs**, **ran**).

#### Connecting Moss to `gemini` (ACP vs HTTP) & caveats
- **Use generic ACP (`gemini --acp`) via `JS-770`, never raw HTTP with OAuth tokens.**
  - Live probe of local `gemini` v0.49.0 (`gemini --acp`) in an empty `HOME` answered `initialize` cleanly with 4 `authMethods`: `oauth-personal`, `gemini-api-key`, `vertex-ai`, and `gateway` (**ran**).
  - Official ACP Registry lists `gemini` v0.74.1 as an `npx` package (`@google/gemini-cli@0.74.1`, `args: ["--acp"]`) (**docs**).
- **Moss confinement & operational caveats (`read`):**
  1. **Start args:** Moss's current `AcpSession` (`rust-spike/agents/src/acp.rs:30`) hardcodes `["acp"]`; `gemini` requires `["--acp"]` (`JS-770` §3.2).
  2. **Node runtime & Landlock:** `@google/gemini-cli` is a bundled Node/npm package (~95 MB in Moss's legacy recipe `packages/cli-runner/src/catalog.ts:161-175`). Moss's current Landlock sandbox opens only the binary's own folder (`confine.rs:56`), which breaks npm-style agents until `JS-770` Phase 1/3 adds whole-package-tree read access and managed Node (`runner/runtimes/`).
  3. **Self-update hazard (`read`):** Legacy Moss (`packages/cli-runner/src/catalog.ts:181-203`) proved that `gemini` spawns `npm install -g @google/gemini-cli@<newer>` unless `.gemini/settings.json` disables both `general.enableAutoUpdate` and `general.enableAutoUpdateNotification`.
  4. **Plaintext sign-in file (`read`):** `gemini` persists OAuth credentials in `<HOME>/.gemini/oauth_creds.json` (`packages/cli-runner/src/login-adapters.ts:207`). In Rust Moss this requires `JS-770` Ruling 1's written exception (which activates only after Phase 1 local-socket confinement tests pass).
  5. **Terms of Service enforcement (`docs`):** Extracting or proxying Gemini CLI / Code Assist OAuth tokens in third-party HTTP clients violates Google ToS and triggers `403 TOS_VIOLATION` bans under a two-strike policy (first strike requires compliance recertification; second strike is a permanent ban from the AI coding service). Running the unmodified official `gemini --acp` binary avoids token harvesting, though consumer Google One accounts should use `agy acp` instead.

---

### 2.3 Direct Gemini API Key (Google AI Studio) & Vertex AI

#### Quota and billing separation (`docs`)
- **AI Studio Free Tier:** Per-GCP-project RPM/TPM/RPD (RPD resets midnight Pacific), completely separate from Antigravity. **Critical privacy caveat:** governed by *Gemini API Additional Terms for Unpaid Services* — prompts and outputs may be reviewed and used to improve Google products. Not suitable for private/confidential Moss data.
- **AI Studio Paid Tier (Tier 1 / 2 / 3):** Completely separate quota and billing from Antigravity and Free Tier. Linked to a Cloud Billing account (Prepay or Postpay):
  - **Tier 1:** active billing (min ~$5 prepay) — $10 rolling 10-min spend rate limit, $250 monthly tier cap.
  - **Tier 2:** $100 prepay (or $100 paid + 3 days postpay) — $200/10-min spend limit, $2,000 cap.
  - **Tier 3:** $1,000 prepay (or $1,000 + 30 days postpay) — $200/10-min spend limit, $20,000–$100,000+ cap.
  - Governed by **Paid Services terms** (data not used for model training). Only `HTTP 200` responses are billed (`4xx`/`5xx` and fully blocked safety refusals are not billed). Thinking tokens (`thoughtsTokenCount`) are billed as output; cache-hit input tokens (`cachedContentTokenCount`) are billed at discounted cache rates (though TPM still counts them 1:1).
  - **Included subscription API credits (`docs`, `https://aistudio.google.com/docs/google-ai-plans.md`):** Paid personal **Google AI Pro** includes **$10/month** and **Google AI Ultra** includes **$40/month (5x) or $100/month (20x)** in claimable Google Developer Program Cloud credits (valid 12 months each). Claiming these in AI Studio lets Moss run direct paid Gemini API calls in a **completely separate quota pool** from Herdr's Antigravity pool without extra out-of-pocket spend up to the credit limit.
- **Vertex AI (Gemini Enterprise Agent Platform):** Separate GCP project billing and `aiplatform.googleapis.com` quotas (PayGo tiers + Provisioned Throughput), Google Cloud ToS, IAM, regional residency (`us`/`eu`/`global`). Auth is OAuth2/ADC (`GOOGLE_APPLICATION_CREDENTIALS` or workload identity) for production, or an API key in **Express Mode** (90-day free prototyping tier with tighter limits).

#### Audit of Moss's existing `Protocol::Google` adapter (`read` in `~/Jarv1s`)

| Capability | Status in Rust Moss today | Exact code reference & gap |
| --- | --- | --- |
| Unary `generateContent` HTTP call | **Supported** | `rust-spike/platform/adapters/src/lib.rs:79, 126-141` — defaults to `https://generativelanguage.googleapis.com`, sends `x-goog-api-key` (marked sensitive), posts to `/v1beta/models/{model}:generateContent`, maps `Assistant -> "model"`, sets `generationConfig.maxOutputTokens`, guards against credential echo (`:255-262`). |
| Basic input/output token counts | **Supported** | `adapters/src/lib.rs:198-201` reads `/usageMetadata/promptTokenCount` and `/usageMetadata/candidatesTokenCount`. |
| Cached & reasoning token counts | **Missing** | `usage_of()` (`adapters/src/lib.rs:192-209`) ignores `/usageMetadata/cachedContentTokenCount` and `/usageMetadata/thoughtsTokenCount`. `routing/src/lib.rs:98-101` (`Usage`) only has `input_tokens`/`output_tokens`. Needed by `JS-763` for accurate cash/trial spend. |
| Multi-part & thinking-part text extraction | **Fragile / bug risk** | `extract()` (`adapters/src/lib.rs:170-173`) reads only `/candidates/0/content/parts/0/text`. On Gemini 3/4 reasoning models, part `0` can carry `"thought": true` or responses can span multiple parts; needs filtering out `thought == true` and joining remaining text parts (matching Anthropic's loop at `:162-169`). |
| Streaming (`:streamGenerateContent`) | **Missing** | `HttpAdapters::generate_counted` (`adapters/src/lib.rs:236-252`) buffers one JSON body (4 MB max); no SSE streaming. |
| System instructions, effort (`thinkingLevel`), rate-limit headers | **Missing** | `TurnRole` (`routing/src/lib.rs:135-138`) has only `User`/`Assistant`; `Protocol::Google` sends no `systemInstruction` and no `thinkingConfig.thinkingLevel`; `HttpAdapters` does not read response rate-limit headers. |
| Native Google model discovery | **Missing in Rust** | `ai_settings.rs:208-262` (`discover_models`) only calls `GET .../v1/models` with `Authorization: Bearer` and parses `data[*].id`. Native Gemini uses `GET /v1beta/models` with `x-goog-api-key` and returns `models[*].name` (`"models/..."`), already proven in legacy TS `packages/ai/src/provider-validation.ts:167-212`. |
| Settings UI / API to add a `google` provider | **Missing in Rust** | `ai_settings.rs:327` hardcodes `'openai-compatible'` on `POST /api/ai/providers`. **Hidden gotcha:** entering Google's OpenAI-compatible URL (`https://generativelanguage.googleapis.com/v1beta/openai`) also fails today because `ai_settings.rs:169-170`, `adapters/src/lib.rs:106` (joined at `:153`), and `runner_relay.rs:326-331` unconditionally append `/v1/models` and `/v1/chat/completions`, whereas Google's OpenAI-compatible paths are `/v1beta/openai/models` and `/v1beta/openai/chat/completions` (**docs**, **read**). |
| Chat runner & shared member relay for `google` keys | **Missing** | `runner_config.rs:27-34, :58` accepts only `claude-acp`, `codex-acp`, `opencode`, and `openai-compatible` rows. `runner_relay.rs:264-271, :301-305` relays only `/v1/messages` (Claude) and `/v1/chat/completions` (OpenCode). Planned in `JS-770` Phase 5. |
| Vertex AI transport & auth | **Missing** | No project/location path builder (`.../v1/projects/{project}/locations/{location}/publishers/google/models/{model}:generateContent` or `.../endpoints/openapi`) and no GCP OAuth2/ADC bearer token refresh. |
| `module_ai.rs` eligibility check | **Drift bug** | `module_ai.rs:65-70, :131` sets `automatic_eligible = protocol(&owner.kind).is_some()` without reading `auth_method` or `acp_agent_id`, so a `google`/`cli` (`antigravity-acp`) row is wrongly marked HTTP-eligible for background jobs (already flagged in `JS-763` §2). |

---

### 2.4 Clean-Room Reference: Provider Catalog & Routing Views (Herdr & `llm-usage-panel`)

To replace Herdr and Bellwethr cleanly while supporting many providers without hardcoding each one in UI or router code, Moss can adopt the **data contracts and view concepts** observed locally across `~/.config/herdr-app/core/{providers,agents,model-menu,usage}.js`, `lib/usage-source.js`, and `~/llm-usage-panel/usage_panel/picker/config/policy.json` (**read**, clean-room schema summary only — no code copied):

#### 1. Four clean data layers

| Layer | Local reference schema (clean-room) | Why it helps Moss (`JS-763` + `JS-770`) |
| --- | --- | --- |
| **A. Provider & maker identity** | `provider_key` -> `{ display_name, full_name, color, icon_slug }`, plus ordered **maker matchers** (`model_id_pattern -> { maker_name, color, icon_slug }`) for multi-model/aggregator routes (e.g., OpenCode Go / OpenRouter serving DeepSeek, GLM, Kimi, Qwen, MiniMax, MiMo). | Lets Moss add dozens of OpenAI-compatible or aggregator providers while showing the actual model maker in chat/task lists without per-provider UI code. |
| **B. Agent CLI & model menu** | Per-agent launch descriptor: binary name, model/effort/permission flag mapping, resume/fork flags, model catalog entries `{ id, name, supported_efforts[], default_effort, fast_tier }`, and model-family version sorting (newest version first per line). Supports both static/synced catalogs and dynamic local caches (e.g., Codex's `models_cache.json`). | Maps directly onto `JS-770` launch records + ACP `configOptions` so Moss never hardcodes provider lists in `runner_config.rs` or `agent_catalog.rs`. |
| **C. Normalized usage feed (multi-pool aware)** | Per-row contract: `{ provider_id, name, plan_label, kind: "pace"|"usage"|"balance"|"spend"|"nodata", windows: [{ label, used_pct, window_secs, reset_at, group }], credits: { reset_credits_count, balance, unlimited, extra_used_usd, extra_limit_usd }, taken_at, stale_secs, hidden }`. | **Critical Gemini insight:** one account (`antigravity`) can expose **multiple independent quota pools** via `window.group` (`Gemini` vs `Claude & GPT`). Moss's `app.ai_route_allowances` in `JS-763` should key windows by `(route_id, pool_group, window_kind)` — or split multi-pool subscriptions into two `PaymentRoute` rows sharing one login — so exhausting `Claude & GPT` never blocks `Gemini` (and vice versa). |
| **D. Routing catalog & explainable ranking** | Separates `catalog_models` (logical model + family + benchmark scores + effort score deltas), `plans` (subscription metadata/promos), `routes` (`plan`, `provider`, `billing_kind`, `quota_pools[]`, `backs_up[]`, `policy_tags[]`, `fallback_job_pct`), and `tasks` (16 task types: `coordinate`, `advise`, `plan`, `review`, `review-final`, `build`, `build-quick`, `build-hard`, `debug`, `cad`, `3d`, `research`, `image`, `long-run`, `bulk`, `ui`). Outputs `{ tasks: [{ task, ranked[], left_out[] }] }` with per-candidate breakdown: `utility = quality - cost - risk + explore - penalty`, plus `pace` tone (`reserve` / `on` / `deficit` / `spent` / `stale`) and explicit `left_out` reasons. | Feeds directly into `JS-763`'s `LogicalModel` / `PaymentRoute` / `DecisionReceipt` model and gives Moss's Settings / Spaces UI a ready-made, plain-language "Why this model?" explanation and staleness handling (stale readings never become `0%`). |

#### 2. Public provider endpoints & discovery conventions to support in Moss

To let users add virtually any provider cleanly without provider-specific Rust hacks:

| Protocol family | Discovery endpoint | Inference endpoint | Auth header | Special conventions Moss must handle |
| --- | --- | --- | --- | --- |
| **OpenAI-compatible (standard)** (OpenAI, OpenRouter, Tinfoil, Kimi, DeepSeek, Ollama `/v1`, LM Studio, vLLM) | `GET {base}/models` (or `/v1/models`) | `POST {base}/chat/completions` | `Authorization: Bearer <key>` | Do **not** blindly force `/v1/` onto a base URL that already ends with a versioned path like `/v1beta/openai` or `/endpoints/openapi`; preserve explicit version paths and only append `/v1` when the URL has no version segment (or let the provider preset specify the path template). |
| **Google Gemini Developer API (native)** | `GET https://generativelanguage.googleapis.com/v1beta/models` (parses `models[].name`, strip `models/`) | `POST .../v1beta/models/{model}:generateContent` (and `:streamGenerateContent`) | `x-goog-api-key: <key>` | Extract `usageMetadata.{promptTokenCount, cachedContentTokenCount, candidatesTokenCount, thoughtsTokenCount}`; ignore `thought: true` parts when building visible reply text; pass `thinkingConfig.thinkingLevel`. |
| **Google Gemini (OpenAI-compatible)** | `GET https://generativelanguage.googleapis.com/v1beta/openai/models` | `POST https://generativelanguage.googleapis.com/v1beta/openai/chat/completions` | `Authorization: Bearer <key>` | Maps `reasoning_effort` (`minimal`/`low`/`medium`/`high`/`xhigh`) to Gemini `thinking_level`; requires **no** extra `/v1/` segment. |
| **Vertex AI (native & OpenAI-compat)** | Model Garden / publisher list or user-configured model IDs | Native: `https://{loc}-aiplatform.googleapis.com/v1/projects/{proj}/locations/{loc}/publishers/google/models/{model}:generateContent`<br>OpenAI-compat: `https://aiplatform.googleapis.com/v1/projects/{proj}/locations/{loc}/endpoints/openapi/chat/completions` | `Authorization: Bearer <OAuth2/ADC token>` (or Express Mode API key) | Requires project ID + region (`global`, `us-central1`, etc.) and short-lived OAuth2 token refresh for standard ADC/service accounts. |
| **Anthropic (API & subscription)** | `GET https://api.anthropic.com/v1/models` | `POST https://api.anthropic.com/v1/messages` | `x-api-key` + `anthropic-version: 2023-06-01` (or OAuth Bearer + `anthropic-beta: oauth-2025-04-20`) | Already implemented in `adapters/src/lib.rs` and `runner_relay.rs`. |
| **ACP Agents (46+ agents)** | `https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json` | Local stdio JSON-RPC (`cmd` + registry `args`, e.g., `["acp", "--process-per-session"]` for `antigravity-acp`, `["--acp"]` for `gemini`) | Negotiated via ACP `initialize.authMethods` (`oauth-personal`, `terminal-login`, `gemini-api-key`, `agent-platform`, etc.) | Single generic ACP driver (`JS-770`) unlocks Antigravity, Gemini CLI, OpenCode, Goose, Muse, and 40+ other agents without per-agent code. |

---

## 3. Concrete Next-Step Recommendations (Alongside `JS-763` and `JS-770`)

1. **Fastest path to Gemini chat & coding agents in Moss (`JS-770` Phases 1–3):**
   - Prioritize `antigravity-acp` (`agy acp`) as the primary subscription Gemini agent through `JS-770`'s generic ACP driver and ACP Registry installer.
   - Advertise ACP terminal auth (`auth.terminal` / `_meta["terminal-auth"]`) in `initialize` so `agy acp` exposes `terminal-login` (`--login`) for phone/headless sign-in in `JS-770` Phase 2.
   - Re-verify `agy acp` inside Linux `moss-confine` Landlock + closed local sockets during `JS-770` Phase 1 to confirm the earlier system-group-lookup crash is resolved.
   - Keep `agy` logins strictly owner-only in `ai_agent_users` (never shared across Moss users, honoring Antigravity ToS).
   - **Expectation setting:** Explain in UI/docs that signing in with the same personal Google account shares Herdr's Antigravity 5h/weekly quota pool.

2. **Fastest path to a *separate* Gemini quota pool + background jobs (`JS-763` + `JS-770` Phase 5):**
   - **Fix `Protocol::Google` and add a Google AI Studio provider preset** in `rust-spike/platform/adapters/src/lib.rs`, `rust-spike/shell/app/src/ai_settings.rs`, and `rust-spike/shell/app/src/runner_relay.rs`:
     - Add `google` as a selectable provider kind in `POST /api/ai/providers` with native `GET /v1beta/models` discovery (porting `packages/ai/src/provider-validation.ts:167-212`).
     - Fix base-URL path handling on `openai-compatible` so versioned paths like `https://generativelanguage.googleapis.com/v1beta/openai` do **not** get `/v1/` appended — this also unlocks OpenAI-compatible gateways and Vertex `/endpoints/openapi` with minimal code.
     - Extend `adapters/src/lib.rs` `Protocol::Google` to parse `cachedContentTokenCount` and `thoughtsTokenCount`, filter out `"thought": true` parts while joining all text parts, and support `systemInstruction`, `thinkingConfig.thinkingLevel`, and `:streamGenerateContent`.
     - Fix `module_ai.rs:65-70, :131` eligibility drift so `google`/`cli` (`antigravity-acp`) is never marked HTTP-eligible for background jobs.
   - **Practical tip for Google AI Pro/Ultra subscribers:** Claim the monthly **$10/mo (Pro)** or **$40–$100/mo (Ultra)** Google Developer Program API credits in Google AI Studio and plug that paid Gemini API key into Moss. That gives Moss a **completely separate Paid Services quota pool** for background summaries, module AI, and shared member chat (via OpenCode + relay) without touching Herdr's Antigravity quota.

3. **Model Antigravity's dual pools in `JS-763` (`moss-platform-routing`):**
   - Ensure `JS-763` Phase 0 represents multi-pool subscriptions cleanly — either via a `pool_group` key on `app.ai_route_allowances` or two `PaymentRoute` entries per Antigravity login (`Gemini` pool vs `Claude & GPT` pool) — and add a lightweight optional usage reader (`agy usage --json` / `agy -p /usage --output-format text`) alongside `picker_v2_bridge` so standalone Moss can pace Antigravity quotas directly.

4. **Treat Gemini CLI (`gemini --acp`) and Vertex AI as targeted secondary paths:**
   - Do **not** build bespoke personal-OAuth code for `gemini` CLI (deprecated for personal/Google One accounts on June 18, 2026). Let `JS-770`'s generic ACP Registry + Node runtime handle `gemini --acp` naturally for Workspace / Code Assist Standard & Enterprise users (adding `.gemini/settings.json` auto-update disable guidance).
   - Add **Vertex AI** support as a follow-up adapter (`Protocol::VertexAi` or `Protocol::Google` auth mode) once enterprise/GCP project billing or regional data residency is needed, supporting ADC/service-account OAuth2 bearer refresh and Express Mode API keys (or immediately via `agy acp` `agent-platform` auth for interactive agent turns).

---

## 4. Sources Verified

### Local repository (`~/Jarv1s`, commit `380cc59a6`)
- `~/Jarv1s/CLAUDE.md` — hard invariants, secrets rules, public-repo hygiene.
- `~/Jarv1s/docs/superpowers/specs/2026-12-21-moss-model-router-design.md` — `JS-763` router architecture, existing seam audit, drift bugs, telemetry tables.
- `~/Jarv1s/docs/superpowers/specs/2026-12-22-any-agent-support-design.md` — `JS-770` generic ACP design, §3.1/§3.3 probe results, Ruling 1 & Phase 1–6 plan.
- `~/Jarv1s/rust-spike/platform/adapters/src/lib.rs` — `Protocol::Google` request/extract/usage/echo guard implementation.
- `~/Jarv1s/rust-spike/platform/routing/src/lib.rs` — `Usage`, `Model`, `Configuration`, `resolve()`.
- `~/Jarv1s/rust-spike/shell/app/src/module_ai.rs` — `protocol()`, `AiStore::for_actor`, `EndpointStore::for_model`, `JobModel`.
- `~/Jarv1s/rust-spike/shell/app/src/ai_settings.rs` — `endpoint()`, `discover_models()`, `POST /api/ai/providers` (`openai-compatible` hardcode).
- `~/Jarv1s/rust-spike/shell/app/src/runner_config.rs`, `runner_relay.rs`, `agent_catalog.rs`, `agent_signin.rs` — agent allowlists, relay path limits, sign-in lifecycle.
- `~/Jarv1s/rust-spike/agents/src/acp.rs`, `confine.rs` — hardcoded `acp` start arg and Landlock allowlist.
- `~/Jarv1s/packages/ai/src/provider-validation.ts` — legacy TS Google `/v1beta/models` discovery.
- `~/Jarv1s/packages/cli-runner/src/catalog.ts`, `login-adapters.ts` — legacy TS `gemini` npm recipe, self-update disable settings, and OAuth paste-flow notes.
- `~/Jarv1s/packages/shared/src/app-map-rust-ai.ts` — current Rust Moss AI settings surface map.

### Local tools & configs (clean-room inspection, read-only)
- `agy` v1.6.5 (`agy --help`, `agy acp --help`, `agy login --help`, `agy usage --help`, and live JSON-RPC `initialize` probes of `agy acp` in an empty `HOME`).
- `gemini` v0.49.0 (`gemini --help` and live JSON-RPC `initialize` probe of `gemini --acp` in an empty `HOME`).
- `~/.config/herdr-app/core/{providers,agents,model-menu,usage}.js`, `lib/usage-source.js`, `mods/tasks/bin/herdr_task/settings.py` — clean-room schema inspection of Herdr's `agy` launch args, provider identity/maker matching, usage feed contract, and picker ranking views.
- `~/llm-usage-panel/README.md`, `usage_panel/readers/google.py`, `usage_panel/picker/config/policy.json` (keys/types only) — clean-room inspection of Antigravity dual-pool parsing and picker v2 policy schema.

### Official online documentation (fetched 2026-12-29)
- Antigravity Plans & AI Credits: `https://antigravity.google/docs/plans.md`
- Antigravity FAQ (Workspace, third-party apps, ACP & headless ToS): `https://antigravity.google/docs/faq.md`
- Antigravity ACP Guide (auth methods, `terminal-login`, flags): `https://antigravity.google/docs/ide/extensions/acp.md`
- Antigravity Models & Orchestrator: `https://antigravity.google/docs/models.md`
- ACP Public Registry (`antigravity-acp` v1.6.2 & `gemini` v0.74.1): `https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json`
- Gemini CLI Authentication (June 18, 2026 replacement banner & auth methods): `https://geminicli.com/docs/get-started/authentication/`
- Gemini CLI Quotas & Pricing: `https://geminicli.com/docs/resources/quota-and-pricing`
- Gemini API Rate Limits & Usage Tiers: `https://ai.google.dev/gemini-api/docs/rate-limits.md`
- Gemini API OpenAI Compatibility (`/v1beta/openai/chat/completions`, `/v1beta/openai/models`, `reasoning_effort`): `https://ai.google.dev/gemini-api/docs/openai.md`
- Gemini API `generateContent` reference (`usageMetadata` fields, `:streamGenerateContent`): `https://ai.google.dev/api/generate-content.md`
- Google AI Plans in AI Studio (monthly Developer Program API credits): `https://aistudio.google.com/docs/google-ai-plans.md`
- Google AI Ultra in Eligible Coding Agents (30-day pilot through Jan 9, 2027): `https://aistudio.google.com/docs/google-ai-plan-in-other-apps.md`
- Vertex AI Gemini API & OpenAI compatibility docs (via `cloud.google.com` search): endpoints, ADC vs Express Mode, billing and quotas.
