# Agent-authored custom connectors with surrogate-token vault

- **Status:** Draft for Ben's approval. No product code written. No implementation starts until Ben
  approves this spec (Phase 0a), resolves the open questions (§9), and approves the screen mockups
  (Phase 0b).
- **Task:** JS-734
- **Date:** 2026-12-21
- **Scope:** Rust Moss (`rust-spike/`), owning-package Postgres SQL (`packages/integrations/sql/` if
  unified per §9 Q1, or a new owning package's `sql/` directory), shared app-map metadata
  (`packages/shared/`)
- **Builds on:** Internal Muse capabilities research note (2026-12-20, kept outside this public
  repo; custom-connector goals summarized in §1),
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
  registered host allowlist and write-approval policy.
- **Surrogate-token runtime:** Helper scripts and MCP calls receive only an ephemeral, scoped
  surrogate token via a cleared process environment inside per-account confinement (never on
  `argv`, never in files, chat, or logs). The Rust host broker swaps in the real secret **only** on
  approved requests to owner-confirmed hosts and scrubs echoed secrets from responses.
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
4. **Surrogate tokens are ephemeral, scoped, confined, and never on `argv`.** Each broker grant is
   bound in memory to `(owner_user_id, connector_id, method_scope, idle_ttl)` and revoked
   immediately on connector disable, secret rotation, deletion, or turn/session end. Helper scripts
   always execute inside the account's OS confinement (`moss-confine` on Linux) with an explicitly
   cleared environment (`env_clear()`) carrying only `MOSS_CONNECTOR_BROKER_URL`,
   `MOSS_CONNECTOR_TOKEN`, and a minimal fixed system allowlist — never inheriting the Moss server's
   environment and never receiving tokens via `argv` or files (**proposed**).
5. **No silent write/mutation bypass and mandatory tainting.** Connector responses are outside
   content (`OutsideSource::ConnectedService`), marking the chat thread tainted so Moss's approval
   rules protect follow-on actions. REST mutation methods (`POST`/`PUT`/`PATCH`/`DELETE`) and
   **all MCP `tools/call` invocations** default to **Ask me first = On**, enforced both in the chat
   approval layer and inside the surrogate broker itself; LLM risk-sorting alone never downgrades
   an MCP tool to auto-run without explicit owner opt-in (**proposed**).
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

| Seam                                       | Verified Location                                                                                                                                                                         | What It Already Gives                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Gaps for Custom Connectors                                                                                                                                                                                                                                                                                                                |
| ------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Vault confinement**                      | `rust-spike/vault/src/lib.rs:82-360`, `allowed_roots.rs:6-55`, `module_files.rs:8`                                                                                                        | `VaultContext::for_access` confines I/O to `<vaults>/<actor_id>`, blocks `..`/symlinks (`O_NOFOLLOW`), enforces `0700`/`0600` atomic temp-rename writes, blocks plain `Root` handles from entering vaults.                                                                                                                                                                                                                                                                                                                                                | Known TOCTOU gap noted at `lib.rs:15-17` (`openat2`/`RESOLVE_BENEATH` planned); no dedicated `connectors/<slug>/` layout or agent-workspace bridge yet (**searched, not found**).                                                                                                                                                         |
| **Keystore & key custody**                 | `rust-spike/keystore/src/custody.rs:75-120,275,610,747`, `database_secrets.rs:6-15`, `store.rs:75`                                                                                        | OS keychain / headless key-file custody with 24-word recovery wrapping `connector-key` and `ai-key`; `find_plaintext` recursively scans files for leaked raw & URL-decoded secret bytes.                                                                                                                                                                                                                                                                                                                                                                  | `database_secrets.rs:6-15` includes `connector-key` and `ai-key`, **not** an integrations key. `shell/app/src/integrations.rs:86-97` reads `JARVIS_INTEGRATIONS_SECRET_KEY` from `std::env` instead of keystore custody. Using `SecretCipher::connectors` avoids this gap (and unifying requires re-encrypting legacy rows, §7 Phase 5a). |
| **Secret & cipher primitives**             | `rust-spike/safety-core/src/secret.rs:18,64-66,70,121`, `rust-spike/tools/check-safety-rules.sh:1-68`                                                                                     | `Secret` (zeroized on drop, compile-time `assert_not_impl_any!` blocking `Debug`/`Display`/`Serialize`/`Clone`), `SecretFields`, `SecretCipher::connectors` (AES-256-GCM envelope). `rust-spike/tools/check-safety-rules.sh` enforces no raw `std::fs`, allowlisted `expose_secret`, and redacting logging.                                                                                                                                                                                                                                               | `rust-spike/tools/check-safety-rules.sh` currently scans only `safety-core/src` and `tasks/src`, and Rule 3 allowlists exact files; the new broker crate must be added to both the folder scan and Rule 3's narrow allowlist.                                                                                                             |
| **Log & text redaction**                   | `rust-spike/safety-core/src/redact.rs:7-205`, `http.rs:37,73`, `server_log.rs:59-82`; `agents/src/redact.rs:4`; `shell/app/src/chat_steps.rs:451-505`                                     | Marker-based JSON/text/query redaction (`password`, `token`, `apikey`, `bearer`, URL userinfo); request logger drops query strings; `chat_steps.rs` (`clean_step_text:451`, `clean_streamed_text:468`, `redact_pem_blocks:475`, `redact_known_credentials:490`) adds PEM & provider-prefix regex redaction (`sk-`, `ghp_`, JWTs).                                                                                                                                                                                                                         | `safety-core/src/redact.rs` has **no value-based scrubbing** (an unlabelled secret echoed in free text passes through) and does not recognize a `moss_surr_` surrogate prefix (**read in code**).                                                                                                                                         |
| **Module-host credential broker & egress** | `rust-spike/module-host/src/credentials.rs:16,171,243,345,410`, `network.rs:15,41-125`, `public_web.rs:21,573`, `services.rs:140,222-250`, `chat_services.rs:172`                         | Per-`(module, actor, name)` file lock (`credential_lock`), `Attachment` (Header/Basic/Body/Fields), OAuth `refresh_token` exchange, DNS resolution + `resolve_to_addrs` pinning, `no_proxy()`, `Policy::none()` redirect re-checking (refusing redirected writes), `public_destination` (blocking private ranges + 6to4 `2002::/16`), and `sanitize_with` (value + base64 + Basic-auth scrubbing).                                                                                                                                                        | Statically tied to `moss.module.json` Wasm manifests; `network.rs:58-63` hardcodes `https` on port `443` only (blocks self-hosted LAN/custom-port services like Home Assistant `:8123`); 1 MiB buffered response cap (no SSE streaming for MCP); no OAuth Authorization Code + PKCE + RFC 7591 DCR (**read in code**).                    |
| **Existing loopback surrogate relay**      | `rust-spike/shell/app/src/runner_relay.rs:30-355`; `agents/src/credential.rs:9,62`                                                                                                        | **Direct precedent:** Axum loopback listener (`127.0.0.1:0`) issues an ephemeral `Uuid` surrogate bearer via env var (`ANTHROPIC_AUTH_TOKEN`/`MOSS_AI_KEY`), checks idle expiry & path/model rules, opens sealed DB row under `DataContext` (RLS), injects real `Authorization` header with `set_sensitive(true)`, logs only fixed phrases (`call_failure_reason`), and rejects echoed secrets (`echoes()` checks raw, JSON-escaped, and SSE `data:` payloads). `agents/src/credential.rs::scrub` wipes leaked values before agent replies reach the app. | Hardcoded to 3 LLM endpoints, JSON-only bodies, 4 MiB buffered replies, single bearer format; `transmit()` does not run DNS pinning/SSRF checks (`valid_endpoint_url` only) and `echoes()` does not check base64 or URL-encoded forms (**read in code**).                                                                                 |
| **Existing MCP integrations**              | `rust-spike/integrations/host/src/mcp.rs:10-172`, `routes.rs:46-559`, `store.rs:24,131`; `shell/app/src/integrations.rs:78`; `packages/integrations/sql/0207_integration_connections.sql` | Owner-scoped `app.integration_connections` table, Streamable HTTP MCP discovery (`initialize`, `tools/list`, JSON + SSE parsing), LLM risk-sorting (`moss-integrations`), bearer/header/query placement.                                                                                                                                                                                                                                                                                                                                                  | `McpDiscoverer` uses plain `reqwest::Client` with **no** `no_proxy()`, **no** DNS pinning/SSRF check, **no** response size limit (`response.text()`), **no** OAuth/DCR, **no** surrogate broker, and `openapi` returns an unimplemented error (**read in code**).                                                                         |
| **Agent confinement, approvals & taint**   | `rust-spike/agents/src/confine.rs:21,86`, `runner.rs:58`, `policy.rs:51`, `approvals.rs:178`, `gateway.rs:1-250`; `shell/app/src/chat_approvals.rs:18,59`, `chat_provenance.rs:26,53`     | Linux Landlock confines each account's agent to `AccountFolders::work`; `Bash` always asks; `moss-tool-gateway` routes Moss tools through `approvals::route` and per-turn `Book`; `PgProvenance` marks threads tainted with `OutsideSource::ConnectedService`.                                                                                                                                                                                                                                                                                            | macOS/Windows confinement is not enforced yet (`confine.rs:10-16,101-114`); no custom-connector tool family or broker-enforced read/write token scope yet (**read in code**).                                                                                                                                                             |
| **Memory indexing & search**               | `rust-spike/module-host/src/memory_vault.rs:19-21`, `memory_search.rs:20-85`                                                                                                              | Owner-scoped `app.memory_chunks` pgvector indexing and query embedding search keyed by `source_kind` and `embed_model_name`.                                                                                                                                                                                                                                                                                                                                                                                                                              | No `source_kind = 'custom_connector'` indexer or `custom_connector_search` tool yet (**searched, not found**).                                                                                                                                                                                                                            |

---

## 4. Architecture

A custom connector has two halves separated by a hard host boundary:

```text
  Owner Browser (HTTPS + session cookie)           Agent / Confined Helper (Landlock + env_clear)
         │                                                │
         │  Sealed page: /settings/connectors/setup/<id>  │  1. Proposes setup / reads CONNECTOR.md
         │  (confirm hosts, enter secret / OAuth PKCE)    │  2. Calls custom_connector_call or
         ▼                                                │     custom_connector_exec (confined)
  ┌───────────────────────────────────────────────────────▼───────────────────────────────────┐
  │ Moss Rust Server (owner-scoped DataContext + RLS)                                         │
  │                                                                                           │
  │  • Custom Connector Store (app.custom_connectors, SecretCipher::connectors)               │
  │  • Setup & OAuth/DCR Controller (RFC 9728 / 8414 / 7591 + PKCE, host-side only)           │
  │  • Approval & Taint Gate (approvals::route + OutsideSource::ConnectedService)             │
  │  • Surrogate-Token Broker (127.0.0.1:0, generalizing runner_relay.rs + network.rs)        │
  │      - Receives MOSS_CONNECTOR_TOKEN (moss_surr_*) from helper script / MCP client        │
  │      - Verifies grant (owner, connector, method/MCP scope, TTL) + owner-confirmed hosts   │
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
migrations:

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
     Never selected by summary queries and never included in `data_export.rs`.
   - `ask_first_writes boolean not null default true`, `readonly_post_paths jsonb not null default '[]'`,
     `owner_approved_readonly_mcp_tools jsonb not null default '[]'`,
     `last_used_at`, `last_error_code`, `created_at`, `updated_at`.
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
   LAN `http://`), credential placement, and `Ask me first for writes` switch.
3. **API key / Bearer / Basic:** Owner pastes into a write-only password input (never hydrated back
   into client state after submit). `POST /api/connectors/setup/{id}/seal` wraps the value in
   `Secret`, optionally runs a host-side connectivity check against the confirmed allowlist, seals
   it with `SecretCipher::connectors`, marks the connector `active`, records a `connected` row in
   owner-only `app.custom_connector_events`, and returns only non-secret status to the UI and chat
   turn.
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
     (matching `ServicePorts::credential_lock` in `module-host/src/services.rs:140`). A permanent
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
- **Surrogate grant lifecycle:**
  - When a turn invokes `custom_connector_call` or `custom_connector_exec`, the host mints a
    256-bit random token `moss_surr_<base64url>` in memory, bound to
    `(owner_user_id, connector_id, scope: ReadOnly | ApprovedWrite { single_use_or_turn }, idle_ttl: 5m)`.
  - Passed to the helper subprocess **only** via cleared env (`MOSS_CONNECTOR_BROKER_URL`,
    `MOSS_CONNECTOR_TOKEN`), never on `argv` and never written to disk.
  - Revoked on subprocess exit (for `custom_connector_exec`), turn end, or any connector
    disable/rotate/delete.
- **Credential swap & approval enforcement:**
  - Broker validates token (constant-time), re-opens `app.custom_connectors` inside `DataContext`
    as the grant's `AccessContext` (re-checking RLS and `status == 'active'`).
  - Checks method & MCP scope:
    - **REST APIs:** `GET`/`HEAD`/`OPTIONS` (plus explicit owner-confirmed `readonly_post_paths`)
      are allowed under `ReadOnly`; `POST`/`PUT`/`PATCH`/`DELETE` require an `ApprovedWrite` grant
      (minted via Moss's approval card or when the owner turned `ask_first_writes` off).
    - **MCP connectors:** Because every MCP request is an HTTP `POST`, the broker parses the
      JSON-RPC `method`. Protocol discovery methods (`initialize`, `notifications/initialized`,
      `tools/list`, `resources/list`, `prompts/list`) are allowed under `ReadOnly`. **Every
      `tools/call` defaults to requiring an `ApprovedWrite` grant** unless the tool name is in the
      connector's **owner-approved** `owner_approved_readonly_mcp_tools` list (or the owner turned
      `ask_first_writes` off). LLM classifier labels (`moss-integrations`) may _suggest_ read-only
      candidates in the UI, but never auto-grant `ReadOnly` execution at the broker.
  - Strips the surrogate token from incoming headers/query/body, attaches the real `Secret` per
    `credential_placement` (with `HeaderValue::set_sensitive(true)`), and sets `no_proxy()` and
    `reqwest::redirect::Policy::none()`.
- **DNS pinning & SSRF policy:**
  - Resolves host once per hop and pins via `resolve_to_addrs` (reusing `network.rs:15,84`).
  - Public hosts: HTTPS required; private/reserved/6to4/IPv4-mapped-IPv6 ranges blocked
    (`public_web.rs:573`).
  - Owner-opted LAN hosts (`allow_private: true` confirmed on sealed page): allows configured
    private host/port (and optional plain `http://` if owner confirmed); **cloud metadata ranges
    (`169.254.169.254/32`, `169.254.0.0/16`, `fe80::/10`, `fd00:ec2::254`) remain unconditionally
    blocked.**
  - Redirects: refused on non-GET (`network.rs:106-111`), deliberately capped at **3 hops**
    (matching `public_web.rs:21`'s `REDIRECT_LIMIT = 3`, tightened from `network.rs:57`'s `0..=5`
    because authenticated API/MCP endpoints do not need 6-hop chains and tighter caps reduce
    redirect-abuse surface), every hop re-verified against `allowed_hosts` + DNS pinning, and
    credentials stripped if a redirect ever crosses hosts.
- **Response filtering & value-aware scrubbing:**
  - Response headers filtered to a strict allowlist (`content-type`, `retry-after`, `x-ratelimit-*`,
    `mcp-session-id`, `etag`, `link`). Upstream `set-cookie`, `www-authenticate`, `authorization`,
    and custom reflection headers are dropped.
  - Response body capped (default 2 MiB; configurable up to 8 MiB for APIs; SSE streaming supported
    for MCP).
  - Value-aware echo detector combines `credentials.rs::sanitize_with` + `runner_relay.rs::echoes`:
    checks raw secret, base64, URL-encoded, Basic `user:pass`, and JSON `\u00XX`-decoded forms
    across buffered bodies and sliding-window SSE chunks. On detection, refuses the response
    (`502 custom_connector_secret_echo_blocked`) and logs only a fixed diagnostic code.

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
  - Never executes as an unconfined child of the Moss server process.
  - Runs under the **same per-account OS confinement** as the agent (`moss-confine` Landlock on
    Linux, scoped to `AccountFolders::work/connectors/<slug>/`, system read paths `SYSTEM_READ`,
    `SYSTEM_WRITE`, and a private per-account `TMPDIR`; see Known Limit 2 for macOS/Windows).
  - Spawns with `Command::env_clear()`, passing **only** `MOSS_CONNECTOR_BROKER_URL`,
    `MOSS_CONNECTOR_TOKEN`, and a fixed minimal allowlist (`PATH`, `HOME=<account_work>`,
    `TMPDIR=<account_tmp>`, `LANG`, `LC_ALL`). Zero Moss server env vars (`JARVIS_*_SECRET_KEY`,
    `DATABASE_URL`, etc.) ever enter the child process.
  - Stdout/stderr are size-capped and scrubbed for both `moss_surr_*` tokens and active patterns
    before returning to the agent or chat.
- **Searchable across conversations:** Saving `CONNECTOR.md` runs secret redaction and enqueues a
  metadata-only job (`{ ownerUserId, connectorId }`) that chunks and embeds `CONNECTOR.md` into
  `app.memory_chunks` with `source_kind = 'custom_connector'` (never indexing `scripts/`).
- **Agent tools (registered through `moss-tool-gateway`, owner-scoped):**
  - `custom_connector_list` / `custom_connector_search` / `custom_connector_read` (Read)
  - `custom_connector_propose_setup` (creates setup link + sealed-page card; never activates)
  - `custom_connector_save_doc` / `custom_connector_save_script` (Write to `connectors/<slug>/`)
  - `custom_connector_call` (direct structured HTTP/MCP request through broker) &
    `custom_connector_exec` (confined helper execution described above).

---

## 5. Threat Model & Verification Matrix

Per `docs/DEVELOPMENT_STANDARDS.md` → _Claims About Security Properties_, every guard below must
have a test observed **failing** when the guard is removed.

| Leak / Attack Vector                                                                          | Guard                                                                                                                                                                                                                                          | Negative-Control Test (Must Fail Without Guard)                                                                                                                                                                                                         |
| --------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Helper script reads server env, keystore, DB, or another user's files                         | `custom_connector_exec` runs under per-account `moss-confine` with `env_clear()` + minimal allowlist                                                                                                                                           | Helper script dumps `env` and tries to open the keystore folder, server data folder, and User B's workspace; finds zero server env vars and gets permission denied on Linux                                                                             |
| Secret sent to unregistered host or via 302 redirect                                          | Broker binds surrogate to one `connector_id`; checks every hop against owner-confirmed `allowed_hosts`; `Policy::none()`; refuses redirected writes                                                                                            | Helper sends surrogate to `attacker.test` directly and via 302 from approved host; sentinel secret never reaches `attacker.test`                                                                                                                        |
| SSRF / DNS rebinding to loopback or cloud metadata                                            | Single DNS resolution per hop pinned via `resolve_to_addrs`; private IPs blocked unless `allow_private`; `169.254.169.254` / link-local always blocked                                                                                         | Fake resolver flips `api.test` to `127.0.0.1` and `169.254.169.254`; broker refuses both without opening secret                                                                                                                                         |
| Upstream echoes secret in body, JSON escape, base64, URL-encoding, SSE, or headers            | Response header allowlist + value-aware scrubber (raw, base64, URL-encoded, Basic, JSON-decoded, SSE sliding window) refuses echoed response                                                                                                   | Stand-in upstream echoes sentinel in each encoding & header; broker returns `502` and agent never receives sentinel                                                                                                                                     |
| Agent widens hosts or activates its own setup session                                         | `allowed_hosts`/`credential_placement` mutated only by authenticated owner routes blocked from `app.callAction`; agent tools cannot write them                                                                                                 | Agent attempting `app.callAction` or tool call to modify `allowed_hosts` / seal secret is refused                                                                                                                                                       |
| Secret or surrogate leaks into `argv`, chat, logs, `CONNECTOR.md`, embeddings, or data export | Env-only surrogate injection; `safety-core/redact.rs` + `chat_steps.rs` + `agents/redact.rs` scrub `moss_surr_*` and active tokens; fixed-phrase logs; `data_export.rs` omits `encrypted_credential`; `keystore::custody::find_plaintext` scan | End-to-end sentinel run scans `/proc/<pid>/cmdline` (or launched argv), logs, Postgres chat/memory rows, workspace files, and data export JSON; zero occurrences                                                                                        |
| Cross-user or admin access                                                                    | `FORCE ROW LEVEL SECURITY` (`owner-only`) on all three tables (including `custom_connector_events`); broker re-opens `DataContext` per request; `VaultContext` per actor                                                                       | User B and Admin query/seal/invoke User A's connector, setup session, and event log; all return 404/403 or empty                                                                                                                                        |
| Prompt injection triggers unapproved REST or MCP write                                        | Broker marks thread `OutsideSource::ConnectedService`; `ReadOnly` surrogate rejects REST `POST`/`PUT`/`PATCH`/`DELETE` and any MCP `tools/call` not in `owner_approved_readonly_mcp_tools`                                                     | (1) Tainted turn with `ReadOnly` surrogate attempts HTTP `DELETE`; broker returns `403`. (2) Tainted turn with `ReadOnly` surrogate sends MCP `POST` `tools/call` for a mutating/unapproved tool (even if classifier-sorted read); broker returns `403` |

### Known Limits (Stated Honestly)

1. **Adversarial upstream encoding:** If an owner-approved host deliberately transforms a secret
   (e.g. hex-encodes, reverses, or drips 1 byte per response), value-based scrubbing cannot catch
   it. Owner confirmation of `allowed_hosts` is the primary confidentiality boundary; scrubbing is
   defense-in-depth against accidental echoes.
2. **Non-Linux host confinement (macOS and Windows):** Per `rust-spike/agents/src/confine.rs:10-16,101-114`
   (**read in code**), OS-level confinement is enforced on Linux (Landlock) only today. On macOS
   and Windows, an agent or helper script runs as the same OS user as the Moss server and **can
   read** same-user files (including any headless key file on disk, the runner's secret file, and
   the server's data folder) and inspect same-user processes' environments (including active
   surrogate tokens). Surrogate isolation on macOS/Windows is therefore defense-in-depth against
   accidental leakage rather than a hostile-script kernel boundary until platform sandboxing
   (Seatbelt / AppContainer) or separate OS harness accounts ship.
3. **Remote semantics of owner-approved read endpoints:** If an owner explicitly adds an MCP tool
   to `owner_approved_readonly_mcp_tools` or a REST endpoint to `readonly_post_paths`, the broker
   permits it under a `ReadOnly` token; Moss cannot verify that the remote server itself is
   side-effect-free.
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
    are included in user exports (explicitly noting credentials are omitted).
- **Phase 4 PR (OAuth 2.0 + DCR):**
  - Add `custom_connector_dcr_failed` error & fallback remediation to `app-map-core.ts`.
- **Phase 5 PR (Searchable `CONNECTOR.md` & MCP unification):**
  - Update `rust-custom-connectors` feature description to cover cross-conversation search,
    helper scripts, and MCP broker routing.

---

## 7. Phased Build & Verification Plan

| Phase                                                              | Deliverables                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Verification Gate                                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **0a. Spec Approval**                                              | Ben approves this spec and settles the open questions (§9); open GitHub tracking issue(s) on project 2.                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Approved spec committed in `docs/superpowers/specs/`.                                                                                                                                                                                                                                                                                                                       |
| **0b. UI Design Gate**                                             | Front-end design discussion with Ben producing agreed mockups using `@moss/ui` / `jds-*` primitives (including empty, loading, LAN-warning, and `needs_reauth` states) for the sealed setup page, `/settings/connectors`, and chat cards.                                                                                                                                                                                                                                                                                                                | Agreed mockups committed in `docs/superpowers/specs/` before any product code.                                                                                                                                                                                                                                                                                              |
| **1. Schema, Sealed Store & Egress Engine**                        | Owning-package SQL (`packages/integrations/sql/` if unified) for `app.custom_connectors`, `app.custom_connector_setup_sessions`, and `app.custom_connector_events` (`FORCE RLS`, `owner-only`); `SecretCipher::connectors` persistence; shared safe-egress engine (`rust-spike/connector-broker/`) supporting DNS pinning, `Policy::none()`, 3-hop redirect cap, custom ports, explicit opt-in LAN hosts, and unconditional metadata-IP blocks; extend `rust-spike/tools/check-safety-rules.sh` (folder scan + Rule 3 narrow `expose_secret` allowlist). | Unit + Postgres RLS tests (owner vs other user vs admin across all 3 tables); negative-control SSRF, DNS-rebinding, redirect, and DB-plaintext tests observed failing with guards removed.                                                                                                                                                                                  |
| **2. Surrogate Broker & Redaction**                                | Loopback Axum surrogate broker (`moss_surr_*` env-only grants, REST + MCP `tools/call` scope enforcement, header allowlist, value-aware + SSE echo scrubbing, `OutsideSource::ConnectedService` tainting); extend `safety-core/src/redact.rs`, `agents/src/redact.rs`, and `chat_steps.rs` for `moss_surr_*` and active-token scrubbing.                                                                                                                                                                                                                 | End-to-end sentinel leak suite across broker, logs, chat steps, streamed text, argv, and MCP `tools/call` gating — every guard verified by negative control.                                                                                                                                                                                                                |
| **3. Sealed UI & `/settings/connectors`**                          | Owner-only sealed setup page (API key, Bearer, Basic, host-allowlist & LAN confirmation, Save & Test), `/settings/connectors` management UI (view, edit hosts, ask-first toggle, owner read-only MCP/POST allowlist, rotate, disable, delete, owner-only activity log), chat-block on all sealed/management routes, `data_export.rs` metadata-only support, and App Map updates in the same PR.                                                                                                                                                          | Live-path UI proof on a real dev instance (owner signup → propose → sealed entry → verified masked/cleared DOM → broker call → rotate/delete → export scan); `app-map-integrity.test.ts`, `check:design-tokens`, `check:ui-classes`.                                                                                                                                        |
| **4. OAuth 2.0 (PKCE + DCR) & Refresh**                            | Host-side RFC 9728 / 8414 discovery and RFC 7591 DCR via SSRF-guarded egress; owner-browser auth flow with callback + loopback paste-back fallback; locked transparent token refresh (`credential_lock` pattern); `needs_reauth` detection and sealed recovery; App Map update for `custom_connector_dcr_failed`.                                                                                                                                                                                                                                        | Local OAuth 2.0 + DCR stand-in server proving discovery, DCR, PKCE, token exchange, concurrent refresh, and `invalid_grant` → `needs_reauth` recovery with zero token leakage.                                                                                                                                                                                              |
| **5a. Legacy Integrations Re-Encryption**                          | _(Required if §9 Q1 unifies with `app.integration_connections`.)_ Idempotent migration re-sealing existing rows from `SecretCipher::integrations` (`JARVIS_INTEGRATIONS_SECRET_KEY`) to `SecretCipher::connectors` (`connector-key` in keystore custody): installs without the legacy key or with zero rows succeed cleanly as a no-op; any row whose legacy key is missing/unopenable transitions to `status = 'needs_reauth'` (never crashing startup and never dropping metadata); retire `JARVIS_INTEGRATIONS_SECRET_KEY` only after migration.      | Fixture tests covering (1) fresh install with no legacy env var, (2) install with valid legacy key re-encrypting rows intact, and (3) install with missing/wrong legacy key marking rows `needs_reauth` without breaking startup.                                                                                                                                           |
| **5b. `CONNECTOR.md`, Confined Scripts, Search & MCP Unification** | `VaultContext` storage at `connectors/<slug>/` bridged into agent `work/connectors/`; `custom_connector_*` tools (`propose_setup`, `list`, `search`, `read`, `save_doc`, `save_script`, `call`, `exec` under `moss-confine` + `env_clear()`); metadata-only job indexing `CONNECTOR.md` into `app.memory_chunks` (`source_kind = 'custom_connector'`); route `rust-spike/integrations/host/` MCP discovery & calls through the shared broker; App Map update.                                                                                            | Live-path proof against one REST API stand-in and one OAuth/DCR Streamable HTTP MCP stand-in: Conversation 1 authors `CONNECTOR.md` + script → owner seals creds → read + approved write succeed → fresh Conversation 2 discovers & reuses connector; negative-control confined-script env/fs escape test; zero sentinels in workspace, embeddings, chat DB, logs, or argv. |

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
   `/settings/connectors` screen, and one surrogate broker (with Phase 5a re-encryption from
   `SecretCipher::integrations` to `SecretCipher::connectors`) so existing MCP connections inherit
   SSRF pinning, OAuth/DCR, keystore custody, and surrogate isolation instead of running two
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
4. **Helper-script execution boundary?**
   _Recommendation:_ **Tool-mediated (`custom_connector_exec` / `custom_connector_call`)** running
   under per-account `moss-confine` + `env_clear()`, so each run receives only that connector's
   ephemeral, method-scoped surrogate token via env, inherits zero Moss server env vars, stays
   clean of `argv`, integrates with approval cards, and taints the thread automatically — rather
   than exporting persistent broker tokens into general Bash sessions.
5. **Stdio MCP servers?**
   _Recommendation:_ **Out of scope for v1** (REST APIs + Streamable HTTP MCP only), because local
   stdio binaries making direct outbound TLS calls cannot be isolated with HTTP surrogate tokens.
6. **Where `CONNECTOR.md` and scripts live on disk?**
   _Recommendation:_ Canonical per-account vault (`connectors/<slug>/`, bridged into the agent's
   confined workspace) rather than the user's synced personal Notes/Obsidian folder, keeping
   executable helper scripts out of synced note trees while still indexing `CONNECTOR.md` for
   search and displaying it in `/settings/connectors`.
7. **Per-connector write & MCP tool approval default?**
   _Recommendation:_ Start every connector with **`Ask me first for writes = On`** for REST
   mutations and **all MCP `tools/call` invocations** (enforced at both chat approval and broker
   scope), with an owner-only toggle plus owner-confirmed `readonly_post_paths` and
   `owner_approved_readonly_mcp_tools` allowlists in `/settings/connectors`.
