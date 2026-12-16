# F116: Moss Chat Acts Through Its Own App and Reads Its Own Code — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Port "Moss acts through its own app and reads its own code" into Rust Moss (`rust-spike/`) as server tools offered to every agent kind (Claude, Codex, OpenCode), wire YOLO and the outside-content mark per Ben's 2026-10-11 and 2026-12-16 rulings, render call-action approval cards and receipts matching the agreed mockup, and prove every security boundary fails closed when its guard is removed.

**Tracking:** Herdr task `JS-684` (F116). Approved specs: `docs/superpowers/specs/2026-12-16-moss-chat-like-claude-code-design.md` (§3.2, §3.4; Ben chose **1a** no server shell, **4a** read-only source pack shipped inside the app for that exact version, **5a** all agent kinds together via server tools) and `docs/superpowers/specs/2026-10-05-moss-acts-through-app-design.md` (issue `#3065`). Mockup: `docs/superpowers/specs/mockups/moss-chat-like-claude-code/3-action-card.html`.

**Architecture:** Three `_moss`-scoped server tools (`app_findAction`, `app_readSource`, `app_callAction`) execute in `moss-server` over the existing runner `ToolBridge` so Claude, Codex, and OpenCode share identical tools and policy. At startup, `moss-server` builds and validates a route catalog covering every registered shell HTTP route and every module manifest route, failing startup if any route lacks a risk class or violates method/block/consent invariants. `app_readSource` serves bounded public excerpts from a deterministic `source.pack` archive built into developer previews and release bundles (`build.sh` and `stage-install.py`). `app_callAction` mints an in-memory single-use pass (act-as grant, seconds TTL, never exposed in prompts, tool results, headers, or logs), dispatches through the server's own front-door Axum `Router` (preserving update-fence, host/origin policy, module enablement, admin checks, Wellness AI consent, and PostgreSQL RLS), strips sign-in headers, and runs every response through the secret cleaner. `GatewayHost` resolves per-call `ToolFacts` and live `CallFacts` (`yolo` + durable/in-turn outside-content mark in `app.chat_conversation_provenance`) from the server so marked writes ask when YOLO is off, marked writes run when YOLO is on, and destructive or outbound actions always ask.

**Tech Stack:** Rust 1.95.0 (`rust-spike/shell/app`, `rust-spike/shell/ui`, `rust-spike/shell/attachments`, `rust-spike/module-host`, `rust-spike/network`, `rust-spike/safety-core`, `rust-spike/agents`), Axum 0.8, Leptos SSR/CSR, PostgreSQL RLS (`app.chat_conversation_provenance`, `app.instance_settings`, `app.preferences`), Python release packaging (`rust-spike/shell/tools/`). All build and test scratch output lives under `/mnt/unity-nvme2/work/moss/js-f116/`.

---

## Ranked Architectural Forks

1. **Route classification storage and startup verification**
   - **Option 1 (Chosen): `chat` metadata on `modules/*/moss.module.json` (`"class": "read" | "write" | "destructive" | "blocked"`) + typed shell route inventory verified at `moss-server` startup.** Axum 0.8 compiles routes into private `matchit` trees and does not support runtime route reflection. Registering shell API routes through a `CatalogRouter` / per-crate declared route inventory (backed by a structural `.route(` scan test) plus `chat` fields on all 402 routes in `modules/*/moss.module.json` lets `moss-server` validate every shell and module route synchronously before `tls::serve_switched` (`rust-spike/shell/app/src/main.rs:778-812`). Using `"class"` (matching `packages/module-sdk/src/route-chat.ts`) also preserves the exact single `"risk": "destructive"` count asserted by `rust-spike/shell/tools/chat-part4d-removals.py:43-52`.
   - **Option 2: Host-only central table for all 402 module routes without touching `moss.module.json`.** Keeps module manifests unchanged, but divorces route risk classes from module manifests—contradicting §3.2 ("built at startup from the shell routes and module manifests") and allowing new manifest routes to drift from their module package.
   - **Option 3: Runtime Axum reflection only.** Impossible on Axum 0.8 without forking Axum because `PathRouter` hides route templates.

2. **Read-only source pack format (§3.2, Decision 4a)**
   - **Option 1 (Chosen): Single deterministic `source.pack` file staged beside `moss-server` by `build.sh` and `stage-install.py`.** Public Rust and module sources (`rust-spike/**/src/**`, `modules/**` excluding `target`, `tests`, `proof`, `fixtures`, `tools`, `.env*`, keys) total ~1,436 files (~11.3 MB raw, ~2.5 MB compressed). Packaging them into one deterministic indexed file `source.pack` registers one entry in `install-manifest.json`, automatically ships across Linux, macOS, and Windows package builders (`layout()` copies `manifest["files"]`), avoids Windows `PATH_LIMIT = 259` (`rust-spike/shell/windows-packages/build.py:13`), and guarantees `app_readSource` never touches raw filesystem paths.
   - **Option 2: Unpacked `source/` directory tree inside the staged install.** Inflates `install-manifest.json` by ~1,436 entries, risks Windows `PATH_LIMIT = 259` failures on deep workspace paths, and tempts filesystem path resolution.
   - **Option 3: `include_bytes!` embedded directly into the `moss-server` binary.** Bloats every test/dev link of `moss-server` and keeps megabytes mapped in RSS even when `app_readSource` is never called.

3. **Front-door action call and single-use pass (§3.2, §3.4)**
   - **Option 1 (Chosen): In-process `Router::oneshot` through the full front-door `app` router (`update_fence` + `web::router` `boundary`/`guarded` + `n.policy.check_why`) using an internal-only `ActAsGrants` single-use pass.** `safety_core` handlers (`/api/me` at `rust-spike/safety-core/src/auth.rs:1019-1024`, `/api/connectors/accounts` at `views.rs:86,170`, `/api/admin/*` at `admin.rs:76`) call `auth::resolve_access` a second time after `network::web::guarded` (`rust-spike/network/src/web.rs:403`). Consuming the single-use pass once in `guarded`, stripping the pass header and any caller `Cookie`/`Authorization` headers before handlers execute, rejecting any pass arriving without the internal front-door dispatch marker (so an external TLS socket can never present the header even theoretically), and having `safety_core` handlers read the verified `Extension<AccessContext>` guarantees **one pass = one request** through the exact front-door middleware stack.
   - **Option 2: Loopback TCP/TLS HTTP call to `127.0.0.1:<port>`.** Exposes the grant header parser on external sockets, requires trusting self-signed/ephemeral test certs during router tests, and adds socket flakiness under high test concurrency.

---

## Determinism Boundary & Verified Seams

### Determinism Boundary (AI Feature Guardrails)

- **Deterministic server code owns:** route catalog construction, startup failure on missing/invalid risk classes, blocked-route refusal, Wellness AI-consent and promised-withheld enforcement, single-use pass minting/expiry/single-consumption, sign-in header stripping, secret cleaning, YOLO setting lookup, durable and mid-turn outside-content marking (`app.chat_conversation_provenance`), approval routing (`approvals::route`), and server-authored approval card titles, warnings, field diffs, and receipts. Approval cards and receipts never trust model-supplied risk labels or narrative claims.
- **Model owns at most two jobs:** selecting which route or source file to query/call (`app_findAction`, `app_readSource`, `app_callAction`) and supplying parameter JSON.
- **Prompt budget:** Standing-instructions guidance added to `rust-spike/shell/app/src/chat_instructions.rs` stays under **150 words** (enforced by unit test) and carries no classification tables or policy rules.

### Verified Codebase Seams (`file:line`)

- **Database migrations already active in Rust:** `rust-spike/bundled-db/src/migrate.rs:19-47` already runs `packages/chat/sql` and `packages/settings/sql`, so `app.chat_conversation_provenance` (`packages/chat/sql/0291_chat_conversation_provenance.sql:1-64`), `chat_threads_initialize_provenance` (`packages/chat/sql/0293_chat_automatic_action_reservations.sql:65-80`), `app.instance_settings`, and `app.preferences` already exist with RLS (`jarvis_app_runtime` can only insert/update `tainted_at IS NOT NULL`).
- **Runner & Gateway static facts gap:** `rust-spike/agents/src/bin/moss-runner.rs:282-284` and `rust-spike/agents/src/runner.rs:487,680-684` pass `plain_facts()` (`CallFacts::default()`), and `rust-spike/agents/src/gateway.rs:228-231` routes solely on static `ToolDef.facts` without per-call resolution.
- **YOLO vs outside-content mismatch:** `rust-spike/agents/src/approvals.rs:167-174` forces `YoloConfirm` when `call.tainted && !call.marked`, and `rust-spike/shell/attachments/src/lib.rs:395-406` (`require_write_approval`, called from `rust-spike/shell/app/src/runner_data.rs:297-299`) mutates write tools to `confirm_under_yolo = true` when attachments exist—contradicting §3.4 and Ben's 2026-10-11 ruling (`#3417`: YOLO on runs marked writes; destructive and outbound sends still ask).
- **Front-door auth double-resolution:** `rust-spike/network/src/web.rs:368-414` (`guarded`) resolves `AccessContext` and inserts `Extension(AccessContext)`, while `rust-spike/safety-core/src/auth.rs:1023`, `views.rs:86,170`, and `admin.rs:76` re-run `auth::resolve_access` from raw `HeaderMap`.
- **Origin & Host enforcement:** `rust-spike/network/src/policy.rs:100-137` requires `Host` matching a configured local authority and `Origin` matching that authority on every non-`GET`/`HEAD` request.
- **Secret cleaner & module credential sanitizer:** `rust-spike/safety-core/src/redact.rs:1-120` scrubs secret-named JSON keys, bearer/JWT/API tokens, URLs with userinfo, and PEM blocks; `rust-spike/module-host/src/credentials.rs` (`ServicePorts::sanitize_chat`) scrubs stored module/connector secret values.
- **Release & install staging:** `rust-spike/shell/build.sh:1-85`, `rust-spike/shell/tools/stage-install.py:16-95`, and `rust-spike/shell/tools/uninstall.py:15-55` govern staged files and allowed install namespaces (`ALLOWED_FILES` / `install-manifest.json`).
- **Action card UI & styles:** `rust-spike/shell/ui/src/chat_cards.rs:1-130` and `rust-spike/shell/assets/shell-extra.css:94-112` render `.action-request-card` and `DoneRow`; `docs/superpowers/specs/mockups/moss-chat-like-claude-code/mockups.css:215-227` and `build.py:112-154,290-314` define `.chatd-was`, `.chatd-receipt`, and the 11px `.action-request-preview__label` floor.

---

## Security Protections & Guard-Removal Matrix

Every row below must have an automated test **observed failing (`rc=101`) when its single guard is removed** in an isolated scratch copy under `/mnt/unity-nvme2/work/moss/js-f116/` and **passing (`rc=0`) with the guard present**:

| #   | Security Protection                                                                                                                                                                                                                                                                                         | Guard Location                                                        | Negative-Control Removal & Failing Test                                                                                              |
| --- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| G1  | Startup fails if a shell or module route lacks a risk class                                                                                                                                                                                                                                                 | `route_catalog::validate_entry` / `CatalogRouter`                     | Omit risk class on one route → startup builder test fails (`rc=101`) when check is bypassed                                          |
| G2  | Startup fails on invalid method/block rules (`GET` write/destructive, `DELETE` read/write, always-blocked path marked callable)                                                                                                                                                                             | `route_catalog::check_invariants`                                     | Relax method/always-blocked invariant → catalog invariant test fails (`rc=101`)                                                      |
| G3  | Single-use pass created/used on server only, expires in seconds, consumed once, rejected on external sockets, never in prompt/tool result                                                                                                                                                                   | `safety_core::act_as::ActAsGrants` + `network::web::guarded`          | Skip single-use `.remove()` or internal-dispatch check or leak header → replay / external-socket / prompt-leak test fails (`rc=101`) |
| G4  | Sign-in headers stripped (`Cookie`, `Authorization` stripped/refused on request; `Set-Cookie` stripped on response)                                                                                                                                                                                         | `app_actions::call_front_door` + `network::web::guarded`              | Forward `Cookie`/`Authorization` or keep `Set-Cookie` → header-stripping test fails (`rc=101`)                                       |
| G5  | Secret-returning & self-authority routes always blocked (`/api/auth/*`, `/api/chat/approvals/*`, `/api/onboarding/provider-login/*`, `/api/modules/{module}/keys*`, `POST /api/ai/providers`, `/api/companion/*`, `/api/notifier/*`, `/api/me/yolo`, `/api/admin/yolo/*`, `POST /api/modules/policy`, etc.) | `route_catalog::is_always_blocked` + `app_actions::preflight`         | Bypass blocked preflight check → blocked-route refusal test fails (`rc=101`)                                                         |
| G6  | Every `app_callAction` result passes the secret cleaner (`safety_core::redact` + module credential redaction)                                                                                                                                                                                               | `app_actions::clean_result`                                           | Bypass `clean_result` → planted secret token/field reaches tool result and fails (`rc=101`)                                          |
| G7  | Admin routes stay admin-only; admin gains no private-data bypass                                                                                                                                                                                                                                            | Front-door `AccessContext` + PostgreSQL RLS                           | Bypass actor binding / admin check → member reaches admin route or admin reads member's private rows, failing test (`rc=101`)        |
| G8  | Wellness AI-consent off refuses `app_callAction`; consent on still withholds therapy notes and raw medication lists/rows                                                                                                                                                                                    | `route_catalog` Wellness rules + `app_actions::check_consent`         | Skip consent or promised-withheld check → Wellness privacy test fails (`rc=101`)                                                     |
| G9  | Outside-content mark & YOLO (§3.4): outside content marks conversation; YOLO off asks on writes; YOLO on runs marked writes; destructive & outbound always ask                                                                                                                                              | `chat_provenance` + `GatewayHost` per-call facts + `approvals::route` | Skip taint mark, skip YOLO override on marked writes, or allow destructive under YOLO → provenance/YOLO matrix test fails (`rc=101`) |
| G10 | `app_readSource` serves only allowlisted public files from `source.pack` and rejects path traversal & secret-bearing excerpts                                                                                                                                                                               | `source_pack::SourcePack::read_excerpt`                               | Bypass path normalization or secret-excerpt scan → traversal/secret test fails (`rc=101`)                                            |

---

## Tasks

### Task 1: Manifest `RouteChat` Schema, Shell Route Inventory & Fail-Closed Startup Catalog (`app_findAction`)

**Files:**

- Modify: `rust-spike/module-host/src/manifest.rs`
- Modify: `modules/*/moss.module.json` (all 20 first-party manifests, 402 routes)
- Modify: `rust-spike/safety-core/src/{lib.rs,http.rs,auth.rs,admin.rs,views.rs}`
- Modify: `rust-spike/network/src/web.rs`
- Modify: `rust-spike/shell/attachments/src/{lib.rs,routes.rs}`
- Modify: `rust-spike/integrations/host/src/{lib.rs,routes.rs}`
- Create: `rust-spike/shell/app/src/yolo_routes.rs`
- Create: `rust-spike/shell/app/src/route_catalog.rs`
- Create: `rust-spike/shell/app/src/route_catalog_shell.rs`
- Modify: `rust-spike/shell/app/src/{main.rs,build.rs}`

**Exported Types & Signatures:**

```rust
// rust-spike/module-host/src/manifest.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteChatClass { Read, Write, Destructive, Blocked }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteContentOrigin { #[default] Own, Outside }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteConsentGate { #[default] None, Ai }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockedReason {
    AuthSession,
    SecretBearing,
    SelfAuthority,
    PrivacyPromise,
    BinaryStream,
    CompanionProtocol,
    InternalTransport,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RouteChat {
    pub class: RouteChatClass,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_because: Option<BlockedReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<RouteContentOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent: Option<RouteConsentGate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outbound: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub covered_by: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RouteChatDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<RouteContentOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent: Option<RouteConsentGate>,
}

// rust-spike/shell/app/src/route_catalog.rs
pub struct RouteCatalog { /* indexed immutable/reloadable catalog */ }
pub struct CatalogEntry {
    pub owner: RouteOwner, // Core or Module(String)
    pub method: http::Method,
    pub pattern: String,
    pub class: RouteChatClass,
    pub title: Option<String>,
    pub blocked_because: Option<BlockedReason>,
    pub content: RouteContentOrigin,
    pub consent: RouteConsentGate,
    pub outbound: bool,
    pub admin_only: bool,
    pub covered_by: Option<String>,
}
pub fn build_startup_catalog(
    shell_routes: &[DeclaredShellRoute],
    manifests: &[moss_module_host::manifest::Manifest],
) -> Result<RouteCatalog, CatalogError>;
pub fn find_actions(&self, query: Option<&str>, area: Option<&str>, enabled_modules: &BTreeSet<String>, is_admin: bool) -> Vec<ActionMatch>;
pub fn match_request(&self, method: &http::Method, path: &str) -> Option<(CatalogEntry, BTreeMap<String, String>)>;
```

- [ ] **Step 1: Write failing unit & structural tests for `RouteChat` parsing, startup fail-closed assertions, and `app_findAction` search**
  - Test cases (must fail before implementation):
    1. Unclassified shell route returns `Err(CatalogError::UnclassifiedRoute { .. })`.
    2. Unclassified module manifest route returns `Err(CatalogError::UnclassifiedRoute { .. })`.
    3. `GET` classified as `write`/`destructive` or `DELETE` classified as `read`/`write` returns `Err(CatalogError::MethodMismatch { .. })`.
    4. Any always-blocked route (`/api/auth/*`, `/api/chat/approvals/*`, `/api/onboarding/provider-login/*`, `/api/modules/{module}/keys*`, `POST /api/ai/providers`, `/api/companion/*`, `/api/notifier/*`, `/api/me/yolo`, `/api/admin/yolo/*`, `POST /api/modules/policy`, Wellness therapy-notes and raw medication lists/rows) classified other than `blocked` fails startup; non-blocked route missing `title` fails startup.
    5. Wellness routes without `consent: Ai` (when callable) fail startup.
    6. Structural scan test verifies every `.route(` across `rust-spike/shell/app/src`, `rust-spike/shell/attachments/src`, `rust-spike/network/src`, `rust-spike/safety-core/src`, and `rust-spike/integrations/host/src` (excluding test/example files and internal loopback-only model relay `/v1/*`) appears in `declared_shell_routes()`.
    7. `find_actions` ranks plain-word queries (`"theme"`, `"sharing"`, `"weather unit"`, `"backup"`), hides `blocked` routes, hides disabled modules' routes, and hides admin-only routes from non-admin callers unless queried as admin.

- [ ] **Step 2: Implement `RouteChat` on `manifest.rs`, classify all 20 `modules/*/moss.module.json` manifests, add `yolo_routes.rs`, and wire `route_catalog` into `main.rs` startup**
  - Add `/api/me/yolo` (`GET`, `PUT`), `/api/admin/yolo/instance` (`PUT`), `/api/admin/yolo/users` (`GET`), and `/api/admin/yolo/users/{id}` (`PUT`) in `yolo_routes.rs` reading/writing `app.instance_settings` (`yolo.instance_enabled`) and `app.preferences` (`yolo.allowed`, `yolo.enabled`) under RLS, all marked `blocked` (`SelfAuthority`) in `route_catalog_shell.rs`.
  - Wire `route_catalog::build_startup_catalog` into `rust-spike/shell/app/src/main.rs` before `tls::serve_switched` (exiting 1 on error) and refresh module entries when `modules::open` / `module_admin` activates or updates a module.

- [ ] **Step 3: Verify Task 1 tests and existing manifest gates**
  - Run:
    ```bash
    mkdir -p /mnt/unity-nvme2/work/moss/js-f116/target
    CARGO_TARGET_DIR=/mnt/unity-nvme2/work/moss/js-f116/target cargo +1.95.0 test -j 2 --manifest-path rust-spike/Cargo.toml -p moss-module-host -p moss-server route_catalog -- --test-threads=1 > /mnt/unity-nvme2/work/moss/js-f116/task1.log 2>&1; echo "EXIT=$?"
    python3 rust-spike/shell/tools/test_first_party_bundle.py > /mnt/unity-nvme2/work/moss/js-f116/task1-bundle.log 2>&1; echo "EXIT=$?"
    ```
  - Expected: both `EXIT=0`. Commit Task 1 files explicitly.

---

### Task 2: Deterministic Read-Only Source Pack & `app_readSource`

**Files:**

- Create: `rust-spike/shell/tools/build-source-pack.py`
- Create: `rust-spike/shell/tools/test_source_pack.py`
- Modify: `rust-spike/shell/build.sh`
- Modify: `rust-spike/shell/tools/stage-install.py`
- Modify: `rust-spike/shell/tools/uninstall.py`
- Modify: `rust-spike/shell/tools/test_install.py`
- Create: `rust-spike/shell/app/src/source_pack.rs`

**Exported Types & Signatures:**

```rust
// rust-spike/shell/app/src/source_pack.rs
pub const MAX_SOURCE_LINES: usize = 400;
pub const MAX_SOURCE_BYTES: usize = 16_000;

pub struct SourcePack { /* memory-backed or indexed read-only archive + version tag */ }

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceExcerpt {
    pub version: String,
    pub path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub total_lines: usize,
    pub truncated: bool,
    pub content: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceMatch {
    pub path: String,
    pub line: usize,
    pub preview: String,
}

impl SourcePack {
    pub fn open(path: &Path) -> Result<Self, SourcePackError>;
    pub fn list_or_search(&self, prefix: Option<&str>, query: Option<&str>, limit: usize) -> Result<Vec<SourceMatch>, SourcePackError>;
    pub fn read_excerpt(&self, rel_path: &str, start_line: usize, line_count: usize) -> Result<SourceExcerpt, SourcePackError>;
}
```

- [ ] **Step 1: Write failing Python packaging tests and Rust `source_pack` unit tests**
  - Test cases (must fail before implementation):
    1. `build-source-pack.py` is byte-identical across two runs on the same tree (deterministic file order, normalized LF, no timestamps/UIDs).
    2. `build-source-pack.py` includes public `rust-spike/**/src/**`, `modules/**/src/**`, `modules/*/moss.module.json`, and `packages/shared/src/app-map*.ts`, while excluding `target/`, `tests/`, `proof/`, `fixtures/`, `.env*`, `*.pem`, `*.key`, `*.pk8`, `*.mosspkg`, and any file containing a literal secret assignment or PEM private key header.
    3. `stage-install.py` stages `source.pack` and records its SHA-256 in `install-manifest.json`; `uninstall.py` permits `source.pack`.
    4. `SourcePack::read_excerpt` rejects `..`, leading `/`, backslashes, NUL bytes, non-allowlisted extensions, and unknown paths; caps responses at 400 lines and 16,000 bytes; and refuses any excerpt triggering the secret detector (`safety_core::redact::contains_secret_material` / PEM / literal credential assignment).

- [ ] **Step 2: Implement `build-source-pack.py`, stage wiring, and `source_pack.rs`**
  - Update `rust-spike/shell/build.sh` and `rust-spike/shell/tools/stage-install.py` to build `source.pack` alongside `moss-server`, and register `"source.pack"` in `rust-spike/shell/tools/uninstall.py`.
  - Load `source.pack` at `moss-server` startup from the binary's sibling stage folder (or explicit `Args::source_pack` override for unit fixtures).

- [ ] **Step 3: Verify Task 2 packaging and Rust unit tests**
  - Run:
    ```bash
    python3 -m unittest rust-spike/shell/tools/test_source_pack.py rust-spike/shell/tools/test_install.py > /mnt/unity-nvme2/work/moss/js-f116/task2-py.log 2>&1; echo "EXIT=$?"
    CARGO_TARGET_DIR=/mnt/unity-nvme2/work/moss/js-f116/target cargo +1.95.0 test -j 2 --manifest-path rust-spike/Cargo.toml -p moss-server source_pack -- --test-threads=1 > /mnt/unity-nvme2/work/moss/js-f116/task2-rs.log 2>&1; echo "EXIT=$?"
    ```
  - Expected: both `EXIT=0`. Commit Task 2 files explicitly.

---

### Task 3: Single-Use Act-As Pass, Front-Door Dispatch, Header Stripping & Secret Cleaning (`app_callAction`)

**Files:**

- Create: `rust-spike/safety-core/src/act_as.rs`
- Modify: `rust-spike/safety-core/src/{lib.rs,auth.rs,admin.rs,views.rs,redact.rs}`
- Modify: `rust-spike/network/src/web.rs`
- Create: `rust-spike/shell/app/src/app_actions.rs`
- Modify: `rust-spike/shell/app/src/{main.rs,chat_tools.rs}`

**Exported Types & Signatures:**

```rust
// rust-spike/safety-core/src/act_as.rs
pub const ACT_AS_HEADER: &str = "x-moss-act-as-grant";
pub const DEFAULT_GRANT_TTL: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug)]
pub struct InternalFrontDoorMark; // Request extension inserted ONLY by in-process front-door caller

pub struct ActAsGrants { /* Mutex<HashMap<[u8; 32], GrantEntry>> using constant-time verification */ }

pub struct GrantClaim {
    pub actor_user_id: Uuid,
    pub thread_id: Uuid,
    pub turn_id: String,
    pub method: http::Method,
    pub path: String,
}

impl ActAsGrants {
    pub fn new() -> Self;
    pub fn issue(&self, claim: GrantClaim, ttl: Duration) -> String;
    pub fn consume(&self, raw_token: &str, method: &http::Method, path: &str) -> Result<GrantClaim, ActAsError>;
}

// rust-spike/shell/app/src/app_actions.rs
pub struct AppActionCaller {
    pub catalog: Arc<RwLock<RouteCatalog>>,
    pub source_pack: Arc<SourcePack>,
    pub front_door: Arc<OnceLock<axum::Router>>,
    pub local_origin: String,
    pub local_authority: String,
    pub platform: safety_core::http::Platform,
    pub modules: crate::modules::Slot,
}

pub async fn execute_call_action(
    caller: &AppActionCaller,
    actor: &AccessContext,
    thread_id: Uuid,
    turn_id: &str,
    input: &serde_json::Value,
) -> Result<CallActionOutcome, AppActionError>;
```

- [ ] **Step 1: Write failing tests for single-use pass lifecycle, external-socket rejection, header stripping, admin/RLS isolation, Wellness consent, and secret cleaning**
  - Test cases (must fail before implementation):
    1. Grant expires after TTL (e.g., 10s / injectable clock), cannot be replayed on a second request (`401`), and fails if used for a different `method` or `path` than issued (`401`).
    2. A request arriving at `web::router` with `x-moss-act-as-grant` **without** `InternalFrontDoorMark` (simulating an external TLS socket client) or **with** `Cookie` or `Authorization` is refused (`401`) and never consumes or leaks auth.
    3. `guarded` consumes the pass once, verifies the user account is still `active` in `app.get_user_by_id`, strips `x-moss-act-as-grant` from `request.headers_mut()` before downstream handlers run, and inserts `Extension(AccessContext)`; `/api/me`, `/api/connectors/accounts`, and `/api/admin/users` succeed on a single pass without double-consuming.
    4. Caller-supplied `headers` in `app_callAction` (or `Cookie`/`Authorization` embedded in inputs) are rejected/stripped; response `Set-Cookie` headers are never returned; the minted pass string never appears anywhere in tool outputs, cards, receipts, or error strings.
    5. Admin routes (`/api/network/logging`, `/api/backups`, `/api/admin/users`) return `403` when `app_callAction` runs for a non-admin member; when `app_callAction` runs for an admin against user-scoped data routes (e.g., `/api/m/tasks/*`, `/api/notifications`, `/api/me/heartbeat/settings`), PostgreSQL RLS returns only the admin's own rows, never another member's rows.
    6. Wellness routes fail closed (`consent_off`) when the signed-in person's Wellness AI consent preference is off, and therapy notes / raw medication lists remain `blocked` (`PrivacyPromise`) even when consent is on.
    7. Every `app_callAction` response passes `safety_core::redact::redact_json` / `redact_text` plus active module credential-value scrubbing (`ServicePorts::sanitize_chat`) and is capped to 16,000 UTF-8 bytes.

- [ ] **Step 2: Implement `ActAsGrants`, `web::router` front-door consumption, `safety-core` `Extension<AccessContext>` reuse, and `app_actions.rs`**
  - Register `app_findAction`, `app_readSource`, and `app_callAction` as `_moss` server tools in `rust-spike/shell/app/src/chat_tools.rs` so `runner_data.rs` offers them to Claude, Codex, and OpenCode identically.

- [ ] **Step 3: Verify Task 3 tests across `safety-core`, `moss-network`, and `moss-server`**
  - Run:
    ```bash
    CARGO_TARGET_DIR=/mnt/unity-nvme2/work/moss/js-f116/target cargo +1.95.0 test -j 2 --manifest-path rust-spike/Cargo.toml -p safety-core -p moss-network -p moss-server app_actions -- --test-threads=1 > /mnt/unity-nvme2/work/moss/js-f116/task3.log 2>&1; echo "EXIT=$?"
    ```
  - Expected: `EXIT=0`. Commit Task 3 files explicitly.

---

### Task 4: Wire YOLO, Outside-Content Mark, Per-Call Gateway Routing & Standing Instructions (§3.4)

**Files:**

- Modify: `rust-spike/agents/src/{approvals.rs,gateway.rs,tool_bridge.rs,turn_tools.rs,runner.rs,bin/moss-runner.rs}`
- Modify: `rust-spike/agents/parity/ts-route.ts`
- Modify: `rust-spike/shell/attachments/src/{lib.rs,tests.rs}`
- Create: `rust-spike/shell/app/src/chat_provenance.rs`
- Modify: `rust-spike/shell/app/src/{runner_data.rs,runner_start.rs,chat_saved.rs,chat_approvals.rs,chat_instructions.rs}`

**Exported Types & Signatures:**

```rust
// rust-spike/agents/src/gateway.rs & tool_bridge.rs
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResolvedCall {
    pub tool_facts: ToolFacts,
    pub call_facts: CallFacts,
    /// Immediate deterministic refusal (e.g. blocked route, unknown route, consent_off) before any card is created.
    pub immediate_refusal: Option<serde_json::Value>,
}

// Added to ToolHost trait in rust-spike/agents/src/gateway.rs:
fn resolve(&self, module: &str, tool: &str, args: &Value) -> Result<Option<ResolvedCall>, HostError>;

// rust-spike/shell/app/src/chat_provenance.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutsideSource {
    Web,
    Notes,
    Mail,
    Attachment,
    ConnectedService,
    RecalledMemory,
    OutsideAppRoute,
}

pub async fn current_call_facts(db: &Database, access: &AccessContext, thread_id: Uuid) -> Result<CallFacts, anyhow::Error>;
pub async fn mark_outside_content(db: &Database, access: &AccessContext, thread_id: Uuid, source: OutsideSource) -> Result<(), anyhow::Error>;
pub async fn yolo_active(cx: &DataContext) -> Result<bool, tokio_postgres::Error>;
```

- [ ] **Step 1: Write failing tests for approval routing under YOLO + outside content, mid-turn tainting, and standing instructions**
  - Test cases (must fail before implementation):
    1. **Approval routing matrix (`approvals.rs` + `parity/ts-route.ts`):**
       - Clean thread, YOLO off: `Read` runs, `Write` runs (with receipt), `Destructive` asks, outbound `Write`/`Destructive` asks.
       - Outside-content-marked thread, YOLO off: `Read` runs, `Write` **asks**, `Destructive` **asks**, outbound **asks**.
       - Outside-content-marked thread, **YOLO on** (Ben's 2026-10-11 ruling `#3417` & §3.4): `Read` runs, `Write` **runs** (`YoloRun`, unless user pinned `AlwaysConfirm` or `confirm_under_yolo`), `Destructive` **asks** (`YoloConfirm`), outbound send **asks** (`YoloConfirm`).
       - Missing/unverified provenance row (`tainted: true, marked: false`, fail-closed corruption case): still asks even under YOLO.
    2. **Durable & mid-turn taint sources (`chat_provenance.rs` + `runner_data.rs`):**
       - Conversation is marked in `app.chat_conversation_provenance` (`tainted_at = now()`) as soon as any of the six §3.4 outside sources enters: (a) agent `Family::Web` (`WebFetch`/`WebSearch`) or outside-work-folder `Read`, (b) notes tool / notes route, (c) mail tool / mail route, (d) conversation attachments, (e) connected-service / outside-content module tools & `app_callAction` routes (`content: Outside`, e.g., connectors, news, weather, sports, people, backtrack), (f) recalled memory block injected into the session (`chat_saved.rs`).
       - Mid-turn causality: if step 1 of a turn reads outside content (e.g., `app_callAction` on `GET /api/m/news/feed` or agent `WebSearch`) and step 2 of the **same turn** calls a write (`PUT /api/me/weather-unit` or `tasks.create`), step 2 immediately sees `tainted = true, marked = true` via `ToolHost::resolve` and asks when YOLO is off (and runs when YOLO is on).
    3. **Attachment taint alignment (`rust-spike/shell/attachments/src/lib.rs`):**
       - Attachments mark the conversation via `OutsideSource::Attachment` rather than hardcoding `confirm_under_yolo = true` on every write tool, so attachments ask on writes when YOLO is off and follow Ben's §3.4 ruling when YOLO is on (while destructive and outbound tools still ask).
    4. **All agent kinds + no server shell (Decisions 1a & 5a):**
       - Verify `runner_data.rs` offers `app_findAction`, `app_readSource`, and `app_callAction` to Claude, Codex, and OpenCode sessions alike, and verify agent `Family::Bash` / shell asks remain denied on the server (`1a`).
    5. **Standing instructions (`chat_instructions.rs`):**
       - When app tools are present, instructions tell Moss in plain words (< 150 words added) that it can find and call app actions through its API and read its own source when unsure how a feature works, without embedding route lists or secrets.

- [ ] **Step 2: Implement `chat_provenance.rs`, `ToolHost::resolve` over `ToolBridge`, `approvals.rs` alignment, attachment taint wiring, and `chat_instructions.rs` update**
  - Update `chat_approvals.rs` so approving an `app_callAction` card binds to `(actor_user_id, thread_id, turn_id, "_moss", "app_callAction", canonical_method_path_query_body)` and executes the exact approved request once.

- [ ] **Step 3: Verify Task 4 tests and TypeScript parity check**
  - Run:
    ```bash
    CARGO_TARGET_DIR=/mnt/unity-nvme2/work/moss/js-f116/target cargo +1.95.0 test -j 2 --manifest-path rust-spike/Cargo.toml -p moss-agents -p moss-shell-attachments -p moss-server -- --test-threads=1 > /mnt/unity-nvme2/work/moss/js-f116/task4.log 2>&1; echo "EXIT=$?"
    ```
  - Expected: `EXIT=0` (including the 14,336-case `approvals` parity suite). Commit Task 4 files explicitly.

---

### Task 5: Action Card & Receipt UI (`3-action-card.html`)

**Files:**

- Modify: `rust-spike/shell/app/src/app_actions.rs` (server-authored card & receipt builder)
- Modify: `rust-spike/shell/ui/src/chat_cards.rs`
- Modify: `rust-spike/shell/assets/shell-extra.css`
- Modify: `rust-spike/shell/contract/src/lib.rs` (only if `DoneField` / `ApprovalCard` needs optional `before` value)

**Exported Types & Signatures:**

```rust
// Server-authored card construction in rust-spike/shell/app/src/app_actions.rs
pub fn build_approval_card(
    entry: &CatalogEntry,
    resolved_path: &str,
    query: Option<&serde_json::Value>,
    body: Option<&serde_json::Value>,
    current_before: Option<&serde_json::Value>,
    tainted_outside: bool,
) -> moss_module_host::chat_tools::PreparedCard;
```

- [ ] **Step 1: Write failing SSR markup and card-builder tests matching `3-action-card.html`**
  - Test cases (must fail before implementation):
    1. `build_approval_card` sets `title` to the catalog entry's plain-English `title` (never model prose), sets `danger: true` on `Destructive` or `outbound` entries, renders exact structured field rows (including `before → after` when prior setting state is readable), appends `"This can't be undone."` on destructive actions, and surfaces a plain outside-content notice when a write asks because outside content entered the conversation.
    2. `chat_cards.rs` renders `DoneRow` with class `chatd-receipt` and `<span class="chatd-was">{before}</span> → {after}` when `before` is present, and `shell-extra.css` sets `.chatd-was` strike-through, `.action-request-card { margin: 0 0 var(--space-4); }`, and `.action-request-card .action-request-preview__label { font-size: 11px; }` (11px minimum type floor).

- [ ] **Step 2: Implement server-authored `app_callAction` cards/receipts and `chat_cards.rs` / `shell-extra.css` updates**
  - Ensure card fields and preview values pass `safety_core::redact` before storage or rendering.

- [ ] **Step 3: Verify Task 5 UI SSR and card tests**
  - Run:
    ```bash
    CARGO_TARGET_DIR=/mnt/unity-nvme2/work/moss/js-f116/target cargo +1.95.0 test -j 2 --manifest-path rust-spike/Cargo.toml -p moss-shell-ui -p moss-server chat_cards -- --test-threads=1 > /mnt/unity-nvme2/work/moss/js-f116/task5.log 2>&1; echo "EXIT=$?"
    ```
  - Expected: `EXIT=0`. Commit Task 5 files explicitly.

---

### Task 6: Guard-Removal Security Verification (G1–G10), App Map & Repo Checks

**Files:**

- Create: `rust-spike/shell/tools/f116-guard-removals.py` (or `tests` driven against isolated scratch copy under `/mnt/unity-nvme2/work/moss/js-f116/removals/`, leaving worktree untouched)
- Modify: `packages/shared/src/app-map-rust-chat.ts`
- Modify: `tests/unit/app-map-integrity.test.ts` (if any new Rust feature/route assertion requires updating)

- [ ] **Step 1: Execute all 10 guard-removal negative controls (`G1`–`G10`) in an isolated scratch tree under `/mnt/unity-nvme2/work/moss/js-f116/removals/`**
  - Following AGENTS.md ("A script that copies the tree for a protection check must also copy `modules/` and use its own `CARGO_TARGET_DIR`"), copy `rust-spike/` and `modules/` into `/mnt/unity-nvme2/work/moss/js-f116/removals/tree`, and for each guard `G1`–`G10`:
    1. Run the targeted test protected → must exit `0`.
    2. Apply the single guard removal → must exit `101` with `FAILED` on the exact security assertion (not a compile error).
    3. Restore the guard → must exit `0`.
  - Command:
    ```bash
    F116_SCRATCH=/mnt/unity-nvme2/work/moss/js-f116/removals python3 rust-spike/shell/tools/f116-guard-removals.py > /mnt/unity-nvme2/work/moss/js-f116/task6-removals.log 2>&1; echo "EXIT=$?"
    ```
  - Expected: `EXIT=0` with all 10 `REMOVAL G1..G10: protected rc=0; removed rc=101; restored rc=0` lines logged for the proof artifact.

- [ ] **Step 2: Update `packages/shared/src/app-map-rust-chat.ts` and rebuild/verify the app map & repo checks**
  - Update `RUST_CHAT_FEATURES` (`rust-chat-standing-instructions`, `rust-chat-attachments`, and new `rust-chat-acts-through-app`) and `RUST_CHAT_REMEDIATIONS` in `packages/shared/src/app-map-rust-chat.ts` so Moss's app map truthfully describes finding and calling app actions, reading shipped public source, single-use server passes, blocked secret routes and secret cleaning, and YOLO vs outside-content approval rules.
  - Format **only** touched Rust files with `cargo +1.95.0 fmt -- <touched files>` and run repo checks:
    ```bash
    pnpm build:app-map > /mnt/unity-nvme2/work/moss/js-f116/app-map-build.log 2>&1; echo "EXIT=$?"
    pnpm vitest run tests/unit/app-map-integrity.test.ts > /mnt/unity-nvme2/work/moss/js-f116/app-map-test.log 2>&1; echo "EXIT=$?"
    pnpm check:file-size > /mnt/unity-nvme2/work/moss/js-f116/file-size.log 2>&1; echo "EXIT=$?"
    pnpm typecheck > /mnt/unity-nvme2/work/moss/js-f116/typecheck.log 2>&1; echo "EXIT=$?"
    pnpm lint > /mnt/unity-nvme2/work/moss/js-f116/lint.log 2>&1; echo "EXIT=$?"
    pnpm format:check > /mnt/unity-nvme2/work/moss/js-f116/format.log 2>&1; echo "EXIT=$?"
    ```
  - Expected: all `EXIT=0`. Commit Task 6 files explicitly.

---

### Task 7: Live Throwaway-Instance Browser Proof, Review Rounds, Proof Artifact & PR

- [ ] **Step 1: Fresh-eyes read-only code review (up to 2 rounds)**
  - Run read-only reviewer against `git diff main...HEAD`, the task brief, and `~/.config/herdr-core/templates/reviewer.md`.
  - Fix every `blocker` and `major` finding, commit, re-review if needed, and record each round on its commit via `herdr-task reviewed JS-684`.

- [ ] **Step 2: Live E2E proof on an isolated throwaway instance**
  - Claim a port in `5180-5299` via `devports claim js-684` (never 5173, never 1533, never Ben's server or live dev DB).
  - Stage a full build (including `source.pack` and bundled modules) and throwaway PostgreSQL instance under `/mnt/unity-nvme2/work/moss/js-f116/instance/`.
  - Open the real UI in `herdr-browser` (`AGENT_BROWSER_ARGS='--no-sandbox,--force-prefers-reduced-motion'`) and capture real screenshots + server/thread verification for all three required journeys:
    1. **Chat changes a setting by calling the app:** Ask Moss in chat to change a real setting (e.g., Weather temperature unit or notification digest / heartbeat setting), observe `app_findAction` + `app_callAction` succeed with a receipt, and screenshot the setting screen reflecting the new value.
    2. **Chat explains a feature by reading its source:** Ask Moss how a feature works under the hood (e.g., how Today's briefing or proactive scan picks items, or how act-as passes expire), observe `app_readSource` read from `source.pack`, and screenshot the grounded plain-English answer.
    3. **A destructive action asks:** Ask Moss to perform a destructive action (e.g., clear legacy network sharing or delete a record/mute), observe execution pause on the approval card matching `3-action-card.html` (plain title, exact fields, `"This can't be undone."`, red destructive confirm button), and screenshot the live drawer card before confirming/cancelling.
  - Stop the throwaway server, runner, and database; release the port with `devports release <port>`.

- [ ] **Step 3: Publish proof recipe artifact, clean `/mnt/unity-nvme2/work/moss/js-f116/`, open PR, and mark ready**
  - Publish one `herdr-artifact guide` titled `"F116: Moss chat step 2 - Moss acts through its own app and reads its own code · Proof"` with 3-part TL;DR, real screenshots and guard-removal outputs with one-line captions, and an explicit `"Not proven"` list.
  - Delete `/mnt/unity-nvme2/work/moss/js-f116/` completely and confirm `git status` is clean.
  - Push branch `task/684-moss-chat-like-claude-code-step-2-moss-a`, open PR against `main` with a plain-English `Added` release note (do **not** merge), and run `herdr-task ready JS-684 --proof <id>`.

---

## Kill Gate

- **Owner:** Ben.
- **Criteria to keep vs simplify/revert after 2 weeks of daily use:**
  1. Zero secret-bearing values, raw credentials, or act-as passes ever appear in a chat prompt, tool result, approval card, or log (`0` tolerance; immediate kill/block on any breach).
  2. When Ben asks Moss to change a setting, inspect how a feature works, or manage modules/data that have an app route, Moss finds and completes (or cleanly asks approval for) the action without hallucinating routes or falling back to "go click Settings → …" in at least 4 of 5 real requests.
  3. Startup route-catalog enforcement adds zero silent unclassified routes across PRs, and `source.pack` adds less than 5 MB to the staged release bundle.
