# Agent-authored custom connectors with surrogate-token vault

- **Status:** Draft for Ben's approval. No product code written. No implementation starts until Ben
  approves this spec (Phase 0a), resolves the open questions (§9), and approves the screen mockups
  (Phase 0b).
- **Task:** JS-734
- **Date:** 2026-12-21
- **Scope:** Rust Moss (`rust-spike/`), owning-package Postgres SQL (`packages/integrations/sql/` if
  unified per §9 Q1, or a new owning package's `sql/` directory, plus `packages/memory/sql/` for
  the `source_kind` constraint), shared app-map metadata (`packages/shared/`)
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

1. **First-party Wasm modules** (`modules/connectors/`) — compiled packages with statically
   declared host allowlists and credentials in `moss.module.json`. Adding a new service (Home
   Assistant, GitLab, Vast.ai, a self-hosted tool, or a niche API) requires authoring and shipping
   a Rust Wasm module.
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
  isolated sibling sandbox with a cleared environment and network confinement to the loopback
  broker (or explicit per-script approval), receiving only an ephemeral, action-bound surrogate
  token (never on `argv`, never in files, chat, or logs). The Rust broker swaps in the real secret
  **only** on approved requests to owner-confirmed hosts and scrubs echoed secrets from responses.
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
   in `/settings/connectors`) commits `allowed_hosts`, `allow_private`, and `credential_placement`.
   After approval, no agent tool can widen hosts or redirect where the secret is attached
   (**proposed**).
4. **Surrogate tokens are ephemeral, single-action-bound, confined, and never on `argv`.** Each
   broker grant is bound in memory to `(owner_user_id, connector_id, exact_scope, idle_ttl)` and
   revoked immediately on connector disable, secret rotation, deletion, or turn/session end. Helper
   scripts execute in a **sibling** per-account sandbox (`moss-confine` on Linux, separate from the
   agent's own Landlock domain, with `PR_SET_DUMPABLE=0`) and an explicitly cleared environment
   (`env_clear()`) carrying only `MOSS_CONNECTOR_BROKER_URL`, `MOSS_CONNECTOR_TOKEN`, and a minimal
   fixed allowlist — never inheriting the Moss server's environment and never receiving tokens via
   `argv` or files (**proposed**).
5. **Action-based asking aligned with Ben's 2026-10-29 rulings, no unasked arbitrary code/egress,
   and mandatory tainting.**
   - Connector responses are outside content (`OutsideSource::ConnectedService`), marking the chat
     thread tainted so Moss's existing taint rules (`rust-spike/agents/src/approvals.rs:178`) require
     confirmation for follow-on non-read actions when YOLO is off.
   - Per Ben's 2026-10-29 rulings (`2026-10-29-integration-scan-and-action-asking.md:10-14,64`),
     asking is decided by the **action kind** sorted automatically by Moss (code-first, raise-only,
     nobody hand-fills risk labels): **Looks something up** (read) and **Changes something** (e.g.
     Home Assistant lights/thermostat/locking) run without asking when untainted; **Guarded change**
     (unlocking/disarming/barriers), **Sends something out**, **Deletes something**, and **Unknown**
     ask first (with per-action owner overrides for Guarded/Sends/Changes, never lowering Deletes or
     Unknown). Each asking approval mints a **single-use** broker grant bound to the exact
     `(method, path)` or `(mcp_tool, deciding_args)` (**proposed**).
   - **No unasked script execution with open network:** Because Linux Landlock ABI V3 confines files
     only (`rust-spike/agents/src/confine.rs:134`) and `Bash` always asks
     (`rust-spike/agents/src/policy.rs:70`), `custom_connector_exec` either (a) restricts helper
     egress to the loopback broker port only (Landlock ABI V4 TCP-connect or isolated network
     namespace) **and** asks unless the owner has approved that exact script SHA-256 digest, or (b)
     always asks with the script diff/hash on the approval card when kernel network confinement is
     unavailable (**proposed**).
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

| Seam                                       | Verified Location                                                                                                                                                                                                                      | What It Already Gives                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Gaps for Custom Connectors                                                                                                                                                                                                                                                                                                                                |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Vault confinement**                      | `rust-spike/vault/src/lib.rs:15-17,82-360`, `allowed_roots.rs:6-55`, `module_files.rs:8`                                                                                                                                               | `VaultContext::for_access` confines I/O to `<vaults>/<actor_id>`, blocks `..`/symlinks (`O_NOFOLLOW`), enforces `0700`/`0600` atomic temp-rename writes, blocks plain `Root` handles from entering vaults.                                                                                                                                                                                                                                                                                                                                                        | Known TOCTOU gap noted at `lib.rs:15-17` (`openat2`/`RESOLVE_BENEATH` planned); no dedicated `connectors/<slug>/` layout or agent-workspace bridge yet (**searched, not found**).                                                                                                                                                                         |
| **Keystore & key custody**                 | `rust-spike/keystore/src/custody.rs:79,307,610,745`, `database_secrets.rs:6-15`, `store.rs:72`                                                                                                                                         | OS keychain / headless key-file custody with 24-word recovery wrapping `connector-key` and `ai-key`; `find_plaintext` recursively scans files for leaked raw & URL-decoded secret bytes.                                                                                                                                                                                                                                                                                                                                                                          | `database_secrets.rs:6-15` includes `connector-key` and `ai-key`, **not** an integrations key. `shell/app/src/integrations.rs:86-97` reads `JARVIS_INTEGRATIONS_SECRET_KEY` from `std::env` instead of keystore custody. Using `SecretCipher::connectors` avoids this gap (and unifying requires Rust startup re-encryption of legacy rows, §7 Phase 5a). |
| **Secret & cipher primitives**             | `rust-spike/safety-core/src/secret.rs:18,64-66,70,122,150`, `rust-spike/tools/check-safety-rules.sh:1-68`                                                                                                                              | `Secret` (zeroized on drop, compile-time `assert_not_impl_any!` blocking `Debug`/`Display`/`Serialize`/`Clone`), `SecretFields`, `SecretCipher::connectors` (`:122`), `SecretCipher::integrations` (`:150`). `rust-spike/tools/check-safety-rules.sh` enforces no raw `std::fs`, allowlisted `expose_secret`, and redacting logging.                                                                                                                                                                                                                              | `rust-spike/tools/check-safety-rules.sh` currently scans only `safety-core/src` and `tasks/src`, and Rule 3 allowlists exact files; the new broker crate must be added to both the folder scan and Rule 3's narrow allowlist.                                                                                                                             |
| **Log & text redaction**                   | `rust-spike/safety-core/src/redact.rs:7-205`, `http.rs:37,73`, `server_log.rs:59-82`; `agents/src/redact.rs:4`; `shell/app/src/chat_steps.rs:449-500`                                                                                  | Marker-based JSON/text/query redaction (`password`, `token`, `apikey`, `bearer`, URL userinfo); request logger drops query strings; `chat_steps.rs` (`clean_step_text:449`, `clean_streamed_text:468`, `redact_pem_blocks:474`, `redact_known_credentials:489`) adds PEM & provider-prefix regex redaction (`sk-`, `ghp_`, JWTs).                                                                                                                                                                                                                                 | `safety-core/src/redact.rs` has **no value-based scrubbing** (an unlabelled secret echoed in free text passes through) and does not recognize a `moss_surr_` surrogate prefix (**read in code**).                                                                                                                                                         |
| **Module-host credential broker & egress** | `rust-spike/module-host/src/credentials.rs:16,181,258,369,435`, `manifest.rs:272`, `network.rs:15,40-125`, `public_web.rs:21,573`, `services.rs:139,233,258`, `chat_services.rs:172`                                                   | Per-`(module, actor, name)` file lock (`credential_lock:139`), `Attachment` (`manifest.rs:272`, Header/Basic/Body/Fields), OAuth `exchange` (`:258`) and `token_swap` (`:181`), DNS resolution + `resolve_to_addrs` pinning (`network.rs:88`), `no_proxy()`, `Policy::none()` redirect re-checking (refusing redirected writes at `network.rs:116-121`), `public_destination` (blocking private ranges + 6to4 `2002::/16`), and `sanitize_with` (`:435`, value + base64 + Basic-auth scrubbing).                                                                  | Statically tied to `moss.module.json` Wasm manifests; `network.rs:58-63` hardcodes `https` on port `443` only (blocks self-hosted LAN/custom-port services like Home Assistant `:8123`); 1 MiB buffered response cap (no SSE streaming for MCP); no OAuth Authorization Code + PKCE + RFC 7591 DCR (**read in code**).                                    |
| **Existing loopback surrogate relay**      | `rust-spike/shell/app/src/runner_relay.rs:30-355`; `agents/src/credential.rs:10,64`                                                                                                                                                    | **Direct precedent:** Axum loopback listener (`127.0.0.1:0`) issues an ephemeral `Uuid` surrogate bearer via env var (`ANTHROPIC_AUTH_TOKEN`/`MOSS_AI_KEY`), checks idle expiry & path/model rules, opens sealed DB row under `DataContext` (RLS), injects real `Authorization` header with `set_sensitive(true)`, logs only fixed phrases (`call_failure_reason`), and rejects echoed secrets (`echoes()` checks raw, JSON-escaped, and SSE `data:` payloads). `agents/src/credential.rs::scrub` (`:64`) wipes leaked values before agent replies reach the app. | Hardcoded to 3 LLM endpoints, JSON-only bodies, 4 MiB buffered replies, single bearer format; `transmit()` does not run DNS pinning/SSRF checks (`valid_endpoint_url` only) and `echoes()` does not check base64 or URL-encoded forms (**read in code**).                                                                                                 |
| **Existing MCP integrations**              | `rust-spike/integrations/host/src/mcp.rs:10-172`, `routes.rs:46-559`, `store.rs:24,131`; `shell/app/src/integrations.rs:78`; `packages/integrations/sql/0207_integration_connections.sql`                                              | Owner-scoped `app.integration_connections` table, Streamable HTTP MCP discovery (`initialize`, `tools/list`, JSON + SSE parsing), LLM risk-sorting (`moss-integrations`), bearer/header/query placement.                                                                                                                                                                                                                                                                                                                                                          | `McpDiscoverer` uses plain `reqwest::Client` with **no** `no_proxy()`, **no** DNS pinning/SSRF check, **no** response size limit (`response.text()`), **no** OAuth/DCR, **no** surrogate broker, and `openapi` returns an unimplemented error (**read in code**).                                                                                         |
| **Agent confinement, approvals & taint**   | `rust-spike/agents/src/confine.rs:21,33,91,134`, `runner.rs:58`, `policy.rs:51,70`, `approvals.rs:178`, `gateway.rs:1-250`; `shell/app/src/chat_approvals.rs:18,59`, `chat_provenance.rs:26,53`                                        | Linux Landlock (ABI V3, files only) confines each account's agent to `AccountFolders::work`; `Bash` always asks; `moss-tool-gateway` routes Moss tools through `approvals::route` and per-turn `Book`; `PgProvenance` marks threads tainted with `OutsideSource::ConnectedService`.                                                                                                                                                                                                                                                                               | Landlock ABI V3 has **no network rules** (`confine.rs:134`) and `/proc` is readable (`confine.rs:33`); macOS/Windows confinement is not enforced yet (`confine.rs:10-16,101-114`); no custom-connector tool family or broker-enforced single-action grant yet (**read in code**).                                                                         |
| **Memory indexing & data export**          | `rust-spike/module-host/src/memory_vault.rs:19-21`, `memory_search.rs:20-85`; `packages/memory/sql/0281_memory_screen_source_kind.sql:16-19`; `rust-spike/host-jobs/src/export_sql.rs:190`; `rust-spike/host-jobs/tests/export.rs:468` | Owner-scoped `app.memory_chunks` pgvector search; `export_sql.rs:190` projects `encrypted_credential IS NOT NULL AS "hasCredential"`; `tests/export.rs:468` verifies negative-control export leak detection.                                                                                                                                                                                                                                                                                                                                                      | `memory_chunks_source_kind_check` (and `memory_file_index`) allows only `'vault'`, `'connector'`, `'chat'`, `'notes'`, `'screen'` (**read in code**) — requires a `packages/memory/sql/` migration to admit `'custom_connector'`.                                                                                                                         |

---

## 4. Architecture

A custom connector has two halves separated by a hard host boundary:

```text
  Owner Browser (HTTPS + session cookie)           Agent Process (Landlock)   Sibling Helper Sandbox
         │                                                │                   (Landlock + net-confined
         │  Sealed page: /settings/connectors/setup/<id>  │                    + env_clear + dumpable=0)
         │  (confirm hosts, enter secret / OAuth PKCE)    │                            │
         ▼                                                ▼                            │ MOSS_CONNECTOR_TOKEN
  ┌────────────────────────────────────────────────────────────────────────────────────▼──────┐
  │ Moss Rust Server (owner-scoped DataContext + RLS)                                         │
  │                                                                                           │
  │  • Custom Connector Store (app.custom_connectors, SecretCipher::connectors)               │
  │  • Setup & OAuth/DCR Controller (RFC 9728 / 8414 / 7591 + PKCE, host-side only)           │
  │  • Action Sorter & Approval/Taint Gate (2026-10-29 action kinds + OutsideSource)          │
  │  • Surrogate-Token Broker (127.0.0.1:0, generalizing runner_relay.rs + network.rs)        │
  │      - Verifies grant (owner, connector, exact action/call scope, single-use/TTL)         │
  │      - DNS-pinned, SSRF-guarded egress (no_proxy, Policy::none, metadata IPs blocked)     │
  │      - Opens SecretCipher under RLS, refreshes OAuth token under lock, injects secret     │
  │      - Filters response headers + scrubs echoed secrets (raw/base64/URL/JSON/SSE)         │
  │  • Vault Workspace & Indexer (VaultContext: connectors/<slug>/CONNECTOR.md + scripts/)    │
  └───────────────────────────────────────────────────────────────────────────────────────────┘
```

### 4.1 Data Model (Postgres, `FORCE ROW LEVEL SECURITY`, `owner-only`)

New SQL files live in the owning package's `sql/` folder — `packages/integrations/sql/` (next to
`0207_integration_connections.sql`) if unified per §9 Q1, or a new owning package's `sql/` folder
if kept separate — never in `infra/postgres/migrations/` (per `CLAUDE.md`) and never editing applied
migrations. The `source_kind` constraint update lives in `packages/memory/sql/` (§4.4):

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
     (per-action overrides following `2026-10-29-integration-scan-and-action-asking.md` §1.2),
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
     `host_blocked`, `secret_echo_blocked`), `connector_id`, and timestamp — never secrets, headers,
     or request/response bodies. Kept separate from `app.admin_audit_events` (which is admin-readable
     per migration `0059`) so admins cannot see which private services a member connected.

### 4.2 Sealed Credential Entry & OAuth 2.0 + DCR Flows

Every sealed route (`/settings/connectors/setup/{id}`, `/api/connectors/setup/{id}/seal`,
`/api/connectors/oauth/*`) is authenticated by the owner's `Secure HttpOnly` session cookie,
enforced by `owner-only` RLS, and explicitly **blocked** from `app.callAction` and from any agent
browser tool (matching `2026-12-20-guided-google-setup-and-browser-handoff-design.md` §7.1).

1. **Proposal:** The agent researches the API or MCP service and calls `custom_connector_propose_setup`.
   The host validates host/scheme syntax, rejects cloud metadata ranges unconditionally, creates a
   pending setup session, and posts a chat card linking the owner to `/settings/connectors/setup/<id>`.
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
   - Host generates PKCE `code_verifier` (sealed in the setup session) + `S256` challenge + `state`
     nonce and opens the authorization URL in the **owner's own browser** (never an agent browser).
   - Callback (or loopback paste-back fallback, see §9 Q3) verifies `state` + signed-in owner,
     exchanges the code at `token_endpoint`, seals tokens in `app.custom_connectors`, and marks the
     connector `active`.
   - Runtime refreshes run transparently inside the broker under a per-`(owner, connector_id)` lock
     (matching `ServicePorts::credential_lock` in `module-host/src/services.rs:139`). A permanent
     `400`/`401`/`invalid_grant` transitions `status` to `needs_reauth` and prompts the owner with
     a new sealed re-auth link.

### 4.3 Surrogate-Token Broker & Egress Guard

Generalizes `rust-spike/shell/app/src/runner_relay.rs` and `rust-spike/module-host/src/network.rs`
into a shared crate (e.g. `rust-spike/connector-broker/`):

- **Addressing:** Loopback Axum listener (`127.0.0.1:0`, owner-local, `no_proxy()`). Helper scripts
  and Streamable HTTP MCP clients target:
  - `http://127.0.0.1:<port>/c/<slug>/<path>` (single-host connectors), or
  - `http://127.0.0.1:<port>/c/<slug>/<registered-host>/<path>` (multi-host connectors).
    Requests naming any host not in the connector's owner-confirmed `allowed_hosts` fail immediately
    with `403 Forbidden` without opening `SecretCipher`.
- **Surrogate grant lifecycle & exact action binding:**
  - Every grant is a 256-bit random token `moss_surr_<base64url>` in memory, bound to
    `(owner_user_id, connector_id, grant_scope, idle_ttl)` and revoked immediately on subprocess
    exit, turn end, or any connector disable/rotate/delete: - **`ReadOnly` grant:** permits HTTP `GET`/`HEAD`/`OPTIONS` and MCP discovery methods
    (`initialize`, `notifications/initialized`, `tools/list`, `resources/list`, `prompts/list`),
    plus MCP `tools/call` or REST operations whose current Moss action-sort kind is
    `Looks something up`. - **`ActionGrant` (single-use, exact-target):** minted for one call — either automatically when
    untainted and sorted `Changes something` (per Ben's 2026-10-29 ruling, so Home Assistant
    commands never ask!), or **only after an approved Moss card** when tainted or sorted
    `Guarded change`, `Sends something out`, `Deletes something`, or `Unknown`. Bound to the exact
    `(method, path)` for REST or `(mcp_tool, deciding_args)` for MCP, with `remaining_uses = 1`
    and `ttl = 2m`. A script or caller approved for `DELETE /api/items/1` cannot reuse the grant
    for `DELETE /api/items/2` or replay it. - **`ScriptGrant` (for `custom_connector_exec`):** bound to `(connector_id, script_sha256,
approved_operations)` — read operations plus only the exact mutating actions approved on the
    card (or sorted auto-run when untainted and the script digest is owner-pinned).
  - Passed to a helper subprocess **only** via cleared env (`MOSS_CONNECTOR_BROKER_URL`,
    `MOSS_CONNECTOR_TOKEN`), never on `argv` and never written to disk.
- **Credential swap & action-kind enforcement:**
  - Broker validates token (constant-time), re-opens `app.custom_connectors` inside `DataContext`
    as the grant's `AccessContext` (re-checking RLS and `status == 'active'`).
  - Checks `grant_scope` against the incoming HTTP method + normalized path (and parsed JSON-RPC
    `method`/`params.name`/deciding arguments for MCP). Code rules always raise, never lower
    (`DELETE` and MCP `destructiveHint: true` are always `Deletes something`; unknown or stale
    action sorts are `Unknown` and ask).
  - Strips the surrogate token from incoming headers/query/body, attaches the real `Secret` per
    `credential_placement` (with `HeaderValue::set_sensitive(true)`), and sets `no_proxy()` and
    `reqwest::redirect::Policy::none()`.
- **DNS pinning & SSRF policy:**
  - Resolves host once per hop and pins via `resolve_to_addrs` (reusing `network.rs:15,88`).
  - Public hosts: HTTPS required; private/reserved/6to4/IPv4-mapped-IPv6 ranges blocked
    (`public_web.rs:573`).
  - Owner-opted LAN hosts (`allow_private: true` confirmed on sealed page): allows configured
    private host/port (and optional plain `http://` if owner confirmed); **cloud metadata ranges
    (`169.254.169.254/32`, `169.254.0.0/16`, `fe80::/10`, `fd00:ec2::254`) remain unconditionally
    blocked.**
  - Redirects: refused on non-GET (`network.rs:116-121`), deliberately capped at **3 hops**
    (matching `public_web.rs:21`'s `REDIRECT_LIMIT = 3`, tightened from `network.rs:58`'s `0..=5`
    because authenticated API/MCP endpoints do not need 6-hop chains and tighter caps reduce
    redirect-abuse surface), every hop re-verified against `allowed_hosts` + DNS pinning, and
    credentials stripped if a redirect ever crosses hosts.
- **Response filtering & value-aware scrubbing:**
  - Response headers filtered to a strict allowlist (`content-type`, `retry-after`, `x-ratelimit-*`,
    `mcp-session-id`, `etag`, `link`). Upstream `set-cookie`, `www-authenticate`, `authorization`,
    and custom reflection headers are dropped.
  - Response body capped (default 2 MiB; configurable up to 8 MiB for APIs; SSE streaming supported
    for MCP).
  - Value-aware echo detector combines `credentials.rs::sanitize_with` (`:435`) +
    `runner_relay.rs::echoes` (`:338`): checks raw secret, base64, URL-encoded, Basic `user:pass`,
    and JSON `\u00XX`-decoded forms across buffered bodies and sliding-window SSE chunks. On
    detection, refuses the response (`502 custom_connector_secret_echo_blocked`) and logs only a
    fixed diagnostic code.

### 4.4 Agent-Authored `CONNECTOR.md`, Helper Scripts & Cross-Conversation Reuse

- **Storage:** Per-owner folder `connectors/<slug>/` managed server-side through `VaultContext`
  and exposed inside the account's confined workspace (`AccountFolders::work/connectors/<slug>/`):
  - `CONNECTOR.md` — structured frontmatter (`slug`, `name`, `kind`, `hosts`, `auth_kind`,
    `capabilities`) plus required sections: _Auth & Broker Usage_, _Operations_, _Limits & Quotas_,
    _Recovery & Troubleshooting_.
  - `scripts/<op>.{py,sh,mjs}` — thin, reusable helpers calling `MOSS_CONNECTOR_BROKER_URL` with
    `MOSS_CONNECTOR_TOKEN`. Static preflight check rejects saving scripts containing literal secret
    patterns (`sk-`, `ghp_`, `moss_surr_`, hardcoded `Authorization: Bearer`).
- **Helper-script execution isolation (`custom_connector_exec`):**
  - **Prefer `custom_connector_call` for single calls:** Standard HTTP/MCP calls run directly in the
    host broker with zero script execution and zero open network access.
  - **Sibling sandbox + cleared env:** When `custom_connector_exec` runs a saved script, it NEVER
    executes as an unconfined child of the Moss server or inside the agent's own Landlock domain.
    On Linux, the host spawns it in a **sibling** `moss-confine` Landlock sandbox (read-only on
    `SYSTEM_READ` + `connectors/<slug>/`, write only on its private `TMPDIR`, `PR_SET_DUMPABLE=0`
    so the agent cannot read `/proc/<helper_pid>/environ` despite `/proc` being in `SYSTEM_READ` at
    `confine.rs:33`). It starts with `Command::env_clear()`, passing **only**
    `MOSS_CONNECTOR_BROKER_URL`, `MOSS_CONNECTOR_TOKEN`, and a minimal fixed allowlist (`PATH`,
    `HOME=<account_work>`, `TMPDIR=<helper_tmp>`, `LANG`, `LC_ALL`). Zero Moss server env vars
    (`JARVIS_*_SECRET_KEY`, `DATABASE_URL`, etc.) enter the process.
  - **Network confinement & approval gate:** On Linux kernels supporting **Landlock ABI V4+**
    (`LANDLOCK_ACCESS_NET_CONNECT_TCP`), the helper sandbox allows TCP connect **only to the
    loopback broker port** (blocking all direct outbound sockets so a script cannot exfiltrate data
    to an attacker host). In addition, `custom_connector_exec` **always raises an approval card**
    (showing the script path, content/diff, and SHA-256 hash) unless the owner explicitly pinned
    that exact SHA-256 digest in `approved_script_hashes` (and any script edit invalidates the pin).
    If kernel network confinement is unavailable (Linux < ABI V4, macOS, Windows), the approval card
    is mandatory on every run and warns that the script has direct network access.
  - Stdout/stderr are size-capped and scrubbed for both `moss_surr_*` tokens and active patterns
    before returning to the agent or chat.
- **Searchable across conversations:**
  - A new migration in `packages/memory/sql/` widens `memory_chunks_source_kind_check` (last set by
    `packages/memory/sql/0281_memory_screen_source_kind.sql:16-19`) and `memory_file_index`'s
    `source_kind` CHECK constraint to admit `'custom_connector'`. Default chat recall stays pinned
    to `'vault'` so connector docs never pollute normal chat recall.
  - Saving `CONNECTOR.md` runs secret redaction and enqueues a metadata-only job
    (`{ ownerUserId, connectorId }`) that chunks and embeds `CONNECTOR.md` into `app.memory_chunks`
    with `source_kind = 'custom_connector'` (never indexing `scripts/`).
- **Agent tools (registered through `moss-tool-gateway`, owner-scoped):**
  - `custom_connector_list` / `custom_connector_search` / `custom_connector_read` (Read)
  - `custom_connector_propose_setup` (creates setup link + sealed-page card; never activates)
  - `custom_connector_save_doc` / `custom_connector_save_script` (Write to `connectors/<slug>/`)
  - `custom_connector_call` (host-executed structured HTTP/MCP request through broker) &
    `custom_connector_exec` (confined helper execution described above).

---

## 5. Threat Model & Verification Matrix

Per `docs/DEVELOPMENT_STANDARDS.md` → _Claims About Security Properties_, every guard below must
have a test observed **failing** when the guard is removed.

| Leak / Attack Vector                                                                          | Guard                                                                                                                                                                                                                                                                  | Negative-Control Test (Must Fail Without Guard)                                                                                                                                                                                           |
| --------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Helper script reads server env, keystore, DB, or another user's files                         | `custom_connector_exec` runs under sibling per-account `moss-confine` with `env_clear()` + minimal allowlist                                                                                                                                                           | Helper script dumps `env` and tries to open the keystore folder, server data folder, and User B's workspace; finds zero server env vars and gets permission denied on Linux                                                               |
| Agent steals surrogate token from helper's `/proc/<pid>/environ`                              | Helper runs in a sibling Landlock domain (not a child of the agent's domain) with `PR_SET_DUMPABLE=0`                                                                                                                                                                  | Confined agent process attempts to open `/proc/<helper_pid>/environ` while helper runs; kernel refuses with `EACCES`/`EPERM`                                                                                                              |
| Prompt-injected helper script exfiltrates broker data directly to attacker host               | `custom_connector_exec` restricts TCP connect to the loopback broker port (Linux Landlock ABI V4 / netns) and requires an approval card for unpinned/edited script hashes                                                                                              | (1) Helper script attempts direct TCP connect to a local non-broker test listener; blocked on Linux ABI V4+. (2) Calling `custom_connector_exec` on a newly written or modified script without owner approval/pin is refused              |
| Secret sent to unregistered host or via 302 redirect                                          | Broker binds surrogate to one `connector_id`; checks every hop against owner-confirmed `allowed_hosts`; `Policy::none()`; refuses redirected writes                                                                                                                    | Helper sends surrogate to `attacker.test` directly and via 302 from approved host; sentinel secret never reaches `attacker.test`                                                                                                          |
| SSRF / DNS rebinding to loopback or cloud metadata                                            | Single DNS resolution per hop pinned via `resolve_to_addrs`; private IPs blocked unless `allow_private`; `169.254.169.254` / link-local always blocked                                                                                                                 | Fake resolver flips `api.test` to `127.0.0.1` and `169.254.169.254`; broker refuses both without opening secret                                                                                                                           |
| Upstream echoes secret in body, JSON escape, base64, URL-encoding, SSE, or headers            | Response header allowlist + value-aware scrubber (raw, base64, URL-encoded, Basic, JSON-decoded, SSE sliding window) refuses echoed response                                                                                                                           | Stand-in upstream echoes sentinel in each encoding & header; broker returns `502` and agent never receives sentinel                                                                                                                       |
| Agent widens hosts or activates its own setup session                                         | `allowed_hosts`/`credential_placement` mutated only by authenticated owner routes blocked from `app.callAction`; agent tools cannot write them                                                                                                                         | Agent attempting `app.callAction` or tool call to modify `allowed_hosts` / seal secret is refused                                                                                                                                         |
| Secret or surrogate leaks into `argv`, chat, logs, `CONNECTOR.md`, embeddings, or data export | Env-only surrogate injection; `safety-core/redact.rs` + `chat_steps.rs` + `agents/redact.rs` scrub `moss_surr_*` and active tokens; fixed-phrase logs; `rust-spike/host-jobs/src/export_sql.rs` omits `encrypted_credential`; `keystore::custody::find_plaintext` scan | End-to-end sentinel run scans `/proc/<pid>/cmdline` (or launched argv), logs, Postgres chat/memory rows, workspace files, and data export archive (following `rust-spike/host-jobs/tests/export.rs:468`); zero occurrences                |
| Cross-user or admin access                                                                    | `FORCE ROW LEVEL SECURITY` (`owner-only`) on all three tables (including `custom_connector_events`); broker re-opens `DataContext` per request; `VaultContext` per actor                                                                                               | User B and Admin query/seal/invoke User A's connector, setup session, and event log; all return 404/403 or empty                                                                                                                          |
| Prompt injection triggers unapproved REST/MCP action or widens an approved write              | Broker marks thread `OutsideSource::ConnectedService`; `ReadOnly` rejects mutations & unapproved MCP `tools/call`; `ActionGrant` binds to exact `(method, path)` or `(mcp_tool, deciding_args)` and `remaining_uses = 1`                                               | (1) Tainted `ReadOnly` grant attempts REST `DELETE` or MCP `tools/call` for a mutating/unknown tool → `403`. (2) Owner approves `DELETE /api/items/1`; caller/script tries `DELETE /api/items/2` or replays `DELETE /api/items/1` → `403` |

### Known Limits (Stated Honestly)

1. **Adversarial upstream encoding:** If an owner-approved host deliberately transforms a secret
   (e.g. hex-encodes, reverses, or drips 1 byte per response), value-based scrubbing cannot catch
   it. Owner confirmation of `allowed_hosts` is the primary confidentiality boundary; scrubbing is
   defense-in-depth against accidental echoes.
2. **Non-Linux host confinement (macOS and Windows):** Per `rust-spike/agents/src/confine.rs:10-16,101-114`
   (**read in code**), OS-level confinement is enforced on Linux only today. On macOS and Windows,
   an agent or helper script runs as the same OS user as the Moss server and **can read** same-user
   files (including any headless key file on disk, the runner's secret file, and the server's data
   folder) and inspect same-user processes' environments (including active surrogate tokens), and
   has unrestricted outbound network access. Surrogate isolation on macOS/Windows is therefore
   defense-in-depth against accidental leakage rather than a hostile-script kernel boundary until
   platform sandboxing (Seatbelt / AppContainer) or separate OS harness accounts ship.
3. **LLM action sorting & remote semantics:** Under Ben's 2026-10-29 rulings, Moss's action sorter
   classifies tools/operations into `Changes something` vs asking kinds (`Guarded change`,
   `Sends something out`, `Deletes something`, `Unknown`) with raise-only code guards. A
   misdescribed remote tool without a destructive hint could be sorted as `Changes something` and
   run untainted without asking, and Moss cannot verify remote server side effects on endpoints
   declared read-only. Tainting (`OutsideSource::ConnectedService`) and per-action owner overrides
   mitigate this.
4. **Stdio MCP servers:** A local stdio MCP binary that opens its own outbound TLS socket cannot
   receive a surrogate token unless it supports a configurable base URL pointing at Moss's broker.
   Arbitrary stdio MCP binaries are therefore **not** covered by the surrogate-token claim (§9 Q5).

---

## 6. App Map Truthfulness Plan

This PR is **design-only** (zero product code or UI shipped), so it makes **no** edits to
`packages/shared/src/app-map-*.ts` or `tests/unit/app-map-integrity.test.ts`. When implementation
PRs ship user-facing surfaces, each PR must update the app map in the **same PR** (per `CLAUDE.md`
and `AGENTS.md`):

- **Phase 3 PR (Sealed setup page & Settings pane):**
  - Add `rust-custom-connectors` (`/settings/connectors`, scope `user`) and
    `rust-custom-connector-setup` (`/settings/connectors/setup/{id}`, scope `user`) to
    `packages/shared/src/app-map-rust-settings.ts` (and `RUST_APP_SCREENS` via `app-map-core.ts`).
  - Add both routes to the expected Rust route list in `tests/unit/app-map-integrity.test.ts`
    (`"builds a separate Rust map"`), and run `pnpm vitest run tests/unit/app-map-integrity.test.ts`.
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
    confined helper scripts, and MCP broker routing.

---

## 7. Phased Build & Verification Plan

| Phase                                                              | Deliverables                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Verification Gate                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **0a. Spec Approval**                                              | Ben approves this spec and settles the open questions (§9); open GitHub tracking issue(s) on project 2.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Approved spec committed in `docs/superpowers/specs/`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| **0b. UI Design Gate**                                             | Front-end design discussion with Ben producing agreed mockups using `@moss/ui` / `jds-*` primitives (including empty, loading, LAN-warning, and `needs_reauth` states) for the sealed setup page, `/settings/connectors`, and chat cards.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Agreed mockups committed in `docs/superpowers/specs/` before any product code.                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| **1. Schema, Sealed Store & Egress Engine**                        | Owning-package SQL (`packages/integrations/sql/` if unified) for `app.custom_connectors`, `app.custom_connector_setup_sessions`, and `app.custom_connector_events` (`FORCE RLS`, `owner-only`); `SecretCipher::connectors` persistence; shared safe-egress engine (`rust-spike/connector-broker/`) supporting DNS pinning, `Policy::none()`, 3-hop redirect cap, custom ports, explicit opt-in LAN hosts, and unconditional metadata-IP blocks; extend `rust-spike/tools/check-safety-rules.sh` (folder scan + Rule 3 narrow `expose_secret` allowlist).                                                                                                                                                                                                                                                                                                                                         | Unit + Postgres RLS tests (owner vs other user vs admin across all 3 tables); negative-control SSRF, DNS-rebinding, redirect, and DB-plaintext tests observed failing with guards removed.                                                                                                                                                                                                                                                                                                                                                                   |
| **2. Surrogate Broker & Redaction**                                | Loopback Axum surrogate broker (`moss_surr_*` env-only grants, action-kind + exact single-use `ActionGrant` enforcement, header allowlist, value-aware + SSE echo scrubbing, `OutsideSource::ConnectedService` tainting); extend `safety-core/src/redact.rs`, `agents/src/redact.rs`, and `chat_steps.rs` for `moss_surr_*` and active-token scrubbing.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | End-to-end sentinel leak suite across broker, logs, chat steps, streamed text, argv, MCP `tools/call` gating, and single-use write-target mismatch — every guard verified by negative control.                                                                                                                                                                                                                                                                                                                                                               |
| **3. Sealed UI & `/settings/connectors`**                          | Owner-only sealed setup page (API key, Bearer, Basic, host-allowlist & LAN confirmation, Save & Test), `/settings/connectors` management UI (view, edit hosts, per-action overrides, pinned script hashes, rotate, disable, delete, owner-only activity log), chat-block on all sealed/management routes, `rust-spike/host-jobs/src/export_sql.rs` metadata-only export (`hasCredential`), and App Map updates in the same PR.                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Live-path UI proof on a real dev instance (owner signup → propose → sealed entry → verified masked/cleared DOM → broker call → rotate/delete → `tests/export.rs`-style export scan); `app-map-integrity.test.ts`, `check:design-tokens`, `check:ui-classes`.                                                                                                                                                                                                                                                                                                 |
| **4. OAuth 2.0 (PKCE + DCR) & Refresh**                            | Host-side RFC 9728 / 8414 discovery and RFC 7591 DCR via SSRF-guarded egress; owner-browser auth flow with callback + loopback paste-back fallback; locked transparent token refresh (`credential_lock` pattern); `needs_reauth` detection and sealed recovery; App Map update for `custom_connector_dcr_failed`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Local OAuth 2.0 + DCR stand-in server proving discovery, DCR, PKCE, token exchange, concurrent refresh, and `invalid_grant` → `needs_reauth` recovery with zero token leakage.                                                                                                                                                                                                                                                                                                                                                                               |
| **5a. Legacy Integrations Re-Encryption**                          | _(Required if §9 Q1 unifies with `app.integration_connections`.)_ Idempotent **Rust startup** migration (not SQL, because it requires both ciphers) re-sealing existing rows from `SecretCipher::integrations` (`JARVIS_INTEGRATIONS_SECRET_KEY`) to `SecretCipher::connectors` (`connector-key` in keystore custody): (1) installs with zero legacy rows are a clean no-op regardless of env; (2) non-prod installs with legacy rows sealed under the dev default (`safety-core/src/secret.rs:150`) open with the dev-default keyring and re-seal; (3) prod installs with `JARVIS_INTEGRATIONS_SECRET_KEY` open and re-seal; (4) any row whose legacy key is missing/unopenable transitions to `status = 'needs_reauth'` (never crashing startup or dropping metadata). Retiring `JARVIS_INTEGRATIONS_SECRET_KEY` updates dev and prod deployment configs in the **same PR** (per `CLAUDE.md`). | Fixture tests covering all 4 migration cases (empty install, non-prod dev-default key, prod valid key, missing/wrong key → `needs_reauth`) without breaking startup.                                                                                                                                                                                                                                                                                                                                                                                         |
| **5b. `CONNECTOR.md`, Confined Scripts, Search & MCP Unification** | `packages/memory/sql/` migration widening `source_kind` CHECK on `app.memory_chunks` and `app.memory_file_index` to admit `'custom_connector'`; `VaultContext` storage at `connectors/<slug>/` bridged into agent `work/connectors/`; `custom_connector_*` tools (`propose_setup`, `list`, `search`, `read`, `save_doc`, `save_script`, `call`, `exec` in sibling `moss-confine` + `PR_SET_DUMPABLE=0` + `env_clear()` + Landlock ABI V4 TCP-connect / script-hash approval); metadata-only job indexing `CONNECTOR.md`; route `rust-spike/integrations/host/` MCP discovery & calls through the shared broker (preserving Ben's 2026-10-29 action-based asking); App Map update.                                                                                                                                                                                                                | Live-path proof against one REST API stand-in and one OAuth/DCR Streamable HTTP MCP stand-in (including a Home Assistant-style `Changes something` non-asking action): Conversation 1 authors `CONNECTOR.md` + script → owner seals creds → read + auto/approved actions succeed → fresh Conversation 2 discovers & reuses connector; negative-control tests for confined-script env/fs escape, `/proc/<pid>/environ` read refusal, direct outbound TCP block, and unpinned script refusal; zero sentinels in workspace, embeddings, chat DB, logs, or argv. |

---

## 8. Alternatives Considered

- **Transparent `HTTPS_PROXY` MITM proxy:** Rejected. Requires generating a local CA and configuring
  trust stores across Python, Node, curl, Go, and Rust runtimes, breaks certificate pinning, and
  intercepts unrelated traffic. Explicit loopback broker endpoints (`/c/<slug>/...`) work out of
  the box with every HTTP/MCP client using standard base-URL configuration (matching `runner_relay.rs`).
- **Passing real credentials to helper scripts via env (like `herdr-secret run`):** Rejected for
  custom connectors. Any prompt-injected helper script or command running in the agent could print,
  exfiltrate to an attacker host, or encode the real secret. Swapping a surrogate token in the host
  broker keeps real credentials out of the agent process entirely.
- **Requiring Wasm module compilation for every new integration:** Rejected. Too slow and rigid for
  personal APIs, homelab services, and ad-hoc MCP servers. First-party bundled modules remain for
  deep domain sync (mail, calendar, finance), while agent-authored connectors handle the long tail.

---

## 9. Open Questions for Ben

1. **Unify with `rust-spike/integrations/` (`app.integration_connections`)?**
   _Recommendation:_ **Yes — unify** behind one store (under `packages/integrations/sql/`), one
   `/settings/connectors` screen, and one surrogate broker (with Phase 5a Rust startup re-encryption
   from `SecretCipher::integrations` to `SecretCipher::connectors`) so existing MCP connections
   inherit SSRF pinning, OAuth/DCR, keystore custody, and surrogate isolation instead of running two
   parallel integration stacks.
2. **Allow opt-in plain `http://` and custom ports for LAN/self-hosted services (e.g. Home Assistant `:8123`)?**
   _Recommendation:_ **Yes** — require HTTPS on public internet hosts, allow custom ports and
   opt-in `http://` only for owner-confirmed private/LAN hosts with an explicit warning badge on
   the sealed page, and unconditionally block cloud metadata ranges (`169.254.0.0/16`, `fe80::/10`,
   `fd00:ec2::254`).
3. **OAuth redirect URI strategy on LAN/tailnet installs?**
   _Recommendation:_ Use Moss's own HTTPS callback (`/api/connectors/oauth/callback`) when the
   server has a reachable HTTPS origin, and support loopback paste-back (matching
   `modules/connectors/host/src/google.rs`) as fallback when providers require localhost redirects.
4. **Helper-script execution boundary & network confinement?**
   _Recommendation:_ Prefer host-executed `custom_connector_call` for single API/MCP requests; run
   multi-step scripts via `custom_connector_exec` in a sibling `moss-confine` sandbox (`env_clear()`
   - `PR_SET_DUMPABLE=0` + Linux Landlock ABI V4 TCP-connect restricted to the broker port) with
     mandatory approval cards unless the owner pins that exact script SHA-256 digest.
5. **Stdio MCP servers?**
   _Recommendation:_ **Out of scope for v1** (REST APIs + Streamable HTTP MCP only), because local
   stdio binaries making direct outbound TLS calls cannot be isolated with HTTP surrogate tokens.
6. **Where `CONNECTOR.md` and scripts live on disk?**
   _Recommendation:_ Canonical per-account vault (`connectors/<slug>/`, bridged into the agent's
   confined workspace) rather than the user's synced personal Notes/Obsidian folder, keeping
   executable helper scripts out of synced note trees while still indexing `CONNECTOR.md` for
   search and displaying it in `/settings/connectors`.
7. **REST custom-connector asking default vs your 2026-10-29 integration rulings?**
   _Recommendation:_ Apply your **2026-10-29 action-based asking rulings**
   (`2026-10-29-integration-scan-and-action-asking.md:10-14,64`) uniformly to both MCP and REST
   custom connectors (`Looks something up` and `Changes something` run without asking when untainted
   so Home Assistant never regresses; `Guarded change`, `Sends something out`, `Deletes something`,
   and `Unknown` ask with single-use exact-target broker grants; Moss sorts actions automatically so
   nobody hand-fills risk labels). Alternative: keep stricter ask-on-every-POST/PUT/PATCH for
   agent-authored REST connectors while preserving 2026-10-29 sorting for MCP connections.
