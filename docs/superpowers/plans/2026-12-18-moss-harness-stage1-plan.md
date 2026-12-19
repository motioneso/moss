# Moss harness stage 1, see and remember: build plan

- Status: **Draft.** Builds only after Ben approves the spec and answers its section 9.
- Task: JS-722 (F154)
- Spec: `docs/superpowers/specs/2026-12-18-moss-harness-stage1-spec.md`
- Design: `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design.md`, section 6
- Date: 2026-12-18

This plan carries decisions: crate and file paths, signatures, DDL, routes, tests and checks. It
carries no function bodies (plan-build section 2).

## Shape

Two phases with a kill gate between them.

| Phase | Parts | What it proves                                                                                  |
| ----- | ----- | ----------------------------------------------------------------------------------------------- |
| 1     | P1–P3 | A bridge can read herdr faithfully: the same statuses as the task panel and the same chat turns |
| 2     | P4–P7 | Moss stores, shows, searches and remembers what the bridge reads                                |

Phase 1 changes nothing in the Moss server, the database or the screens. It is cheap to throw away.
Phase 2 is planned to contract level here; its builder re-checks the seams it touches before starting.

| Part | Builder-sized unit                                       | Depends on | Live proof                                                     |
| ---- | -------------------------------------------------------- | ---------- | -------------------------------------------------------------- |
| P1   | Link contract crate and schema                           | —          | Schema test output                                             |
| P2   | Bridge: spaces, coordinators, tasks, events              | P1         | Parity report against herdr's own task list on the real server |
| P3   | Bridge: chat log reader, segments, secret masking        | P1, P2     | Turn parity report against herdr's chat view                   |
| —    | **Kill gate**                                            | P2, P3     | Coordinator reports; Ben decides                               |
| P4   | Storage, linking, overview API                           | gate       | Linking on a dev instance through the real page                |
| P5   | Drawer, agent chat, Agents pages, dot colours            | P4         | Browser test and screenshots, desktop and phone width          |
| P6   | Live follow and import                                   | P4, P5     | A new herdr turn appears in Moss; import counts                |
| P7   | Search, recall tool, notes section, facts switch, export | P6         | A recall answer quoting an agent chat; the day's notes section |

Stand-in commands are not in this plan. If Ben answers spec question 2 with (b), they become P8 after
P7, with their own short plan.

## Verified seams

Read on 2026-12-18 in this worktree unless marked otherwise.

| Seam                                                                                  | Evidence                                                                             |
| ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| Migrations: one runner, chat SQL lives in `packages/chat/sql`, checksums refuse edits | `rust-spike/bundled-db/src/migrate.rs:19` (folder list, chat at :29)                 |
| Migration numbers are shared repo-wide; highest today is 0373                         | `modules/wellness/sql/0373_*`; `scripts/check-migration-collisions.ts`               |
| Chat threads have a `surface` column with a format check                              | `packages/chat/sql/0174_*.sql:3-8`                                                   |
| chat-store filters every thread query on the drawer surface                           | `rust-spike/chat-store/src/lib.rs:31-38`, `:277-284`, `:350-356`                     |
| Main-thread rule only allows the drawer surface                                       | `packages/chat/sql/0299_*` (constraint `chat_threads_main_eligible`)                 |
| Chat RLS: owner, or owner-or-share for thread reads                                   | `packages/chat/sql/0025_chat_owner_or_share.sql:11-40`                               |
| Message origin record shape (version, kind)                                           | `rust-spike/chat-store/src/lib.rs:219-221`                                           |
| Drawer conversation panel, client-side Leptos, polls while a turn runs                | `rust-spike/shell/ui/src/chat.rs:202-218`, `:507-516`, `:822`                        |
| Chat routes registered in the shell                                                   | `rust-spike/shell/app/src/shell_routes.rs:147-175`                                   |
| Turn embedding writes `memory_chunks` with source kind `chat`                         | `rust-spike/host-jobs/src/model_jobs.rs:568-600`                                     |
| `memory_chunks.source_kind` is a CHECK list                                           | `packages/memory/sql/0040_memory_chat_source.sql:5-8`                                |
| Recall reads only source kind `chat`                                                  | `rust-spike/chat-store/src/lib.rs:900-911`                                           |
| Follow-up jobs per saved turn (embed, facts, archive)                                 | `rust-spike/shell/app/src/chat_saved.rs:350`                                         |
| Fact extraction job, ids-only payload                                                 | `rust-spike/host-jobs/src/extract_facts.rs:19-50`                                    |
| Daily archive query includes every surface except private and meeting chats           | `rust-spike/host-jobs/src/archive_job.rs:290-300`                                    |
| Job kinds and cron declared in one table                                              | `rust-spike/host-jobs/src/lib.rs:76` (`struct Kind`)                                 |
| Job worker runs in the server process with injected services                          | `rust-spike/shell/app/src/main.rs:813`                                               |
| A long-lived server-held manager exists as precedent                                  | `rust-spike/shell/app/src/modules.rs:362` (IMAP IDLE manager)                        |
| Pairing pattern: attempt, signed-in approval, redeem                                  | `rust-spike/shell/app/src/companion.rs:201`, `:303`, `:371`                          |
| Secret redaction                                                                      | `rust-spike/safety-core/src/redact.rs:95`; `shell/app/src/chat_steps.rs:449`, `:468` |
| Export includes every chat thread, no surface filter                                  | `rust-spike/host-jobs/src/export_sql.rs:256-290`                                     |
| Theme list and appearance save                                                        | `rust-spike/shell/app/src/profile_settings.rs:36`, `:348`                            |
| Status dot primitive                                                                  | `packages/ui/src/styles/components-core.css:716-726`                                 |
| Sidebar links                                                                         | `rust-spike/shell/contract/src/stub.rs:36`, `:66`                                    |
| App map declarations                                                                  | `packages/shared/src/app-map-core.ts`, `packages/shared/src/app-map-rust-chat.ts`    |
| herdr task list gives shown status, needs, aside and reason                           | `herdr-task list --json --all` output, read on the server                            |
| herdr's status rules and the full status set                                          | herdr task tool `agents.py:53` (eight statuses), `:105` (rules)                      |
| herdr coordinators by space                                                           | `herdr-task assistants --json` output                                                |
| herdr overwrites a task agent's session link on a context clear                       | herdr task tool `sessions.py:96-106`                                                 |
| herdr keys chat records by byte offset                                                | herdr service `core/chat-log.js:1152`                                                |
| herdr core protocol: JSON-RPC 2.0 lines, generation 1, stable error kinds             | `hc schema`                                                                          |

herdr rows cite Ben's herdr service fork, read on the server; they are not in this repo.

### Open questions (each with an owner)

| Id  | Question                                                                                                                             | Owner                    | Blocks |
| --- | ------------------------------------------------------------------------------------------------------------------------------------ | ------------------------ | ------ |
| O1  | Is the coordinator list plus the task stores a complete list of spaces, or must the bridge also read herdr's shared spaces document? | P2 builder               | P2     |
| O2  | Does `events.subscribe` on herdr core fire when an agent finishes a turn, or must the bridge watch log sizes?                        | P2 builder               | P3, P6 |
| O3  | Which agent programs' logs exist on the server and in what share (sets the kill gate's sample)                                       | P3 builder               | Gate   |
| O4  | Spec section 9, questions 1 to 4                                                                                                     | Ben, via the coordinator | P4, P7 |

## Determinism boundary

- Every status, dot, count, progress line and state line renders from bridge data or stored rows.
- The bridge never writes into a Moss chat thread; only the sync job writes agent turns, and only into
  agent threads.
- Nothing is injected into Moss's main chat.
- Models get two jobs, both existing paths: answering with the new "search agent chats" tool, and fact
  extraction where a space allows it. The tool description stays under 150 words.

## Phase 1: the bridge

### P1. Link contract

Files:

- `rust-spike/harness-link/` — new standalone crate (own lock file, like `chat-store`), `publish = false`.
  - `src/lib.rs` — the types both sides share.
  - `schema/link.openrpc.json` — the published schema.
  - `tests/schema.rs`.

Contract:

```rust
pub const GENERATION: u32 = 1;

pub enum LinkState { Unlinked, Pending, Linked }
pub enum ErrorKind { Generation, NotLinked, WrongOwner, HerdrDown, NotFound, Unreadable, TooLarge }

pub struct Hello { pub generation: u32, pub bridge_id: Uuid, pub link: LinkState, pub herdr_up: bool }
pub struct Space { pub id: String, pub name: String, pub machine: Option<String>, pub coordinator: Option<ConversationId> , pub coordinator_state: AgentState }
pub enum AgentState { Working, Idle, Stopped, Offline, None }
pub enum Status { Todo, Queued, Hold, Working, Needs, Ready, Merging, Done }
pub struct Task { pub reference: String, pub title: String, pub space: String, pub status: Status, pub needs: Option<String>, pub aside: Option<String>, pub line: Option<String>, pub progress: Option<Progress> }
pub struct Progress { pub done: u8, pub left_ms: Option<u64> }
pub enum ConversationKind { Coordinator, Task }
pub struct Conversation { pub id: ConversationId, pub kind: ConversationKind, pub space: String, pub task: Option<String>, pub program: Option<String>, pub readable: Readable, pub segments: Vec<Segment> }
pub enum Readable { Yes, Program, Remote }
pub struct Segment { pub key: String, pub position: u32, pub size: u64 }
pub enum Origin { Person, Coordinator, Agent, Moss, Schedule, Unmarked }
pub struct Turn { pub offset: u64, pub at: DateTime<Utc>, pub role: Role, pub origin: Origin, pub sender: Option<String>, pub text: String, pub steps: Vec<String> }
pub struct Artifact { pub id: String, pub title: String, pub task: Option<String>, pub space: String, pub version: u32, pub at: DateTime<Utc> }
pub enum Event { Spaces, Tasks, Grew { conversation: ConversationId }, Herdr { up: bool }, Gap }

pub const READ_ONLY_METHODS: &[&str] = &["hello", "link.pending", "link.confirm", "spaces.list", "tasks.list",
    "conversations.list", "turns.read", "artifacts.list", "events.subscribe"];
```

`link.confirm` is the one method that changes state, and it changes only the bridge's own binding.

Tests:

- The schema lists exactly `READ_ONLY_METHODS`. Fails if anyone adds a method that could change herdr
  without updating the list and this plan.
- Every type round-trips through the schema's JSON shapes. Fails if a Rust field and the published
  schema drift apart.
- `Status` deserialises every one of herdr's eight status words and refuses an unknown one with
  `ErrorKind::Generation`. Fails if herdr adds a status silently.

Check:

```bash
cargo test --manifest-path rust-spike/harness-link/Cargo.toml > /tmp/js722-p1.log 2>&1; echo "EXIT=$?"
```

Expected `EXIT=0`.

### P2. Bridge: spaces, coordinators, tasks, events

Files:

- `rust-spike/harness-bridge/` — new standalone crate, binary `moss-bridge`.
  - `src/main.rs` — the `serve`, `link <code>`, `status` and `probe` commands.
  - `src/server.rs` — the socket and JSON-RPC dispatch.
  - `src/herdr_tasks.rs` — runs the herdr task list and coordinator list, parses them into link types.
  - `src/herdr_core.rs` — herdr core socket client: `hello`, `terminal.list`, `events.subscribe`.
  - `src/owner.rs` — the bridge's own state file and owner binding.
  - `tests/fixtures/` — recorded, scrubbed task-list and coordinator-list outputs.

Decisions:

- Socket: `$XDG_RUNTIME_DIR/moss-bridge/link.sock`, folder mode 0700, socket 0600.
- The bridge's state lives in its own folder under the account's data directory, never in herdr's.
- Task list refresh: on herdr core change events, debounced to two seconds, and at least every 60
  seconds. One cached snapshot serves every call.
- The bridge never computes a status. It maps herdr's word to `Status` and passes the needs kind,
  aside and reason through.
- `probe` prints counts and a status table to the terminal for the live proof. It never prints task
  briefs.

Signatures:

```rust
pub async fn serve(state: BridgeState, socket: &Path) -> anyhow::Result<()>;
pub async fn task_snapshot(cmd: &HerdrCommands) -> Result<TaskSnapshot, BridgeError>;
pub fn parse_task_list(json: &[u8]) -> Result<Vec<Task>, BridgeError>;
pub fn parse_coordinators(json: &[u8]) -> Result<Vec<Space>, BridgeError>;
pub struct HerdrCommands { pub task_tool: PathBuf, pub core_socket: PathBuf }
```

Tests (fixtures, no live herdr):

- Every status in the fixture maps to the same word herdr printed. Fails if the bridge recomputes or
  drops a status.
- A task whose herdr status is Working with an aside keeps Working and carries the aside. Fails if the
  bridge turns asides red, which Ben ruled against.
- Done tasks are left out of `tasks.list` unless asked. Fails if the drawer would show done tasks.
- A call naming another owner gets `WrongOwner`. Remove the check in `owner.rs` and this test must
  fail (security claim rule).
- With the task tool missing, `hello` reports `herdr_up: false` and list calls return `HerdrDown`
  instead of crashing.

Checks:

```bash
cargo test --manifest-path rust-spike/harness-bridge/Cargo.toml > /tmp/js722-p2.log 2>&1; echo "EXIT=$?"
cargo clippy --manifest-path rust-spike/harness-bridge/Cargo.toml -- -D warnings > /tmp/js722-p2c.log 2>&1; echo "EXIT=$?"
```

Expected `EXIT=0` for both.

Live proof: run `moss-bridge probe` on the server as the person's account, beside a fresh run of
herdr's task list. A small script compares the two by task ref. The report shows matched and
mismatched counts per status. Target: every open task matches.

### P3. Bridge: chat log reader, segments, masking

Files:

- `rust-spike/harness-bridge/src/logs/mod.rs` — segment discovery and `turns.read`.
- `rust-spike/harness-bridge/src/logs/claude.rs`, `src/logs/codex.rs` — one reader per program.
- `rust-spike/harness-bridge/src/logs/markers.rs` — herdr's sender markers to `Origin`.
- `rust-spike/harness-bridge/src/mask.rs` — exact-value masking from herdr's secret vault.
- `rust-spike/harness-bridge/tests/logs.rs` plus scrubbed log fixtures.

Decisions:

- A conversation's segments: the logs herdr recorded for its agents, every log in a task's worktree
  log folder, and each new session the bridge sees a live agent open. Ordered by first record time.
- Old coordinator sessions follow spec question 4. The default build takes option (a).
- A turn's id is `(segment key, byte offset)`. The segment key is the program plus its session id,
  never a file path.
- `turns.read` returns at most 200 turns or 1 MiB, whichever comes first, and the next offset.
- Programs other than Claude Code and Codex give `Readable::Program`; remote spaces give
  `Readable::Remote`.
- Masking loads the vault values into memory at start and on change, replaces exact copies with a
  fixed mask, and never logs or returns a value. Step labels then pass through Moss's step cleaning
  rules, copied into the bridge as a small function with the same test cases.

Signatures:

```rust
pub fn segments_for(task: &TaskRecord, seen: &SeenSessions) -> Vec<Segment>;
pub fn read_turns(segment: &SegmentSource, after: u64, limit: ReadLimit) -> Result<TurnPage, BridgeError>;
pub struct TurnPage { pub turns: Vec<Turn>, pub next: u64, pub at_end: bool }
pub fn origin_of(text: &str) -> (Origin, Option<String>);
pub struct Masker { /* private */ }
impl Masker { pub fn load(vault: &Path) -> Result<Self, BridgeError>; pub fn mask(&self, text: &str) -> Cow<'_, str>; }
```

Tests:

- Reading a fixture twice from offset 0 gives identical turns and offsets. Fails if ids are not stable,
  which would duplicate turns in Moss.
- Reading from a mid offset returns only later turns. Fails if live follow would re-send old turns.
- A log cut off mid-line returns the turns before it and an offset at the cut. Fails if a log being
  written breaks the reader.
- A fixture with a vault value in a reply and a step label comes back masked in both. Remove the
  masking call and the test must fail.
- A reaction line and a news line map to the person and to herdr's news sender. A copied marker inside
  an agent reply stays part of the reply text. Fails if quoted text can change a sender.
- An unknown program's segment reports `Unreadable` instead of guessing.

Checks: as P2, expected `EXIT=0`.

Live proof (the turn parity report):

- Sample at least 20 conversations across both programs, coordinators and tasks, recent and old (O3
  sets the mix).
- For each, compare the bridge's turns with herdr's own chat view: message count, each message's first
  80 characters, and sender labels.
- The report lists matches and every mismatch with its cause. It shows no message text, only counts and
  hashes.

### Kill gate

The coordinator reports, Ben decides. Phase 2 does not start until he does.

| Observation                                                                                       | Means                                                       |
| ------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| Every open task's status matches herdr's, and at least 19 of 20 sampled chats match turn for turn | Go                                                          |
| Statuses match but chats miss turns or misplace senders in more than 1 of 20                      | Stop the log approach. Re-plan around hooks before Moss UI. |
| Statuses do not match herdr's task list                                                           | Stop. The task list is not a usable contract.               |
| The bridge's idle CPU or memory is noticeable on the server                                       | Fix before phase 2                                          |

## Phase 2: Moss

Each phase 2 part runs the full gate through the `verify-gate` skill before it calls itself done.
DB-touching tests run only through that skill.

```bash
scripts/run-gate.sh > /tmp/js722-gate.log 2>&1; echo "EXIT=$?"
```

Expected `EXIT=0`. The skill gives the exact invocation and the wait.

### P4. Storage, linking, overview API

SQL (`packages/chat/sql/`, next free numbers at build time, checked by
`scripts/check-migration-collisions.ts`):

```sql
CREATE TABLE app.agent_links (
  owner_user_id uuid PRIMARY KEY REFERENCES app.users(id) ON DELETE CASCADE,
  bridge_id uuid NOT NULL UNIQUE,
  generation integer NOT NULL,
  linked_at timestamptz NOT NULL DEFAULT now(),
  last_seen_at timestamptz
);

CREATE TABLE app.agent_link_codes (
  owner_user_id uuid PRIMARY KEY REFERENCES app.users(id) ON DELETE CASCADE,
  code_hash text NOT NULL,
  expires_at timestamptz NOT NULL
);

CREATE TABLE app.agent_spaces (
  id uuid PRIMARY KEY,
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  herdr_space_id text NOT NULL,
  name text NOT NULL,
  machine text,
  learn_facts boolean NOT NULL DEFAULT false,
  share_facts boolean NOT NULL DEFAULT false,
  UNIQUE (owner_user_id, herdr_space_id)
);

CREATE TABLE app.agent_conversations (
  thread_id uuid PRIMARY KEY REFERENCES app.chat_threads(id) ON DELETE CASCADE,
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  space_id uuid NOT NULL REFERENCES app.agent_spaces(id) ON DELETE CASCADE,
  herdr_conversation_id text NOT NULL,
  kind text NOT NULL CHECK (kind IN ('coordinator', 'task')),
  task_ref text,
  program text,
  readable text NOT NULL CHECK (readable IN ('yes', 'program', 'remote')),
  UNIQUE (owner_user_id, herdr_conversation_id)
);

CREATE TABLE app.agent_log_segments (
  id uuid PRIMARY KEY,
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  thread_id uuid NOT NULL REFERENCES app.agent_conversations(thread_id) ON DELETE CASCADE,
  segment_key text NOT NULL,
  position integer NOT NULL,
  read_offset bigint NOT NULL DEFAULT 0,
  UNIQUE (thread_id, segment_key)
);

CREATE TABLE app.agent_turn_sources (
  segment_id uuid NOT NULL REFERENCES app.agent_log_segments(id) ON DELETE CASCADE,
  source_offset bigint NOT NULL,
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  message_id uuid NOT NULL UNIQUE REFERENCES app.chat_messages(id) ON DELETE CASCADE,
  PRIMARY KEY (segment_id, source_offset)
);
```

Each table: `ENABLE` and `FORCE ROW LEVEL SECURITY`, one policy per statement with
`owner_user_id = app.current_actor_user_id()`, grants to the runtime and worker roles only, no
`BYPASSRLS`. Agent threads use `surface = 'agent'`, `is_main = false`, `incognito = false`. No share
policy covers agent threads: the existing thread read policy allows shares, so a new policy or trigger
refuses a share on a thread whose surface is `agent`.

Rust:

- `rust-spike/chat-store/src/agents.rs` — every query on the tables above, taking an open data context
  client like the rest of chat-store.
- `rust-spike/shell/app/src/agents_link.rs` — the server-held link manager (one connection per linked
  owner, reconnects, generation check, events fan-out), modelled on the IMAP IDLE manager.
- `rust-spike/shell/app/src/agents_routes.rs` — routes below.

```rust
pub async fn ensure_space(db: &Client, s: &harness_link::Space) -> Result<Uuid, Error>;
pub async fn ensure_conversation(db: &Client, space: Uuid, c: &harness_link::Conversation) -> Result<Uuid, Error>;
pub async fn list_agent_threads(db: &Client) -> Result<Vec<AgentThreadRow>, Error>;
pub async fn agent_messages(db: &Client, thread: Uuid) -> Result<Vec<StoredMessage>, Error>;
pub async fn set_space_switches(db: &Client, space: Uuid, learn: bool, share: bool) -> Result<bool, Error>;
```

Routes (signed-in browser session, owner-scoped, declared in the route catalog):

| Route                                   | Does                                                                                                     |
| --------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `POST /api/agents/link/code`            | Issues a code for the caller, stores its hash with a ten-minute expiry, returns the code and the command |
| `GET /api/agents/link`                  | Link state for the caller: unlinked, waiting for the code, linked, bridge down, wrong generation         |
| `DELETE /api/agents/link`               | Unlinks; keeps stored chats                                                                              |
| `GET /api/agents/overview`              | Spaces, coordinators and open tasks for the drawer                                                       |
| `GET /api/agents/spaces/{id}`           | One space: board columns, chats, artifacts                                                               |
| `PUT /api/agents/spaces/{id}/switches`  | The two facts switches                                                                                   |
| `GET /api/agents/threads/{id}/messages` | One agent conversation's messages                                                                        |

Linking: the manager sees a pending code through `link.pending`, hashes it, finds the one unexpired
code row with that hash, and calls `link.confirm` with that row's owner. The code row is deleted in the
same transaction that writes the link row. Codes are single use, rate-limited like phone pairing.

Tests:

- Owner A cannot read, list or change owner B's agent rows through any route, and an admin cannot
  either. Fails if a policy is missing on any table.
- Sharing an agent thread is refused. Fails if the existing share policy leaks agent threads.
- `find_main`, `find_current` and `list_threads` never return an agent thread. Fails if the drawer's
  Moss chat could jump into an agent chat.
- A code issued to A and typed into the bridge links A, never B, even when B has a newer code. Remove
  the hash match and the test must fail.
- An expired or reused code is refused.

Live proof: on a dev instance (never port 1533), issue a code from the Move from herdr page, run the
command, and record the page moving to linked with the found counts. Screenshot plus the server log's
fixed sentence.

App map: `packages/shared/src/app-map-core.ts` gains the Agents screen and the Move from herdr screen
with their errors (not linked, bridge down, wrong generation, code expired) and remediations.

### P5. Drawer, agent chat, Agents pages, dot colours

Files:

- `rust-spike/shell/ui/src/chat.rs` — the conversations panel gains the spaces section.
- `rust-spike/shell/ui/src/agent_chat.rs` — the read-only agent chat view.
- `rust-spike/shell/ui/src/agents_pages.rs` — spaces list, space page, Move from herdr.
- `rust-spike/shell/ui/src/you_settings.rs` — Task colours row.
- `rust-spike/shell/contract/src/stub.rs` — the Agents sidebar link.
- `rust-spike/shell/app/src/profile_settings.rs` — four colour values in appearance.
- Token CSS beside the existing indicator styles (`packages/ui/src/styles/`), names
  `--jds-task-working`, `--jds-task-needs`, `--jds-task-ready`, `--jds-task-waiting`, set per theme.

Decisions:

- Use the design-system skill and `docs/design-system.md` before writing any markup. Mockup-only
  classes (`mk-*`) are not shipped; each becomes an existing `jds-*` primitive or a reviewed addition.
- Status to dot: Working yellow; Needs you red; Ready and Merging green (Merging adds its word); To do,
  Queued and On hold grey; Done hidden. Nothing animates.
- The overview reloads every five seconds while the drawer is open and stops when it closes. The
  drawer has no push channel today, and this matches how it already reloads.
- Look only and Unmarked senders show on every agent chat (spec 6.2).
- Absent, not disabled: composer, Accept, Answer, Proof, New task, Open terminal, Schedules, New space,
  Link a machine.
- Phone width: the conversation list and the chat fill the screen, as the drawer does today.
- Stored colour values are checked as `#rrggbb` on save; anything else is refused.

Browser test (`rust-spike/shell/tools/` or the repo's Playwright live config, whichever the drawer's
existing live tests use):

- With a bridge serving fixture data, the drawer shows the spaces in order, each task's dot class and
  word matching its status, and no done task. Fails if the mapping or ordering breaks.
- Opening a task chat shows its messages, the two tags, and no composer.
- Bridge stopped: spaces stay, task rows give way to the not reachable line.
- A changed ready colour in Appearance shows on a ready dot after reload.
- At phone width the list fills the screen.

The fixture bridge is the real `moss-bridge` reading fixture herdr files, not a faked response, so the
test runs the real data path (no network interception).

Live proof: the same views on the dev instance linked to the person's real herdr. Desktop and phone
screenshots, task rows compared by eye with the herdr task panel at the same minute.

App map: the drawer section and agent chat in `packages/shared/src/app-map-rust-chat.ts`; the Task
colours setting in the settings map.

### P6. Live follow and import

Jobs (`rust-spike/host-jobs/src/agent_sync.rs`, declared in the `Kind` table):

| Kind                       | Payload                 | Key                                              |
| -------------------------- | ----------------------- | ------------------------------------------------ |
| `agents.sync-conversation` | owner id, thread id     | thread id and the segment offsets it starts from |
| `agents.import`            | owner id, import run id | run id and step                                  |

- The link manager enqueues `agents.sync-conversation` on each `Grew` event and once per conversation
  after a `Gap`.
- The job reads turns from each segment's stored offset, cleans each with Moss's redaction, writes the
  message and its turn source in one transaction, then moves the offset. A repeat run writes nothing
  new.
- Import walks every conversation the bridge lists, oldest first, by enqueuing sync jobs in small
  batches, and records progress in an import run row (owner-only, same RLS pattern). Pause stops new
  batches.
- Bridge down: jobs retry with backoff, then stop; the Move from herdr page shows the state. No chat
  message is posted in stage 1.

SQL:

```sql
CREATE TABLE app.agent_import_runs (
  id uuid PRIMARY KEY,
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  state text NOT NULL CHECK (state IN ('running', 'paused', 'done', 'failed')),
  conversations_total integer NOT NULL DEFAULT 0,
  conversations_done integer NOT NULL DEFAULT 0,
  started_at timestamptz NOT NULL DEFAULT now(),
  finished_at timestamptz
);
```

Tests:

- Two sync jobs for the same conversation at once write each turn once. Fails without the unique turn
  source key.
- A job payload contains only ids. Fails if text, a path or a brief reaches the queue.
- A turn containing a known secret shape is stored redacted. Remove the redaction call and the test
  must fail.
- Pause, then resume, finishes with the same counts as an unpaused import.

Live proof: on the dev instance, send a message to a real herdr coordinator from herdr's own window and
record the time until it shows in Moss. Then run the full import and record its counts against the
bridge's `probe`.

App map: import states and errors on the Move from herdr screen.

### P7. Search, recall, notes, facts, export

- `packages/memory/sql/` — widen the source kind CHECK on `memory_chunks` and `memory_file_index` to
  add `agent_chat`.
- `agents.embed-turn` job, as chat's embed job, writing source kind `agent_chat`. Main-chat automatic
  recall stays on `chat` only.
- `rust-spike/shell/app/src/chat_tools.rs` — one tool, "search agent chats": question, optional space.
  Owner-scoped, read-only, no approval. Its answer is quotes with conversation links.
- `rust-spike/host-jobs/src/archive_job.rs` — exclude `surface = 'agent'` from the existing sections;
  add one section per space from task records and ready summaries.
- Fact extraction: enqueue for an agent turn only when its space's learn switch is on; a fact from an
  agent chat records its space. Defaults follow Ben's answer to spec question 1.
- `rust-spike/host-jobs/src/export_sql.rs` — add the agent side tables to the export. Account deletion
  already cascades.

Tests:

- Main-chat automatic recall never returns an agent chunk. Fails if the source kind filter slips.
- The tool returns only the caller's chunks. Fails without the owner filter.
- The day's notes for a fixture day contain one section per space and no agent transcript in the
  ordinary sections.
- With the learn switch off, no extraction job is queued for that space's turns.
- The export contains the agent tables and no other owner's rows.

Live proof: on the dev instance, ask main Moss a question whose answer is only in an imported agent
chat; record the reply and the conversation link it gives. Show the day's notes file section.

App map: the recall tool as a chat feature; the two space switches as settings.

## Review and proof per part

- Each part: commit as you go, one review round by a reviewer from a different provider, fixes, then
  the live proof recorded on the pull request.
- Phase 2 parts follow the live-path gate: code-complete without the live proof is not done.
- Every verification command above is unpiped and states its exit code.

## Rulings ledger

| Finding                                                                                             | Kind     | Evidence                             |
| --------------------------------------------------------------------------------------------------- | -------- | ------------------------------------ |
| Stage 1 must not copy herdr's status rules; it reads the computed status                            | Decision | spec 3.1                             |
| One agent chat is several logs, because herdr replaces the session link on a clear                  | Fact     | herdr `sessions.py:96-106`           |
| The daily archive would include agent threads unless filtered                                       | Fact     | `archive_job.rs:290-300`             |
| Main-chat recall would fill with coding chatter if agent turns used the chat source kind            | Fact     | `chat-store/src/lib.rs:911`          |
| The thread read policy allows shares, so agent threads need an explicit refusal                     | Fact     | `0025_chat_owner_or_share.sql:11-20` |
| `standins` is already a crate name (test servers); the stand-in commands need another name          | Fact     | `rust-spike/standins/Cargo.toml`     |
| Server and bridge share an account in stage 1, so the owner check protects against other users only | Decision | spec 7                               |
