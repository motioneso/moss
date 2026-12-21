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
| 2     | P3–P7 | Moss links, keeps chats, shows them, takes orders from the linked account, and remembers            |

Phase 1 touches no Moss server code, database or screen. It is cheap to throw away. Phase 2 is planned
to contract level; each builder re-checks the seams it touches before starting.

| Part | Builder-sized unit                                                  | Depends on | Live proof                                                                   |
| ---- | ------------------------------------------------------------------- | ---------- | ---------------------------------------------------------------------------- |
| P1   | Backend seam crate, its types, the fake backend, the contract suite | —          | Contract suite output                                                        |
| P2   | herdr adapter and a probe command                                   | P1         | Parity report against herdr's own window on the real server                  |
| —    | **Kill gate**                                                       | P2         | Coordinator reports; Ben decides                                             |
| P3   | Storage, linking, the server-held adapter, overview routes          | gate       | Start links on a dev instance; overview route matches the probe              |
| P4   | Chat keeping and history import, with their routes                  | P3         | A new coordinator message lands in storage; import counts                    |
| P5   | Drawer, agent chat with composer, owner check, dot colours          | P4         | Browser test on a dev instance; a sent message reaches a scratch coordinator |
| P6   | Agents pages, task board with Accept, Move from herdr               | P4         | Browser test; Accept on a scratch task; import card counts                   |
| P7   | Search, recall tool, notes section, the learn-facts switch, export  | P4         | A recall answer quoting an agent chat; the day's notes section               |

P5, P6 and P7 can run in parallel after P4.

## Verified seams

Read on 2026-12-18 in this worktree unless marked otherwise.

| Seam                                                                             | Evidence                                                                                                                                    |
| -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Migrations: one runner, chat SQL in `packages/chat/sql`, checksums refuse edits  | `rust-spike/bundled-db/src/migrate.rs:19` (folder list, chat at :29)                                                                        |
| Migration numbers are shared repo-wide; highest today is 0373                    | `scripts/check-migration-collisions.ts`; a folder scan on 2026-12-18                                                                        |
| Chat threads have a `surface` column with a format check                         | `packages/chat/sql/0174_chat_surface.sql:3-8`                                                                                               |
| chat-store filters every thread query on the drawer surface                      | `rust-spike/chat-store/src/lib.rs:31-38`, `:277-284`, `:350-356`                                                                            |
| Only the drawer surface may hold a main thread                                   | constraint `chat_threads_main_eligible` in `packages/chat/sql/` (builder cites the file)                                                    |
| Chat RLS for the app role, with shares in four policies                          | `packages/chat/sql/0025_chat_owner_or_share.sql:11-80`                                                                                      |
| Worker role may insert only main drawer threads and heartbeat or notice messages | `packages/chat/sql/0345_chat_heartbeat_worker_publish.sql:11-32`                                                                            |
| Shares are rows keyed by resource type and id                                    | `infra/postgres/migrations/0017_shares.sql:3-11`                                                                                            |
| Owner-listing helper pattern for work with no actor yet                          | `packages/chat/sql/0343_chat_heartbeat.sql:162-179` (`app.list_heartbeat_due_owners`); its read policy for the migration owner at `:99-102` |
| Message origin record (version, kind)                                            | `rust-spike/chat-store/src/lib.rs:219-221`                                                                                                  |
| Drawer panel, client-side Leptos, polls while a turn runs                        | `rust-spike/shell/ui/src/chat.rs:202-218`, `:507-516`, `:822`                                                                               |
| Chat routes registered in the shell                                              | `rust-spike/shell/app/src/shell_routes.rs:147-175`                                                                                          |
| Chat embedding keeps one chunk per thread (deletes by thread, then inserts)      | `rust-spike/host-jobs/src/model_jobs.rs:568-600`                                                                                            |
| `memory_chunks.source_kind` is a named CHECK list                                | `packages/memory/sql/0040_memory_chat_source.sql:5-8`                                                                                       |
| `memory_facts` has no space column; episodes have their own source-kind CHECK    | `packages/memory/sql/0118_memory_graph_substrate.sql:36-100`                                                                                |
| Recall reads only source kind `chat`                                             | `rust-spike/chat-store/src/lib.rs:900-911`                                                                                                  |
| Follow-up jobs per saved turn (embed, facts, archive)                            | `rust-spike/shell/app/src/chat_saved.rs:350`                                                                                                |
| Fact extraction marks a fact volunteered from the model's word                   | `rust-spike/host-jobs/src/extract_facts.rs:375`, `:621-628`                                                                                 |
| Daily archive includes every surface except private and meeting chats            | `rust-spike/host-jobs/src/archive_job.rs:290-300`                                                                                           |
| Job kinds declared in one table                                                  | `rust-spike/host-jobs/src/lib.rs:76` (`struct Kind`)                                                                                        |
| Job worker runs in the server process with injected services                     | `rust-spike/shell/app/src/main.rs:813`                                                                                                      |
| The server already holds a long-lived connection manager                         | `rust-spike/shell/app/src/modules.rs:359-363` (`ServerModules`, IMAP idle)                                                                  |
| Admin check                                                                      | `rust-spike/shell/app/src/yolo_routes.rs:210-216` (`app.current_actor_is_admin()`)                                                          |
| A companion device credential opens only its own short list of paths             | `rust-spike/network/src/web.rs:440-447`                                                                                                     |
| Mail goes out only through a person's own mail connector                         | SMTP code lives in the mail connector and test stand-ins (`rust-spike/standins/src/smtp.rs`)                                                |
| Vault writes through an access-checked context                                   | `rust-spike/vault/src/lib.rs:341-354` (`VaultContext`)                                                                                      |
| Secret redaction                                                                 | `rust-spike/safety-core/src/redact.rs:95`                                                                                                   |
| Export includes every chat thread; the query file is generated                   | `rust-spike/host-jobs/src/export_sql.rs:1`, `:256-290`; `rust-spike/host-jobs/tools/gen_export_sql.py`                                      |
| Worker role may update only `id` on chat threads (for row locks)                 | `packages/chat/sql/0036_chat_worker_runtime_grants.sql:16`; `0320_chat_reminder_destinations.sql:11`                                        |
| Unread tracking fires only for drawer threads                                    | `packages/chat/sql/0323_chat_unread_messages.sql:30-48`                                                                                     |
| Only extraction itself and the export read `app.memory_facts`                    | `extract_facts.rs:583`, `:826`; `export_sql.rs:396` (grep on 2026-12-18)                                                                    |
| Theme list and appearance save                                                   | `rust-spike/shell/app/src/profile_settings.rs:36`, `:348`                                                                                   |
| Status dot primitive                                                             | `packages/ui/src/styles/components-core.css:716-726`                                                                                        |
| Sidebar links                                                                    | `rust-spike/shell/contract/src/stub.rs:36`, `:66`                                                                                           |
| App map declarations and their integrity test                                    | `packages/shared/src/app-map-core.ts`; `tests/unit/app-map-integrity.test.ts:119-149`                                                       |
| Gate runner takes `start` and `wait --follow`                                    | `scripts/run-gate.sh:53-77`, `:987-993`                                                                                                     |
| No screenshots as live-path evidence                                             | `docs/DEVELOPMENT_STANDARDS.md:112`                                                                                                         |

herdr's service, read in Ben's herdr service fork on the server (not in this repo):

| Seam                                                                                      | Evidence                                             |
| ----------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| Listens on 127.0.0.1, port from its settings, default 7788                                | `service/paths.ts:12`                                |
| Local callers (the window, the CLI) send the token from herdr's token file, no origin     | `service/paths.ts:10`; `service/auth.ts:51` (`gate`) |
| Live socket: hello, named views, whole snapshot on change                                 | `service/live.ts:38-46`, `:62`                       |
| Watch up to 40 chat keys; each chat sent whole on change                                  | `service/live.ts:70-86`                              |
| Snapshot, Chat and Message shapes                                                         | `web/shared/types.ts:1175`, `:819`, `:539`           |
| A space: name, machine, coordinator chat key, folder (home-relative), coordinator tab     | `web/shared/types.ts:79-135`                         |
| A task: times (`at`, `doneAt`), done facts line; a chat names its program (`cli`)         | `web/shared/types.ts:302-337`, `:850`                |
| Artifacts: id, title, space, time, author                                                 | `web/shared/types.ts:460-475`                        |
| Done tasks stay in the snapshot for seven days                                            | `service/compat.ts:376`                              |
| Chat keys map to agents inside the service; a finished task keeps only its last log       | `service/compat.ts:288`, `:379`                      |
| Send as the person; accept through herdr's own accept                                     | `service/actions.ts:529`, `:577`                     |
| Health                                                                                    | `service/main.ts:351`                                |
| The file route serves only files a chat names (so the export file cannot come through it) | `service/main.ts:398-412`                            |

### Open questions (each with an owner)

| Id  | Question                                                                                            | Owner       | Blocks |
| --- | --------------------------------------------------------------------------------------------------- | ----------- | ------ |
| O1  | Is a herdr message id stable across reconnects and service restarts?                                | P2 builder  | gate   |
| O2  | Do the window and Moss both watching the same chats change what herdr does (read marks, unread)?    | P2 builder  | gate   |
| O4  | Which scratch space and throwaway task the live proofs for send and Accept use                      | Coordinator | P5, P6 |
| O5  | Which task field carries the agent's ready summary? If none, the notes section shows the facts line | P2 builder  | P7     |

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
pub struct Space { pub id: SpaceId, pub name: String, pub machine: String, pub coordinator: Option<ChatKey>,
                   pub folder: Option<PathBuf>, pub coordinator_running: bool }
pub struct Task { pub reference: String, pub title: String, pub space: SpaceId, pub status: Status,
                  pub status_line: Option<String>, pub progress: Option<u8>, pub needs: Option<String>,
                  pub chat: Option<ChatKey>, pub updated_at: Option<SystemTime>,
                  pub done_at: Option<SystemTime>, pub summary: Option<String> }
pub struct Artifact { pub id: String, pub title: String, pub space: SpaceId, pub at: SystemTime, pub by: String }
pub struct Overview { pub machines: Vec<Machine>, pub spaces: Vec<Space>, pub tasks: Vec<Task>,
                      pub artifacts: Vec<Artifact> }
pub struct Message { pub id: String, pub sender: Sender, pub text: String, pub at: SystemTime, pub settled: bool }
pub struct Chat { pub key: ChatKey, pub program: Option<String>, pub messages: Vec<Message>,
                  pub working: bool, pub finished: bool }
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
- `Space.folder` is absolute, and set only for a space on this machine. Fails if a home-relative or
  remote path crosses the seam.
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
- The adapter expands herdr's home-relative folder to an absolute path for spaces on this machine and
  leaves it unset for others. Nothing above the seam sees herdr's path form.
- `Task.summary` is filled only from a field herdr serves (O5); the adapter never writes one.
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
```

- Each table: `ENABLE` and `FORCE ROW LEVEL SECURITY`; one policy per role (`jarvis_app_runtime`,
  `jarvis_worker_runtime`) with `owner_user_id = app.current_actor_user_id()`; grants as the 0036
  pattern.
- Worker inserts for agent chats: a policy `FOR INSERT TO jarvis_worker_runtime` on `app.chat_threads`
  with `owner_user_id = app.current_actor_user_id() AND surface = 'agent' AND NOT is_main AND NOT
incognito`, and one on `app.chat_messages` limited to the owner's `agent` threads with an origin
  kind from the spec's sender list.
- `chat_key` holds the backend's key for `coordinator` and `task` threads. An `export` thread holds
  Moss's own key, `export/<space id>/<file chat id>`; the kind in the unique key keeps the two apart.
- The worker never updates `app.chat_threads`: it holds `UPDATE (id)` only. Agent thread order comes
  from the backend, so keeping a chat writes messages and side rows only.
- No sharing: a `BEFORE INSERT` trigger on `app.shares` raises when `resource_type` names a chat
  thread whose surface is `agent`. No share row can exist, so the four share-aware policies in 0025
  never match an agent thread.
- `app.agent_link_owner() RETURNS uuid`, `SECURITY DEFINER`, `REVOKE ALL … FROM PUBLIC`, granted to
  the app role only, as the 0343 helper. The server calls it at start to know whom to connect for.
- `app.agent_links` also gets `CREATE POLICY agent_links_owner_lookup ON app.agent_links FOR SELECT TO
jarvis_migration_owner USING (true)`, as `0343_chat_heartbeat.sql:99-102`. Forced RLS applies to the
  function's owner too, so without it `agent_link_owner()` returns NULL for everyone.

Files:

- `rust-spike/chat-store/src/agents.rs` — `ensure_thread`, `store_message` (idempotent on the source
  key), `spaces`, `set_learn_facts`, `link`, `link_owner`.
- `rust-spike/shell/app/src/agents_backend.rs` — holds `Option<Arc<dyn AgentBackend>>` in
  `ServerModules`, beside the IMAP idle manager; connects at start when a link exists.
- `rust-spike/shell/app/src/agents_routes.rs` — routes, registered in `shell_routes.rs`:

| Route                         | Who                        | Does                                                                    |
| ----------------------------- | -------------------------- | ----------------------------------------------------------------------- |
| `GET /api/agents/link`        | any signed-in account      | link state, linked account name, herdr health                           |
| `POST /api/agents/link`       | admin, only while unlinked | Start: connect, store the link, post the link notice                    |
| `GET /api/agents/overview`    | the linked account         | spaces, machines, tasks from the backend; spaces from storage when down |
| `PUT /api/agents/spaces/{id}` | the linked account         | the learn-facts switch                                                  |

- Unlinking: `moss-server agents unlink` on the server, recovery only.
- App map: the Agents item and its routes in `packages/shared/src/app-map-core.ts`, the Rust screen
  ids in `tests/unit/app-map-integrity.test.ts`.

Tests:

- A non-admin `POST /api/agents/link` gets 403. Fails if the admin check is skipped.
- With a link stored, `agent_link_owner()` called as the app role returns the linked account. Fails with
  the migration-owner read policy dropped.
- A second account's `POST` after a link gets 409, and the stored link is unchanged.
- Account B reads none of account A's agent rows under RLS. Observed failing with the policy dropped.
- A share insert on an agent thread raises. Observed failing with the trigger dropped.
- The worker role can insert an agent thread and message for its actor, and cannot for another owner.

Checks, each expected `EXIT=0`:

```bash
pnpm check:migration-numbers > /tmp/p3-migrations.log 2>&1; echo "EXIT=$?"
cargo test --manifest-path rust-spike/chat-store/Cargo.toml > /tmp/p3-chat-store.log 2>&1; echo "EXIT=$?"
cargo test --manifest-path rust-spike/shell/Cargo.toml > /tmp/p3-shell.log 2>&1; echo "EXIT=$?"
```

Then the full gate (last section).

Live proof on a dev instance (never 1533): Start as an admin; `GET /api/agents/overview` matches
`moss-herdr-probe overview` task for task; the link notice is in the admin's main chat. Evidence is
the two JSON outputs diffed and the server log's fixed sentence.

## P4. Chat keeping and history import

Job kinds in `rust-spike/host-jobs/src/lib.rs` (ids-only payloads):

- `agents.keep-chat` — `{ owner, chat_key }`: reads the chat through the backend, stores settled
  messages through `store_message`, enqueues embedding per new message.
- `agents.import` — `{ owner, run_id }`: walks every space and task the overview lists (herdr keeps done
  tasks for seven days), enqueuing `agents.keep-chat` for each, then reads each space's export file from
  `Space.folder`. A space with no folder reports "export not readable from here".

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

Both tables go in migration `packages/chat/sql/0375_agent_import.sql`, with the same RLS, grants and owner
policies as P3.

```rust
pub struct ExportFile { pub header: ExportHeader, pub chats: Vec<ExportChat>, pub turns: Vec<ExportTurn>,
                        pub notes: Vec<ExportNote>, pub skipped: SkipCounts }
pub fn parse_export(bytes: &[u8], expected_space: &str) -> Result<ExportFile, ExportError>;
```

- `parse_export` follows spec 5.4: header first, version 1, matching space, 16 MiB and 100,000-line
  caps, 256 KiB per note or turn, every id and the space name matching `^[A-Za-z0-9_-]{1,80}$`,
  unknown types counted, first of a repeated id kept.
- The note path is built only from the validated space name and note id. The writer checks that the
  final path's parent is exactly `Agents/<space>/` before writing.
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
- A note id of `../x`, `a/b` or an empty string is refused, and nothing is written outside
  `Agents/<space>/`. Observed failing with the id check removed.
- A note whose file exists is left alone. Fails if import overwrites.
- Payloads carry ids only (a test serialises every new payload and checks its keys).

Checks, each expected `EXIT=0`:

```bash
cargo test --manifest-path rust-spike/host-jobs/Cargo.toml > /tmp/p4-host-jobs.log 2>&1; echo "EXIT=$?"
cargo test --manifest-path rust-spike/chat-store/Cargo.toml > /tmp/p4-chat-store.log 2>&1; echo "EXIT=$?"
```

Then the full gate.

Live proof on a dev instance linked to the server's herdr: a line written to the scratch coordinator
from herdr's own window appears in `GET /api/agents/threads/{id}/messages` within ten seconds; an
import run on a scratch space with a small export file reports the expected counts.

## P5. Drawer, agent chat, owner check, dot colours

Files: `rust-spike/shell/ui/src/agents_drawer.rs`, `rust-spike/shell/ui/src/agent_chat.rs`, edits in
`rust-spike/shell/ui/src/chat.rs`; CSS tokens beside the indicator styles in `packages/ui/src/styles/`;
the Task colours row in `rust-spike/shell/app/src/profile_settings.rs`.

Route: `POST /api/agents/chats/{key}/send`.

- `send` requires that the actor is the linked account (`link_owner`) and a key that is some space's
  `coordinator` in the backend's overview. It never parses the key's text. Either failure returns 403.
  The linked account sees task chats with **Look only** and no composer; other accounts see no agent
  rows.
- Tokens `--jds-task-working`, `--jds-task-needs-you`, `--jds-task-ready`, `--jds-task-waiting`.
  Status to dot: Working yellow; Needs you red; Ready and Merging green; To do, Queued and On hold
  grey (design note, mockup rulings). Done tasks are not shown.
- The drawer refreshes the overview every five seconds while open; an open chat refreshes on the
  route's change notice.

Tests (Playwright on a dev instance with the fake backend for layout, and the real adapter for the
live proof):

- Drawer order: Moss, side chats, then spaces with coordinator and task rows. Desktop and phone
  widths by layout assertions.
- Another signed-in account gets 403 from `send`. Fails if the owner check is skipped.
- The linked account sees the composer on a coordinator chat and none on a task chat; `send` to a task
  chat's key returns 403.
- Each status shows its dot token. Fails if a status is coloured by a fallback.

Checks: `pnpm check:design-tokens` and `pnpm check:ui-classes`, each `> /tmp/p5-<name>.log 2>&1; echo
"EXIT=$?"`, expect `EXIT=0`.

Checks also: `cargo test --manifest-path rust-spike/shell/Cargo.toml > /tmp/p5-shell.log 2>&1; echo
"EXIT=$?"`, expect `EXIT=0`; then the full gate.

Live proof: signed in as the linked account on a dev instance, send one line to the scratch coordinator; herdr's
window shows it as the person's message. Evidence is the herdr chat record and the route's reply.

## P6. Agents pages, task board with Accept, Move from herdr

Files: `rust-spike/shell/ui/src/agents_pages.rs`, `rust-spike/shell/ui/src/move_from_herdr.rs`; the
sidebar item in `rust-spike/shell/contract/src/stub.rs`.

Route: `POST /api/agents/tasks/{ref}/accept` (`{ comment? }`), the linked account only.

- Spaces list (name, folder, whether the coordinator runs, open tasks, the learn-facts switch), space
  page (Tasks, Chats, Artifacts as a list from `Overview.artifacts`), Move from herdr card for admins only,
  showing the linked account, export-file counts per space, the Import notes tick box and progress
  with Pause.

Tests:

- Accept shows only on Ready tasks, to the linked account; the route refuses otherwise.
- A non-admin never sees the Move from herdr card.
- The card shows the linked account name from the link record.

Checks: `cargo test --manifest-path rust-spike/shell/Cargo.toml > /tmp/p6-shell.log 2>&1; echo
"EXIT=$?"`, `pnpm check:design-tokens > /tmp/p6-tokens.log 2>&1; echo "EXIT=$?"` and
`pnpm check:ui-classes > /tmp/p6-classes.log 2>&1; echo "EXIT=$?"`, each expected `EXIT=0`; then the full
gate.

Live proof: Accept the throwaway scratch task as the linked account; herdr's own task list shows it
accepted. Run an import with Import notes on; the note files appear under `Agents/<space>/`.

## P7. Memory

Migration `packages/memory/sql/0376_agent_chat_memory.sql`:

- Drop and re-add `memory_chunks_source_kind_check` (and the file-index one from 0040) with
  `'agent_chat'` added.
- `ALTER TABLE app.memory_facts ADD COLUMN agent_space_id text;`
- `app.memory_episodes.source_kind` is left alone: agent-chat episodes keep `'chat'`
  (`extract_facts.rs:812-818`), and their thread's surface tells them apart.

Files:

- `rust-spike/host-jobs/src/agents_embed.rs` — `agents.embed-message`, one chunk per message:
  `source_path = '<thread id>/<message id>'`. It never deletes another message's chunk.
- `rust-spike/shell/app/src/chat_tools.rs` — the "search agent chats" tool: owner-scoped, optional
  space, returns quotes with thread links.
- `rust-spike/host-jobs/src/extract_facts.rs` — for an `agent` thread: run only when the space's
  learn switch is on, force provenance inferred, record `agent_space_id`.
- Who starts extraction: agent messages never pass the saved-turn path (`chat_saved.rs:350`), so
  `agents.keep-chat` enqueues the existing fact job for the thread, with the payload that path builds,
  when the space's learn switch is on and it stored at least one new message.
- Fact readers in stage 1 are main Moss and its side chats, acting as the owner, plus the export. Main
  Moss sees every space (ruling), so there is nothing for a sharing switch to gate yet. The sharing
  switch and its filter arrive with the first reader scoped to one space. P7 adds no share column.
- `rust-spike/host-jobs/src/archive_job.rs` — leave `surface = 'agent'` out of the existing sections;
  add one section per space from the backend's overview.
- `rust-spike/host-jobs/tools/gen_export_sql.py` — add the agent side tables to the account export, then
  regenerate `export_sql.rs` (never edited by hand).

Tests:

- Ten messages in one agent thread leave ten chunks. Fails with the chat embed job's delete copied.
- Every fact extracted from an agent thread has `agent_space_id` set to that thread's space. Observed
  failing with the column write removed. The deferred sharing switch depends on this, with no backfill.
- A forged "person said" marker in an agent chat yields only inferred facts. Observed failing with the
  provenance guard removed.
- Learn switch off: no fact job runs for that space.
- Main-chat recall returns no agent chunk; the tool returns them.

Checks, each expected `EXIT=0`:

```bash
cargo test --manifest-path rust-spike/host-jobs/Cargo.toml > /tmp/p7-host-jobs.log 2>&1; echo "EXIT=$?"
cargo test --manifest-path rust-spike/shell/Cargo.toml > /tmp/p7-shell.log 2>&1; echo "EXIT=$?"
python3 -I rust-spike/host-jobs/tools/gen_export_sql.py > /tmp/p7-gen.log 2>&1; echo "EXIT=$?"
git diff --exit-code rust-spike/host-jobs/src/export_sql.rs > /tmp/p7-gen-diff.log 2>&1; echo "EXIT=$?"
```

The last line runs after the commit, so it proves the committed file matches the generator.

Live proof: on a dev instance, ask main Moss about a line from the scratch coordinator chat; the
answer quotes it with a link. The next daily notes file has the scratch space's section.

## Gate and review for every part

- Rust parts: the part's own `cargo test` lines above, unpiped, expect `EXIT=0`.
- Every part from P3 on: the full gate through the `verify-gate` skill. Expected `EXIT=0` from each:

```bash
scripts/run-gate.sh start > /tmp/gate-start.log 2>&1; echo "EXIT=$?"
scripts/run-gate.sh wait --follow --log <the log path start printed> > /tmp/gate-wait.log 2>&1; echo "EXIT=$?"
```

- The `wait --follow` call runs in the background; the builder acts on its one completion notice.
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

| Finding (review round 2, Gemini)                                                 | Verdict | Evidence or action                                                                                                 |
| -------------------------------------------------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------ |
| A browser sign-in carries no device, so the paired-device check refuses everyone | Ruled   | web.rs:440-480 read; Ben chose any signed-in session of the linked account for stage 1; device approval is stage 2 |
| The seam types miss folder, coordinator state, artifacts, program, times         | Fixed   | types.ts:79-135, :302-337, :460-475, :850 read; P1 types extended; O5                                              |
| Nothing enforces the share switch                                                | Fixed   | Only extraction and export read facts; share switch deferred to the first space-scoped reader                      |
| Note ids and space names could escape the notes folder                           | Fixed   | P4 id pattern, caps, parent-folder check and a traversal test                                                      |
| Worker cannot update thread activity; export keys could collide                  | Fixed   | 0036:16, 0320:11 read; the worker never updates threads; kind joins the unique key                                 |
| The plan edits a generated file                                                  | Fixed   | export_sql.rs:1 read; P7 edits the generator and checks the output                                                 |
| Parts lack exact check commands                                                  | Fixed   | Each part lists unpiped commands with expected exit codes                                                          |
| Queued shown yellow; a status that does not exist                                | Fixed   | Design note line 441; Queued is grey; Waiting removed                                                              |
| Done tasks are in herdr's snapshot for seven days only                           | Fixed   | compat.ts:376; P4 and spec 5.3 say so                                                                              |
| The send check could parse herdr's key text                                      | Fixed   | P5 checks the key against the overview's coordinators                                                              |
| Wildcard file names and a drifted line in the seams table                        | Fixed   | Globs dropped; extraction line now :621-628                                                                        |
| Episodes' source kind decision unstated                                          | Fixed   | P7 states episodes keep `'chat'`                                                                                   |

Rulings after review (coordinator, relaying Ben, 2026-12-18):

| Ruling                                                                                                       | Effect on the plan                                                                                   |
| ------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| Any signed-in session of the linked account may send and accept in stage 1; device approval comes in stage 2 | The approved-devices part is removed; parts after it are renumbered (drawer P5, pages P6, memory P7) |
| The per-space sharing switch waits, on condition every agent-chat fact is tagged with its space now          | P7 tests the tag; no backfill later                                                                  |

| Finding (review round 3, Gemini)                                 | Verdict | Evidence or action                                                   |
| ---------------------------------------------------------------- | ------- | -------------------------------------------------------------------- |
| Forced RLS hides `app.agent_links` from its own definer function | Fixed   | 0343:99-102 read; P3 adds the migration-owner read policy and a test |
| P5 send said other accounts see **Look only**                    | Fixed   | 403 either way; other accounts see no agent rows                     |
| Spec header said four answers, section 10 has five               | Fixed   | Header says five                                                     |
