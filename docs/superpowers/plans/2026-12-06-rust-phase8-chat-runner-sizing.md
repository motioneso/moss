# Rust phase 8: sizing the chat pieces the Rust app lacks (JS-488 part 2)

Read-only research on `main` at `fac9a62be`. No code for this part. File and line cites are to
that commit. The job rows live in `rust-spike/cutover/parity/phase8-job-dispositions.json`.

## TL;DR

The Rust app has two unconnected chats. The screen's chat drawer keeps its messages in memory and
runs a turn through the per-account agent runner. The background jobs read and write the same
Postgres chat tables the TypeScript app uses. Nothing joins them. Every blocked port below waits
on that join, not on a pile of separate gaps.

| Part | Piece to build                                   | Size | Unblocks                                          | Order |
| ---- | ------------------------------------------------ | ---- | ------------------------------------------------- | ----- |
| C1   | Shared chat store in Postgres (Main thread)      | M    | one copy of the writers; C2                       | 1     |
| C2   | Drawer saves and reads its turns from that store | L    | the producer for 6u04, 6u06, 6u07; screen checks  | 2     |
| C3   | Turn producers (queue jobs after a saved turn)   | S    | 6u04, 6u06, 6u07 start without the proof planting | 3     |
| C4   | Background turn runner (a job starts a turn)     | M    | 6u16 voice-request                                | 4     |
| C5   | Source reads and publish path                    | M    | 6u08 heartbeat-beat, then 6u10 sweep              | 5     |
| C6   | Scheduled-read attempt state                     | M    | 6u13 scheduled-read, 6u14 bookkeeping             | 6     |

C1 and C2 are the keystone. C3 is small once C2 lands. C4, C5 and C6 do not depend on each other
and can run in parallel after C2.

## What exists today

### The screen's chat (in memory)

- `GET /api/chat/thread`, `POST /api/chat/messages` and `POST /api/chat/approvals/{id}` are served
  by `rust-spike/shell/app/src/main.rs:174-199`.
- With a runner folder configured, each account gets a `RunnerShellData`
  (`main.rs:89-95`). Without one it gets sample data (`StubShellData`).
- A turn runs on its own thread. The server opens the runner's owner-only socket, sends the chat
  op with the offered tools, answers tool calls and approval asks over the same socket, and
  finishes when the runner reports the turn done (`runner_data.rs`, `run_turn` and
  `send_message`).
- The messages are a `Vec<ChatMessage>` inside `State` in `runner_data.rs`. A restart loses them,
  and a fresh conversation clears them. There is one thread per account, no thread list and no
  Main flag.
- No code under `rust-spike/shell` touches `app.chat_threads` or `app.chat_messages`.
- The packaged parity run says so: `parity_core.py:601-606` fails the chat row with "the package
  ships no chat runner or AI provider, so chat only gives sample replies". Part 6i (package and
  start the runner) covers the runner half of that.

### The jobs (Postgres)

- `rust-spike/host-jobs/src/reminder_deliver.rs` posts a due reminder into the owner's Main
  thread with an `INSERT INTO app.chat_messages` (around line 231). `chat.notify-reminder` and
  `chat.heartbeat-notify` (`chat_jobs.rs`) turn a stored message into a notification.
- `model_jobs.rs` reads `app.chat_threads` and `app.chat_messages` to summarize a thread and to
  embed the last turn.
- Meetings' recording notice now writes into Main through `PgMainChat`
  (`modules/meetings/host/src/chat.rs`), and creates the Main thread when none exists.
- None of these messages can appear in the screen's drawer, because the drawer does not read the
  tables. That includes reminders that already ship. It is why JS-488 part 1 has no screen check:
  no Rust screen shows the notice yet.

### What the old app did, for reference

- Thread and message store: `packages/chat/src/repository.ts` (Main lookup, ensure, and the
  thread-selection lock).
- Saving a finished turn and queuing the follow-up jobs: `packages/chat/src/live/persistence.ts`
  (981 lines; the archive-day queue call is near line 700).

## What is missing, per port

### 6u04 `chat.archive-day`, 6u06 `chat.embed-turn`, 6u07 `chat.extract-facts` (producers)

- `embed-turn` and `summarize-conversation` are ported, but nothing queues them after a turn (the
  dispositions file says so for both). `archive-day` and `extract-facts` are not ported.
- Missing: a saved turn (C2) and a hook that queues the jobs after the save (C3).
- `archive-day` also needs the job itself. The Notes writer exists, as the job-infra sizing doc
  (`2026-12-06-rust-phase8-job-infra-sizing.md`) records.

### 6u16 `chat.voice-request`

- Old: `voice-request-jobs.ts` (66 lines) schedules and works the job. `voice-request-service.ts`
  (141 lines) processes it by handing the transcript to the live chat session manager's
  `submitMainVoiceTurn` (`voice-request-runtime.ts`). The queue retries for up to two weeks
  (retry limit 20,160 at one-minute delay).
- Rust: Meetings hands a finished recording to a `VoiceChat` port that refuses
  (`NoVoiceChat` in `modules/meetings/host/src/chat.rs`). The table `app.chat_voice_requests`
  exists (`packages/chat/sql/0327_chat_voice_requests.sql`). No code starts a turn from a job.
- Missing: C4. The drawer's turn runner sits behind the screen's per-account handle
  (`RunnerShellData`). A job needs a handle to the same runner that starts a turn as the owner,
  waits for it, and reports success or busy so the queue can retry.

### 6u08 `chat.heartbeat-beat`, 6u10 `chat.heartbeat-sweep`

- Old beat: `heartbeat/beat-job.ts` (266 lines) plus `collect.ts`, `filter.ts`, `generation.ts`,
  `allowance.ts`, `store.ts` and `publish.ts`, about 900 lines in all. It reads the owner's
  sources through `runBackgroundReadForActor`, drops muted and already-settled items, asks the
  model for a short check-in, charges an allowance row, then publishes one message and queues
  the notify job.
- Rust: the notify job exists (`chat_jobs.rs`). The tables exist (`0343_chat_heartbeat.sql`).
  The module host can call a module's API as an owner (`installer.call(...)`, as the Notes
  archive writer's live test does). Model calls go through the `Intelligence` port the other
  model jobs use.
- Missing: C5. A read of each source's heartbeat tool as the owner without a chat turn; the
  mute, checkpoint and allowance reads and writes; the generation call with the old validator;
  and the publish insert with the heartbeat origin (worker role policy in
  `packages/chat/sql/0345_chat_heartbeat_worker_publish.sql`).
- The sweep (`sweep.ts`, 86 lines) only queues beats, so it follows the beat.

### 6u13 `chat.scheduled-read`, 6u14 `chat.scheduled-read-bookkeeping`

- Old: `scheduled-reads/` is 14 files, about 1,900 lines. `attempts.ts` (359 lines) holds the
  attempt lease: a token, an ordinal of 1 or 2, a 90-second lease renewed every 20 seconds.
  `bookkeeping.ts` (264) is the watchdog that recovers a stuck attempt. `runner.ts` (246) runs
  the read, asks the model for the report (`report-generation.ts`), completes the reminder and
  queues its notification.
- Rust: the reminder lock, delivery and notification pieces exist (`reminder_deliver.rs`,
  `chat_jobs.rs`). The table exists (`packages/chat/sql/0318_chat_scheduled_reads.sql`).
- Missing: C6. The attempt state and lease, the model report call, the gateway read as the owner
  (shared with C5), and the completion that writes the message.

## Proposed parts

Sizes are by complexity. Every safety claim has a control observed failing with its guard
removed. Screen checks use the real app and no intercepted responses.

### C1 Shared chat store for Main (M)

Move the Postgres operations that the poster, the reminder delivery and the model jobs repeat
into one small crate: find or create the owner's Main thread under the thread-selection lock,
insert an assistant message, insert a notice receipt. Switch `PgMainChat` and `reminder_deliver.rs`
to it.

- Proof: the existing reminder and recording-notice rows still pass unchanged. Two concurrent
  posts leave one Main thread. Control: remove the lock and that test must fail.

### C2 Drawer saves and reads its turns from the store (L)

Make `RunnerShellData` read and write the owner's Main thread in Postgres instead of its
in-memory list: save the user message when a turn starts, save the assistant reply (or an
interrupted note) when it ends, and build the thread view from the table. Approvals and the held
socket stay as they are. This is the part that makes notices, reminders and check-ins show on
screen.

- Decide first: one Main thread only, or the old thread list too. Also how an interrupted turn
  is stored (the old app stored an interrupted-reply note that `summarize-conversation` already
  counts).
- Proof: on a fresh VM with the model fixture, send a turn, restart the server, and the thread
  still shows both messages. A second account sees none of them (observed failing with the owner
  filter removed). A reminder and a recording notice written by jobs show in the drawer after a
  reload. This is the screen check JS-488 part 1 could not make.

### C3 Turn producers (S)

After C2 saves a turn, queue the follow-up jobs the old `persistence.ts` queued: summarize,
embed-turn, extract-facts (when 6u07 lands) and archive-day (when 6u04 lands, and only when the
setting is on). Queue after commit with a stable key, so a retry queues nothing new.

- Proof: a saved turn leaves one queued job of each kind, and a second save adds one more rather
  than repeating the first. Control: with the archive setting off, no archive-day job.

### C4 Background turn runner (M)

Give jobs a handle to the same runner as the drawer: start a Main turn as an owner with a given
transcript, return busy when a turn is already running, and report the result. Then port
`chat.voice-request` over it, replacing `NoVoiceChat` with a real port that writes the request
row.

- Proof: a voice recording on the fixture VM produces one reply in the owner's Main thread. A
  retry while busy produces one reply, not two. A second account's thread stays empty. Control:
  swapping back to the refusing port fails the row.

### C5 Source reads and publish path (M)

An owner-scoped background read of a module's heartbeat tool, the mute, allowance and checkpoint
store, generation with the old validator, and the publish insert. Port `chat.heartbeat-beat`
over it, then `chat.heartbeat-sweep`.

- Proof: a planted due task yields one check-in message and one notification. A muted item
  yields none. An exhausted allowance yields none. Two sweeps queue one beat per owner. Control:
  stopping the model fixture fails the beat row.

### C6 Scheduled-read attempt state (M)

The attempt lease and watchdog, the report generation, and the completion write. Port
`chat.scheduled-read` and `chat.scheduled-read-bookkeeping` together.

- Proof: a planted scheduled read yields one report message. A lease left to expire is recovered
  by the watchdog once. Control: stopping the model fixture ends the occurrence with the
  failed-report message, not silence.

## Order

1. C1, so the writers share one copy before more arrive.
2. C2, because every screen check and the producers depend on it. This is the long pole.
3. C3 right after C2.
4. C4, C5 and C6 in parallel. C5 first if only one builder is free, since C6 reuses its read.

Part 6i (package and start the runner) is a prerequisite for C2's fresh-VM proof, and the 6h
fixtures are the model source for every row above.

## Open questions for Ben

- Does the Rust drawer keep one Main thread, or grow the old thread list? C2's size depends on
  it, and one thread is the smaller build.
- Until C2 lands, recording notices and reminders are stored but invisible on screen. Is that
  acceptable for the rehearsal, or should C2 move ahead of other phase 8 parts?
