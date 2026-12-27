# Rust phase 8: sizing the five job ports that batch A left (JS-483)

Read-only research on `main` at `de7d8b62a`. No builds or tests were run. Every claim below
cites a file; the dispositions file is `rust-spike/cutover/parity/phase8-job-dispositions.json`.

## TL;DR

| Part | Kind                              | Real size (plan said) | Blocked by                              | Verdict                                         |
| ---- | --------------------------------- | --------------------- | --------------------------------------- | ----------------------------------------------- |
| 6u04 | `chat.archive-day`                | M (S)                 | nothing new; needs a chat-turn producer | Build. The vault writer already exists.         |
| 6u14 | `chat.scheduled-read-bookkeeping` | M (S)                 | 6u13, plus reminder pieces 6u05/6u11    | Build with 6u13. Not a simple join.             |
| 6u20 | `goals-memory-sync`               | M (S)                 | nothing; memory public API exists       | Build. Goals module needs a jobs port.          |
| 6u21 | `goals-memory-sync-reconcile`     | none                  | -                                       | Drop. The old app never queues it.              |
| 6u28 | `proactive-scan-source`           | L (S)                 | none                                    | Build in two parts (a scanner, then providers). |

Two plan corrections: 6u04's builder note ("Rust has no vault layer") is wrong, and 6u14 is not
the "next-run stamp" job the proof row says it is.

## 6u04 `chat.archive-day`

**What the old job does.** After every saved chat turn, if the setting `chat-archive.enabled` is
on, the chat worker queues one job per local day (`packages/chat/src/live/persistence.ts:700-710`).
The job (`packages/chat/src/jobs.ts:408-520`) reads that day's messages, groups them by thread,
renders Markdown, and writes `<folder>/<date>.md` (or `<date> (moss).md` when the first name is a
person's own file) into the linked notes folder, then queues a notes sync. It stores a status
(`failed`, `paused`) in a preference when the write cannot happen.

**What exists in Rust.**

- A vault layer: `rust-spike/vault/src/lib.rs` (`Root`, `VaultContext`, `AllowedRoots`,
  `FolderLock`) and the linked-folder port `rust-spike/module-host/src/linked_notes.rs`
  (folder resolved from the account's saved preference, never from guest input).
- The writer itself. `modules/notes/src/daily_archive.rs` is the whole Rust port of
  `writeDailyChatArchive`: marker line, primary and fallback names, compare-write, sync request.
  One difference: the Rust writer rejects a malformed date as `bad-folder`, which the old one did not check. Its live test calls it as `installer.call("notes", access, "api", writeDailyChatArchive ...)`
  (`modules/notes/tools/tests/server/installed.rs:890-935`). The notes manifest says "the daily
  trigger [is] not joined yet".

**What is missing.**

1. A host job `chat.archive-day` in `rust-spike/host-jobs` that reads the day's messages for the
   owner, builds the sessions list with the time label already formatted in the owner's zone
   (the Rust writer takes `timeLabel`, not `createdAt`), calls the Notes `writeDailyChatArchive`
   API through the installer, and writes the status preference.
2. The preference reads (`chat-archive.enabled`, `chat-archive.folder`, `locale`).
3. A producer. No Rust code in the repo saves chat turns (no reference to the chat message or
   thread tables under `rust-spike` or `modules`), so nothing queues the job after a turn. The
   queue call belongs wherever the Rust chat runner persists a turn. Until then the job can only
   be started by the proof, which is enough for the 6e row.

Going through the vault context is already satisfied: the job never touches the filesystem; the
Notes writer does, via the linked-folder port.

**Size M.** Dependencies: Notes module installed on the proof guest. No fixture.

**Proof row (6e).** Kind `chat.archive-day`, plant: one chat day with turns and the setting on,
with a linked notes folder. Run: start the kind (as host purge rows do). Result: the file
`<folder>/<date>.md` exists, starts with the marker, and contains both turns; a second run
replaces it; a person's own file of the same name stays untouched and the `(moss)` file appears.
(The old plan row said "the day has an archive row"; there is no row, the result is a file.)

## 6u14 `chat.scheduled-read-bookkeeping`

**What the old job does.** It is a watchdog, not a stamp mover
(`packages/chat/src/scheduled-reads/bookkeeping.ts`). Each scheduled-read run queues one wake-up
for its due time. When it wakes, it locks the reminder, and depending on the attempt state it
defers, reports "in flight", queues a second attempt of `chat.scheduled-read` (the model call), or
gives up: it fences the attempt, then completes the read as failed with an "interrupted" message,
moves the next-run time for repeating reads, and queues the reminder notification.

**What exists in Rust.** Nothing. No reference to the scheduled-read or reminder tables exists
anywhere in `rust-spike` or `modules`. Chat in Rust today is tool policy and approvals
(`chat_services.rs`, `chat_tools.rs`).

**Can it simply join the model-ports batch? Partly.** It must be built in the same part as 6u13
(`chat.scheduled-read`), because both share the attempt state, the reminder lock and the
completion step. It also reuses the reminder pieces from 6u05 (`chat.deliver-reminder`) and 6u11
(`chat.notify-reminder`): the destination lock and the notification queue. Build order:
reminder tables and lock, 6u11 and 6u05, then 6u13 and 6u14 together.

**Size M** on top of 6u13 (a model fixture is needed only for the retry branch).

**Proof row (6e).** Kind `chat.scheduled-read-bookkeeping`, fixture none. Plant one scheduled read
stuck in "running" with its deadline passed and no live attempt. Run: release the delayed wake-up
(the `release_delayed` clock move already in `job_rows.py`). Result: the read is completed as
failed with the interruption text, a repeating read's next-run time has moved, and one reminder
notification row exists. The no-model path is the give-up branch, so no fixture is needed.

## 6u20 `goals-memory-sync`

**What the old job does** (`packages/goals/src/workers.ts:11-98`). After a goal is created,
updated or given evidence (`packages/goals/src/routes.ts:171,208`), it takes a per-goal lock, then:
deleted or archived goal means forget its memory entry; otherwise write a briefing (outcome,
status, priority, target, progress, blockers, next action, ten recent evidence lines) into a
memory entry found by the alias `jarvis_goal:<id>`, creating the entry and alias the first time.
It then stamps `memory_synced_at` and `memory_synced_goal_updated_at`, or records an error class.

**What exists in Rust.**

- Memory graph operations, all handled in the `run` dispatch of `modules/memory/host/src/public.rs`: `findEntityByAlias`
  (438), `createEntity` (449), `updateEntity` (450), `addAlias` (465), `forgetEntity` (479).
  The Memory module's guest API wraps them (`modules/memory/src/public.rs`), and Meetings,
  Backtrack and People already call Memory through the `api` port.
- The sync columns (`memory_synced_at`, `memory_synced_goal_updated_at`,
  `memory_sync_error_class`) are in the goals migration `0123` that the Rust module reuses.
- A pattern to copy: People's `sync-person-memory` job (`modules/people/src/jobs.rs`) declares a
  `jobs` capability and queues after commit.

**What is missing.** The Rust goals module (`modules/goals/moss.module.json`) declares only `db`,
`context` and `tools`, and says "No memory sync jobs yet". It needs: a `jobs` capability and a
declared `goals-memory-sync` job; an `api` capability for the Memory calls; enqueue on create,
update and add-evidence; the worker body (briefing text must match the old one byte for byte);
and an answer for the advisory lock, which the guest database port may not allow. A queue
singleton per goal replaces it.

**Size M** (the plan said S). Dependencies: Memory module installed. No fixture.

**Proof row (6e).** Kind `goals-memory-sync`, fixture none. Plant one goal (created through the
route). Result: the memory entry exists, found by alias `jarvis_goal:<id>`, its summary carries
the briefing, and the goal's `memory_synced_goal_updated_at` equals its `updated_at`. A second
check archives the goal and expects the entry to be forgotten.

## 6u21 `goals-memory-sync-reconcile` (safe to drop)

**Evidence nothing depends on it.**

- Nothing ever queues it. A search of the whole repo for `GOALS_MEMORY_SYNC_RECONCILE_QUEUE` and
  the string `goals-memory-sync-reconcile` finds only: its constant (`packages/goals/src/manifest.ts:20`),
  its queue definition (`packages/module-registry/src/index.ts:2084`), its worker
  (`packages/goals/src/workers.ts:110`), a queue-name unit test, and the parity data files. There
  is no `sendJob`, no schedule, and no cron for it. The only queue calls in the goals routes are
  for `goals-memory-sync`.
- `phase8-job-schedules.json` has no row for it.
- What the worker would do (queue a sync for every goal whose sync stamp is missing or behind) is already covered
  by 6u20's own retries (three, with backoff), and by the stamps imported from the old data.

**Proposal.** Rule it as E8-9: drop `goals-memory-sync-reconcile`, mark the disposition row
dropped with this evidence. It needs Ben's ruling because the checklist accepts a drop only when
ruled. If Ben wants the catch-up behaviour kept, the cheap form is one pass inside 6u20 on first
start that queues a sync for every goal with a missing or older stamp; that would be size S.

## 6u28 `proactive-scan-source`

**What the old app does** (`packages/proactive-monitoring`). One queue, `proactive-scan-source`.
A job names an owner and a source (tasks, calendar, notes, email) and a reason. The worker
(`jobs.ts:55-82`) finds the source's monitor provider and runs the scanner
(`scanner.ts`, 320 lines): provider reads signals, the scanner applies the anti-spam, quiet-hours
and priority rules, and places or refuses cards in `app.proactive_cards`. Jobs come from the
manual refresh route (`routes.ts:93`) and from a per-owner, per-source schedule every 30 minutes
(`module-registry/src/index.ts:1560-1704`, rebuilt whenever the owner saves proactive settings).

**What exists in Rust.**

- The refresh route and card list: `rust-spike/module-host/src/proactive_cards.rs`
  (`refresh` at line 87, `place` at 176).
- The pure rules: `rust-spike/usefulness-rules`.
- The scan job is written to the Phase 0b stand-in table `spike_jobs.jobs`
  (`rust-spike/safety-core/src/queue.rs`). The only reader of that table is the Tasks deferred-status
  worker (`rust-spike/tasks/src/jobs.rs:73`, a different queue). The real runner reads
  `moss_queue`. So scan rows are written and never read: the refresh button answers
  "enqueued" and nothing happens.

**What is missing.**

1. Switch the refresh route to the real queue (S).
2. A worker for the kind in the host-jobs crate: port the scanner (anti-spam, quiet hours,
   priority, card placement), reusing `place` and the rules crate (M).
3. The four providers (`packages/{tasks,calendar,notes,email}/src/monitor-provider.ts`, about 400
   lines in total). Each reads another module's data, so each must go through that module's public
   API, not its tables (M).
4. The 30-minute schedule per owner and source, saved by `ensure_schedules`-style code at app
   open and rebuilt on settings save, plus the per-source monitor-state table (S).

**Size L.** Split it: **6u28a** (items 1, 2, 4 and the tasks provider, M) and **6u28b** (calendar,
notes and email providers, M). No outside service, so fixture none.

**Proof row (6e).** Kind `proactive-scan-source`, fixture none, schedule-driven. Plant one owner
with the tasks source enabled and one task due soon. Run: open the app so the schedule is saved,
make it due, wait for the one run. Result: one card row for that task on Today, via the cards list
route. 6u28b adds one row per extra source.

**Not safe to drop.** Today's cards come only from scans, and the schedule is the product's
promise of fresh cards without a click.

## Proposed rows for the plan's "Missing job ports" table

Replace the rows for 6u04, 6u14, 6u20, 6u21 and 6u28, and add 6u28b:

| Part / size | Builds the Rust counterpart of                                                                                               | Proof fixture | E8   |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------- | ---- |
| 6u04 / M    | `chat.archive-day`: the day's archive file exists with both turns, a person's file is untouched                              | none          |      |
| 6u14 / M    | `chat.scheduled-read-bookkeeping`: a stuck read finishes as failed, its next run moves; build with 6u13, after 6u05 and 6u11 | none          |      |
| 6u20 / M    | `goals-memory-sync`: a memory entry for the goal, found by its alias                                                         | none          |      |
| 6u21 / -    | `goals-memory-sync-reconcile`: dropped, nothing queues it                                                                    | none          | E8-9 |
| 6u28 / M    | `proactive-scan-source`, part a: switch refresh to the real queue, scanner, schedule, tasks provider: a card row on Today    | none          |      |
| 6u28b / M   | `proactive-scan-source`, part b: calendar, notes and email providers: a card per source                                      | none          |      |

New E8 question for Ben:

- **E8-9** (`goals-memory-sync-reconcile`). Drop this TypeScript kind? Proposal: Drop. Basis: no
  code, schedule or route in the old app ever queues it; 6u20's retries cover failed syncs.

## Not checked

- Whether the Rust chat runner (outside this repo's `rust-spike` and `modules`) persists turns;
  that decides where 6u04's producer lives.
- Whether the guest database port can take an advisory lock (6u20 assumes not).
- Whether any user setting screen for the archive exists in the Rust app; the notes manifest says
  the settings screen is not joined.
