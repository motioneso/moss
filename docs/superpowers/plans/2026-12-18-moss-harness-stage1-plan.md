# Moss harness stage 1, a front end for herdr: build plan

- Status: **Draft.** Builds only after Ben approves the spec.
- Task: JS-722 (F154)
- Spec: `docs/superpowers/specs/2026-12-18-moss-harness-stage1-spec.md`
- Design: `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design.md`, section 6
- Date: 2026-12-18

This plan carries decisions: crate and file paths, signatures, DDL, routes, tests and checks. It
carries no function bodies (plan-build section 2).

## Shape

Two phases with a kill gate between them.

| Phase | Parts | What it proves                                                                                      |
| ----- | ----- | --------------------------------------------------------------------------------------------------- |
| 1     | P1–P2 | Moss can drive herdr through herdr's own service: same statuses, stable chats, send and accept work |
| 2     | P3–P7 | Moss links, keeps chats, shows them, takes orders from approved devices, and remembers              |

Phase 1 touches no Moss server code, database or screen. It is cheap to throw away. Phase 2 is planned
to contract level; each builder re-checks the seams it touches before starting.

| Part | Builder-sized unit                                                  | Depends on | Live proof                                                                   |
| ---- | ------------------------------------------------------------------- | ---------- | ---------------------------------------------------------------------------- |
| P1   | Backend seam crate, its types, the fake backend, the contract suite | —          | Contract suite output                                                        |
| P2   | herdr adapter and a probe command                                   | P1         | Parity report against herdr's own window on the real server                  |
| —    | **Kill gate**                                                       | P2         | Coordinator reports; Ben decides                                             |
| P3   | Storage, linking, the server-held adapter, overview routes          | gate       | Start links on a dev instance; overview route matches the probe              |
| P4   | Chat keeping and history import, with their routes                  | P3         | A new coordinator message lands in storage; import counts                    |
| P5   | Drawer, agent chat with composer, device check, dot colours         | P4         | Browser test on a dev instance; a sent message reaches a scratch coordinator |
| P6   | Agents pages, task board with Accept, Move from herdr               | P4         | Browser test; Accept on a scratch task; import card counts                   |
| P7   | Search, recall tool, notes section, facts switches, export          | P4         | A recall answer quoting an agent chat; the day's notes section               |

P5 and P6 can run in parallel after P4. P7 can run in parallel with P5 and P6.

## Verified seams

Read on 2026-12-18 in this worktree unless marked otherwise.

| Seam                                                                             | Evidence                                                                                        |
| -------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| Migrations: one runner, chat SQL in `packages/chat/sql`, checksums refuse edits  | `rust-spike/bundled-db/src/migrate.rs:19` (folder list, chat at :29)                            |
| Migration numbers are shared repo-wide; highest today is 0373                    | `scripts/check-migration-collisions.ts`; a folder scan on 2026-12-18                            |
| Chat threads have a `surface` column with a format check                         | `packages/chat/sql/0174_chat_surface.sql:3-8`                                                   |
| chat-store filters every thread query on the drawer surface                      | `rust-spike/chat-store/src/lib.rs:31-38`, `:277-284`, `:350-356`                                |
| Only the drawer surface may hold a main thread                                   | `packages/chat/sql/0299_*` (constraint `chat_threads_main_eligible`)                            |
| Chat RLS for the app role, with shares in four policies                          | `packages/chat/sql/0025_chat_owner_or_share.sql:11-80`                                          |
| Worker role may insert only main drawer threads and heartbeat or notice messages | `packages/chat/sql/0345_chat_heartbeat_worker_publish.sql:11-32`; `0342_*:33`; `0306_*:152-171` |
| Shares are rows keyed by resource type and id                                    | `infra/postgres/migrations/0017_shares.sql:3-11`                                                |
| Owner-listing helper pattern for work with no actor yet                          | `packages/chat/sql/0343_chat_heartbeat.sql:162-179` (`app.list_heartbeat_due_owners`)           |
| Message origin record (version, kind)                                            | `rust-spike/chat-store/src/lib.rs:219-221`                                                      |
| Drawer panel, client-side Leptos, polls while a turn runs                        | `rust-spike/shell/ui/src/chat.rs:202-218`, `:507-516`, `:822`                                   |
| Chat routes registered in the shell                                              | `rust-spike/shell/app/src/shell_routes.rs:147-175`                                              |
| Chat embedding keeps one chunk per thread (deletes by thread, then inserts)      | `rust-spike/host-jobs/src/model_jobs.rs:568-600`                                                |
| `memory_chunks.source_kind` is a named CHECK list                                | `packages/memory/sql/0040_memory_chat_source.sql:5-8`                                           |
| `memory_facts` has no space column; episodes have their own source-kind CHECK    | `packages/memory/sql/0118_memory_graph_substrate.sql:36-100`                                    |
| Recall reads only source kind `chat`                                             | `rust-spike/chat-store/src/lib.rs:900-911`                                                      |
| Follow-up jobs per saved turn (embed, facts, archive)                            | `rust-spike/shell/app/src/chat_saved.rs:350`                                                    |
| Fact extraction marks a fact volunteered from the model's word                   | `rust-spike/host-jobs/src/extract_facts.rs:375`, `:620`                                         |
| Daily archive includes every surface except private and meeting chats            | `rust-spike/host-jobs/src/archive_job.rs:290-300`                                               |
| Job kinds declared in one table                                                  | `rust-spike/host-jobs/src/lib.rs:76` (`struct Kind`)                                            |
| Job worker runs in the server process with injected services                     | `rust-spike/shell/app/src/main.rs:813`                                                          |
| The server already holds a long-lived connection manager                         | `rust-spike/shell/app/src/modules.rs:359-363` (`ServerModules`, IMAP idle)                      |
| Admin check                                                                      | `rust-spike/shell/app/src/yolo_routes.rs:210-216` (`app.current_actor_is_admin()`)              |
| A request's paired device                                                        | `rust-spike/shell/app/src/companion.rs:476` (`device_of`), pairing at `:201`, `:303`, `:371`    |
| Vault writes through an access-checked context                                   | `rust-spike/vault/src/lib.rs:341-354` (`VaultContext`)                                          |
| Secret redaction                                                                 | `rust-spike/safety-core/src/redact.rs:95`                                                       |
| Export includes every chat thread                                                | `rust-spike/host-jobs/src/export_sql.rs:256-290`                                                |
| Theme list and appearance save                                                   | `rust-spike/shell/app/src/profile_settings.rs:36`, `:348`                                       |
| Status dot primitive                                                             | `packages/ui/src/styles/components-core.css:716-726`                                            |
| Sidebar links                                                                    | `rust-spike/shell/contract/src/stub.rs:36`, `:66`                                               |
| App map declarations and their integrity test                                    | `packages/shared/src/app-map-core.ts`; `tests/unit/app-map-integrity.test.ts:119-149`           |
| Gate runner takes `start` and `wait --follow`                                    | `scripts/run-gate.sh:53-77`, `:987-993`                                                         |
| No screenshots as live-path evidence                                             | `docs/DEVELOPMENT_STANDARDS.md:112`                                                             |

herdr's service, read in Ben's herdr service fork on the server (not in this repo):

| Seam                                                                                      | Evidence                                             |
| ----------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| Listens on 127.0.0.1, port from its settings, default 7788                                | `service/paths.ts:12`                                |
| Local callers (the window, the CLI) send the token from herdr's token file, no origin     | `service/paths.ts:10`; `service/auth.ts:51` (`gate`) |
| Live socket: hello, named views, whole snapshot on change                                 | `service/live.ts:38-46`, `:62`                       |
| Watch up to 40 chat keys; each chat sent whole on change                                  | `service/live.ts:70-86`                              |
| Snapshot, Chat and Message shapes                                                         | `web/shared/types.ts:1175`, `:819`, `:539`           |
| Chat keys map to agents inside the service; a finished task keeps only its last log       | `service/compat.ts:288`, `:379`                      |
| Send as the person; accept through herdr's own accept                                     | `service/actions.ts:529`, `:577`                     |
| Health                                                                                    | `service/main.ts:351`                                |
| The file route serves only files a chat names (so the export file cannot come through it) | `service/main.ts:398-412`                            |

### Open questions (each with an owner)

| Id  | Question                                                                                         | Owner       | Blocks |
| --- | ------------------------------------------------------------------------------------------------ | ----------- | ------ |
| O1  | Is a herdr message id stable across reconnects and service restarts?                             | P2 builder  | gate   |
| O2  | Do the window and Moss both watching the same chats change what herdr does (read marks, unread)? | P2 builder  | gate   |
| O3  | Does the Rust desktop app's session carry a paired device id, or only the phone's?               | P5 builder  | P5     |
| O4  | Which scratch space and throwaway task the live proofs for send and Accept use                   | Coordinator | P5, P6 |

## Determinism boundary

- Every status, dot, count and "not reachable" line renders from the backend's data or stored rows.
- The person's message goes to herdr word for word; no model sits in between.
- The only message Moss writes into a chat is the link notice, rendered from the link record.
- Models get exactly two jobs, both existing: the "search agent chats" tool and fact extraction where a
  space allows it. The tool description stays under 150 words.

## P1. Backend seam

Files: `rust-spike/agent-backend/` (new crate, own workspace like `rust-spike/agents/`).

- `src/lib.rs` — the trait and types:

```rust
pub const SEAM_VERSION: u32 = 1;

pub enum Status { ToDo, Queued, OnHold, Working, NeedsYou, Ready, Merging, Done }
pub enum Sender { Person, Agent, Coordinator, Moss, Schedule, Unmarked }
pub enum Health { Up { version: String }, Down { since: SystemTime }, WrongVersion { found: String } }

pub struct SpaceId(pub String);
pub struct ChatKey(pub String);
pub struct Machine { pub id: String, pub label: String, pub online: bool }
pub struct Space { pub id: SpaceId, pub name: String, pub machine: String, pub coordinator: Option<ChatKey> }
pub struct Task { pub reference: String, pub title: String, pub space: SpaceId, pub status: Status,
                  pub status_line: Option<String>, pub progress: Option<u8>, pub needs: Option<String>,
                  pub chat: Option<ChatKey> }
pub struct Overview { pub machines: Vec<Machine>, pub spaces: Vec<Space>, pub tasks: Vec<Task> }
pub struct Message { pub id: String, pub sender: Sender, pub text: String, pub at: SystemTime, pub settled: bool }
pub struct Chat { pub key: ChatKey, pub messages: Vec<Message>, pub working: bool, pub finished: bool }
pub enum Change { Overview, Chat(ChatKey), Health }
pub struct OwnerId(pub uuid::Uuid);

pub enum BackendError { NotLinked, WrongOwner, Down, NotFound, Refused(String), WrongVersion(String) }

#[async_trait::async_trait]
pub trait AgentBackend: Send + Sync {
    async fn health(&self) -> Health;
    async fn overview(&self, owner: &OwnerId) -> Result<Overview, BackendError>;
    async fn chat(&self, owner: &OwnerId, key: &ChatKey) -> Result<Chat, BackendError>;
    async fn watch(&self, owner: &OwnerId, keys: &[ChatKey]) -> Result<(), BackendError>;
    fn changes(&self) -> tokio::sync::broadcast::Receiver<Change>;
    async fn send(&self, owner: &OwnerId, key: &ChatKey, text: &str) -> Result<(), BackendError>;
    async fn accept(&self, owner: &OwnerId, task: &str, comment: Option<&str>) -> Result<(), BackendError>;
}
```

- `src/fake.rs` — `FakeBackend`, scripted in tests.
- `src/contract.rs` — `pub async fn run_contract(b: &dyn AgentBackend, script: &ContractScript)`, the
  suite every implementation must pass.

Tests (`cargo test --manifest-path rust-spike/agent-backend/Cargo.toml`):

- A call naming another owner returns `WrongOwner`. Fails if any method skips the owner check.
- `Message.settled` is false while the chat is working and its message is last. Fails if a streaming
  message would be stored half-written.
- The type list has no herdr-only field (a compile-time check that `agent-backend` depends on no herdr
  crate). Fails if herdr shapes leak above the seam.

Check: `cargo test --manifest-path rust-spike/agent-backend/Cargo.toml > /tmp/p1.log 2>&1; echo "EXIT=$?"`,
expect `EXIT=0`.

## P2. herdr adapter and probe

Files: `rust-spike/agent-backend/src/herdr/{mod.rs,socket.rs,snapshot.rs,chat.rs,actions.rs}`,
`rust-spike/agent-backend/src/bin/moss-herdr-probe.rs`, `rust-spike/agent-backend/fixtures/herdr/`.

```rust
pub struct HerdrConfig { pub port: u16, pub token_file: PathBuf }
impl HerdrConfig { pub fn from_herdr_defaults() -> Result<Self, BackendError>; }
pub struct HerdrService { /* one socket, latest snapshot, watched keys */ }
impl HerdrService { pub async fn connect(cfg: HerdrConfig, owner: OwnerId) -> Result<Self, BackendError>; }
impl AgentBackend for HerdrService { /* … */ }
```

- `from_herdr_defaults` finds the port and token file where herdr's service keeps them. No new
  settings-file value. The token is read at connect time and held in memory only; `Debug` prints a
  fixed placeholder.
- One socket. Overview comes from the latest snapshot. `watch` keeps at most 40 keys, the service's
  limit, and rotates background keys (spec 5.2).
- Status maps herdr's shown status word to `Status` one to one; an unknown word is an error, never a
  guess.
- Probe commands, read-only unless named: `moss-herdr-probe overview --json`,
  `moss-herdr-probe chat <key> --json`, `moss-herdr-probe parity`, and, for the live proof only,
  `moss-herdr-probe send <key> <text>` and `moss-herdr-probe accept <ref>`.

Tests:

- Snapshot fixtures recorded from the real service parse to `Overview` with every task's status. Fails
  if a status word is dropped or mapped by guess.
- A chat fixture read twice gives the same message ids. Fails if ids come from position.
- Watching 41 keys keeps 40 and reports the one dropped. Fails if the adapter silently exceeds the
  service limit.
- `HerdrService` passes `run_contract` on the fixtures.
- The token never appears in `Debug`, errors or logs. Observed failing with the placeholder removed.

Live proof (on the server, as the herdr account; never port 1533):

- `moss-herdr-probe parity > <scratch>/parity.json 2>&1; echo "EXIT=$?"`, expect `EXIT=0`. It compares
  every open task's status with herdr's own `herdr-task list --json --all` and prints mismatches.
- Read 20 chats twice, a minute apart; report how many keep identical message ids.
- In the scratch space from O4: `send` one line to its coordinator and `accept` one throwaway task;
  record herdr's own record of both.

## Kill gate

The P2 builder reports to the coordinator; Ben decides. Go needs all of:

- every open task's status matches herdr's own list;
- at least 19 of 20 chats keep identical message ids across two reads (O1);
- send and accept land in herdr as if made from herdr's window;
- O2 answered: Moss watching a chat does not change what the person sees in herdr.

Stop or rethink if statuses disagree, ids are unstable (Moss could not keep chats without duplicates),
or the service refuses a second client.

## P3. Storage, linking, server-held adapter, overview routes

Migration `packages/chat/sql/0374_agent_chats.sql` (number re-checked against
`scripts/check-migration-collisions.ts` at build):

```sql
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
  share_facts boolean NOT NULL DEFAULT false,
  PRIMARY KEY (owner_user_id, space_id)
);

CREATE TABLE app.agent_threads (
  thread_id uuid PRIMARY KEY REFERENCES app.chat_threads(id) ON DELETE CASCADE,
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  chat_key text NOT NULL,
  space_id text NOT NULL,
  task_ref text,
  kind text NOT NULL CHECK (kind IN ('coordinator', 'task', 'export')),
  UNIQUE (owner_user_id, chat_key)
);

CREATE TABLE app.agent_message_sources (
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  thread_id uuid NOT NULL REFERENCES app.agent_threads(thread_id) ON DELETE CASCADE,
  source text NOT NULL CHECK (source IN ('service', 'export')),
  source_id text NOT NULL,
  message_id uuid NOT NULL REFERENCES app.chat_messages(id) ON DELETE CASCADE,
  PRIMARY KEY (thread_id, source, source_id)
);
```

- Each table: `ENABLE` and `FORCE ROW LEVEL SECURITY`; one policy per role (`jarvis_app_runtime`,
  `jarvis_worker_runtime`) with `owner_user_id = app.current_actor_user_id()`; grants as the 0036
  pattern.
- Worker inserts for agent chats: a policy `FOR INSERT TO jarvis_worker_runtime` on `app.chat_threads`
  with `owner_user_id = app.current_actor_user_id() AND surface = 'agent' AND NOT is_main AND NOT
incognito`, and one on `app.chat_messages` limited to the owner's `agent` threads with an origin
  kind from the spec's sender list.
- No sharing: a `BEFORE INSERT` trigger on `app.shares` raises when `resource_type` names a chat
  thread whose surface is `agent`. No share row can exist, so the four share-aware policies in 0025
  never match an agent thread.
- `app.agent_link_owner() RETURNS uuid`, `SECURITY DEFINER`, `REVOKE ALL … FROM PUBLIC`, granted to
  the app role only, as the 0343 helper. The server calls it at start to know whom to connect for.

Files:

- `rust-spike/chat-store/src/agents.rs` — `ensure_thread`, `store_message` (idempotent on the source
  key), `spaces`, `set_switches`, `link`, `link_owner`.
- `rust-spike/shell/app/src/agents_backend.rs` — holds `Option<Arc<dyn AgentBackend>>` in
  `ServerModules`, beside the IMAP idle manager; connects at start when a link exists.
- `rust-spike/shell/app/src/agents_routes.rs` — routes, registered in `shell_routes.rs`:

| Route                         | Who                        | Does                                                                    |
| ----------------------------- | -------------------------- | ----------------------------------------------------------------------- |
| `GET /api/agents/link`        | any signed-in account      | link state, linked account name, herdr health                           |
| `POST /api/agents/link`       | admin, only while unlinked | Start: connect, store the link, post the link notice                    |
| `GET /api/agents/overview`    | the linked account         | spaces, machines, tasks from the backend; spaces from storage when down |
| `PUT /api/agents/spaces/{id}` | the linked account         | the two memory switches                                                 |

- Unlinking: `moss-server agents unlink` on the server, recovery only.
- App map: the Agents item and its routes in `packages/shared/src/app-map-core.ts`, the Rust screen
  ids in `tests/unit/app-map-integrity.test.ts`.

Tests:

- A non-admin `POST /api/agents/link` gets 403. Fails if the admin check is skipped.
- A second account's `POST` after a link gets 409, and the stored link is unchanged.
- Account B reads none of account A's agent rows under RLS. Observed failing with the policy dropped.
- A share insert on an agent thread raises. Observed failing with the trigger dropped.
- The worker role can insert an agent thread and message for its actor, and cannot for another owner.

Live proof on a dev instance (never 1533): Start as an admin; `GET /api/agents/overview` matches
`moss-herdr-probe overview` task for task; the link notice is in the admin's main chat. Evidence is
the two JSON outputs diffed and the server log's fixed sentence.

## P4. Chat keeping and history import

Job kinds in `rust-spike/host-jobs/src/lib.rs` (ids-only payloads):

- `agents.keep-chat` — `{ owner, chat_key }`: reads the chat through the backend, stores settled
  messages through `store_message`, enqueues embedding per new message.
- `agents.import` — `{ owner, run_id }`: walks every space and task the overview lists, done tasks
  included, enqueuing `agents.keep-chat` for each, then reads each space's export file.

Files: `rust-spike/host-jobs/src/agents_keep.rs`, `rust-spike/host-jobs/src/agents_import.rs`,
`rust-spike/host-jobs/src/agents_export_file.rs`.

```sql
CREATE TABLE app.agent_import_runs (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  state text NOT NULL CHECK (state IN ('running', 'paused', 'done', 'failed')),
  import_notes boolean NOT NULL,
  counts jsonb NOT NULL DEFAULT '{}',
  started_at timestamptz NOT NULL DEFAULT now(),
  finished_at timestamptz
);
CREATE TABLE app.agent_imported_notes (
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  space_id text NOT NULL,
  note_id text NOT NULL,
  vault_path text NOT NULL,
  PRIMARY KEY (owner_user_id, space_id, note_id)
);
```

Same RLS, grants and owner policies as P3.

```rust
pub struct ExportFile { pub header: ExportHeader, pub chats: Vec<ExportChat>, pub turns: Vec<ExportTurn>,
                        pub notes: Vec<ExportNote>, pub skipped: SkipCounts }
pub fn parse_export(bytes: &[u8], expected_space: &str) -> Result<ExportFile, ExportError>;
```

- `parse_export` follows spec 5.4: header first, version 1, matching space, 16 MiB cap, 256 KiB per
  note, unknown types counted, first of a repeated id kept.
- Export turns store with source `export` and the **Unmarked senders** origin. Notes write through
  `VaultContext` to `Agents/<space>/<note id>.md` only when the run's `import_notes` is set and the
  file does not exist.
- The adapter's change notices enqueue `agents.keep-chat` for a changed chat at most once every two
  seconds per chat.

Routes: `GET /api/agents/threads/{id}/messages` (stored messages of one agent thread),
`POST /api/agents/import` (`{ import_notes }`), `POST /api/agents/import/pause`,
`POST /api/agents/import/resume`, `GET /api/agents/import` (state and counts).

Tests:

- The same chat kept twice stores each message once. Fails without the source key.
- A message still being written is not stored until settled.
- `parse_export` refuses a wrong version, a wrong space and an oversize file; counts unknown types.
- A note whose file exists is left alone. Fails if import overwrites.
- Payloads carry ids only (a test serialises every new payload and checks its keys).

Live proof on a dev instance linked to the server's herdr: a line written to the scratch coordinator
from herdr's own window appears in `GET /api/agents/threads/{id}/messages` within ten seconds; an
import run on a scratch space with a small export file reports the expected counts.

## P5. Drawer, agent chat, device check, dot colours

Files: `rust-spike/shell/ui/src/agents_drawer.rs`, `rust-spike/shell/ui/src/agent_chat.rs`, edits in
`rust-spike/shell/ui/src/chat.rs`; CSS tokens beside the indicator styles in `packages/ui/src/styles/`;
the Task colours row in `rust-spike/shell/app/src/profile_settings.rs`.

Route: `POST /api/agents/chats/{key}/send`.

- `send` requires a paired device on the request (`device_of`) and a coordinator chat key. Otherwise
  403 and the screen shows **Look only**.
- Tokens `--jds-task-working`, `--jds-task-needs-you`, `--jds-task-ready`, `--jds-task-waiting`.
  Status to dot: Working and Queued yellow; Needs you red; Ready and Merging green; To do, On hold and
  Waiting grey.
- The drawer refreshes the overview every five seconds while open; an open chat refreshes on the
  route's change notice.

Tests (Playwright on a dev instance with the fake backend for layout, and the real adapter for the
live proof):

- Drawer order: Moss, side chats, then spaces with coordinator and task rows. Desktop and phone
  widths by layout assertions.
- A browser session with no paired device sees **Look only** and no composer; `send` returns 403.
- A paired device sees the composer on a coordinator chat and none on a task chat.
- Each status shows its dot token. Fails if a status is coloured by a fallback.

Checks: `pnpm check:design-tokens` and `pnpm check:ui-classes`, each `> /tmp/p5-<name>.log 2>&1; echo
"EXIT=$?"`, expect `EXIT=0`.

Live proof: from a paired device on a dev instance, send one line to the scratch coordinator; herdr's
window shows it as the person's message. Evidence is the herdr chat record and the route's reply.

## P6. Agents pages, task board with Accept, Move from herdr

Files: `rust-spike/shell/ui/src/agents_pages.rs`, `rust-spike/shell/ui/src/move_from_herdr.rs`; the
sidebar item in `rust-spike/shell/contract/src/stub.rs`.

Route: `POST /api/agents/tasks/{ref}/accept` (`{ comment? }`), paired device required.

- Spaces list, space page (Tasks, Chats, Artifacts as a list), Move from herdr card for admins only,
  showing the linked account, export-file counts per space, the Import notes tick box and progress
  with Pause.

Tests:

- Accept shows only on Ready tasks on a paired device; the route refuses otherwise.
- A non-admin never sees the Move from herdr card.
- The card shows the linked account name from the link record.

Live proof: Accept the throwaway scratch task from a paired device; herdr's own task list shows it
accepted. Run an import with Import notes on; the note files appear under `Agents/<space>/`.

## P7. Memory

Migration `packages/memory/sql/0375_agent_chat_memory.sql`:

- Drop and re-add `memory_chunks_source_kind_check` (and the file-index one from 0040) with
  `'agent_chat'` added.
- `ALTER TABLE app.memory_facts ADD COLUMN agent_space_id text;`

Files:

- `rust-spike/host-jobs/src/agents_embed.rs` — `agents.embed-message`, one chunk per message:
  `source_path = '<thread id>/<message id>'`. It never deletes another message's chunk.
- `rust-spike/shell/app/src/chat_tools.rs` — the "search agent chats" tool: owner-scoped, optional
  space, returns quotes with thread links.
- `rust-spike/host-jobs/src/extract_facts.rs` — for an `agent` thread: run only when the space's
  learn switch is on, force provenance inferred, record `agent_space_id`.
- `rust-spike/host-jobs/src/archive_job.rs` — leave `surface = 'agent'` out of the existing sections;
  add one section per space from the backend's overview.
- `rust-spike/host-jobs/src/export_sql.rs` — add the agent side tables to the account export.

Tests:

- Ten messages in one agent thread leave ten chunks. Fails with the chat embed job's delete copied.
- A forged "person said" marker in an agent chat yields only inferred facts. Observed failing with the
  provenance guard removed.
- Learn switch off: no fact job runs for that space.
- Main-chat recall returns no agent chunk; the tool returns them.

Live proof: on a dev instance, ask main Moss about a line from the scratch coordinator chat; the
answer quotes it with a link. The next daily notes file has the scratch space's section.

## Gate and review for every part

- Rust parts: `cargo test` for each touched workspace, unpiped with `echo "EXIT=$?"`, expect `EXIT=0`.
- Parts with SQL or TypeScript: the full gate through the `verify-gate` skill:
  `scripts/run-gate.sh start` then `scripts/run-gate.sh wait --follow --log <path>`, expect `EXIT=0`.
- Live-path evidence is executable output and record diffs, never screenshots.
- Each part gets a cross-model read-only review before merge.

## Rulings ledger

| Finding (review round 1, Gemini)                                     | Verdict      | Evidence or action                                                |
| -------------------------------------------------------------------- | ------------ | ----------------------------------------------------------------- |
| Link-code lookup and startup owner lookup cannot pass owner-only RLS | Fixed        | Codes are gone (Start only); `app.agent_link_owner()` added in P3 |
| Worker role cannot insert agent threads or messages                  | Fixed        | 0345:11-32 read; P3 adds two worker insert policies               |
| Copying chat's embed job keeps one chunk per thread                  | Fixed        | model_jobs.rs:592 read; P7 keys chunks per message                |
| Facts have no space column; episode source kinds are a CHECK         | Fixed        | 0118 read; P7 adds `agent_space_id`                               |
| UI planned before the data it shows; no import routes; P5 too large  | Fixed        | P4 holds keeping and import routes; UI split into P5 and P6       |
| Screenshots named as live evidence                                   | Fixed        | DEVELOPMENT_STANDARDS.md:112; evidence is output and diffs        |
| Gate command lacked its subcommands; design checks missing           | Fixed        | run-gate.sh:987-993; P5 names both checks                         |
| A new policy cannot block shares (policies are permissive)           | Fixed        | A trigger on `app.shares` refuses agent threads                   |
| Forged senders could yield volunteered facts                         | Fixed        | extract_facts.rs:375, :620; P7 forces inferred                    |
| "Ben" is a personal name in a public repo                            | Not a defect | Repo docs and CLAUDE.md cite Ben's rulings by name throughout     |
| App-map integrity test not named                                     | Fixed        | P3 names `tests/unit/app-map-integrity.test.ts`                   |

The round 1 review read the earlier bridge-based draft. Findings about the bridge, its log reader and
link codes no longer apply because those parts are gone.
