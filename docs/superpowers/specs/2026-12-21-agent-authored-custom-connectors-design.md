# Agent-authored custom connectors with surrogate-token vault

- **Status:** Accepted for building by Ben on 2026-12-22 (Phase 0a). He settled the questions on
  2026-12-21 and the delete and send rule on 2026-12-22 (§9). No product code written. Product code
  still waits for Ben to approve the screen mockups (Phase 0b).
- **Task:** JS-734
- **Date:** 2026-12-21
- **Scope:** Rust Moss (`rust-spike/`), owning-package Postgres SQL (`packages/integrations/sql/`,
  plus `packages/memory/sql/` for the `source_kind` constraints), shared app-map metadata (`packages/shared/` and
  `modules/connectors/moss.module.json` for the link from Connections)
- **Builds on:** Internal Muse capabilities research note (2026-12-20, kept outside this public
  repo; custom-connector goals summarized in §1),
  [Integration scan and action-based asking](2026-10-29-integration-scan-and-action-asking.md)
  (Ben's 2026-10-29 asking rulings),
  [Moss as the agent harness](2026-12-18-moss-as-agent-harness-design.md) §2.3 & §3.5,
  [Guided Google setup, masked sign-in and browser takeover](2026-12-20-guided-google-setup-and-browser-handoff-design.md) §4 & §7.

Every security statement below carries a verification mark per `docs/DEVELOPMENT_STANDARDS.md`:
**read in code** (verified in `~/Jarv1s` on 2026-12-21), **searched, not found**, or **proposed**.

---

## 1. Problem & Goal

Moss currently supports two integration paths, neither of which lets Moss self-integrate an
arbitrary service cleanly:

1. **First-party Wasm modules** (`modules/connectors/`, surfaced at `/settings/connections`) —
   compiled packages with statically declared host allowlists and credentials in `moss.module.json`.
   Adding a new service (Home Assistant, GitLab, Vast.ai, a self-hosted tool, or a niche API)
   requires authoring and shipping a Rust Wasm module.
2. **Connected MCP integrations** (`rust-spike/integrations/host/`) — supports Streamable HTTP MCP
   discovery with manual API-key/bearer entry, but lacks OAuth 2.0 / Dynamic Client Registration
   (DCR), surrogate-token isolation, SSRF/DNS-pinning guards, OpenAPI/REST execution, and
   agent-authored operational docs/scripts (**read in code**).

**Goal:** Let Moss integrate any HTTP API or Streamable HTTP MCP service on demand, safely and
durably:

- **Sealed credential entry:** The user enters secrets (OAuth 2.0 with PKCE / DCR, API key, bearer
  token, or Basic auth) on a sealed Moss page the agent never sees, and explicitly confirms the
  registered host allowlist and auth placement.
- **Surrogate-token runtime:** Direct connector calls (`custom_connector_call`) execute in the Rust
  host without arbitrary code execution. Helper scripts (`custom_connector_exec`) run in an
  isolated sibling sandbox with a cleared environment and (where supported) isolated Linux namespaces
  (`CLONE_NEWUSER`, `CLONE_NEWNET`, `CLONE_NEWNS`) bridged to the host broker over an inherited
  anonymous `socketpair` FD (no socket path on the host filesystem), or behind a mandatory per-run
  approval card when kernel network isolation is unavailable. Helpers receive only an ephemeral,
  scoped surrogate token via env (never on `argv`, never in files, chat, or logs). The Rust broker
  swaps in the real secret **only** on approved requests to owner-confirmed hosts and scrubs echoed
  secrets from responses.
- **Agent-authored, reusable package:** The agent writes a structured `CONNECTOR.md` (auth usage,
  operations, rate limits, error recovery) plus secret-free helper scripts in the owner's confined
  workspace, automatically indexed so future conversations discover and reuse the connector without
  bloating the static system prompt.

---

## 2. Hard Invariants

1. **Real secrets never reach the agent or frontend.** Secrets enter only through the owner's
   authenticated sealed page or host-side OAuth token exchange, are wrapped in
   `safety_core::secret::Secret` (zeroized on drop, no `Debug`/`Display`/`Serialize`/`Clone`), and
   are sealed at rest with `SecretCipher` (AES-256-GCM). They never appear in chat turns, prompts,
   tool arguments/results, `CONNECTOR.md`, helper scripts, command lines (`argv`), logs, pg-boss
   job payloads, memory embeddings, or user data exports (**proposed**).
2. **Owner-only isolation, no admin bypass.** Custom connectors, setup sessions, credentials,
   surrogate grants, connector activity events, and `CONNECTOR.md`/scripts belong to one owner
   under PostgreSQL `FORCE ROW LEVEL SECURITY` (`owner_user_id = app.current_actor_user_id()`) and
   `VaultContext`. Admins cannot inspect, edit, or invoke another person's custom connectors or see
   which services another person connected (**proposed**, matching `CLAUDE.md` invariants).
3. **Host allowlist and credential placement are owner-bound.** The agent may _propose_ hosts and
   auth placement in a setup session, but only the owner confirming on the sealed page (or editing
   in Custom Connectors settings) commits `allowed_hosts`, `allow_private`, and
   `credential_placement`. After approval, no agent tool can widen hosts or redirect where the
   secret is attached (**proposed**).
4. **Surrogate tokens are ephemeral, scope-bound, confined, and never on `argv`.** Each broker grant
   is bound in memory to `(owner_user_id, connector_id, grant_scope, idle_ttl)` (`ActionGrant` is
   single-use and target-pinned; `ReadOnly` and `ScriptGrant` are bounded to the call/run) and
   revoked immediately on connector disable, secret rotation, deletion, or turn/session end. Helper
   scripts execute in a **sibling** per-account Landlock domain (`moss-confine` on Linux, separate
   from the agent's own Landlock domain so the kernel refuses cross-domain `/proc/<pid>/environ`
   reads) with an explicitly cleared environment (`env_clear()`) carrying only the broker endpoint,
   `MOSS_CONNECTOR_TOKEN`, and a minimal fixed allowlist — never inheriting the Moss server's
   environment and never receiving tokens via `argv` or files (**proposed**).
5. **Action-based asking aligned with Ben's 2026-10-29 and 2026-12-22 rulings, YOLO parity, no unasked
   arbitrary code/egress, and mandatory tainting.**
   - Connector responses are outside content (`OutsideSource::ConnectedService`), marking the chat
     thread tainted so Moss's existing taint rules (`rust-spike/agents/src/approvals.rs:240-244`)
     require confirmation for follow-on non-read actions when YOLO is off.
   - Per Ben's 2026-10-29 rulings (`2026-10-29-integration-scan-and-action-asking.md:10-14,64`),
     asking is decided by the **action kind** sorted automatically by Moss (code-first, raise-only,
     nobody hand-fills risk labels): **Looks something up** (read) and **Changes something** (e.g.
     Home Assistant lights/thermostat/locking) run without asking when untainted; **Guarded change**
     (unlocking/disarming/barriers), **Sends something out**, **Deletes something**, and **Unknown**
     ask first (with per-action owner overrides per §1.2 and §3.1, fingerprint-bound per §2.5).
     Nothing lowers Unknown. The owner can also set their own permission rules (§4.5).
   - Per Ben's 2026-12-22 ruling, `Deletes something` and `Sends something out` ask by default, also
     under YOLO and under "never ask on this service again". The owner can turn that asking off in
     settings. This replaces the 2026-10-29 rules on two points: YOLO no longer skips the card for a
     connector send, and an owner can now stop a delete from asking.
   - Each asking approval mints a **single-use** `ActionGrant` bound to the exact
     `(method, path)` or `(mcp_tool, deciding_args)`.
   - **YOLO parity & per-call policy resolution:** Because `custom_connector_call` is a single
     multi-action tool, static registration-time `ToolFacts` cannot keep `Deletes something` or
     `Unknown` asking under YOLO (`rust-spike/agents/src/approvals.rs:167-176` returns `true` for
     external tools with no family unless `risk == Risk::Destructive` or `confirm_under_yolo` is
     set). Therefore `custom_connector_call` resolves **per call** via `ToolHost::resolve`
     (`rust-spike/agents/src/gateway.rs:34-50`, returning `ResolvedToolCall { tool_facts, call_facts }`
     with `is_external = true`, matching `app.callAction`): `Looks something up` → `Risk::Read`;
     `Changes something` / `Guarded change` → `Risk::Write` (with
     `call_facts.confirm_override = true` for owner `Ask first` overrides, preserving
     `YoloConfirm`); `Unknown` → `Risk::Destructive` (always asking, even under YOLO + taint, via
     `YoloConfirm` at `approvals.rs:227-238`); `Sends something out` → `Risk::Outbound` and
     `Deletes something` → `Risk::Destructive`, both with `call_facts.force_confirm = true`, which
     `route` checks before YOLO and every other rule (`approvals.rs:208-211`, **read in code**
     2026-12-22). When the owner has turned asking off for that action, the resolver drops
     `force_confirm`, sets `sorted_safe = true`, and maps a delete to `Risk::Write` for that call. A
     missing or unreadable setting means ask. Unpinned `custom_connector_exec` scripts likewise set `confirm_under_yolo = true`.
   - **No unasked script execution with open network:** Because Linux Landlock ABI V3 confines files
     only (`rust-spike/agents/src/confine.rs:134`), Landlock ABI V4 TCP rules match ports only (not
     IPs or UDP), and `Bash` always asks (`rust-spike/agents/src/policy.rs:75,394`),
     `custom_connector_exec` either (a) runs inside isolated Linux namespaces (`CLONE_NEWUSER`,
     `CLONE_NEWNET` with loopback only, and `CLONE_NEWNS`, communicating with the host broker over
     an inherited anonymous `socketpair` FD with a tiny in-sandbox loopback-to-FD forwarder — zero
     socket path on the host filesystem, working cleanly for child processes like `curl` while
     inaccessible from the agent's sibling Landlock domain) **and** asks unless the owner has pinned
     that exact script SHA-256 digest, or (b) where namespace isolation is unavailable, uses the
     host loopback broker and **always** raises a mandatory approval card showing the script
     diff/hash and warning that the script has direct network access (with token replay bounded to
     the approved operations and run lifetime, Known Limit 3) (**proposed**).
6. **Zero new required deployment config.** Connector secrets seal with `SecretCipher::connectors`
   (already managed by `rust-spike/keystore/` as `connector-key`), so shipping this feature adds no
   new required env var or hand-edited config file ("a PR must never break prod") (**read in code**
   for keystore custody; **proposed** for custom connector storage).
7. **Prompt-cache discipline.** Static standing instructions remain byte-stable per user
   (`rust-spike/shell/app/src/chat_instructions.rs`). Custom connectors are discovered on demand
   via owner-scoped search/list tools, never interpolated into the static prompt prefix
   (**proposed**).
8. **Vault I/O through `VaultContext` and metadata-only jobs.** Server-side reads/writes of
   `CONNECTOR.md` and scripts use `VaultContext` (never raw `std::fs`). Background indexing and
   token-refresh jobs carry only IDs (`{ ownerUserId, connectorId }`), never doc text or secrets
   (**proposed**).

---

## 3. Audit of Existing Rust Seams

All file paths and line numbers below were **read in code** in `~/Jarv1s` on 2026-12-21.

| Seam                                           | Verified Location                                                                                                                                                                                                                                                                                                                                                                                  | What It Already Gives                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Gaps for Custom Connectors                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Vault confinement**                          | `rust-spike/vault/src/lib.rs:15-17,82-360`, `allowed_roots.rs:6-55`, `module_files.rs:8`                                                                                                                                                                                                                                                                                                           | `VaultContext::for_access` confines I/O to `<vaults>/<actor_id>`, blocks `..`/symlinks (`O_NOFOLLOW`), enforces `0700`/`0600` atomic temp-rename writes, blocks plain `Root` handles from entering vaults.                                                                                                                                                                                                                                                                                                                                                                                                    | Known TOCTOU gap noted at `lib.rs:15-17` (`openat2`/`RESOLVE_BENEATH` planned); no dedicated `connectors/<slug>/` layout or agent-workspace bridge yet (**searched, not found**).                                                                                                                                                                                                                                                                 |
| **Keystore & key custody**                     | `rust-spike/keystore/src/custody.rs:79,307,610,745`, `database_secrets.rs:6-15`, `store.rs:72`                                                                                                                                                                                                                                                                                                     | OS keychain / headless key-file custody with 24-word recovery wrapping `connector-key` and `ai-key`; `find_plaintext` recursively scans files for leaked raw & URL-decoded secret bytes.                                                                                                                                                                                                                                                                                                                                                                                                                      | `database_secrets.rs:6-15` includes `connector-key` and `ai-key`, **not** an integrations key. `shell/app/src/integrations.rs:86-97` reads `JARVIS_INTEGRATIONS_SECRET_KEY` from `std::env` instead of keystore custody. Using `SecretCipher::connectors` avoids this gap (and unifying requires Rust startup re-encryption of legacy rows, §7 Phase 5a).                                                                                         |
| **Secret & cipher primitives**                 | `rust-spike/safety-core/src/secret.rs:18,64-66,70,122,150`, `rust-spike/tools/check-safety-rules.sh:1-68`                                                                                                                                                                                                                                                                                          | `Secret` (zeroized on drop, compile-time `assert_not_impl_any!` blocking `Debug`/`Display`/`Serialize`/`Clone`), `SecretFields`, `SecretCipher::connectors` (`:122`), `SecretCipher::integrations` (`:150`). `rust-spike/tools/check-safety-rules.sh` enforces no raw `std::fs`, allowlisted `expose_secret`, and redacting logging.                                                                                                                                                                                                                                                                          | `rust-spike/tools/check-safety-rules.sh` currently scans only `safety-core/src` and `tasks/src`, and Rule 3 allowlists exact files; the new broker crate must be added to both the folder scan and Rule 3's narrow allowlist.                                                                                                                                                                                                                     |
| **Log & text redaction**                       | `rust-spike/safety-core/src/redact.rs:7-205`, `http.rs:37,73`, `server_log.rs:59-82`; `agents/src/redact.rs:4`; `shell/app/src/chat_steps.rs:449-500`                                                                                                                                                                                                                                              | Marker-based JSON/text/query redaction (`password`, `token`, `apikey`, `bearer`, URL userinfo); request logger drops query strings; `chat_steps.rs` (`clean_step_text:449`, `clean_streamed_text:468`, `redact_pem_blocks:474`, `redact_known_credentials:489`) adds PEM & provider-prefix regex redaction (`sk-`, `ghp_`, JWTs).                                                                                                                                                                                                                                                                             | `safety-core/src/redact.rs` has **no value-based scrubbing** (an unlabelled secret echoed in free text passes through) and does not recognize a `moss_surr_` surrogate prefix (**read in code**).                                                                                                                                                                                                                                                 |
| **Module-host credential broker & egress**     | `rust-spike/module-host/src/credentials.rs:16,181,258,369,435`, `manifest.rs:272`, `network.rs:15,40-125`, `registry.rs:315-340`, `public_web.rs:21,576`, `services.rs:139,233,258`, `chat_services.rs:172`                                                                                                                                                                                        | Per-`(module, actor, name)` file lock (`credential_lock:139`), `Attachment` (`manifest.rs:272`, Header/Basic/Body/Fields), OAuth `exchange` (`:258`) and `token_swap` (`:181`), DNS resolution + `resolve_to_addrs` pinning (`network.rs:88`), `no_proxy()`, `Policy::none()` redirect re-checking (refusing redirected writes at `network.rs:116-121`), `registry::public_ip` (`:315-340`, blocking private ranges + IPv4-mapped IPv6, called by `network.rs:76`), `public_destination` (`public_web.rs:576`, adding 6to4 `2002::/16`), and `sanitize_with` (`:435`, value + base64 + Basic-auth scrubbing). | Statically tied to `moss.module.json` Wasm manifests; `network.rs:58-63` hardcodes `https` on port `443` only (blocks self-hosted LAN/custom-port services like Home Assistant `:8123`); 1 MiB buffered response cap (no SSE streaming for MCP); no OAuth Authorization Code + PKCE + RFC 7591 DCR (**read in code**).                                                                                                                            |
| **Existing loopback surrogate relay**          | `rust-spike/shell/app/src/runner_relay.rs:30-420`; `agents/src/credential.rs:10,64`                                                                                                                                                                                                                                                                                                                | **Direct precedent:** Axum loopback listener (`127.0.0.1:0`) issues an ephemeral `Uuid` surrogate bearer via env var (`ANTHROPIC_AUTH_TOKEN`/`MOSS_AI_KEY`), checks idle expiry & path/model rules, opens sealed DB row under `DataContext` (RLS), injects real `Authorization` header with `set_sensitive(true)`, logs only fixed phrases (`call_failure_reason`), and rejects echoed secrets (`echoes:399` checks raw, JSON-escaped, and SSE `data:` payloads). `agents/src/credential.rs::scrub` (`:64`) wipes leaked values before agent replies reach the app.                                           | Hardcoded to 3 LLM endpoints, JSON-only bodies, 4 MiB buffered replies, single bearer format; `transmit()` does not run DNS pinning/SSRF checks (`valid_endpoint_url` only) and `echoes()` does not check base64 or URL-encoded forms (**read in code**).                                                                                                                                                                                         |
| **Existing Connections UI & MCP integrations** | `modules/connectors/moss.module.json` (`/settings/connections`, verified at `shell/app/src/source_pack.rs:630-645` & `shell/contract/src/settings.rs:405`); `rust-spike/integrations/host/src/mcp.rs:10-172`, `routes.rs:46-559`, `store.rs:24,131`; `rust-spike/integrations/src/sort.rs:22-36`; `shell/app/src/integrations.rs:78`; `packages/integrations/sql/0207_integration_connections.sql` | Existing `/settings/connections` module screen for first-party connectors (Gmail, Calendar, Outlook, IMAP); owner-scoped `app.integration_connections` table, Streamable HTTP MCP discovery (`initialize`, `tools/list`, JSON + SSE parsing), 4-group tool-level sorting (`sort.rs:22-36`), bearer/header/query placement.                                                                                                                                                                                                                                                                                    | `McpDiscoverer` uses plain `reqwest::Client` with **no** `no_proxy()`, **no** DNS pinning/SSRF check, **no** streaming/size warning (`response.text()`), **no** OAuth/DCR, **no** surrogate broker, and `openapi` returns an unimplemented error (**read in code**). The 2026-10-29 6-kind **action-level** sorter (`Guarded change`, `Unknown`, deciding arguments) is **searched, not found** in `rust-spike/` and must be built in Phase 2/5b. |
| **Agent confinement, approvals & taint**       | `rust-spike/agents/src/confine.rs:21,34,91,134`, `runner.rs:58`, `policy.rs:51,75,394`, `approvals.rs:167-189,208,227-244`, `gateway.rs:34-50,1-250`; `shell/app/src/chat_approvals.rs:18,59`, `chat_provenance.rs:25,37,44-47`                                                                                                                                                                    | Linux Landlock (ABI V3, files only) confines each account's agent to `AccountFolders::work`; `Bash` (`:75`) always asks (`:394`); `moss-tool-gateway` supports per-call `ToolHost::resolve` (`gateway.rs:34-50`) feeding `approvals::route` (`:208`) and per-turn `Book`; `PgProvenance` (`:44-47`) marks threads tainted with `OutsideSource::ConnectedService` (`:25,37`).                                                                                                                                                                                                                                  | Landlock ABI V3 has **no network rules** (`confine.rs:134`), `/proc` is readable (`confine.rs:34`), and the session bus is reachable (`confine.rs:98`); macOS/Windows confinement is not enforced yet (`confine.rs:10-16,101-114`); no custom-connector tool family, `ToolHost::resolve` action-kind mapper, or broker-enforced grant yet (**read in code**).                                                                                     |
| **Memory indexing & data export**              | `rust-spike/module-host/src/memory_vault.rs:19-21`, `memory_search.rs:20-85`; `packages/memory/sql/0281_memory_screen_source_kind.sql:12-19`, `0106_memory_notes_source_kind.sql:10-13`; `rust-spike/host-jobs/src/export_sql.rs:190`; `rust-spike/host-jobs/tests/export.rs:468`                                                                                                                  | Owner-scoped `app.memory_chunks` pgvector search; `export_sql.rs:190` projects `encrypted_credential IS NOT NULL AS "hasCredential"`; `tests/export.rs:468` verifies negative-control export leak detection.                                                                                                                                                                                                                                                                                                                                                                                                  | `memory_chunks_source_kind_check` (`0281:16-19`) allows only `'vault'`, `'connector'`, `'chat'`, `'notes'`, `'screen'`, while `memory_file_index_source_kind_check` (`0106:10-13`, untouched by `0281:12-15`) allows only `'vault'`, `'connector'`, `'chat'`, `'notes'` (**read in code**) — requires a `packages/memory/sql/` migration widening both to admit `'custom_connector'`.                                                             |

---

## 4. Architecture

A custom connector has two halves separated by a hard host boundary:

```text
  Owner Browser (HTTPS + session cookie)           Agent Process (Landlock)   Sibling Helper Sandbox
         │                                                │                   (Sibling Landlock + env_clear
         │  Sealed setup page                             │                    + CLONE_NEWUSER/NEWNET/NEWNS
         │  (confirm hosts, enter secret / OAuth PKCE)    │                    + inherited socketpair FD, or
         ▼                                                ▼                    mandatory approval card)
  ┌────────────────────────────────────────────────────────────────────────────────────▼──────┐
  │ Moss Rust Server (owner-scoped DataContext + RLS)                                         │
  │                                                                                           │
  │  • Custom Connector Store (app.custom_connectors, SecretCipher::connectors)               │
  │  • Setup & OAuth/DCR Controller (RFC 9728 / 8414 / 7591 + PKCE, host-side only)           │
  │  • Action Sorter & Approval/Taint Gate (2026-10-29 action kinds + YOLO + OutsideSource)   │
  │  • Surrogate-Token Broker (inherited socketpair FD in netns, or 127.0.0.1:0)              │
  │      - Verifies grant (owner, connector, exact action/call scope, single-use/TTL)         │
  │      - DNS-pinned, SSRF-guarded egress (no_proxy, Policy::none, metadata IPs blocked)     │
  │      - Opens SecretCipher under RLS, refreshes OAuth token under lock, injects secret     │
  │      - Filters response headers + scrubs echoed secrets (raw/base64/URL/JSON/SSE)         │
  │  • Vault Workspace & Indexer (VaultContext: connectors/<slug>/CONNECTOR.md + scripts/)    │
  └───────────────────────────────────────────────────────────────────────────────────────────┘
```

### 4.1 Data Model (Postgres, `FORCE ROW LEVEL SECURITY`, `owner-only`)

New SQL files live in `packages/integrations/sql/` (next to `0207_integration_connections.sql`),
because custom connectors and existing integrations share one store (§9, Q1). They never go in
`infra/postgres/migrations/` (per `CLAUDE.md`) and never edit applied migrations. The `source_kind` constraint updates live in `packages/memory/sql/` (§4.4):

1. **`app.custom_connectors`**
   - `id uuid primary key`, `owner_user_id uuid not null`, `slug text not null`
     (`^[a-z0-9][a-z0-9-]{0,62}$`, unique per `(owner_user_id, slug)`).
   - `display_name text not null`, `kind text not null` (`api` | `mcp`),
     `status text not null` (`draft` | `pending_credentials` | `active` | `needs_reauth` | `disabled`).
   - `allowed_hosts jsonb not null`: array of `{ scheme: "https"|"http", host, port, allow_private: bool }`.
     Immutable by agent tools once confirmed by the owner.
   - `auth_kind text not null` (`none` | `api_key` | `bearer` | `basic` | `oauth2_pkce` | `oauth2_dcr`),
     `credential_placement jsonb`: `{ kind: "bearer"|"header"|"basic"|"query"|"body_field", name?: string, prefix?: string }`.
   - `oauth_metadata jsonb`: non-secret endpoints (`issuer`, `authorization_endpoint`,
     `token_endpoint`, `registration_endpoint`, `scopes`, `token_expires_at`).
   - `encrypted_credential jsonb`: `SecretCipher::connectors` AES-256-GCM envelope holding
     `value` / `username`+`password` / `accessToken`+`refreshToken`+`clientId`+`clientSecret`.
     Never selected by summary queries; `rust-spike/host-jobs/src/export_sql.rs` projects only
     `encrypted_credential IS NOT NULL AS "hasCredential"` (matching `:190`).
   - `action_sort_map jsonb not null default '{}'`, `owner_action_overrides jsonb not null default '{}'`
     (per-user, per-connection, per-action fingerprint marks following
     `2026-10-29-integration-scan-and-action-asking.md` §1.2 at `:67`, §2.5 at `:166`, and §3.1 at
     `:187-194`),
     `owner_permission_rules jsonb not null default '{}'` (the owner's service-wide rule, §4.5),
     `approved_script_hashes jsonb not null default '{}'` (owner-pinned `{ script_path -> sha256 }`
     for `custom_connector_exec`), `last_used_at`, `last_error_code`, `created_at`, `updated_at`.
2. **`app.custom_connector_setup_sessions`**
   - Short-lived (15 min TTL), single-use, `owner-only` setup/re-auth intents.
   - Holds `id`, `owner_user_id`, optional `connector_id` (for re-auth), proposed `slug`,
     `display_name`, `kind`, proposed `allowed_hosts`, proposed `auth_kind`, `credential_placement`,
     `oauth_metadata`, `oauth_state`, `encrypted_pkce_verifier` (`SecretCipher::connectors`),
     `status` (`pending` | `completed` | `cancelled` | `expired`), `expires_at`.
3. **`app.custom_connector_events`** (owner-only activity log)
   - `FORCE ROW LEVEL SECURITY` (`owner_user_id = app.current_actor_user_id()`).
   - Holds fixed event codes (`connected`, `rotated`, `reauth_required`, `disabled`, `deleted`,
     `host_blocked`, `secret_echo_blocked`, `permission_rule_changed`), `connector_id`, and timestamp — never secrets, headers,
     or request/response bodies. Kept separate from `app.admin_audit_events` (which is admin-readable
     per migration `0059`) so admins cannot see which private services a member connected.

### 4.2 Sealed Credential Entry & OAuth 2.0 + DCR Flows

Every sealed route (`/settings/custom-connectors/setup/{id}`, `/api/connectors/setup/{id}/seal`,
`/api/connectors/oauth/*`) is authenticated by the owner's `Secure HttpOnly` session cookie,
enforced by `owner-only` RLS, and explicitly **blocked** from `app.callAction` and from any agent
browser tool (matching `2026-12-20-guided-google-setup-and-browser-handoff-design.md` §7.1). See §6
for how this relates to the existing `/settings/connections` screen.

1. **Proposal:** The agent researches the API or MCP service and calls `custom_connector_propose_setup`.
   The host validates host/scheme syntax, rejects cloud metadata ranges unconditionally, creates a
   pending setup session, and posts a chat card linking the owner to
   `/settings/custom-connectors/setup/<id>`.
2. **Owner confirmation (all auth kinds):** On the sealed page, the owner inspects (and may edit)
   the registered host allowlist, scheme/port, explicit LAN warning badge (if `allow_private` or
   LAN `http://`), and credential placement.
3. **API key / Bearer / Basic:** Owner pastes into a write-only password input (never hydrated back
   into client state after submit). `POST /api/connectors/setup/{id}/seal` wraps the value in
   `Secret`, optionally runs a host-side connectivity check against the confirmed allowlist, seals
   it with `SecretCipher::connectors`, marks the connector `active`, records a `connected` row in
   owner-only `app.custom_connector_events`, triggers Moss's automatic action scan/sort (for MCP
   or declared REST operations), and returns only non-secret status to the UI and chat turn.
4. **OAuth 2.0 (PKCE + RFC 7591 DCR):**
   - Host discovers metadata via RFC 9728 (`/.well-known/oauth-protected-resource`) and RFC 8414
     (`/.well-known/oauth-authorization-server`) through the SSRF-guarded egress client.
   - If `oauth2_dcr` and `registration_endpoint` is advertised, the host performs RFC 7591 Dynamic
     Client Registration on the confirmed issuer/registration host and seals any returned
     `client_secret`. If DCR fails or is unsupported, the sealed page falls back cleanly to masked
     Client ID / Client Secret inputs (remediation `custom_connector_dcr_failed`).
   - Host generates PKCE `code_verifier` (sealed in the setup session) and `S256` challenge and
     `state` nonce, and opens the authorization URL in the **owner's own browser** (never an agent
     browser).
   - Callback (or loopback paste-back when Moss has no reachable HTTPS address or the provider requires a
     localhost redirect) verifies `state` and signed-in owner,
     exchanges the code at `token_endpoint`, seals tokens in `app.custom_connectors`, and marks the
     connector `active`.
   - Runtime refreshes run transparently inside the broker under a per-`(owner, connector_id)` lock
     (matching `ServicePorts::credential_lock` in `module-host/src/services.rs:139`). A permanent
     `400`/`401`/`invalid_grant` transitions `status` to `needs_reauth` and prompts the owner with
     a new sealed re-auth link.

### 4.3 Surrogate-Token Broker & Egress Guard

Generalizes `rust-spike/shell/app/src/runner_relay.rs` and `rust-spike/module-host/src/network.rs`
into a shared crate (e.g. `rust-spike/connector-broker/`):

- **Addressing:**
  - When running a Linux namespace-confined helper (§4.4), the host creates an anonymous Unix
    `socketpair` and hands one end to the helper sandbox as an inherited FD (with no path on the
    host filesystem; an in-sandbox loopback-to-FD shim exposes `MOSS_CONNECTOR_BROKER_URL` on the
    sandbox's private loopback so shell scripts calling `curl` or Python child processes work
    without path or PID-match failures). Because `/proc/<pid>/fd` is blocked across sibling Landlock
    domains, the agent process cannot obtain the FD or reach the sandbox's private loopback, so even
    an encoded surrogate printed to stdout cannot be replayed by the agent against the broker.
  - For host-executed `custom_connector_call`, MCP Streamable HTTP clients, or non-namespace
    helpers, the broker listens on loopback (`127.0.0.1:0`, owner-local, `no_proxy()`):
    `/c/<slug>/<path>` (single-host) or `/c/<slug>/<registered-host>/<path>` (multi-host).
  - Requests naming any host not in the connector's owner-confirmed `allowed_hosts` fail immediately
    with `403 Forbidden` without opening `SecretCipher`.
- **Surrogate grant types & exact action binding:** Every grant is a 256-bit random token
  `moss_surr_<base64url>` in memory, bound to `(owner_user_id, connector_id, grant_scope, idle_ttl)`
  and revoked immediately on subprocess exit, turn end, or connector disable/rotate/delete:

| Grant type        | When minted                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | What it permits                                                                                                                                                                              | Lifetime & uses                               |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------- |
| **`ReadOnly`**    | Automatic on any read call                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | HTTP `GET`/`HEAD`/`OPTIONS`, MCP discovery (`initialize`, `notifications/initialized`, `tools/list`, `resources/list`, `prompts/list`), and operations currently sorted `Looks something up` | Single call or helper run (idle TTL 5m)       |
| **`ActionGrant`** | Resolved per call via `ToolHost::resolve` (`gateway.rs:34-50`, `is_external = true`): auto-minted when untainted and sorted `Changes something` (unless owner set `Ask first`), or when untainted and the owner set `Run without asking` on `Guarded change`, `Sends something out`, or `Deletes something` (§4.5), or when untainted and the service-wide rule covers a `Guarded change` (§4.5), or under YOLO for `Changes something`, `Guarded change`, and any send or delete the owner set to `Run without asking`; otherwise minted **only** after an approved Moss card (sends and deletes ask even under YOLO and the service-wide rule; `Unknown` always asks; owner `Ask first` sets `confirm_override = true`) | Exact `(method, normalized_path)` for REST or exact `(mcp_tool, deciding_args)` for MCP; cannot target another path or tool                                                                  | **Single use** (`remaining_uses = 1`, TTL 2m) |
| **`ScriptGrant`** | Minted for `custom_connector_exec` after owner approval card (or when namespace-isolated and `script_sha256` is owner-pinned)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Bound to `(connector_id, script_sha256, approved_operations)` — read operations plus only the exact mutating actions approved on the card (or auto-run actions when untainted and pinned)    | Revoked immediately on subprocess exit        |

- **Credential swap & action-kind enforcement:**
  - Broker validates token (constant-time), checks that an inherited-`socketpair` grant arrives only
    over its paired host FD, and re-opens `app.custom_connectors` inside `DataContext` as the
    grant's `AccessContext` (re-checking RLS and `status == 'active'`).
  - Checks `grant_scope` against the incoming HTTP method, normalized path, and (for MCP) parsed
    JSON-RPC `method`/`params.name`/deciding arguments. Code rules always raise, never lower
    (`DELETE` and MCP `destructiveHint: true` are always `Deletes something`; unknown or stale
    action sorts are `Unknown` and ask).
  - Strips the surrogate token from incoming headers/query/body, attaches the real `Secret` per
    `credential_placement` (with `HeaderValue::set_sensitive(true)`), and sets `no_proxy()` and
    `reqwest::redirect::Policy::none()`.
- **DNS pinning & SSRF policy:**
  - Resolves host once per hop and pins via `resolve_to_addrs` (reusing `network.rs:15,88`).
  - Public hosts: HTTPS required; private/reserved/IPv4-mapped-IPv6 (`registry.rs:315-340`, called
    at `network.rs:76`) and 6to4 `2002::/16` (`public_web.rs:576`) ranges blocked.
  - Owner-opted LAN hosts (`allow_private: true` confirmed on sealed page): allows configured
    private host/port (and optional plain `http://` if owner confirmed); **cloud metadata ranges
    (`169.254.169.254/32`, `169.254.0.0/16`, `fe80::/10`, `fd00:ec2::254`) remain unconditionally
    blocked.**
  - Redirects: refused on non-GET (`network.rs:116-121`), deliberately capped at **3 hops**
    (matching `public_web.rs:21`'s `REDIRECT_LIMIT = 3`, tightened from `network.rs:58`'s `0..=5`
    because authenticated API/MCP endpoints do not need 6-hop chains and tighter caps reduce
    redirect-abuse surface), every hop re-verified against `allowed_hosts` and DNS pinning, and
    credentials stripped if a redirect ever crosses hosts.
- **Response filtering, streaming & value-aware scrubbing:**
  - Response headers filtered to a strict allowlist (`content-type`, `retry-after`, `x-ratelimit-*`,
    `mcp-session-id`, `etag`, `link`). Upstream `set-cookie`, `www-authenticate`, `authorization`,
    and custom reflection headers are dropped.
  - **Streaming & size handling (ruled 2026-12-21, §9 Q8):** Responses stream incrementally
    (supporting SSE for MCP and paged or streamed reads for large APIs).
    - Moss warns when one response passes **2 MiB**, and writes that response to an `.md` or data
      file attached to the chat. The agent reads the file in parts.
    - Moss holds at most **16 MiB** of one read in memory. Anything larger must stream to the file.
    - The attached file has no size limit, and neither do Moss's own replies.
    - The echo detector below runs on each chunk **before** it reaches the file. On detection Moss
      deletes the partial file and refuses the response (**proposed**).
  - Value-aware echo detector combines `credentials.rs::sanitize_with` (`:435`) and
    `runner_relay.rs::echoes` (`:399`): checks raw secret, base64, URL-encoded, Basic `user:pass`,
    and JSON `\u00XX`-decoded forms across buffered bodies and sliding-window SSE/stream chunks. On
    detection, refuses the response (`502 custom_connector_secret_echo_blocked`) and logs only a
    fixed diagnostic code.

### 4.4 Agent-Authored `CONNECTOR.md`, Helper Scripts & Cross-Conversation Reuse

- **Storage:** Each account has a private connector vault at `connectors/<slug>/`, outside any synced
  Notes or Obsidian folder. Notes sync must never read or copy it, and no chosen notes folder may
  contain it (**proposed**). The owner can search and read it on `/settings/custom-connectors`
  (Phase 5b). It is managed
  server-side through `VaultContext` and exposed inside the account's confined workspace (`AccountFolders::work/connectors/<slug>/`):
  - `CONNECTOR.md` — structured frontmatter (`slug`, `name`, `kind`, `hosts`, `auth_kind`,
    `capabilities`) plus required sections: _Auth & Broker Usage_, _Operations_, _Limits & Quotas_,
    _Recovery & Troubleshooting_.
  - `scripts/<op>.{py,sh,mjs}` — thin, reusable helpers calling `MOSS_CONNECTOR_BROKER_URL` with
    `MOSS_CONNECTOR_TOKEN`. Static preflight check rejects saving
    scripts containing literal secret patterns (`sk-`, `ghp_`, `moss_surr_`, hardcoded
    `Authorization: Bearer`).
- **Helper-script execution isolation (`custom_connector_exec`):**
  - **Prefer `custom_connector_call` for single calls:** Standard HTTP/MCP calls run directly in the
    host broker with zero script execution and zero open network access.
  - **Sibling Landlock domain and cleared env:** When `custom_connector_exec` runs a saved script,
    it NEVER executes as an unconfined child of the Moss server or inside the agent's own Landlock
    domain. On Linux, the host spawns it in a **sibling** `moss-confine` Landlock sandbox (read-only
    on `SYSTEM_READ` and `connectors/<slug>/`, write only on its private `TMPDIR`). Because Landlock
    refuses ptrace-mode `/proc/<pid>/environ` reads across sibling domains (even though `/proc` is
    in `SYSTEM_READ` at `confine.rs:34`), the agent process cannot inspect the helper's environment.
    The helper starts with `Command::env_clear()`, passing **only** the broker endpoint,
    `MOSS_CONNECTOR_TOKEN`, and a minimal fixed allowlist (`PATH`, `HOME=<account_work>`,
    `TMPDIR=<helper_tmp>`, `LANG`, `LC_ALL`). Zero Moss server env vars (`JARVIS_*_SECRET_KEY`,
    `DATABASE_URL`, etc.) enter the process.
  - **Network isolation & approval gate:** Landlock ABI V4 `ConnectTcp` matches port numbers only
    (not destination IPs) and does not restrict UDP/DNS, so Landlock alone cannot prevent network
    exfiltration. Therefore:
    - **With Linux namespaces (`CLONE_NEWUSER`, `CLONE_NEWNET`, `CLONE_NEWNS`):** Unprivileged
      creation of `CLONE_NEWNET` and `CLONE_NEWNS` runs inside `CLONE_NEWUSER`. Inside the sandbox,
      only a private loopback interface exists (zero external interfaces, blocking remote TCP on
      all ports — including the broker port — and all UDP/DNS). The helper and any child process it
      spawns (such as `curl` or Python subprocesses) reach the host broker through a tiny in-sandbox
      loopback shim forwarding over an inherited anonymous `socketpair` FD (no socket path on the
      host filesystem). Even with namespace isolation, `custom_connector_exec` asks unless the owner
      explicitly pinned that exact `script_sha256` in `approved_script_hashes` (any edit invalidates
      the pin).
    - **Without namespace isolation** (Linux hosts where AppArmor restricts unprivileged
      `CLONE_NEWUSER` without a helper profile, macOS, Windows): the helper connects to the host
      loopback broker (`127.0.0.1:0`), Moss makes **no** network-isolation claim, and
      `custom_connector_exec` **always** raises a mandatory approval card showing the script path,
      content/diff, and SHA-256 hash and warning that the script has direct network access. Once
      approved, any encoded-token replay by the agent stays bounded to the approved operations shown
      on the card and the run's lifetime (Known Limit 3).
  - Stdout/stderr are scrubbed for `moss_surr_*` tokens and active patterns before returning to the
    agent or chat. Large output follows the same 2 MiB warning, attached file, and 16 MiB memory
    limit as responses (§4.3).
- **Searchable across conversations:**
  - A new migration in `packages/memory/sql/` widens both `memory_chunks_source_kind_check` (last
    set by `packages/memory/sql/0281_memory_screen_source_kind.sql:16-19`) and
    `memory_file_index_source_kind_check` (last set by
    `packages/memory/sql/0106_memory_notes_source_kind.sql:10-13`, intentionally untouched by `0281`)
    to admit `'custom_connector'`. Default chat recall stays pinned to `'vault'` so connector docs
    never pollute normal chat recall.
  - Saving `CONNECTOR.md` runs secret redaction and enqueues a metadata-only job
    (`{ ownerUserId, connectorId }`) that chunks and embeds `CONNECTOR.md` into `app.memory_chunks`
    with `source_kind = 'custom_connector'` (never indexing `scripts/`).
- **Agent tools (registered through `moss-tool-gateway`, owner-scoped):**
  - `custom_connector_list` / `custom_connector_search` / `custom_connector_read` (Read)
  - `custom_connector_propose_setup` (creates setup link and sealed-page card; never activates)
  - `custom_connector_propose_rule` (raises a card for Ask first or the service-wide rule,
    §4.5; never saves one)
  - `custom_connector_save_doc` / `custom_connector_save_script` (Write to `connectors/<slug>/`)
  - `custom_connector_call` (host-executed structured HTTP/MCP request through broker) and
    `custom_connector_exec` (confined helper execution described above).

### 4.5 Owner Permission Rules

The 2026-10-29 action rules are the default, as changed by the 2026-12-22 ruling below. The owner can
change what asks and when (ruled 2026-12-21, §9 Q7). How the rules work below is **proposed**.

**Deletes and sends (ruled 2026-12-22, §9 Q9):** Both ask by default, also with YOLO or "never ask on
this service again" on. The owner can turn that asking off in settings.

| Rule                                          | Effect                                                                                  | How the owner sets it                                                   |
| --------------------------------------------- | --------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| Ask first, on one action or the whole service | Actions that would run now ask                                                          | Custom Connectors settings, or by asking in chat and approving the card |
| Run without asking, on one action             | One `Guarded change`, `Sends something out`, or `Deletes something` action runs         | Custom Connectors settings only                                         |
| Never ask on this service again               | `Guarded change` actions on that connector run. Sends, deletes, and `Unknown` still ask | Approval card **and** the owner's password, both required               |

| Send or delete                          | YOLO off, clean chat | YOLO off, chat holds outside content | YOLO on |
| --------------------------------------- | -------------------- | ------------------------------------ | ------- |
| Default                                 | Asks                 | Asks                                 | Asks    |
| Owner turned asking off for that action | Runs                 | Asks (working default, §9)           | Runs    |

- **What the wide rule still does:** `Looks something up` and `Changes something` already run, so the
  wide rule now changes `Guarded change` actions only. The card says so before the owner approves it.
- **Turning asking off for a send or delete:** Only the owner's own settings screen can do it. The
  route is blocked from `app.callAction` and agent browser tools, and no agent tool can propose it.
  The per-action switch reuses the existing `Run without asking` mark. It is this spec's working
  default for the ruled setting (§9, Not settled).
- **Starting a rule in chat:** The owner can ask in chat. `custom_connector_propose_rule` then raises
  the card. It can propose only Ask first and the service-wide rule.
  Only the owner's approval saves a rule. Moss can never approve the card or fill in the
  password.
- **Password entry:**
  - The host draws the password field. The password never enters chat text, model input, tool
    arguments, logs, or job payloads.
  - The host checks the signed-in owner's own password. Sign-in already has the check
    (`verify_password` in `rust-spike/portability/src/password.rs:42`, called from
    `rust-spike/safety-core/src/auth.rs`, **read in code** 2026-12-22). A re-check for a signed-in
    owner is **searched, not found** there and must be built.
  - A wrong or missing password changes nothing, and repeated wrong attempts are limited.
- **Route:** The route that saves the rule is blocked from `app.callAction` and from agent browser
  tools, like the sealed setup routes (§4.2).
- **Reach:** The rule covers one connector and one owner. Deleting the connector deletes the rule.
- **Narrowing:** Turning the rule off, or adding Ask first, needs no password. Ask first on one
  action beats the wide rule.
- **Limits kept:** `Unknown` always asks, as in the 2026-10-29 rules. A tainted chat still asks while
  YOLO is off, until Ben rules otherwise (§9, Not settled).

---

## 5. Threat Model & Verification Matrix

Per `docs/DEVELOPMENT_STANDARDS.md` → _Claims About Security Properties_, every guard below must
have a test observed **failing** when the guard is removed.

| Leak / Attack Vector                                                                                           | Guard                                                                                                                                                                                                                                                                                                                                                                                                                            | Negative-Control Test (Must Fail Without Guard)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| -------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Helper script reads server env, keystore, DB, or another user's files                                          | `custom_connector_exec` runs under sibling per-account `moss-confine` with `env_clear()` and minimal allowlist                                                                                                                                                                                                                                                                                                                   | Helper script dumps `env` and tries to open the keystore folder, server data folder, and User B's workspace; finds zero server env vars and gets permission denied on Linux                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Agent steals surrogate token from helper's `/proc/<pid>/environ`                                               | Helper runs in a **sibling** Landlock domain (spawned by host outside the agent's domain)                                                                                                                                                                                                                                                                                                                                        | Confined agent attempts to read `/proc/<helper_pid>/environ` while helper runs; refused with `EACCES`/`EPERM` (observed succeeding when sibling Landlock domain is removed)                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Prompt-injected helper script exfiltrates broker data directly to attacker host                                | Linux `CLONE_NEWUSER` + `CLONE_NEWNET` + `CLONE_NEWNS` (loopback-only netns + inherited anonymous `socketpair` FD to broker) and mandatory script-hash approval card (always mandatory without namespace isolation)                                                                                                                                                                                                              | Inside netns, helper (and a child process like `curl`) succeeds through the inherited `socketpair` shim while (1) TCP to non-broker port, (2) TCP to non-loopback address on the **same** port as the broker, and (3) UDP/DNS packet to a test UDP listener all fail (observed succeeding with netns removed). Without approval/pin, `custom_connector_exec` refuses                                                                                                                                                                                                                                                    |
| Helper prints encoded surrogate token to stdout for agent to replay                                            | Inherited anonymous `socketpair` FD has no host filesystem path, and sibling Landlock domain blocks `/proc/<helper_pid>/fd` (loopback fallback bounds damage to grant's approved operations and TTL)                                                                                                                                                                                                                             | Agent reads base64-encoded surrogate from helper stdout and attempts to reach `/proc/<helper_pid>/fd` or replay the token against the host loopback broker; `/proc/<pid>/fd` returns `EACCES`/`EPERM` and host loopback refuses an inherited-FD-bound grant (observed succeeding when FD binding is removed)                                                                                                                                                                                                                                                                                                            |
| Secret sent to unregistered host or via 302 redirect                                                           | Broker binds surrogate to one `connector_id`; checks every hop against owner-confirmed `allowed_hosts`; `Policy::none()`; refuses redirected writes                                                                                                                                                                                                                                                                              | Helper sends surrogate to `attacker.test` directly and via 302 from approved host; sentinel secret never reaches `attacker.test`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| SSRF / DNS rebinding to loopback or cloud metadata                                                             | Single DNS resolution per hop pinned via `resolve_to_addrs`; private IPs blocked unless `allow_private`; `169.254.169.254` / link-local always blocked                                                                                                                                                                                                                                                                           | Fake resolver flips `api.test` to `127.0.0.1` and `169.254.169.254`; broker refuses both without opening secret                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Upstream echoes secret in body, JSON escape, base64, URL-encoding, SSE, or headers                             | Response header allowlist and value-aware scrubber (raw, base64, URL-encoded, Basic, JSON-decoded, SSE sliding window) refuses echoed response                                                                                                                                                                                                                                                                                   | Stand-in upstream echoes sentinel in each encoding and header; broker returns `502` and agent never receives sentinel                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Agent widens hosts or activates its own setup session                                                          | `allowed_hosts`/`credential_placement` mutated only by authenticated owner routes blocked from `app.callAction`; agent tools cannot write them                                                                                                                                                                                                                                                                                   | Agent attempting `app.callAction` or tool call to modify `allowed_hosts` / seal secret is refused                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| Secret or surrogate leaks into `argv`, chat, logs, `CONNECTOR.md`, embeddings, or data export                  | Env-only surrogate injection; `safety-core/redact.rs`, `chat_steps.rs`, and `agents/redact.rs` scrub `moss_surr_*` and active tokens; fixed-phrase logs; `rust-spike/host-jobs/src/export_sql.rs` omits `encrypted_credential`; `keystore::custody::find_plaintext` scan                                                                                                                                                         | End-to-end sentinel run scans `/proc/<pid>/cmdline` (or launched argv), logs, Postgres chat/memory rows, workspace files, and data export archive (following `rust-spike/host-jobs/tests/export.rs:468`); zero occurrences                                                                                                                                                                                                                                                                                                                                                                                              |
| Cross-user or admin access                                                                                     | `FORCE ROW LEVEL SECURITY` (`owner-only`) on all three tables (including `custom_connector_events`); broker re-opens `DataContext` per request; `VaultContext` per actor                                                                                                                                                                                                                                                         | User B and Admin query/seal/invoke User A's connector, setup session, and event log; all return 404/403 or empty                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| Prompt injection triggers unapproved REST/MCP action, bypasses YOLO `DELETE` card, or widens an approved write | Broker marks thread `OutsideSource::ConnectedService`; `ToolHost::resolve` maps per-call `Unknown` to `Risk::Destructive`, sends and deletes to `force_confirm = true` unless the owner turned asking off, and owner `Ask first` to `confirm_override = true`; `ReadOnly` rejects mutations & unapproved MCP `tools/call`; `ActionGrant` binds to exact `(method, path)` or `(mcp_tool, deciding_args)` and `remaining_uses = 1` | (1) Tainted `ReadOnly` grant attempts REST `DELETE` or MCP `tools/call` for a mutating/unknown tool → `403`. (2) Under YOLO + taint, `custom_connector_call` with `DELETE /api/items/1` and a `Sends something out` call each show a card, and still do with the service-wide rule on (each observed running unasked when the per-call `ToolHost::resolve` mapping is removed). With asking turned off in settings for that one action, the same call runs and a second delete still asks. (3) Owner approves `DELETE /api/items/1`; caller/script tries `DELETE /api/items/2` or replays `DELETE /api/items/1` → `403` |
| Agent gives itself "never ask on this service again"                                                           | The wide rule needs a host-drawn card plus the owner's password; its save route is blocked from `app.callAction` and agent browser tools; no agent tool can write `owner_permission_rules` or a `Run without asking` mark (`custom_connector_propose_rule` only raises the card)                                                                                                                                                 | Agent calls the save route through `app.callAction` and through a tool; the owner approves with a wrong password and with none. All four are refused and the next `Guarded change` still asks (observed running unasked when the password check is removed). Agent calls the route that turns asking off for a delete; it is refused and the next delete still asks (observed running unasked when the route block is removed). A sentinel password never appears in chat rows, logs, tool arguments, or job payloads                                                                                                   |
| Secret echo or cross-user read through a spilled response file                                                 | Echo detector runs on each chunk before it is written; partial file deleted on detection; file written through `VaultContext` for its owner only                                                                                                                                                                                                                                                                                 | Stand-in upstream returns a 20 MiB body with the sentinel past the 16 MiB mark and across a chunk boundary; response refused, no file left, and a recording file writer never received the whole sentinel (observed receiving it when the check runs after the write). User B cannot open User A's file                                                                                                                                                                                                                                                                                                                 |

### Known Limits (Stated Honestly)

1. **Adversarial upstream encoding:** If an owner-approved host deliberately transforms a secret
   (e.g. hex-encodes, reverses, or drips 1 byte per response), value-based scrubbing cannot catch
   it. Owner confirmation of `allowed_hosts` is the primary confidentiality boundary; scrubbing is
   defense-in-depth against accidental echoes.
2. **Non-Linux host confinement (macOS and Windows) and Linux without netns:** Per
   `rust-spike/agents/src/confine.rs:10-16,101-114` (**read in code**), OS-level confinement is
   enforced on Linux only today, and even on Linux `confine.rs:98` leaves the session bus reachable
   and unprivileged user namespaces may be restricted by AppArmor. On macOS and Windows, an agent or
   helper script runs as the same OS user as the Moss server and **can read** same-user files
   (including any headless key file on disk, the runner's secret file, and the server's data folder),
   inspect same-user processes' environments (including active surrogate tokens), and open direct
   outbound network connections. Surrogate isolation there is defense-in-depth against accidental
   leakage rather than a hostile-script kernel boundary until platform sandboxing (Seatbelt /
   AppContainer) or separate OS harness accounts ship.
3. **Encoded surrogate echo in loopback-TCP mode:** When a helper runs over host loopback TCP
   instead of an inherited anonymous `socketpair` FD inside a private namespace, an agent-authored
   script could print the surrogate token base64-encoded so raw `moss_surr_` stdout scrubbing misses
   it, allowing the agent to reuse that token until the grant ends; damage stays bounded to that
   grant's approved operations and TTL.
4. **LLM action sorting & remote semantics:** Under Ben's 2026-10-29 rulings, Moss's action sorter
   classifies tools/operations into `Changes something` vs asking kinds (`Guarded change`,
   `Sends something out`, `Deletes something`, `Unknown`) with raise-only code guards. A
   misdescribed remote tool without a destructive hint could be sorted as `Changes something` and
   run without asking when untainted or under YOLO, so the delete and send rule is only as good as the
   sorting, and Moss cannot verify remote server side effects on endpoints
   declared read-only. Tainting (`OutsideSource::ConnectedService`) and per-action owner overrides
   mitigate this.
5. **Stdio MCP servers:** A local stdio MCP binary that opens its own outbound TLS socket cannot
   receive a surrogate token unless it supports a configurable base URL pointing at Moss's broker.
   Arbitrary stdio MCP binaries are therefore **not** covered by the surrogate-token claim and
   are out of scope for v1 (§9, Q5).

---

## 6. App Map Truthfulness Plan

This PR is **design-only** (zero product code or UI shipped), so it makes **no** edits to
`packages/shared/src/app-map-*.ts`, `modules/connectors/moss.module.json`, or
`tests/unit/app-map-integrity.test.ts`. When implementation PRs ship user-facing surfaces, each PR
must update the app map in the **same PR** (per `CLAUDE.md` and `AGENTS.md:20-22`):

- **Ownership split (reconciling with existing `/settings/connections`):**
  - First-party bundled connectors (Gmail, Google Calendar, Outlook, IMAP) remain owned by the
    `connectors` Wasm module, which declares `/settings/connections` in
    `modules/connectors/moss.module.json` (verified at `shell/app/src/source_pack.rs:630-645` and
    `shell/contract/src/settings.rs:405`).
  - Agent-authored custom connectors (and unified MCP integrations) are a **core Rust host surface**
    at `/settings/custom-connectors` and sealed `/settings/custom-connectors/setup/{id}` (so they
    stay available even if the `connectors` module is disabled, and never collide with
    `/settings/connections`). `/settings/connections` links to this screen. The PR that adds the link must update `modules/connectors/moss.module.json`'s `settings` and
    `features` metadata in the same PR.
- **Phase 3 PR (Sealed setup page & Custom Connectors settings pane):**
  - Add `rust-custom-connectors` (`/settings/custom-connectors`, scope `user`) and
    `rust-custom-connector-setup` (`/settings/custom-connectors/setup/{id}`, scope `user`) to
    `packages/shared/src/app-map-rust-settings.ts` (and `RUST_APP_SCREENS` via `app-map-core.ts`).
  - Add both routes to the expected Rust route list in `tests/unit/app-map-integrity.test.ts`
    (`"builds a separate Rust map"`), and run `pnpm vitest run tests/unit/app-map-integrity.test.ts`.
  - Describe the owner's permission rules and the password step in the `rust-custom-connectors`
    feature.
  - Declare feature `rust-custom-connectors`, error codes (`custom_connector_needs_reauth`,
    `custom_connector_host_blocked`, `custom_connector_approval_required`,
    `custom_connector_setup_expired`, `custom_connector_secret_echo_blocked`), and their
    remediations in `packages/shared/src/app-map-core.ts`.
  - Update `rust-data-export` description in `app-map-core.ts` once custom connector metadata/docs
    are added to `rust-spike/host-jobs/src/export_sql.rs` (explicitly noting credentials are omitted).
- **Phase 4 PR (OAuth 2.0 + DCR):**
  - Add `custom_connector_dcr_failed` error & fallback remediation to `app-map-core.ts`.
- **Phase 5b PR (Searchable `CONNECTOR.md` & MCP unification):**
  - Update `rust-custom-connectors` feature description to cover cross-conversation search,
    confined helper scripts, MCP broker routing, and the owner's vault search and file view.

---

## 7. Phased Build & Verification Plan

| Phase                                                              | Deliverables                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Verification Gate                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **0a. Spec Approval**                                              | **Accepted by Ben on 2026-12-22.** Remaining: open GitHub tracking issue(s) on project 2.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Approved spec committed in `docs/superpowers/specs/`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| **0b. UI Design Gate**                                             | Front-end design discussion with Ben producing agreed mockups using `@moss/ui` / `jds-*` primitives (including empty, loading, LAN-warning, and `needs_reauth` states) for the sealed setup page, `/settings/custom-connectors`, permission rules, the per-action switch that turns asking off for a delete or a send, the "never ask again" card with its password field, connector vault search and file view, attached large responses, and chat cards.                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Agreed mockups committed in `docs/superpowers/specs/` before any product code.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| **1. Schema, Sealed Store & Egress Engine**                        | SQL in `packages/integrations/sql/` for `app.custom_connectors`, `app.custom_connector_setup_sessions`, and `app.custom_connector_events` (`FORCE RLS`, `owner-only`); `SecretCipher::connectors` persistence; shared safe-egress engine (`rust-spike/connector-broker/`) supporting DNS pinning, `Policy::none()`, 3-hop redirect cap, custom ports, explicit opt-in LAN hosts, and unconditional metadata-IP blocks; extend `rust-spike/tools/check-safety-rules.sh` (folder scan and Rule 3 narrow `expose_secret` allowlist).                                                                                                                                                                                                                                                                                                                                                                                         | Unit + Postgres RLS tests (owner vs other user vs admin across all 3 tables); negative-control SSRF, DNS-rebinding, redirect, and DB-plaintext tests observed failing with guards removed.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| **2. Surrogate Broker & Redaction**                                | Surrogate broker (inherited anonymous `socketpair` FD transport for namespace-confined helpers plus loopback Axum listener; `moss_surr_*` env-only grants, 2026-10-29 action-kind resolver wired through `ToolHost::resolve` + YOLO + single-use `ActionGrant` enforcement, header allowlist, streaming + value-aware/SSE echo scrubbing, 2 MiB warning with an attached file, 16 MiB in-memory limit per read, `owner_permission_rules` lookup, `OutsideSource::ConnectedService` tainting); extend `safety-core/src/redact.rs`, `agents/src/redact.rs`, and `chat_steps.rs` for `moss_surr_*` and active-token scrubbing.                                                                                                                                                                                                                                                                                               | End-to-end sentinel leak suite across broker, logs, chat steps, streamed text, argv, MCP `tools/call` gating, card negative controls for a delete and a send under YOLO, under taint, and under the service-wide rule, single-use write-target mismatch, and a large-response test (3 MiB warns and attaches; 20 MiB attaches in full while memory held for the read stays under 16 MiB) — every guard verified by negative control.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| **3. Sealed UI & `/settings/custom-connectors`**                   | Owner-only sealed setup page (API key, Bearer, Basic, host-allowlist & LAN confirmation, Save & Test), `/settings/custom-connectors` management UI (view, edit hosts, per-action overrides, service-wide permission rules, `custom_connector_propose_rule` and the "never ask again" card with password check (§4.5), pinned script hashes, rotate, disable, delete, owner-only activity log), chat-block on all sealed/management routes, `rust-spike/host-jobs/src/export_sql.rs` metadata-only export (`hasCredential`), and App Map updates in the same PR.                                                                                                                                                                                                                                                                                                                                                           | Live-path UI proof on a real dev instance (owner signup → propose → sealed entry → verified masked/cleared DOM → broker call → "never ask again" refused on a wrong password and saved on the right one → a send and a delete each still ask → asking turned off for one delete in settings, which then runs → rotate/delete → `tests/export.rs`-style export scan); `app-map-integrity.test.ts`, `check:design-tokens`, `check:ui-classes`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| **4. OAuth 2.0 (PKCE + DCR) & Refresh**                            | Host-side RFC 9728 / 8414 discovery and RFC 7591 DCR via SSRF-guarded egress; owner-browser auth flow with callback + loopback paste-back fallback; locked transparent token refresh (`credential_lock` pattern); `needs_reauth` detection and sealed recovery; App Map update for `custom_connector_dcr_failed`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Local OAuth 2.0 + DCR stand-in server proving discovery, DCR, PKCE, token exchange, concurrent refresh, and `invalid_grant` → `needs_reauth` recovery with zero token leakage.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| **5a. Legacy Integrations Re-Encryption**                          | _(Required: custom connectors share one store with `app.integration_connections`, §9 Q1.)_ Idempotent **Rust startup** migration (not SQL, because it requires both ciphers) re-sealing existing rows from `SecretCipher::integrations` (`JARVIS_INTEGRATIONS_SECRET_KEY`) to `SecretCipher::connectors` (`connector-key` in keystore custody): (1) installs with zero legacy rows are a clean no-op regardless of env; (2) non-prod installs with legacy rows sealed under the dev default (`safety-core/src/secret.rs:150`) open with the dev-default keyring and re-seal; (3) prod installs with `JARVIS_INTEGRATIONS_SECRET_KEY` open and re-seal; (4) any row whose legacy key is missing/unopenable transitions to `status = 'needs_reauth'` (never crashing startup or dropping metadata). Retiring `JARVIS_INTEGRATIONS_SECRET_KEY` updates dev and prod deployment configs in the **same PR** (per `CLAUDE.md`). | Fixture tests covering all 4 migration cases (empty install, non-prod dev-default key, prod valid key, missing/wrong key → `needs_reauth`) without breaking startup.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| **5b. `CONNECTOR.md`, Confined Scripts, Search & MCP Unification** | `packages/memory/sql/` migration widening `source_kind` CHECK on both `app.memory_chunks` (`0281:16-19`) and `app.memory_file_index` (`0106:10-13`) to admit `'custom_connector'`; `VaultContext` storage at `connectors/<slug>/` bridged into agent `work/connectors/`; owner search and read-only file view of the vault on `/settings/custom-connectors`; `custom_connector_*` tools (`propose_setup`, `list`, `search`, `read`, `save_doc`, `save_script`, `call`, `exec` in sibling `moss-confine` with `env_clear()` and `CLONE_NEWUSER`/`CLONE_NEWNET`/`CLONE_NEWNS` + inherited `socketpair` FD bridge or mandatory approval card); metadata-only job indexing `CONNECTOR.md`; route `rust-spike/integrations/host/` MCP discovery & calls through the shared broker (preserving Ben's 2026-10-29 action-based asking, as changed by the 2026-12-22 delete and send ruling, §9 Q9); App Map update.               | Live-path proof against one REST API stand-in and one OAuth/DCR Streamable HTTP MCP stand-in (including a Home Assistant-style `Changes something` non-asking action): Conversation 1 authors `CONNECTOR.md` + script → owner seals creds → read + auto/approved actions succeed → fresh Conversation 2 discovers & reuses connector; negative-control tests for confined-script env/fs escape, sibling `/proc/<pid>/environ` and `/proc/<pid>/fd` read refusal, child-process (`curl`) broker access inside netns, netns TCP (other-port & same-port-remote) + UDP block, inherited-FD token replay refusal, unpinned script refusal, and notes sync never picking up `connectors/`; the owner searches and opens `CONNECTOR.md` in Settings while User B and an admin find nothing; `app-map-integrity.test.ts`, `check:design-tokens`, `check:ui-classes`; an existing integration's send and delete each still ask under YOLO (observed running unasked with the mapping removed); zero sentinels in workspace, embeddings, chat DB, logs, or argv. |

---

## 8. Alternatives Considered

- **Transparent `HTTPS_PROXY` MITM proxy:** Rejected. Requires generating a local CA and configuring
  trust stores across Python, Node, curl, Go, and Rust runtimes, breaks certificate pinning, and
  intercepts unrelated traffic. Explicit broker endpoints (inherited `socketpair` FD / loopback `/c/<slug>/...`)
  work out of the box with every HTTP/MCP client using standard base-URL configuration (matching
  `runner_relay.rs`).
- **Passing real credentials to helper scripts via env (like `herdr-secret run`):** Rejected for
  custom connectors. Any prompt-injected helper script or command running in the agent could print,
  exfiltrate to an attacker host, or encode the real secret. Swapping a surrogate token in the host
  broker keeps real credentials out of the agent process entirely.
- **Requiring Wasm module compilation for every new integration:** Rejected. Too slow and rigid for
  personal APIs, homelab services, and ad-hoc MCP servers. First-party bundled modules remain for
  deep domain sync (mail, calendar, finance), while agent-authored connectors handle the long tail.

---

## 9. Decisions (resolved 2026-12-21 and 2026-12-22)

Ben settled the eight questions on 2026-12-21, and item 9 on 2026-12-22:

1. **Q1 — One store and one screen:** Custom connectors and existing integrations **share one store
   and one broker**. Both appear at `/settings/custom-connectors`, linked from
   `/settings/connections`.
2. **Q2 — LAN services:** Plain `http://` and custom ports are **allowed for LAN and private hosts**
   when the owner opts in, with a warning badge. Internet hosts need HTTPS. Cloud metadata addresses
   stay blocked.
3. **Q3 — OAuth sign-in:** Moss uses its **own HTTPS callback** when reachable. Localhost
   paste-back is the fallback, including for providers that require a localhost redirect.
4. **Q4 — Helper scripts:** Single calls run on the Moss host. Multi-step scripts run in a **locked
   Linux sandbox** whose only network path goes through Moss. Without the sandbox, Moss shows a
   warning and an approval card.
5. **Q5 — Local stdio MCP servers:** **Out of scope for v1.** V1 covers REST APIs and HTTP MCP.
6. **Q6 — File location:** `CONNECTOR.md` and scripts live in each account's **private connector
   vault**, outside synced Notes and Obsidian folders. The owner can search and read it in Settings.
7. **Q7 — Asking:**
   - The **2026-10-29 rules** apply, as changed by item 9, and the owner can define their own permission
     rules on top.
   - "Never ask on this service again" needs an **approval card and the owner's password**.
8. **Q8 — Large responses:** Large inbound output goes to an **attached `.md` or data file**. Moss
   warns at 2 MiB and holds at most 16 MiB of one read in memory. The attached file and
   Moss's own replies have no size limit.
9. **Q9 — Deletes and sends:** They **ask by default**, including with YOLO or "never ask on this
   service again" on. Users can turn that asking off in settings. This settles two items that were
   open here: deletes under "never ask again", and sends that run without a card.

These follow from the decisions above and are this spec's choices, not separate rulings:

- A response moves to an attached file at the same 2 MiB point where Moss warns.
- Script output follows the same size rules as responses.
- Only the service-wide rule needs the password. Per-action marks need none, as in the 2026-10-29
  rules.
- Narrowing a rule needs no password.
- A pinned script still asks again after any edit (§4.4).

### Not settled by the record

- **Shape of the setting that turns asking off.** The ruling says users can do it in settings. It does
  not say whether that is one switch per action, per service, or for all of Moss, or whether it needs
  the password. This spec uses one switch per action with no password, like the existing marks.
- **Tainted chats under "never ask again".** Every connector reply marks the chat as holding outside
  content, so later changes in that chat still ask when YOLO is off. The record does not say whether
  the wide rule, or asking turned off for one action, should lift that. This spec keeps the card. Moss's
  built-in switched tools are looser today. With asking off, they ask in such a chat only when Moss
  chose the recipient (`approvals.rs:200-206`).
- **Accounts with no password.** The record does not name another way to confirm the owner. Until
  ruled, those accounts cannot turn the wide rule on.
- **Attached files.** The record does not say where they are kept, for how long, or how much disk
  they may use.
