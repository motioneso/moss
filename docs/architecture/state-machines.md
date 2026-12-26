# State machines in Moss

Scope: the Rust server, app and agent code under `rust-spike/` and the modules in `modules/`.
The old TypeScript server is out of scope. Grounded on `dcb474d33`.

Each section lists states, invariants, transitions, and who writes the state.
"Guard" is the condition the code checks. File names are relative to the files named at the top of
the section.

## Areas

- [x] 1. Job queue
- [x] 2. Approvals
- [x] 3. Chat turns, saved chats, agent threads
- [x] 4. Background host jobs
- [x] 5. Module lifecycle
- [x] 6. App update
- [x] 7. Backup and restore
- [x] 8. Bundled database and key storage
- [x] 9. Network sharing and paired devices
- [x] 10. Accounts, sessions and sign-in
- [x] 11. Agent runner and on-device models
- [x] 12. Integrations
- [x] 13. Connectors, email and calendar
- [x] 14. Memory, notes and people
- [x] 15. Meetings and backtrack
- [x] 16. Finance and meals
- [x] 17. News, sports, briefings, weather, web research
- [x] 18. Tasks, commitments, goals, wellness, scratchpad
- [x] 19. Screen phases in the app

## 1. Job queue

Files: `rust-spike/platform/jobs/src/lib.rs`, `rust-spike/platform/jobs/sql/`,
`rust-spike/module-host/src/jobs.rs`, `rust-spike/module-host/src/migrations.rs`,
`rust-spike/module-host/sql/0003_queue_join.sql`.

### 1.1 Job row (`moss_queue.jobs.state`)

States: `pending`, `running`, `completed`, `failed`, `cancelled`. The last three are final.

| Invariant                                                                        | Enforced by                   |
| -------------------------------------------------------------------------------- | ----------------------------- |
| `state` is one of the five values                                                | table check                   |
| A `running` row has a lease token and a lease end, no other state does           | code only                     |
| Only the holder of a live lease token renews or finishes the row                 | `WHERE` clause of each update |
| A row starts at most `retry_limit + 1` times                                     | code only                     |
| One row exists per account, queue and idempotency key until retention deletes it | unique constraint             |
| `finished_at` is set exactly when the state is final                             | trigger `stamp_finished`      |
| An account sees only its own rows                                                | row security                  |

| From                 | Event                                              | To                                         | Guard                                       | Where                                                |
| -------------------- | -------------------------------------------------- | ------------------------------------------ | ------------------------------------------- | ---------------------------------------------------- |
| none                 | enqueue                                            | `pending`                                  | no row with the same account, queue and key | `insert` in `jobs/lib.rs`                            |
| none                 | a module call queues it                            | `pending`, saved with the rows of the call | same                                        | `in_call_transaction` in `module-host/jobs.rs`       |
| `pending`            | claim                                              | `running`                                  | due, visible to the worker, `SKIP LOCKED`   | `Queue::claim` in `jobs/lib.rs`                      |
| `pending`            | claim, payload invalid                             | `failed`                                   | payload or owner does not match             | `Queue::claim` in `jobs/lib.rs`                      |
| `running`            | finish ok                                          | `completed`                                | token matches, lease live                   | `Queue::finish` in `jobs/lib.rs`                     |
| `running`            | finish failed                                      | `pending`                                  | same, `attempts <= retry_limit`             | `Queue::finish` in `jobs/lib.rs`                     |
| `running`            | finish failed                                      | `failed`                                   | same, `attempts > retry_limit`              | `Queue::finish` in `jobs/lib.rs`                     |
| `running`            | lease ended, any worker claims                     | `pending` or `failed`                      | by `attempts`                               | `Queue::claim` in `jobs/lib.rs`                      |
| `pending`            | module cancels its job                             | `cancelled`                                | owner, queue                                | `JobPorts` `cancel` in `module-host/jobs.rs`         |
| `pending`            | admin or account switches the module off           | `cancelled`                                | module, account                             | `cancel_waiting_jobs` in `module-host/migrations.rs` |
| `pending`, `running` | module version changes, parameters still valid     | same state, bound to the new version       |                                             | `jobs::reconcile` in `module-host/jobs.rs`           |
| `pending`, `running` | module version changes, parameters no longer valid | `failed`                                   |                                             | `jobs::reconcile` in `module-host/jobs.rs`           |
| any                  | module removed                                     | deleted                                    | module not installed                        | `jobs::reconcile` in `module-host/jobs.rs`           |
| final                | retention passes                                   | deleted                                    |                                             | `purge_finished` in `jobs/lib.rs`                    |
| `pending`            | 14 days after first run time                       | deleted                                    |                                             | `purge_finished` in `jobs/lib.rs`                    |

Writers: the app role inserts, and updates only `state`, `lease_token`, `lease_until`. The worker
role writes everything. The migration login writes during module changes.

Notes:

- A module call saves a one-off job in its own transaction, and later lookups and cancels in that call join
  it. The worker sees the job only once the rows of the call are saved, and a failed call leaves no job. A
  refused job undoes only itself, so a module that handles the refusal keeps its rows.
- A module changes version only while none of its jobs run in this server. A row still `running` then
  belongs to a stopped run. It returns to the queue when its lease ends.
- Delivery is at least once. The handler commits before `finish`, so a crash between the two runs the
  job again.
- `run_one` renews the lease three times per lease. `Installer::run_job` never renews. It relies on
  the 30 second call ceiling staying under the 60 second lease.
- Enqueue with a used key does nothing, even when the earlier row is `failed` or `cancelled`.

### 1.2 Schedule row (`moss_queue.schedules`)

States: active (`disabled_reason` null), `invalid-payload`, `invalid-schedule`, deleted.

| Invariant                                     | Enforced by                                              |
| --------------------------------------------- | -------------------------------------------------------- |
| One row per id                                | primary key                                              |
| A tick makes at most one job per due time     | job key from schedule id and due time, unique constraint |
| The job and the new `next_at` commit together | one transaction in `Queue::tick`                         |

| From   | Event                                  | To                                                   | Guard               | Where                                                                             |
| ------ | -------------------------------------- | ---------------------------------------------------- | ------------------- | --------------------------------------------------------------------------------- |
| any    | `schedule`                             | active, `next_at` recomputed                         | valid cron and zone | `Queue::schedule` in `jobs/lib.rs`                                                |
| any    | `ensure_schedule`                      | active, `next_at` kept if cron and zone are the same |                     | `Queue::ensure_schedule` in `jobs/lib.rs`                                         |
| active | tick                                   | active, job enqueued                                 | due                 | `Queue::tick` in `jobs/lib.rs`                                                    |
| active | tick finds bad payload or cron         | disabled                                             |                     | `Queue::tick` in `jobs/lib.rs`                                                    |
| active | module change makes parameters invalid | `invalid-payload`                                    |                     | `jobs::reconcile` in `module-host/jobs.rs`                                        |
| any    | `unschedule` or module removed         | deleted                                              | owner               | `Queue::unschedule`, `jobs::reconcile` in `jobs/lib.rs` and `module-host/jobs.rs` |

### 1.3 Deferred job (`enqueue-after-commit`)

The job is saved in the transaction of the call, like every other one-off job, so it has no state of its own.
`module-host/src/after_commit_jobs.rs` still holds jobs in memory until the commit, but only for a queue
outside that database. The application does not use it.

A job shares the transaction of the call, which is also the one the module's own queries use. Some host
adapters, such as those of Connectors and Email, save on their own connection at once. When the call then
fails, their rows stay and the job does not. The send mark of an email refresh therefore joins the transaction
of the call (13.3). The others find their work again through a schedule, a job retry or a check for stalled runs.

### 1.4 Start-up warm-up gate (`Installer.warm`)

States: `Some(set)` while modules compile, `None` when done or failed. Jobs are claimed only for
modules in the set and the modules they call. The `Release` guard always returns the gate to `None`.

## 2. Approvals

Files: `rust-spike/module-host/src/{approval_port,chat_services,services,chat_tools}.rs`,
`rust-spike/module-host/sql/0005_module_approvals.sql`, `rust-spike/agents/src/approvals.rs`,
`rust-spike/shell/app/src/{chat_approvals,runner_data}.rs`.

### 2.1 Saved module approval (`moss_modules.approvals.status`)

States: `pending`, `confirmed`, `rejected`, `cancelled`. No Rust code writes the last two. A pending
row never expires.

| Invariant                                                   | Enforced by                            |
| ----------------------------------------------------------- | -------------------------------------- |
| `resolved_at` is set exactly when the row is not `pending`  | table check                            |
| Only the owner reads or changes a row                       | row security, forced                   |
| A row is confirmed once                                     | `WHERE status='pending'` on the update |
| The confirmation outlives the module call that asked for it | own transaction per port call          |

| From      | Event   | To          | Guard          | Where              |
| --------- | ------- | ----------- | -------------- | ------------------ |
| none      | propose | `pending`   | signed-in user | `approval_port.rs` |
| `pending` | confirm | `confirmed` | owner, pending | `approval_port.rs` |

Writers: the approvals port only.

### 2.2 One-use tool grant (file, module host)

States: absent, granted, consumed, expired (300 seconds). `services.rs` `approve_tool` writes the
grant and the tool call consumes it. Both hold `serial_lock`, so one grant allows one call.

### 2.3 Chat approval card (`Book` in `chat_approvals.rs`, in memory)

States: `Pending`, `Approved`, `Used`, `Declined`, `TimedOut`, `Voided`. A restart drops every card.

| Invariant                                                                                 | Enforced by                       |
| ----------------------------------------------------------------------------------------- | --------------------------------- |
| An approved card runs one call                                                            | `consume` under the state lock    |
| A card is valid only for its own turn                                                     | `void_turn`, `cancel_turn`        |
| A call id is dispatched once per turn                                                     | `dispatch_checked`                |
| "Allow for this turn" never covers dangerous, batch, content, tainted or host-level calls | rule check in `chat_approvals.rs` |
| The 50 card limit never drops a pending or approved card                                  | `Book` insert                     |

| From                  | Event                  | To         | Guard                     | Where                                |
| --------------------- | ---------------------- | ---------- | ------------------------- | ------------------------------------ |
| none                  | tool needs approval    | `Pending`  | turn is live              | `raise_approval` in `runner_data.rs` |
| `Pending`             | approve an action      | `Approved` | owner, in time            | `decide` in `runner_data.rs`         |
| `Pending`             | approve a permission   | `Used`     | owner, in time            | `decide` in `runner_data.rs`         |
| `Pending`             | decline                | `Declined` | owner                     | `decide` in `runner_data.rs`         |
| `Pending`             | 10 minutes pass        | `TimedOut` |                           | `expire` in `chat_approvals.rs`      |
| `Approved`            | the call is dispatched | `Used`     | same tool, input and turn | `consume` in `chat_approvals.rs`     |
| `Pending`, `Approved` | turn ends              | `Voided`   |                           | `void_turn` in `chat_approvals.rs`   |
| `Pending`, `Approved` | person stops the turn  | removed    |                           | `cancel_turn` in `chat_approvals.rs` |

### 2.4 Ask-first decision

`agents/src/approvals.rs` routes each call to `AutoRun`, `Confirm`, `YoloRun` or `YoloConfirm`. The
host reads the person's switches again before it runs the call. An unknown switch or a missing host
means ask.

## 3. Chat turns, saved chats, agent threads

Files: `rust-spike/shell/app/src/{runner_data,runner_start,runner_relay,chat_saved,chat_voice}.rs`,
`rust-spike/chat-store/src/{lib,voice,agents}.rs`, `rust-spike/host-jobs/src/chat_jobs.rs`.

### 3.1 Live turn (`State.turn` in `runner_data.rs`, in memory, per account)

States: idle (`None`), open, open in background (after 2 minutes), cancelling.

| Invariant                                        | Enforced by                   |
| ------------------------------------------------ | ----------------------------- |
| One open turn per account                        | `Option` under the state lock |
| The turn is claimed before the question is saved | order in `start_turn`         |
| Every refusal after the claim releases it        | code only, no drop guard      |
| Every open turn ends in `finish_turn`            | code only, no drop guard      |

| From       | Event                                                 | To               | Guard                    | Where                             |
| ---------- | ----------------------------------------------------- | ---------------- | ------------------------ | --------------------------------- |
| idle       | send                                                  | open             | no open turn             | `start_turn` in `runner_start.rs` |
| open       | send                                                  | open             | answer is Busy or Queued | `start_turn` in `runner_start.rs` |
| open       | start refused                                         | idle             |                          | `release` in `runner_start.rs`    |
| open       | 2 minutes pass                                        | open, background |                          | `run_turn` in `runner_data.rs`    |
| open       | done, error, helper closed, or 300 seconds of silence | idle             |                          | `finish_turn` in `runner_data.rs` |
| open       | stop, or steer                                        | cancelling       | owner                    | `runner_data.rs`                  |
| cancelling | helper settles or the wait ends                       | idle             |                          | `finish_turn` in `runner_data.rs` |

`finish_turn` voids approvals, saves the reply, clears the turn, then wakes the oldest queued message
or the waiting voice requests.

### 3.2 Running-turn marker (`app.preferences`, key `chat.active_job:<thread>:<turn>`)

States: absent, present with this boot id, present with an older boot id. `reconcile_restarted_jobs`
turns an older marker into a "Stopped: Moss restarted" note and deletes it. It runs once per boot and
only for the account's current thread.

### 3.3 Queued message (`app.preferences`, key `chat.queued_msg:<id>`)

| From   | Event                      | To                 | Guard                                                     | Where            |
| ------ | -------------------------- | ------------------ | --------------------------------------------------------- | ---------------- |
| none   | send while a turn is open  | queued             |                                                           | `chat_saved.rs`  |
| queued | turn ends, or the job runs | sent as a question | `DELETE ... RETURNING` and the insert share a transaction | `chat_saved.rs`  |
| queued | dismiss, or Stop           | removed            | owner                                                     | `runner_data.rs` |
| queued | its job uses all 100 tries | queued, no job     | tries are 5 seconds apart                                 | `chat_jobs.rs`   |

### 3.4 Saved message (`app.chat_messages.status`)

User messages: `pending` with a queued mark, `stored`. Assistant messages: `stored`, `error`.
`repair_interrupted` in `chat-store/lib.rs` adds an interrupted note to a question with no answer.
A summary carries a revision and a frontier. It is saved only when both still match.

### 3.5 Voice request (`app.chat_voice_requests.state`)

States: `queued`, `no-speech`, `ready-to-send`, `dispatching`, `interrupted`, `replied`.
`admit` marks every new row `auto_send`, so only an imported row can reach `ready-to-send`.

| From                         | Event                           | To              | Guard                                    | Where                 |
| ---------------------------- | ------------------------------- | --------------- | ---------------------------------------- | --------------------- |
| none                         | recording transcribed           | `queued`        | one row per device and recording         | `chat-store/voice.rs` |
| none                         | recording has no words          | `no-speech`     |                                          | `chat-store/voice.rs` |
| `queued`                     | claim, row needs a confirmation | `ready-to-send` | row lock, not `auto_send`, not confirmed | `chat-store/voice.rs` |
| `queued`                     | claim                           | `dispatching`   | row lock, state is `queued`              | `chat-store/voice.rs` |
| `dispatching`                | Moss restarted, or turn lost    | `interrupted`   | state is `dispatching`                   | `chat-store/voice.rs` |
| `dispatching`, `interrupted` | turn finished                   | `replied`       | checked by the caller, not the update    | `chat-store/voice.rs` |

The `chat.voice-request` job offers a waiting request again for up to two weeks.

### 3.6 Agent import run (`app.agent_import_runs.state`)

States: `running`, `paused`, `done`, `failed`. A unique index allows one running or paused run per
person.

| From      | Event         | To                | Guard              | Where                            |
| --------- | ------------- | ----------------- | ------------------ | -------------------------------- |
| none      | start         | `running`         | no active run      | `chat-store/agents.rs`           |
| `running` | job ends      | `done`, `failed`  | state is `running` | `finish_import_run`              |
| `running` | pause         | `paused`          | state is `running` | `chat-store/agents.rs`           |
| `paused`  | resume        | `running`         | state is `paused`  | `chat-store/agents.rs`           |
| `running` | Moss restarts | `running`, no job | none               | nothing settles it, see findings |

### 3.7 Agent session (in memory)

States: none, live thread, needs replay. A new saved chat, a failed turn, or more than 64,000 tokens
starts a new thread and replays the saved chat into it.

## 4. Background host jobs

Files: `rust-spike/host-jobs/src/`. One loop (`work` in `lib.rs`) runs every job, one at a time. Job
states and retries follow section 1.

| Job kind                                                                     | Retries | Lease (seconds) |
| ---------------------------------------------------------------------------- | ------- | --------------- |
| log and history purges                                                       | 3       | 300             |
| push, push summary, reminder and heartbeat notices, upgrade check and notice | 3       | 60              |
| reminder delivery                                                            | 8       | 60              |
| scheduled read                                                               | 1       | 300             |
| scheduled read bookkeeping                                                   | 1       | 120             |
| heartbeat beat                                                               | 1       | 300             |
| heartbeat sweep, digest                                                      | 0       | 120             |
| chat summary                                                                 | 0       | 180             |
| message search index, agent chat copy, agent search index                    | 3       | 120             |
| fact extraction, day archive                                                 | 2       | 120             |
| proactive scan                                                               | 2       | 300             |
| background chat notice                                                       | 2       | 60              |
| queued chat message                                                          | 100     | 60              |
| voice request                                                                | 100     | 960             |
| export build                                                                 | 0       | 900             |
| export clean-up                                                              | 0       | 300             |
| agent import                                                                 | 0       | 900             |

### 4.1 Reminder (`app.chat_reminders.state`)

States: `queued`, `paused`, `delivered`, `failed`, `cancelled`, `expired`.

| From     | Event                   | To                  | Guard                                | Where                 |
| -------- | ----------------------- | ------------------- | ------------------------------------ | --------------------- |
| `queued` | due, delivered          | `delivered`         | row lock, `state='queued'`, version  | `reminder_deliver.rs` |
| `queued` | too late                | `expired`           | same                                 | `reminder_deliver.rs` |
| `queued` | not possible to deliver | `failed`            | same                                 | `reminder_deliver.rs` |
| `queued` | repeats                 | `queued`, next time | message and next time share a commit | `reminder_deliver.rs` |

No Rust code inserts, pauses or cancels a reminder. Rows come from the imported old installation.

### 4.2 Scheduled read attempt (`app.chat_scheduled_reads.attempt_state`)

States: `ready`, `running`, `retry_pending`, `bookkeeping_pending`, `terminal`, `legacy_unknown`.

Invariants: at most two attempts per occurrence. Only the holder of a live token (90 second lease)
renews or finishes. Every change runs under the reminder's lock. All are enforced in
`scheduled_read.rs`, not by the table.

| From                             | Event                          | To                    | Guard                     | Where               |
| -------------------------------- | ------------------------------ | --------------------- | ------------------------- | ------------------- |
| `ready`                          | due                            | `running`, attempt 1  | reminder queued           | `scheduled_read.rs` |
| `running`, attempt 1             | attempt failed, or lease ended | `retry_pending`       | no recovery job yet       | `dispatch_recovery` |
| `retry_pending`                  | recovery job runs              | `running`, attempt 2  | same message              | `scheduled_read.rs` |
| `running`                        | final effects not yet saved    | `bookkeeping_pending` |                           | `scheduled_read.rs` |
| `running`, `bookkeeping_pending` | final effects saved, repeats   | `ready`               | token, or no live attempt | `finish`            |
| `running`, `bookkeeping_pending` | final effects saved, last run  | `terminal`            | token, or no live attempt | `finish`            |

A watchdog job is queued with each attempt, so a crash still leads to the retry.

### 4.3 Heartbeat check-in (`app.heartbeat_occurrences.outcome`)

States: `running`, `quiet`, `message`, `held_allowance`, `degraded`, `failed`. The whole beat is one
transaction, so another reader never sees `running`.

| From      | Event                        | To                         | Guard                                    | Where          |
| --------- | ---------------------------- | -------------------------- | ---------------------------------------- | -------------- |
| none      | beat starts                  | `running`                  | switched on, same settings revision, due | `heartbeat.rs` |
| `running` | beat ends                    | one of the five end states | outcome is `running`                     | `heartbeat.rs` |
| `message` | message saved, notice queued | `message`                  | notice is queued after the commit        | `heartbeat.rs` |

The sweep queues one beat per due person who has none pending or running.

### 4.4 Data export (`app.data_export_jobs.status`)

States: `pending`, `building`, `ready`, `failed`, `expired`.

| From                  | Event                 | To         | Guard                                                 | Where                            |
| --------------------- | --------------------- | ---------- | ----------------------------------------------------- | -------------------------------- |
| none                  | start                 | `pending`  | no pending or building row, else that row is returned | `shell/app/src/data_export.rs`   |
| `pending`             | queue refuses the job | `failed`   |                                                       | `shell/app/src/data_export.rs`   |
| `pending`             | job starts            | `building` |                                                       | `export.rs`                      |
| `building`            | file written          | `ready`    |                                                       | `export.rs`                      |
| `building`            | build fails           | `failed`   |                                                       | `export.rs`                      |
| `ready`               | 24 hours pass         | `expired`  |                                                       | `export.rs`                      |
| `pending`, `building` | Moss restarts         | unchanged  | none                                                  | nothing settles it, see findings |

### 4.5 Push delivery

A claim row (`app.push_delivery_claims`) gives one sender one minute per device. A device row counts
failures, can be disabled, and remembers the last delivered key only. Verdicts are send, skip, wait.

### 4.6 Other jobs

| Machine              | State kept                                                       | Commit order                                                                            |
| -------------------- | ---------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| Digest               | watermark per person                                             | send, then save the watermark. A crash between the two repeats items in the next digest |
| Proactive scan       | cursor, failure count, last check per source                     | cursor and cards together                                                               |
| Day archive          | `null`, `paused`, `failed` preference                            | rewrites the whole day note                                                             |
| Fact extraction      | candidate `pending` or `promoted`; fact `active` or `superseded` | one transaction. The job never fails by design, so its retry limit has no effect        |
| Message search index | chunks per message                                               | replaces all chunks of a message together                                               |
| Upgrade notice       | last version announced                                           | one notice per version                                                                  |

## 5. Module lifecycle

Files: `rust-spike/module-host/src/{store,activation,recovery,revocation,module_policy,migrations,lifecycle,registry_manager}.rs`.

### 5.1 Installed module (catalog)

States per module: absent, installed, retained (removed, data kept). An installed module also has
independent flags: `disabled` (admin switch), `revocations` (from the registry), `pin`,
`skipped_digest`. It is blocked when `disabled` is set or any revocation has level `Block`.

| Invariant                                                                                          | Enforced by                                    |
| -------------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| A catalog write loses if the `revision` moved                                                      | revision compared in the update                |
| A module id is never both installed and retained                                                   | code only                                      |
| Code runs only for an installed, unblocked module that is on for the account, with no open journal | checks in `store.rs` before each call          |
| An installed version moves forward only, or keeps the same digest                                  | code only. `restore_snapshot` is the exception |

| From                        | Event             | To                          | Guard                                                 | Where                                                                     |
| --------------------------- | ----------------- | --------------------------- | ----------------------------------------------------- | ------------------------------------------------------------------------- |
| absent, retained            | install           | installed                   | admin, signature, consent, dependencies               | `install_selected`, `activate_verified` in `store.rs` and `activation.rs` |
| installed                   | update            | installed (new digest)      | newer version, not pinned, approval when access grows | `update`, `activate_verified` in `store.rs` and `activation.rs`           |
| installed                   | remove, keep data | retained                    | removable, no dependents                              | `remove` in `store.rs`                                                    |
| installed, retained         | remove with data  | absent                      | typed name, snapshot taken                            | `remove` in `store.rs`                                                    |
| absent, retained, installed | restore snapshot  | installed (snapshot digest) | typed name, not expired                               | `restore_snapshot` in `recovery.rs`                                       |
| installed                   | admin switch      | `disabled` set or cleared   | admin                                                 | `set_server_enabled` in `module_policy.rs`                                |
| installed                   | registry refresh  | revocation added or lifted  | signed index                                          | `apply_revocations` in `revocation.rs`                                    |

Writers: `Installer` only, under the process write fence and an exclusive `host.lock`.

### 5.2 Module change journal (`operation.json`)

States: none, open (target digest, or no target for a purge), and each open journal is either
uncommitted (catalog revision unchanged) or committed (revision plus one).

| From              | Event                          | To   | Guard                       | Where                              |
| ----------------- | ------------------------------ | ---- | --------------------------- | ---------------------------------- |
| none              | `begin_change`                 | open | snapshot taken, jobs paused | `recovery.rs`                      |
| open              | change succeeds                | none | catalog committed           | `complete_change` in `recovery.rs` |
| open              | change fails                   | none | snapshot restored           | `complete_change` in `recovery.rs` |
| open              | change fails and restore fails | open | calls and jobs stay refused | `complete_change` in `recovery.rs` |
| open, uncommitted | start-up or next change        | none | snapshot restored           | `recover_locked` in `recovery.rs`  |
| open, committed   | start-up or next change        | none | nothing to restore          | `recover_locked` in `recovery.rs`  |

### 5.3 Paused jobs (`moss_modules.paused_modules`)

States: paused, running. The worker role cannot see a paused module's jobs or schedules. A module is
paused during every lifecycle change and while blocked. `reconcile_module_runtime` sets the flag from
the catalog. Start-up runs it for every installed module.

### 5.4 Snapshot

States: incomplete (no `snapshot.json`), kept 30 days, expired (small record only), deleted.
Start-up and each clean-up discard incomplete ones. A restore refuses an expired one.

### 5.5 Account switch (`moss_modules.account_choices`)

States: no row (manifest default), on, off. Switching off cancels that account's waiting jobs.
Schedules stay, and row security hides them until the account switches the module on again.

### 5.6 Module operation record (`module-operations/<id>.json`)

Files: `rust-spike/shell/app/src/{module_operation,module_management,module_lifecycle,module_lifecycle_service}.rs`.

States: `reviewed`, `queued`, `checking`, `downloading`, `verifying`, `setting_up_data`, `activating`,
`installing`, `succeeded`, `failed`. The last two are final.

| Invariant                                                     | Enforced by                                                        |
| ------------------------------------------------------------- | ------------------------------------------------------------------ |
| A final record never restarts                                 | check in `execute`                                                 |
| One process works on an operation                             | lock file per operation                                            |
| One module change runs at a time                              | `module-install.lock` and `admin.gate`                             |
| Every record that has started ends as `succeeded` or `failed` | code only. An install cut off by a restart breaks it, see findings |

| From              | Event                             | To                          | Guard                                            | Where                                     |
| ----------------- | --------------------------------- | --------------------------- | ------------------------------------------------ | ----------------------------------------- |
| none              | review                            | `reviewed`                  | admin                                            | `module_management.rs`                    |
| `reviewed`        | approve                           | `queued`                    | admin, same review                               | `execute` in `module_management.rs`       |
| `queued`          | child process works               | each working stage in order | holds the lock                                   | `module_operation.rs`                     |
| any working stage | child succeeds                    | `succeeded`                 |                                                  | `module_operation.rs`                     |
| any working stage | child fails                       | `failed`                    | lock is free                                     | `module_management.rs`                    |
| `queued`          | cancel a removal or restore       | `failed`                    | not started                                      | `module_lifecycle.rs`                     |
| any working stage | Moss restarts, removal or restore | resumed, then final         | catalog revision compared with `before_revision` | `resume_pending` in `module_lifecycle.rs` |
| any working stage | Moss restarts, install            | unchanged                   | none                                             | nothing resumes it, see findings          |

### 5.7 Install request (`moss_modules.install_requests`)

File: `rust-spike/shell/app/src/module_install_requests.rs`.

States: pending, declined, or the stage of the linked operation. A request with an unreadable
operation record reads as unavailable.

| From    | Event          | To                     | Guard                                             | Where                        |
| ------- | -------------- | ---------------------- | ------------------------------------------------- | ---------------------------- |
| none    | person asks    | pending                | signed in                                         | `module_install_requests.rs` |
| pending | admin approves | stage of the operation | row lock, no operation yet or the last one failed | `module_install_requests.rs` |
| pending | admin declines | declined               | row lock, no operation                            | `module_install_requests.rs` |

## 6. App update

Files: `rust-spike/update-switch/src/`, `rust-spike/app-update/src/lib.rs`,
`rust-spike/shell/launcher/src/app_update.rs`, `rust-spike/shell/launcher/src/service.rs`,
`rust-spike/shell/app/src/updates.rs`, `rust-spike/portability/src/update_fence.rs`,
`rust-spike/portability/src/installed_instances.rs`.

### 6.1 Update run (`update-<id>/journal.jsonl` and `update-pending.json`)

States: the last journal step. In order: `preflight`, `schema-inspected`, `feed-received`, `downloaded`,
`verified`, `fence-intent`, `consumers-stopped`, then for each server `writers-fenced`, `snapshot`,
`restored`, `old-database-stopped`, `migrated`, `checked`, `staged-database-stopped`, then
`switch-intent`, `old-cluster-retained`, `cluster-selected`, `program-selected`, `activated`,
`consumers-started`. Each risky step writes an `-intent` line first. `activated` is the point of no return.

Invariants:

- One update runs for a program folder at a time. Enforced by `update.lock`.
- A new update never starts over an unfinished one. Enforced by the check for `update-pending.json`.
- No server writes to its data while the update copies it. Enforced by the `update-fenced` marker and the
  consumer lock.
- Before `activated`, recovery returns every server to the old version. After it, recovery only goes
  forward. Enforced by `recovery.rs`, code only.
- A journal line that was cut off is ignored. Enforced by `journal.rs`.

| From                         | Event                     | To                  | Guard                            | Where                      |
| ---------------------------- | ------------------------- | ------------------- | -------------------------------- | -------------------------- |
| none                         | apply                     | `preflight`         | lock free, no pending pointer    | `main.rs` `apply`          |
| `preflight`                  | feed checked and unpacked | `verified`          | signature, serial, digest        | `main.rs`, `download.rs`   |
| `verified`                   | fence servers             | `consumers-stopped` | every server stopped             | `main.rs`                  |
| `consumers-stopped`          | copy and migrate each     | `checked`           | the new version passes its check | `main.rs`, `generation.rs` |
| `checked`                    | switch                    | `activated`         | every server checked             | `main.rs`                  |
| `activated`                  | start servers             | pointer removed     | server answers in time           | `main.rs`                  |
| before `fence-intent`        | cut off, then recover     | verify failed       | none                             | `recovery.rs`              |
| `fence-intent` to `switch-*` | cut off, then recover     | rolled back         | old copies still present         | `recovery.rs`              |
| `activated`                  | cut off, then recover     | activated           | none                             | `recovery.rs`              |
| any                          | a recovery step fails     | recovery needed     | the pointer stays                | `recovery.rs`              |

Writers: the update helper only. The launcher calls its `recover` before a server or the app starts.

### 6.2 Last release seen (`update-seen.json`)

States: none, or a serial number, an index digest and a key fingerprint.

Invariants:

- The serial never goes down, and one serial has one digest. Enforced in `app-update/src/lib.rs`.
- The file is whole or absent. Enforced by writing `update-seen.next` and renaming it.

| From | Event          | To         | Guard                            | Where       |
| ---- | -------------- | ---------- | -------------------------------- | ----------- |
| any  | verified index | new serial | serial higher, or same and equal | `save_seen` |

Writers: the update helper, in check and in apply. The launcher kills a check after 90 seconds.

### 6.3 Install shown to the owner (`update-install.json`)

States: none, `running`, `done`, `failed` with a code.

| From      | Event                                     | To                 | Guard                                        | Where                        |
| --------- | ----------------------------------------- | ------------------ | -------------------------------------------- | ---------------------------- |
| any       | Install                                   | `running`          | admin, `update-install.lock` free            | `updates.rs` `start`         |
| `running` | helper reports success                    | `done`             | exit 0                                       | `launcher/app_update.rs`     |
| `running` | helper reports a problem                  | `failed`           | exit other than 0                            | `launcher/app_update.rs`     |
| `running` | lock free, 30 seconds passed, status read | `done` or `failed` | the running version is or is not the old one | `updates.rs` `install_state` |

Notes: `update-check.json` holds the last check. A failed check keeps the last release found.

### 6.4 Server service (`service-stopped`, `service.lock`, `running.json`)

States: unregistered, starting, running, inactive, failed. Stopped by the owner is a separate marker file.

| From     | Event         | To       | Guard                                    | Where        |
| -------- | ------------- | -------- | ---------------------------------------- | ------------ |
| any      | Start         | starting | clears `service-stopped`                 | `service.rs` |
| running  | Stop          | inactive | writes `service-stopped`                 | `service.rs` |
| inactive | login or boot | starting | no `service-stopped`, no `update-fenced` | `service.rs` |
| running  | server exits  | starting | at most 5 starts in 10 minutes on Linux  | `service.rs` |
| starting | limit reached | failed   | none                                     | `service.rs` |

Writers: the launcher, the update helper, restore and import.

## 7. Backup and restore

Files: `rust-spike/backup/src/`, `rust-spike/shell/app/src/backups.rs`, `backup_restore.rs`,
`rust-spike/shell/connect/src/docker_import.rs`, `restore.rs`.

### 7.1 Backup (`ledger` row and archive folder)

States: being written (`<id>.partial`), saved, `verified`, `verify_failed`. `pinned` is a separate flag.

Invariants:

- One backup, restore or folder move runs at a time. Enforced by `backup-operation.lock`.
- No program writes during a copy. Enforced by `write-fence.lock`, shared for writers, exclusive for the copy.
- Pruning keeps 7 daily, 4 weekly, all pinned and the newest verified copy. Enforced by `retention.rs`.
- Every archive on disk has a ledger row. Not enforced.

| From       | Event           | To              | Guard                   | Where          |
| ---------- | --------------- | --------------- | ----------------------- | -------------- |
| none       | capture         | `.partial`      | operation lock          | `capture.rs`   |
| `.partial` | copy complete   | saved           | rename, then ledger row | `capture.rs`   |
| saved      | test restore ok | `verified`      | opens, loads and reads  | `drill.rs`     |
| any saved  | test fails      | `verify_failed` | any error               | `drill.rs`     |
| any saved  | prune           | removed         | retention rules         | `retention.rs` |

### 7.2 Schedule (`last_day`, `problem`)

| From | Event               | To                  | Guard                   | Where        |
| ---- | ------------------- | ------------------- | ----------------------- | ------------ |
| due  | backup and prune ok | done for today      | hour reached, not today | `backups.rs` |
| due  | any step fails      | due, with `problem` | next try in an hour     | `backups.rs` |

### 7.3 Backup folder move

States, in memory: moving, done, failed. On disk: `<folder>.copy-<random>`, then the new folder, then the
saved setting.

| From       | Event        | To         | Guard                    | Where                    |
| ---------- | ------------ | ---------- | ------------------------ | ------------------------ |
| old folder | copy         | staging    | the new folder is absent | `settings.rs` `relocate` |
| staging    | rename       | new folder | every file matches       | `settings.rs` `relocate` |
| new folder | save setting | moved      | none                     | `settings.rs` `relocate` |

### 7.4 Restore on the same computer (`backup-restore.json`)

States: `archive-checked`, `staging-created`, `data-checked`, `switching`, `done`, or a failure code. The work
folder keeps its own journal: `restoring`, `prepare-failed`, `staged-checked`, `source-fenced`,
`source-stopped`, `switch-intent`, `activated`.

Invariants:

- A failed restore leaves the old server running. Enforced by the `Rollback` drop guard, in the live process only.
- The old data is moved aside, never deleted. Code only.

| From              | Event                    | To                | Guard                  | Where               |
| ----------------- | ------------------------ | ----------------- | ---------------------- | ------------------- |
| none              | Restore                  | `archive-checked` | recovery words open it | `backup_restore.rs` |
| `archive-checked` | load into a new database | `data-checked`    | row checks pass        | `backup_restore.rs` |
| `data-checked`    | fence and stop           | `switching`       | operation lock         | `backup_restore.rs` |
| `switching`       | two renames, start       | `done`            | the server answers     | `backup_restore.rs` |
| `switching`       | error                    | failure code      | the drop guard runs    | `backup_restore.rs` |

### 7.5 Import from Docker (`import-state.json`, fence receipt, `instance-retired`)

States of the new server: `awaiting-approval`, `starting`, `active`. States of the fence receipt: `fencing`,
`fenced`, `releasing`, `released`, `recovered`. The old install is retired when `instance-retired` exists.

Invariants:

- The old and the new server never both accept writes. Enforced by the read-only setting, the stopped
  containers and the fence on the new server.
- One activation runs at a time. Enforced by `import-activation.lock`.

| From                | Event             | To                      | Guard                     | Where                       |
| ------------------- | ----------------- | ----------------------- | ------------------------- | --------------------------- |
| none                | fence old install | `fencing`, `fenced`     | no other writer           | `one_writer.rs`, `fence.rs` |
| `fenced`            | stage             | `awaiting-approval`     | data checks pass          | `import/mod.rs`             |
| `awaiting-approval` | approve           | `starting`              | lock, old install retired | `import/activation.rs`      |
| `starting`          | start succeeds    | `active`                | none                      | `import/activation.rs`      |
| `starting`          | start fails       | `awaiting-approval`     | same process              | `import/activation.rs`      |
| `fenced`            | cancel            | `releasing`, `released` | data not taken            | `rollback.rs`               |
| `active`            | go back           | rollback branch         | `rollback-branch.json`    | `branch.rs`, `reconcile.rs` |

## 8. Bundled database and key storage

Files: `rust-spike/bundled-db/src/`, `rust-spike/shell/launcher/src/database.rs`,
`rust-spike/keystore/src/custody.rs`, `database_secrets.rs`, `platform.rs`, `store.rs`,
`rust-spike/shell/connect/src/main.rs`, `provision.rs`, `rust-spike/shell/app/src/main.rs`.

### 8.1 Database folder

States: absent, `db.partial`, `db`.

| From         | Event               | To           | Guard           | Where                     |
| ------------ | ------------------- | ------------ | --------------- | ------------------------- |
| absent       | first run           | `db.partial` | supervisor lock | `cluster.rs` `initialize` |
| `db.partial` | created and checked | `db`         | rename          | `cluster.rs` `initialize` |
| `db.partial` | cut off, next start | absent       | supervisor lock | `cluster.rs`              |

Migrations run one transaction for each file under an advisory lock. A changed file is refused by checksum.

### 8.2 Database supervisor (process and lock)

States: stopped, starting, ready, stopping. The lock is held in all but the first.

| From     | Event          | To       | Guard                           | Where                           |
| -------- | -------------- | -------- | ------------------------------- | ------------------------------- |
| stopped  | server starts  | starting | lock free                       | `database.rs` `ensure_database` |
| starting | migrated       | ready    | database answers                | `bundled-db/main.rs`            |
| ready    | stop asked     | stopping | fast, then immediate, then kill | `cluster.rs`                    |
| ready    | Postgres exits | stopped  | logs `database-exited`          | `bundled-db/main.rs`            |

### 8.3 Key custody (bundle file, OS key store entry, plain `credentials.json`)

States:

| State    | Bundle  | Master key in the store | Plain file |
| -------- | ------- | ----------------------- | ---------- |
| plain    | absent  | absent                  | present    |
| prepared | present | opens the bundle        | present    |
| done     | present | opens the bundle        | removed    |
| locked   | present | store locked            | removed    |

Invariants:

- A bundle on disk opens with the master key in the store. Checked at each start. Code only.
- The plain file goes only after both keys open the bundle that is on disk. Enforced by `commit_with`.
- One place always holds the only copy of the database passwords. Code only.

| From     | Event                    | To       | Guard                                    | Where                           |
| -------- | ------------------------ | -------- | ---------------------------------------- | ------------------------------- |
| plain    | prepare                  | prepared | store works, no stray copies             | `custody.rs` `prepare`          |
| prepared | app quits, prepare again | prepared | the old bundle opens with the stored key | `custody.rs` `prepare`          |
| prepared | owner types the words    | done     | both keys open the bundle                | `custody.rs` `commit_with`      |
| prepared | finish fails             | plain    | puts files, bundle and key back          | `custody.rs` `commit_with`      |
| locked   | recovery words           | done     | the words open the bundle                | `custody.rs` `restore_to_store` |

Writers: the desktop app and `moss-server migrate-keys`, restore and import.

### 8.4 Key file for local packages (`keystore/src/store.rs` `status`)

States: not set up, unlocked, key file missing, damaged, exposed, not ours, for another key, bundle missing,
bundle damaged, keys do not match. The state is worked out from the files on each read. Setup writes the test
credential, the bundle, then the key file. The words repair a missing or damaged key file.

## 9. Network sharing and paired devices

Files: `rust-spike/network/src/`, `rust-spike/shell/app/src/main.rs`, `companion.rs`,
`rust-spike/shell/connect/src/store.rs`, `reach.rs`, `link.rs`, `modules/meetings/host/src/pairing.rs`,
`rust-spike/module-host/sql/0004_companion_devices.sql`.

### 9.1 Sharing (`network.json` `sharing`, the request rule, the open sockets)

States: off, on, paused. Paused means the setting is on but the firewall rule could not be checked at start.

Invariants:

- With sharing off, the server listens on this computer only. Enforced by `tls.rs` `Binder` and again by
  `policy.rs` on each request.
- One change runs at a time. Enforced by the `config` mutex in `web.rs`.
- The saved setting, the request rule and the sockets agree. Code only.

| From   | Event    | To     | Guard                               | Where                   |
| ------ | -------- | ------ | ----------------------------------- | ----------------------- |
| off    | turn on  | on     | admin, firewall rule approved       | `sharing.rs` `apply`    |
| on     | turn off | off    | admin                               | `sharing.rs` `apply`    |
| on     | restart  | on     | live rule carries the Moss marker   | `firewall.rs` `startup` |
| on     | restart  | paused | the marker is missing or unreadable | `firewall.rs` `startup` |
| paused | Resume   | on     | same port and program, rule checked | `firewall.rs` `resume`  |

### 9.2 Firewall record (`firewall.json`)

States: not asked, asked (not confirmed), allowed, paused, paused and blocked, legacy, disabled (macOS).

| From          | Event                | To        | Guard                      | Where                        |
| ------------- | -------------------- | --------- | -------------------------- | ---------------------------- |
| not asked     | open                 | asked     | a firewall manager exists  | `firewall.rs` `open`         |
| asked         | helper confirms      | allowed   | marker on the live rule    | `firewall.rs` `open`         |
| asked         | owner declines       | not asked | the helper never ran       | `firewall.rs` `open`         |
| asked, paused | open again           | not asked | removes the old rule first | `firewall.rs` `close`        |
| allowed       | restart, check fails | paused    | sharing was on             | `firewall.rs` `startup`      |
| allowed       | close                | not asked | Moss added the rule        | `firewall.rs` `close`        |
| legacy        | owner clears it      | not asked | record has no token        | `firewall.rs` `clear_legacy` |

### 9.3 Paired device (`app.companion_pair_attempts.status`, `app.companion_devices`)

States of an attempt: `pending`, `approved`, `denied`, `redeemed`. An attempt ends after 10 minutes. A device
exists or is removed. It ends 90 days after its last contact and 365 days after pairing.

Invariants:

- Only one answer and one redeem win. Enforced by the `status` guard in each `UPDATE`.
- A decided attempt names an account. Enforced by a table check.
- A removed device cannot sign in. Its row holds the only copy of the credential hash.

| From       | Event                            | To                       | Guard                         | Where                        |
| ---------- | -------------------------------- | ------------------------ | ----------------------------- | ---------------------------- |
| none       | device asks                      | `pending`                | 20 a minute for each address  | `pairing.rs` `create`        |
| `pending`  | owner answers                    | `approved` or `denied`   | browser sign-in, not expired  | `pairing.rs` `decide`        |
| `approved` | device redeems                   | `redeemed`, device added | verifier matches, not expired | `pairing.rs` `redeem`        |
| any        | device cancels                   | removed, device too      | verifier matches              | `pairing.rs` `cancel`        |
| device     | unlink, sign-out, module removal | removed                  | owner, admin or the device    | `pairing.rs`                 |
| device     | any call                         | end date moves           | account active, not expired   | `0004_companion_devices.sql` |

A redeem whose answer is lost cannot be repeated. The device must cancel and pair again, which works.

### 9.4 Saved servers in the app (`servers.json`, `open-request.json`)

A remote server is unchecked, trusted (a saved certificate code, or the system's own trust), or changed. A changed
certificate stops the connection until the person checks the code again. One window holds `app.lock`. An open
request is used once and dropped after 60 seconds.

## 10. Accounts, sessions and sign-ins

Files: `safety-core/src/{auth,admin,act_as,companion_gate,device_requests}.rs`,
`shell/app/src/{agent_signin,codex_shared,codex_login_io,codex_login,runner_config,ai_settings,profile_settings}.rs`.

### 10.1 Account (`app.users.status`, `is_instance_admin`, `is_bootstrap_owner`)

States: `pending`, `active`, `deactivated`. Two flags sit beside the state: admin and owner.

| Invariant                                                | Enforced by                                                                |
| -------------------------------------------------------- | -------------------------------------------------------------------------- |
| There is one owner                                       | advisory lock `jarv1s:first-user-bootstrap` in `auth.rs` `bootstrap`       |
| An account that exists has a password                    | nothing. The two rows are saved by separate commits. See F-10-1 and F-10-2 |
| An instance with an account has an owner who can sign in | nothing. See F-10-1                                                        |
| Only an `active` account can use Moss                    | `check_active_user` on every request. Sign-in itself does not check        |
| The owner is never deactivated, demoted or deleted       | code checks in `admin.rs`                                                  |
| At least one active admin remains                        | advisory lock `jarv1s:last-active-admin` and a count                       |
| A person cannot deactivate their own account             | code check in `set_status`                                                 |

| From                   | Event                         | To                            | Guard                                             | Where                         |
| ---------------------- | ----------------------------- | ----------------------------- | ------------------------------------------------- | ----------------------------- |
| none                   | sign-up, first step           | `pending`, no password        | email is new and sign-ups are allowed. Own commit | `auth.rs` `insert_user`       |
| `pending`, no password | sign-up, second step          | `active`, admin and owner     | no owner exists, under the lock. Own commit       | `auth.rs` `bootstrap`         |
| `pending`, no password | sign-up, second step          | `pending`                     | an owner exists and sign-ups are open             | `auth.rs` `bootstrap`         |
| `pending`, no password | second step refuses or errors | removed                       | the request is still running                      | `auth.rs` `sign_up`           |
| any, no password       | sign-up, third step           | same state, with a password   | own commit. An error here cleans nothing up       | `auth.rs` `insert_credential` |
| `pending`              | approve                       | `active`                      | account is `pending`                              | `admin.rs` `approve`          |
| `pending`              | reject                        | removed                       | the delete repeats the `pending` check            | `admin.rs` `reject`           |
| any                    | reactivate                    | `active`                      | none                                              | `admin.rs` `set_status`       |
| any                    | deactivate                    | `deactivated`, sessions ended | not the owner, not self, not the last admin       | `admin.rs` `set_status`       |
| any                    | promote or demote             | admin flag changes            | demote refuses the owner and the last admin       | `admin.rs` `set_admin`        |

Deleting an account answers 501, so no other end state exists. Writers: the sign-up route and admins.
There is no route to change or reset a password, so an account without one stays without one.

### 10.2 Browser session (`app.better_auth_sessions`)

States: live, due for refresh, expired, gone. An expired row still exists until it is next read.

| Invariant                                            | Enforced by                                        |
| ---------------------------------------------------- | -------------------------------------------------- |
| A session lasts 7 days from its last refresh         | `expires_at`, checked on every read                |
| A deactivated account's session does nothing         | `check_active_user`, even before the rows are gone |
| A person cannot end the session in use from the list | code check, answers 422                            |

| From    | Event                                | To                | Guard            | Where                                              |
| ------- | ------------------------------------ | ----------------- | ---------------- | -------------------------------------------------- |
| none    | sign-in or sign-up                   | live              | password matches | `auth.rs` `create_session`                         |
| live    | a day has passed and a request comes | live, 7 more days | not expired      | `auth.rs`                                          |
| expired | a request comes                      | gone              | none             | `auth.rs`                                          |
| live    | sign out, or end from the list       | gone              | own session      | `auth.rs`, `profile_settings.rs`                   |
| live    | deactivate, or remove all devices    | gone              | none             | `admin.rs`, `modules/meetings/host/src/pairing.rs` |

### 10.3 Act-as pass (`safety-core/src/act_as.rs`)

States: issued, used, expired. In memory. A pass works once, for 10 seconds, for one method and path. Taking
it out of the map is the use, so two callers cannot share it. No finding. `companion_gate.rs` and
`device_requests.rs` decide each request from stored rows and hold no state of their own.

### 10.4 Agent sign-in (`agent_signin.rs` `Flow`)

States: `awaiting_authorization`, `awaiting_token`, `submitted`, `ready`, `failed`, expired. In memory, one
login program per flow. The shown state is worked out from `url`, `code`, `submitted`, `closed` and the
login found on disk. The agent itself shows `not_installed`, `needs_login` or `ready`.

| Invariant                                        | Enforced by                                              |
| ------------------------------------------------ | -------------------------------------------------------- |
| A flow lives at most 10 minutes                  | timer started with the flow                              |
| At most 8 flows at once                          | count in `start`. Finished flows still count. See F-10-5 |
| One code is typed at most once                   | `submitted` flag                                         |
| `submitted` means the login program got the code | nothing. See F-10-3                                      |
| A login the person finished is saved             | nothing on the Claude path. See F-10-4                   |
| A login folder does not outlive its server       | folders are swept at start                               |

| From                     | Event                        | To                                             | Guard                                                      | Where                                       |
| ------------------------ | ---------------------------- | ---------------------------------------------- | ---------------------------------------------------------- | ------------------------------------------- |
| none                     | start                        | `awaiting_authorization`                       | agent installed, fewer than 8 flows                        | `agent_signin.rs`                           |
| `awaiting_authorization` | the program prints its link  | `awaiting_token`, or waits for the vendor page | none                                                       | `agent_signin.rs`                           |
| `awaiting_token`         | person submits the code      | `submitted`                                    | not submitted before, else 409                             | `agent_signin.rs` `submit`                  |
| `submitted` or waiting   | login appears                | `ready`                                        | Claude token parsed, or the vendor accepts the Codex login | `agent_signin.rs` `settle_codex`, `persist` |
| any open                 | program ends without a login | `failed`                                       | none                                                       | `agent_signin.rs`                           |
| any                      | cancel, or 10 minutes        | gone                                           | none                                                       | `agent_signin.rs`                           |

### 10.5 Shared Codex login (`codex_shared.rs`)

States: absent, present, refused. Verdict from the vendor: accepted, refused, unknown. One process-wide
lock covers every change. The file is replaced in one step. Only a newer login of the same account, checked
with the vendor, replaces the shared one. An unknown verdict changes nothing. See F-10-6 for the one gap.

### 10.6 AI provider and model rows (`ai_settings.rs`) and the runner entry (`runner_config.rs`)

Provider states: `active`, `revoked`. Model states: `active`, `disabled`. The runner entry of an account is
either in step with its provider or absent. No Rust code revokes a provider or switches a model off. Those rows come
from the older server, and Rust code only skips them.

| From       | Event                           | To                                   | Guard                                                                | Where                                         |
| ---------- | ------------------------------- | ------------------------------------ | -------------------------------------------------------------------- | --------------------------------------------- |
| none       | sign-in or key saved            | provider `active`                    | an existing row is locked. A new row has no unique guard. See F-10-7 | `agent_signin.rs` `persist`, `ai_settings.rs` |
| none       | refresh finds a model           | model `disabled`                     | admin only. One commit per provider                                  | `ai_settings.rs` `refresh`                    |
| `disabled` | switch on                       | model `active`                       | none                                                                 | `ai_settings.rs`                              |
| any        | chat message or settings change | runner entry rewritten, sign-in sent | write lock, file replaced in one step                                | `runner_config.rs` `sync`                     |
| in step    | the runner refuses the sign-in  | runner entry removed                 | none                                                                 | `runner_config.rs` `sync`                     |

## 11. Agent runner and on-device models

Files: `agents/src/{runner,acp,session,credential,tool_bridge,gateway,turn_tools,terminal}.rs`,
`agents/src/bin/moss-runner.rs`, `shell/app/src/{runner_relay,runner_start,agents_backend}.rs`,
`shell/launcher/src/service/chat_runner.rs`, `on-device/src/{lib,download,worker,lock}.rs`,
`agent-backend/src/`.

### 11.1 Agent process of an account (`agents/src/runner.rs`)

States: none, idle, in a turn. The runner keeps at most one agent per account.

| Invariant                                     | Enforced by                                                         |
| --------------------------------------------- | ------------------------------------------------------------------- |
| One turn at a time per account                | per-account turn lock                                               |
| An agent never answers with an old sign-in    | `configure` takes the turn lock and stops the agent on a change     |
| An agent that failed a turn is not used again | the failed turn stops it                                            |
| The agent knows the conversation it answers   | nothing. The server guesses from its own `agent_thread`. See F-11-1 |
| An agent is stopped only between turns        | code only in `configure`. `stop` takes no lock. See F-11-3          |

| From      | Event                             | To                   | Guard                                             | Where                               |
| --------- | --------------------------------- | -------------------- | ------------------------------------------------- | ----------------------------------- |
| none      | message                           | in a turn            | turn lock. Always a new, empty agent session      | `runner.rs`, `acp.rs`               |
| idle      | message, same conversation        | in a turn            | turn lock                                         | `runner.rs`                         |
| idle      | message with `fresh_conversation` | new agent, in a turn | turn lock                                         | `runner.rs`                         |
| in a turn | answer done                       | idle                 | none                                              | `runner.rs`                         |
| in a turn | error                             | none                 | none                                              | `runner.rs`                         |
| in a turn | server closes the socket          | none                 | the turn is dropped, then `stop` without the lock | `moss-runner.rs`                    |
| idle      | sign-in or model changed          | none                 | turn lock. The server is not told                 | `runner.rs` `configure`             |
| any       | account file changed              | none                 | no lock. The server is not told                   | `moss-runner.rs` `accounts.refresh` |

### 11.2 Server's view of the agent (`State.agent_thread`, `shell/app/src/runner_start.rs`)

States: unset, or the id of the conversation the agent last answered.

| From | Event                            | To                        | Guard      | Where                        |
| ---- | -------------------------------- | ------------------------- | ---------- | ---------------------------- |
| any  | message in another conversation  | that id, history replayed | ids differ | `runner_start.rs:127`, `267` |
| set  | message in the same conversation | same, nothing replayed    | ids match  | `runner_start.rs:127`        |
| set  | failed turn                      | unset                     | none       | `runner_data.rs:1430`        |
| set  | release                          | unset                     | none       | `runner_start.rs:52`         |

Nothing unsets it when the agent process goes away between turns. That is F-11-1.

### 11.3 Turn socket and questions (`moss-runner.rs`, `tool_bridge.rs`)

States: hello, ready, in a turn, closed. The first line must carry the shared secret. A socket holds one turn
at a time. A question to the person waits 11 minutes in the runner and 10 in the server, so the server always
answers first. Tool passes belong to one turn and end with it. No finding.

### 11.4 Shared model grant (`shell/app/src/runner_relay.rs`)

States: live, idle too long, gone. One grant per member, provider, model and kind. It ends after 15 idle
minutes. A fifth call at once gets 429. A new grant has a new token, so the runner sees a changed sign-in and
stops the agent. That is one of the ways into F-11-1.

### 11.5 Runner process (`shell/launcher/src/service/chat_runner.rs`)

| From               | Event            | To                 | Guard                                                            |
| ------------------ | ---------------- | ------------------ | ---------------------------------------------------------------- |
| not started        | Moss starts      | running            | none                                                             |
| running            | the process ends | waiting to restart | waits 2 seconds, doubling to 30. Resets after 60 healthy seconds |
| waiting to restart | the wait ends    | running            | service not stopping                                             |

Every agent dies with the runner, which is another way into F-11-1.

### 11.6 On-device model (`on-device/src/lib.rs`, `download.rs`)

Phases: idle, downloading, failed. Shown: `NotDownloaded`, `Downloading`, `Ready`, `Failed`.

| Invariant                                        | Enforced by                                                        |
| ------------------------------------------------ | ------------------------------------------------------------------ |
| A model is `Ready` only when its files are whole | size and hash checked before the file gets its final name          |
| One process downloads into the folder            | folder lock, up to 900 seconds of waiting                          |
| A download that cannot work ends                 | code only, and not for a full answer of the wrong size. See F-11-2 |
| `Downloading` means a download is running        | code only. See F-11-5                                              |

| From        | Event                            | To            | Guard                                | Where         |
| ----------- | -------------------------------- | ------------- | ------------------------------------ | ------------- |
| idle        | first use or ask                 | downloading   | files missing                        | `lib.rs`      |
| downloading | all files whole                  | idle, `Ready` | size and hash match                  | `download.rs` |
| downloading | error                            | failed        | no bytes gained in the last try      | `download.rs` |
| failed      | ask                              | downloading   | 600 seconds passed, or an admin asks | `lib.rs`      |
| `Ready`     | the model program reports damage | downloading   | hash does not match                  | `lib.rs`      |

### 11.7 On-device model program (`on-device/src/worker.rs`)

States: stopped, running, busy. It stops after 600 idle seconds. The idle stop and a new request take the
same lock, so a request never reaches a stopping program. An error in a call ends the program and the next
call starts a new one. No finding.

### 11.8 Task service link (`agent-backend/src/herdr/`, `shell/app/src/agents_backend.rs`)

Health: up, down since a time, wrong version. The server holds no backend, or one backend.

| From       | Event                      | To         | Guard                                                   | Where                     |
| ---------- | -------------------------- | ---------- | ------------------------------------------------------- | ------------------------- |
| no backend | Moss starts, link stored   | up         | connects within 2 seconds                               | `agents_backend.rs`       |
| no backend | first try fails            | retrying   | 5 seconds, doubling to 30. Ends when any backend is set | `agents_backend.rs`       |
| no backend | link lookup fails at start | no backend | never tried again. See F-11-6                           | `agents_backend.rs`       |
| any        | person links               | up         | connected first, then replaced                          | `agents_backend.rs` `set` |
| up         | socket lost                | down       | none                                                    | `herdr/socket.rs`         |
| down       | reconnect                  | up         | 1 second, doubling to 30                                | `herdr/socket.rs`         |

Task states belong to the service. Accepting a task checks again that it is ready before the call. Chat
notices are joined to one job per chat every two seconds, and a last notice is always sent.

## 12. Integrations

Files: `integrations/host/src/{store,jobs,prepare_jobs,prepare,routes,view,mcp,ports}.rs`,
`integrations/src/{sort,sortmap,lib}.rs`, `shell/app/src/integrations.rs`, `packages/integrations/sql/`.

### 12.1 Connection (`app.integration_connections`)

States come from three fields: `enabled`, `classifier_enabled` and `last_error`.

| Invariant                                     | Enforced by                                                |
| --------------------------------------------- | ---------------------------------------------------------- |
| The saved tools came from the saved address   | nothing. See F-12-2 and F-12-9                             |
| A connection with an error is not prepared    | code check in `prepare_jobs.rs`                            |
| An enabled connection gets its tools prepared | code only, and not when it is switched back on. See F-12-3 |
| Only the owner sees or changes it             | row level security                                         |

| From     | Event                     | To                             | Guard                                                              | Where                 |
| -------- | ------------------------- | ------------------------------ | ------------------------------------------------------------------ | --------------------- |
| none     | create                    | enabled, tools or `last_error` | tools fetched first. The sort job is saved with the row            | `routes.rs` `create`  |
| any      | refresh finds tools       | tools replaced, error cleared  | no lock and no version check. The sort job is saved with the tools | `routes.rs` `refresh` |
| any      | refresh fails             | `last_error`, old tools kept   | same                                                               | `routes.rs` `refresh` |
| any      | change address or sign-in | same tools, same error         | none. Nothing is fetched                                           | `routes.rs` `update`  |
| enabled  | switch off                | disabled                       | none                                                               | `routes.rs` `update`  |
| disabled | switch on                 | enabled                        | none. Nothing is queued                                            | `routes.rs` `update`  |
| any      | switch the sort on        | `classifier_enabled`           | the sort job is saved with the change                              | `routes.rs` `update`  |
| any      | remove                    | gone                           | none. A running job finds no row and ends                          | `routes.rs` `remove`  |

### 12.2 Sort of one tool (`classifier_sort`)

States: never tried, current, stale, failed (`error`, `unsafe`, `no_model`, `interrupted`). A current sort
may also carry "send without asking".

| Invariant                                                     | Enforced by                                                                                                                                 |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| A sort counts only for the tool text it was made from         | fingerprint. A changed tool is stale                                                                                                        |
| "Send without asking" ends when the tool changes              | same fingerprint check                                                                                                                      |
| Two jobs do not lose each other's results                     | row locked for every map write                                                                                                              |
| A job that dies leaves a state that can be retried            | `interrupted` is saved before the model is asked. The job runs again after 31 minutes, when the mark is old enough                          |
| A tool that waits for a model is sorted once a model is ready | only for `no_model`. See F-12-1                                                                                                             |
| A new tool can always be sorted                               | nothing. The map stops at 1000 entries and keeps old ones. See F-12-4                                                                       |
| Every tool that needs a sort has a job coming                 | the job is saved with the change, runs up to three times, and start-up queues a sort for every connection with a tool that was never sorted |

| From               | Event                                    | To                            | Guard                                                        | Where                                |
| ------------------ | ---------------------------------------- | ----------------------------- | ------------------------------------------------------------ | ------------------------------------ |
| never tried, stale | sort job claims it                       | `interrupted`                 | row locked, model access not paused                          | `jobs.rs` first step                 |
| `interrupted`      | model answers                            | current                       | fingerprint still matches                                    | `jobs.rs`, `store.rs` `save_sorts`   |
| `interrupted`      | model fails                              | `error` or `unsafe`           | same                                                         | `jobs.rs`                            |
| `interrupted`      | model not ready                          | stays `interrupted`           | the job ends as done                                         | `jobs.rs`                            |
| never tried, stale | no model chosen                          | `no_model`                    | none                                                         | `jobs.rs`                            |
| failed             | retry                                    | `interrupted`                 | the last try is over 30 minutes old, or is not `interrupted` | `jobs.rs`                            |
| `interrupted`      | the job runs again, or another sort runs | `interrupted`, then as above  | the last try is over 30 minutes old                          | `jobs.rs` `targets_for`              |
| `no_model`         | model ready                              | `interrupted`                 | none                                                         | `jobs.rs`                            |
| current            | tool text changes                        | stale                         | none                                                         | `sort.rs`                            |
| current            | person allows sending                    | current, sends without asking | row locked, sort still current                               | `store.rs` `set_send_without_asking` |

### 12.3 Preparation of one tool (`classifier_preparation`)

Shown: `off`, `kept_out`, `not_used`, `preparing`, `ready`, `failed`. Failures: `unsafe`, `provider_error`,
`invalid_draft`, `definition_too_large`, `unsupported_shape`, `too_many_tools`, `no_model`, `interrupted`.
An entry carries a version that goes up with each new preparation.

| From                  | Event                                           | To                                                 | Guard                                        | Where                                 |
| --------------------- | ----------------------------------------------- | -------------------------------------------------- | -------------------------------------------- | ------------------------------------- |
| `off`                 | sort switched on                                | `preparing`                                        | none. The state is shown, no job is implied  | `view.rs`                             |
| `preparing`           | prepare job claims it                           | `interrupted`, shown as `preparing` for 30 minutes | connection enabled, sort on, no `last_error` | `prepare_jobs.rs`                     |
| claimed               | draft passes its checks                         | `ready`                                            | definition unchanged, fewer than 200 entries | `store.rs` `save_prepared_entry`      |
| claimed               | draft refused                                   | `failed`                                           | definition unchanged                         | `store.rs` `save_preparation_failure` |
| `failed`              | retry                                           | claimed                                            | not claimed in the last 30 minutes           | `prepare_jobs.rs`                     |
| `interrupted`         | the job runs again, or another preparation runs | claimed                                            | the last try is over 30 minutes old          | `prepare_jobs.rs` `targets_for`       |
| `failed` (`no_model`) | model ready                                     | claimed                                            | none                                         | `prepare_jobs.rs`                     |
| any                   | person keeps a tool out                         | `kept_out`                                         | row locked                                   | `store.rs` `set_kept_out`             |

`preparing` is what the screen shows when nothing is stored. It does not mean a job exists. F-12-3 and F-12-5
both end there.

### 12.4 Sort and prepare jobs

Queue states: `pending`, `running`, `completed`, `failed`. A job starts up to three times, 31 minutes apart,
because a tool counts as in use for 30 minutes after its last try. The lease is 30 minutes. One loop runs
the jobs in order. A change to a connection and its job share one transaction, so a refused job fails the
request and saves nothing. A sort job queues the preparation at its end and runs again if that fails. Asking
for a sort or a preparation by hand saves no row and returns the refusal. Opening a connection also queues the
tools that waited for a model. A refusal there is logged and the page still opens.

The 31 minutes apply to every failed run, because a queue has one delay for all its retries.

At start-up the server queues a sort for every connection with a tool that was never sorted. A refused one is
logged and does not stop the others. A lost preparation is not looked for.

## 13. Connectors, email and calendar

Files: `modules/connectors/`, `modules/email/`, `modules/calendar/`. Connector database operations
commit one by one. Email and calendar calls are one transaction per whole module call
(`rust-spike/module-host/src/transactional_database.rs`).

### 13.1 Connected account (`app.connector_accounts.status`)

States: `active`, `error`, `revoked`.

| From | Event             | To               | Guard                                                      | Where                      |
| ---- | ----------------- | ---------------- | ---------------------------------------------------------- | -------------------------- |
| none | connect           | `active`         | owner                                                      | `connectors/host/store.rs` |
| any  | reconnect or edit | the given status | owner. A given status clears the revoke time               | `connectors/host/store.rs` |
| any  | disconnect        | `revoked`        | owner. The saved sign-in is overwritten in the same update | `connectors/host/store.rs` |
| any  | delete            | removed          | owner                                                      | `connectors/host/store.rs` |

A Google token refresh locks the row again after Google answers. It writes only when the account is
still `active` and the saved sign-in is unchanged, so it cannot undo a disconnect.

### 13.2 Sync run (columns `last_sync_*` on the account)

States: never ran, running (`last_sync_status` null with a start time), `success`, `partial`, `failed`.

| From            | Event                      | To                             | Guard                                              | Where                            |
| --------------- | -------------------------- | ------------------------------ | -------------------------------------------------- | -------------------------------- |
| any but running | start                      | running                        | not revoked                                        | `google_sync.rs`, `imap_sync.rs` |
| running         | start                      | running, new owner             | started more than 840 seconds ago                  | `google_sync.rs`, `imap_sync.rs` |
| running         | chunk saved                | running, new start time        | Google only                                        | `google_sync.rs`                 |
| running         | finish                     | `success`, `partial`, `failed` | not revoked. No check that the run is the same one | `google_sync.rs`, `imap_sync.rs` |
| any             | Google refuses the sign-in | `failed`, `auth-error`         | row locked, sign-in unchanged                      | `google.rs`                      |

### 13.3 Email refresh (`app.connector_email_refreshes`, `app.connector_email_refresh_accounts`)

States of both rows: `queued`, `running`, `succeeded`, `partial`, `failed`. An account row also has
`dispatch_status` (`pending`, `dispatched`) and up to 3 dispatch attempts.

| Invariant                                         | Enforced by                  |
| ------------------------------------------------- | ---------------------------- |
| One queued or running refresh per person          | unique index                 |
| `completed_at` is set exactly in an end state     | table checks                 |
| The parent ends only when every account has ended | `aggregate` under a row lock |

| From (account)      | Event             | To                                         | Guard                                        | Where        |
| ------------------- | ----------------- | ------------------------------------------ | -------------------------------------------- | ------------ |
| none                | start             | `queued`, `pending`                        | no active refresh, else that one is returned | `refresh.rs` |
| `queued`, `pending` | job queued        | `queued`, `dispatched`, saved with the job | both states match                            | `refresh.rs` |
| `queued`, `pending` | third queue error | `failed`                                   | `queued`                                     | `refresh.rs` |
| `queued`, `running` | job starts        | `running`                                  | row locked and checked                       | `refresh.rs` |
| `queued`, `running` | job ends          | `succeeded`, `partial`, `failed`           | not ended                                    | `refresh.rs` |
| `queued`, `running` | sweep             | `failed`                                   | `dispatched`, refresh older than 15 minutes  | `refresh.rs` |

### 13.4 Live mail watcher (`imap_idle.rs`, in memory, per account)

States: connecting, idling, polling (every 15 minutes, for a provider without idle), backing off
(2 seconds to 5 minutes), stopped. The supervisor starts and stops watchers from the list of active
accounts. A watcher only asks for a sync, and section 13.2 blocks a second run.

### 13.5 Email understanding (`modules/email/src/understand/pass.rs`)

States of a message: not analysed (fewer than 5 tries), given up (5 tries), analysed, skipped,
waiting for a second judgement. An analysed message may then be alerted.

| From                  | Event         | To                      | Guard                             | Where                      |
| --------------------- | ------------- | ----------------------- | --------------------------------- | -------------------------- |
| not analysed          | model answers | analysed or skipped     | message unchanged                 | `email/host/understand.rs` |
| not analysed          | model fails   | not analysed, try added | fewer than 5                      | `email/host/understand.rs` |
| not analysed          | fifth failure | given up                |                                   | `email/host/understand.rs` |
| waiting for judgement | judge answers | analysed                |                                   | `understand/pass.rs`       |
| analysed              | alert due     | alerted                 | post and mark share a transaction | `email/host/alert.rs`      |

### 13.6 Sending and changing mail and events

Sends, archive, trash, label and invitation replies keep no state. Each needs an approval (section 2)
and calls the provider once. A lost answer is reported as a failure and is not retried. A batch trash
reports the messages already moved.

### 13.7 Calendar day plan

Files: `modules/calendar/src/{apply,execution,change_approval,auto_plan,jobs,operations}.rs`,
`packages/calendar/sql/0230_day_plan_ownership.sql`.

Machines:

- A block has `pending_change` (`add`, `move`, `remove` or null) and `actual_placement`.
- An operation has a unique idempotency key per plan, an expected revision and a frozen selection.
- An item has an outcome of `pending`, `applied`, `failed` or `unknown`.

| Invariant                                    | Enforced by                                                    |
| -------------------------------------------- | -------------------------------------------------------------- |
| `applied` never changes                      | update guard `outcome IN (pending, failed, unknown)`           |
| An addition creates one event                | event id derived from the operation, lookup before insert      |
| Moves and removals have an approval          | `change_approval.rs`, unless the person trusts automatic plans |
| An outcome survives a crash in the same call | nothing. The whole call is one transaction                     |

| From (item)          | Event                                      | To        | Guard                                   | Where          |
| -------------------- | ------------------------------------------ | --------- | --------------------------------------- | -------------- |
| none                 | reserve                                    | `pending` | plan revision matches                   | `apply.rs`     |
| `pending`            | provider confirms                          | `applied` | block unchanged                         | `execution.rs` |
| `pending`            | provider refuses, or access denied         | `failed`  |                                         | `execution.rs` |
| `pending`            | answer lost, or the plan save loses a race | `unknown` |                                         | `execution.rs` |
| `failed`, `unknown`  | retry                                      | by result | selected again                          | `execution.rs` |
| `pending`, `unknown` | recover, event found at the target         | `applied` | block still has the same pending change | `execution.rs` |
| `unknown`            | recover, removed event is missing          | `applied` | item is `unknown`                       | `execution.rs` |
| `pending`            | recover, removed event is missing          | `failed`  | wrong end state, see findings           | `execution.rs` |

## 14. Memory, notes and people

Files: `modules/memory/`, `modules/notes/`, `modules/people/`. Memory host operations each run in
one transaction of their own (`modules/memory/host/src/ports.rs` `within`). Notes and people calls
are one transaction per whole module call.

### 14.1 Memory fact (`app.memory_facts.status`)

States: `active`, `stale`, `expired`, `superseded`, `rejected`, `conflicting`.

| Invariant                                                            | Enforced by                                           |
| -------------------------------------------------------------------- | ----------------------------------------------------- |
| `status` is one of the six values                                    | table check                                           |
| A fact has a text or an entity as its object, never both             | table check                                           |
| A superseded fact never becomes active again                         | code only, and only in the status action. See F-14-1  |
| A replaced fact has exactly one live replacement                     | nothing. See F-14-1                                   |
| A `conflicting` fact belongs to an open conflict group               | code only                                             |
| A fact that belongs to a recording changes only through section 14.3 | code check `recording_managed` in every person action |
| The search document is `inactive` when its fact is retired           | code only, in the same transaction                    |

| From | Event                                           | To                                                   | Guard                                                            | Where                   |
| ---- | ----------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------- | ----------------------- |
| none | saved by chat, a tool or an accepted suggestion | `active`                                             | valid request                                                    | `host/src/store.rs`     |
| any  | confirm                                         | `active`, siblings `superseded`                      | not from a recording. The from-state is not checked              | `host/src/lifecycle.rs` |
| any  | correct                                         | `superseded`, plus a new `active` fact               | not from a recording. The from-state is not checked              | `host/src/lifecycle.rs` |
| any  | set status or mark stale                        | `active`, `stale`, `expired`, `rejected`             | no conflict group. `active` is refused when a replacement exists | `host/src/lifecycle.rs` |
| any  | supersede                                       | `superseded`                                         | not from a recording. A conflict group stays open                | `host/src/lifecycle.rs` |
| any  | delete                                          | removed, a lone conflicting sibling becomes `active` | not from a recording                                             | `host/src/lifecycle.rs` |
| any  | approved forget                                 | removed                                              | version hash equals the approved one, checked under row locks    | `host/src/lifecycle.rs` |

Writers: the signed-in person through the Memory routes, and the assistant through its tools. Every
action locks the whole conflict group in id order.

### 14.2 Memory suggestion (`app.memory_candidates.status`)

States: `pending`, `promoted`, `rejected`, `merged`, `suppressed`. No Rust code writes `merged`.

| From      | Event    | To           | Guard                             | Where                   |
| --------- | -------- | ------------ | --------------------------------- | ----------------------- |
| none      | proposed | `pending`    | signature is new for this account | `host/src/dashboard.rs` |
| `pending` | accept   | `promoted`   | row locked and still `pending`    | `host/src/dashboard.rs` |
| `pending` | reject   | `rejected`   | still `pending`                   | `host/src/dashboard.rs` |
| `pending` | suppress | `suppressed` | still `pending`                   | `host/src/dashboard.rs` |

The unique index on account and signature keeps a decided suggestion from being offered again. The
accept and the new fact commit together.

### 14.3 Recording memory (`app.memory_recording_receipts.state`, `app.memory_recording_proposals.state`, `app.memory_recording_fact_versions.state`)

Receipt states: `pending`, `applied`, `undone`, `forgotten`. Proposal states: `prepared`, `applied`.
Fact version states: `current`, `superseded`, `forgotten`.

| From                | Event               | To                                   | Guard                                                                                      | Where                           |
| ------------------- | ------------------- | ------------------------------------ | ------------------------------------------------------------------------------------------ | ------------------------------- |
| none                | prepare             | receipt `pending`, proposal prepared | source is current in Meetings                                                              | `host/src/recording/prepare.rs` |
| `pending`           | apply               | `applied`                            | receipt and fact revisions match, source version and side match before and after the locks | `host/src/recording/apply.rs`   |
| `applied`           | undo                | `undone`                             | receipt and fact revisions match                                                           | `host/src/recording/apply.rs`   |
| `undone`            | restore             | `applied`                            | the fact is `active`, `stale` or `rejected` and has no conflict group                      | `host/src/recording/apply.rs`   |
| `applied`, `undone` | change text or side | same state, new fact                 | receipt and fact revisions match                                                           | `host/src/recording/apply.rs`   |
| any                 | clean-up            | `forgotten`                          | Meetings reports the clean-up open. 20 receipts per call                                   | `host/src/recording/cleanup.rs` |
| `forgotten`         | source retired      | removed                              | Meetings has sealed the source and no receipt is left                                      | `host/src/recording/cleanup.rs` |

A repeated apply of an applied proposal answers `unchanged`. Locks are taken without waiting, and a
lock that cannot be taken answers 409.

### 14.4 Search model rebuild (`app.memory_reembed_runs.status`)

States: `running`, `done`, `cancelled`, `failed`.

| Invariant                             | Enforced by                             |
| ------------------------------------- | --------------------------------------- |
| One running rebuild per account       | partial unique index                    |
| New vectors appear all at once        | one transaction in `swap`               |
| A cancelled run never stages or swaps | row lock taken by `hold` and by cancel  |
| A running rebuild always has a job    | code only, a 15 minute tick. See F-14-2 |

| From      | Event                            | To          | Guard                                | Where                 |
| --------- | -------------------------------- | ----------- | ------------------------------------ | --------------------- |
| none      | start                            | `running`   | no running run, something needs it   | `host/src/reembed.rs` |
| `running` | step                             | `running`   | row lock, still `running`            | `host/src/ports.rs`   |
| `running` | last step                        | `done`      | nothing left                         | `host/src/ports.rs`   |
| `running` | model changed or unusable vector | `failed`    | row lock, still `running`            | `host/src/ports.rs`   |
| `running` | step hits an error               | `running`   | the job retries, then ends           | `host/src/ports.rs`   |
| `running` | 15 minute tick                   | `running`   | job key from run id and staged count | `src/reembed.rs`      |
| `running` | cancel                           | `cancelled` | row lock                             | `host/src/reembed.rs` |

### 14.5 File indexing (`app.memory_ingest_nudges`, sweep offset)

A nudge row means one exported note waits to be indexed or dropped. The job deletes the row when it
succeeds. A sweep every 15 minutes pages through every file and purges rows whose file is gone, so a
lost or failed nudge is repaired by the next sweep.

### 14.6 Notes folder sync (`app.notes_sync_checkpoints`)

States of a checkpoint: open (no `workerResult`), finished, deferred (finished with a child checkpoint).

| From | Event                                | To                   | Guard                                                           | Where                        |
| ---- | ------------------------------------ | -------------------- | --------------------------------------------------------------- | ---------------------------- |
| none | manual request, tick, write, archive | open                 | a manual request or tick reuses an open one under 2 minutes old | `notes/src/sync_worker.rs`   |
| open | job done                             | finished             | row locked for the whole call                                   | `notes/src/sync_worker.rs`   |
| open | 100 chunk limit reached              | deferred, child open | same transaction                                                | `notes/src/sync_worker.rs`   |
| open | job fails                            | open                 | status shows the error                                          | `notes/src/sync_worker.rs`   |
| any  | 24 hours old                         | removed              | tick                                                            | `notes/src/sync_recovery.rs` |

The tick publishes open checkpoints again and starts a new whole-folder sync, so a checkpoint whose job
ended for good is replaced within 15 minutes.

The tables for managed notes and recording contributions (`notes_managed_actors`,
`notes_recording_contributions`, `notes_contribution_operations`) exist, but no Rust code writes them.

### 14.7 Person (`app.person_context_people.status`)

States: `active`, `archived`, `merged`.

| Invariant                                          | Enforced by              |
| -------------------------------------------------- | ------------------------ |
| A `merged` person points at a person who is live   | nothing. See F-14-3      |
| Only a `merged` person has `merged_into_person_id` | nothing. See F-14-3      |
| One link per person, source and link kind          | unique index. See F-14-4 |

| From | Event                       | To                    | Guard                                       | Where                               |
| ---- | --------------------------- | --------------------- | ------------------------------------------- | ----------------------------------- |
| none | create, note refresh, split | `active`              | a free note name, or no person of that name | `notes_service.rs`, `repository.rs` |
| any  | note refresh                | the state in the note | the note names the person                   | `notes_service.rs`                  |
| any  | edit without a note         | the given state       | valid state name only                       | `repository.rs` `update_projection` |
| any  | archive                     | `archived`            | person exists                               | `routes.rs`                         |
| any  | merge                       | `merged`              | both people exist                           | `repository_mutations.rs` `merge`   |

### 14.8 Person suggestion (`app.person_context_match_candidates.status`)

States: `pending`, `accepted`, `rejected`, `suppressed`. Accept, reject and suppress check only that the
row exists, so a decided suggestion can be decided again (F-14-5). A repeated proposal keeps the decision.

### 14.9 People job command (`people-commands` records)

A command record is written once and never changes. Its id is also the job key, so a repeat is ignored.
The index job is a no-op because no code sets the provider list (`person-providers`).

## 15. Meetings and Backtrack

Files: `modules/meetings/src`, `modules/meetings/host/src`, `packages/meetings/sql`, `modules/backtrack/src`,
`modules/backtrack/host/src`.

### 15.1 Recording grant (`app.meeting_capture_grants.status` and `state_json.desired`)

A grant is one Mac's right to record one meeting for at most two hours. Two fields hold its state. The
column holds the grant's life. The JSON field `desired` holds what the Mac should do.

Status: `approved`, `active`, `finalizing`, `complete`, `revoked` (`pending` is unused by the Rust code).
Desired: `idle`, `recording`, `paused`, `stopped`, `revoked`.

| Invariant                                           | Enforced by                                                              |
| --------------------------------------------------- | ------------------------------------------------------------------------ |
| One active grant per meeting and per Mac connection | unique indexes, plus the device and meeting locks                        |
| One grant per start request                         | unique index on the start key, and the stored fingerprint                |
| A command acts on the state the caller saw          | `generation` check in `capture_control.rs`                               |
| `complete` and `revoked` are final                  | code only, and not everywhere. See F-15-3 and F-15-4                     |
| `status` agrees with `desired`                      | `capture_store::save` only. `register` and `retire` set the status alone |

| From                          | Event                                        | To               | Guard                                       | Where                                                                      |
| ----------------------------- | -------------------------------------------- | ---------------- | ------------------------------------------- | -------------------------------------------------------------------------- |
| none                          | Start in the browser                         | `approved`       | free Mac, no earlier recording, model ready | `capture_start.rs`                                                         |
| `approved`                    | Mac claims                                   | `active`         | within 60 s, proof, `desired` recording     | `capture_connection.rs` `claim`                                            |
| `approved`                    | 60 s pass unclaimed                          | `revoked`        | not paused                                  | `capture_maintenance.rs`, `capture_status.rs`, `capture_store.rs` `retire` |
| `active`                      | Record, Pause, source change                 | `active`         | generation, live permission                 | `capture_service.rs`                                                       |
| `active`                      | Mac silent for 30 s                          | `active`, paused | the next request or status read sees it     | `capture_state.rs` `expire_lease`                                          |
| `approved`, `active`          | Stop or cancelled start                      | `finalizing`     | generation (Stop only)                      | `capture_state.rs` `stop`                                                  |
| `finalizing`                  | Mac reports all clips sent                   | `complete`       | no open clip, current generation            | `capture_status.rs` `native_status`                                        |
| `finalizing`                  | 60 s pass and a status read or new start     | `complete`       | deadline passed                             | `capture_status.rs`, `capture_store.rs`                                    |
| `approved`, `active`          | permission lost, two hours over, Revoke      | `revoked`        | none                                        | `capture_maintenance.rs`, `capture_native.rs`                              |
| all but `complete`, `revoked` | Mac opens a new connection                   | `revoked`        | none. See F-15-4                            | `capture_store.rs` `revoke_open`                                           |
| any                           | browser reads status after the grant expired | `revoked`        | none. See F-15-3                            | `capture_status.rs` `browser_status`                                       |

A check job runs every 5 seconds per grant and queues the next one. Its key is the grant and a sequence
number. The chain ends when the grant leaves `approved` or `active`. If one check is lost, the chain stops,
but a status read or the next start on that Mac ends the grant instead.

### 15.2 Audio clip and control receipt (`app.meeting_capture_receipts`)

States: open (`result_json` null), saved, failed and retryable, failed.

| From              | Event                  | To                 | Guard                                                | Where                                     |
| ----------------- | ---------------------- | ------------------ | ---------------------------------------------------- | ----------------------------------------- |
| none              | clip arrives           | open               | next sequence number, 2 open per owner, 120 a minute | `capture_receipts.rs`                     |
| open              | text stored            | saved              | inside the finish window                             | `capture_audio_service.rs`                |
| open              | provider error         | failed, retryable  | under 4 tries and under a minute old                 | `capture_audio_service.rs`                |
| failed, retryable | the Mac sends it again | open               | waited long enough                                   | `capture_receipts.rs`                     |
| open, retryable   | a minute passes        | failed, with a gap | seen by the next request. See F-15-5                 | `capture_receipts.rs` `reconcile_expired` |

A repeat of the same request key gives the stored answer. A different body under that key is refused.

### 15.3 Ring recording import (`app.meeting_recording_imports.state`)

States: upload open (`ready` false), `queued`, `transcribing`, `complete`, `failed`.

| From                     | Event                      | To             | Guard                                        | Where                  |
| ------------------------ | -------------------------- | -------------- | -------------------------------------------- | ---------------------- |
| none                     | reserve                    | upload open    | device allowed, unique recording id          | `ring_upload.rs`       |
| upload open              | finalize                   | `queued`       | all parts stored, within the hour limit      | `ring_upload.rs`       |
| upload open              | limit passes               | removed        | `ready` still false. See F-15-7              | `ring_import.rs`       |
| `queued`, `transcribing` | one 20 s window done       | `transcribing` | window number matches `next_window_ms`       | `ring_import.rs`       |
| `transcribing`           | last window done           | `complete`     | same                                         | `ring_import.rs`       |
| `queued`, `transcribing` | model error                | `failed`       | none                                         | `ring_import.rs`       |
| `failed`                 | Retry on a voice recording | `queued`       | `retryable`. Meetings have no Retry (F-15-6) | `ring_voice_routes.rs` |

See F-15-1 for the fourth failure and F-15-2 for a job that ends for good.

### 15.4 Voice switch per ring (`app.meeting_recording_voice_enablements`)

On while `disabled_at` is null. A partial unique index allows one per device. Turning it on again switches
the older one off in the same transaction. A repeat of the request key returns the first answer.

### 15.5 Summary request (`app.meeting_output_requests`)

States: pending (`result_json` null), saved, failed. The reserve and the result are written in one
transaction under the meeting lock, so another request never sees pending. An expired pending row is closed
as `meeting_output_interrupted` by the next request. Output versions only grow, and a caller must name the
version, notes revision and transcript revision it saw.

### 15.6 Automatic summary (`app.meeting_stop_summaries.status`)

States: `waiting`, `submitted`, `skipped`. A job is saved in the transaction of the call that needs it.

| From      | Event                                             | To           | Guard                                     | Where                      |
| --------- | ------------------------------------------------- | ------------ | ----------------------------------------- | -------------------------- |
| none      | Stop, finished import, manual entry               | `waiting`    | one per meeting                           | `stop_summary.rs`          |
| `waiting` | job runs, inputs ready                            | `submitted`  | same key, under the meeting lock          | `stop_summary.rs`          |
| `waiting` | job finds the grant revoked, setting off, no text | `skipped`    | same                                      | `stop_summary.rs`          |
| `waiting` | wait passes                                       | shown failed | read-time rule, so a lost job never hangs | `stop_summary.rs` `status` |

### 15.7 Action candidate, note copy and filing

- `app.meeting_action_candidates.review_state` goes from `pending` to `accepted` or `dismissed`. The update
  requires `pending` and the read locks the row.
- A note copy has `writeStatus` (`pending`, `saved`, `failed`, `conflict`) and `indexStatus`
  (`not-requested`, `delayed`, `conflict`, `queued`). It checks the existing file first and never overwrites.
  A failed copy needs a new request key. Nothing sets `queued`, so every saved copy stays `delayed`.
- Recording filing (type and side) is guarded by the metadata `revision`.

### 15.8 Device pairing

See section 9.3.

### 15.9 Backtrack

- `app.backtrack_preferences.paused` is a switch. Upload, delete and pause take the same lock per person, so
  no text is stored after Pause returns.
- A segment is unindexed until it has a row in `app.backtrack_index_marks`. A missed index job is picked up by
  the hourly upkeep. One segment that Memory always refuses would stop the ones behind it (F-15-8).
- A deletion marker blocks a late upload for the deleted range. Upkeep keeps markers 38 days and text 37 days.

## 16. Finance and meals

Files: `modules/finance/src`, `modules/finance/host`, `modules/meals/src`, `modules/meals/ui`.

Each module call is one database transaction. It commits when the call succeeds, and a refusal such as a 409
also commits. The host stops every module call after 30 seconds, whatever limit the module asks for. A
state such as `writing` that a job sets and leaves again in the same call is never seen from outside.

### 16.1 Bank link session (`app.finance_link_sessions`)

States: waiting (row exists), completed (row deleted), dropped (row deleted).

| Invariant                         | Enforced by                                              |
| --------------------------------- | -------------------------------------------------------- |
| A session belongs to one account  | owner on the row and row security                        |
| One completed link makes one bank | code. `complete()` finds a used public token by its slot |

| From    | Event                         | To        | Guard                  | Where                          |
| ------- | ----------------------------- | --------- | ---------------------- | ------------------------------ |
| none    | Connect or reconnect a bank   | waiting   | keys are set up        | `modules/finance/src/connect*` |
| waiting | poll job sees a finished link | completed | provider says finished | `connect` poll job, every 15 s |
| waiting | 30 minutes pass               | dropped   | age                    | same poll job                  |

Writers: the finance routes and the poll job. Each poll queues the next one after it commits.

### 16.2 Bank (`app.finance_items.status`)

States: `connected`, `reauth-required`, `error`.

| From | Event                           | To                | Guard | Where                         |
| ---- | ------------------------------- | ----------------- | ----- | ----------------------------- |
| none | link completes                  | `connected`       | none  | `connect`                     |
| any  | sync succeeds                   | `connected`       | none  | `modules/finance/src/sync.rs` |
| any  | provider asks for a new sign-in | `reauth-required` | none  | `sync.rs`                     |
| any  | any other sync failure          | `error`           | none  | `sync.rs`                     |

The sync runs for every bank every six hours, including banks in `error`, so one good run heals the state.
F-16-2 is the case where no later run can be good.

### 16.3 Sync cursor (`app.finance_bank_links.sync_cursor`, `pagination_start`)

States: no cursor, between runs, half way through a page set.

| Invariant                                                 | Enforced by                           |
| --------------------------------------------------------- | ------------------------------------- |
| The cursor moves only with the rows it covers             | one transaction                       |
| A page set that changed is read again from its first page | code, inside one run only. See F-16-2 |

| From     | Event                          | To           | Guard           | Where                 |
| -------- | ------------------------------ | ------------ | --------------- | --------------------- |
| any      | page read, more to come        | half way     | 2 pages per run | `sync.rs` `sync_item` |
| any      | last page read                 | between runs | none            | same                  |
| half way | provider says the data changed | restart      | 3 restarts      | same. See F-16-2      |

### 16.4 Budget draft (`app.finance_budget_drafts.status`)

States: `open`, `started`, `discarded`.

| From   | Event        | To          | Guard                                                 | Where                                 |
| ------ | ------------ | ----------- | ----------------------------------------------------- | ------------------------------------- |
| none   | make a draft | `open`      | none                                                  | `modules/finance/src/budget_write.rs` |
| `open` | start budget | `started`   | review fingerprint matches, checks pass, still `open` | same                                  |
| `open` | discard      | `discarded` | still `open`                                          | same, line 132                        |

`started` and `discarded` are final.

### 16.5 Bill occurrence (`state`)

States: projected (no row), `skipped`, `matched`. "Posted" and "review" are worked out when read.
A transaction matches at most one occurrence through a unique key on owner and transaction. No finding.

### 16.6 Transaction (`review_state`, splits, links)

| Part         | States                    | Guard                                                                  |
| ------------ | ------------------------- | ---------------------------------------------------------------------- |
| Review       | `needs_look`, `confirmed` | `writeRevision` the caller saw. A changed amount asks for review again |
| Pending twin | pending, posted           | the posted row takes over the pending row's choices                    |
| Splits       | whole, split              | `split_revision`. Refused for pending rows and linked transfers        |
| Note         | text                      | compare and set                                                        |
| CSV import   | not imported, imported    | import id plus a digest of the operation, and `ledger_revision`        |

No finding.

### 16.7 Household mirror (`modules/finance/src/shared.rs` `sync_mirror`)

The mirror has no stored progress. Every run compares the full list and repairs it. No finding.
`app.finance_provider_handoffs` has no writer in the Rust code. Only the account export reads it.

### 16.8 Meal plan (`app.meals_plans.state`)

States: `active`, `paused` (with `paused_reason`), `stopped`.

| From                | Event                          | To        | Guard        | Where                         |
| ------------------- | ------------------------------ | --------- | ------------ | ----------------------------- |
| none                | make a plan                    | `active`  | none         | `modules/meals/src` plan code |
| `active`            | the queue refuses the next day | `paused`  | none         | `enqueue_day`                 |
| `active`            | Stop                           | `stopped` | none         | plan routes                   |
| `paused`, `stopped` | Resume                         | `active`  | not `active` | plan routes, chat tool        |

### 16.9 Plan day (`status`, `generation`)

States: `pending`, `writing`, `ready`, `failed`.

| Invariant                                   | Enforced by                        |
| ------------------------------------------- | ---------------------------------- |
| A job writes only for the newest generation | `finish_day` compares `generation` |
| One day per plan is being written           | `claim_day`                        |
| A `pending` day has a job                   | code only. See F-16-5              |

| From              | Event                 | To        | Guard                    | Where        |
| ----------------- | --------------------- | --------- | ------------------------ | ------------ |
| `pending`         | job starts            | `writing` | generation, no other day | `claim_day`  |
| `writing`         | all meals written     | `ready`   | generation               | `finish_day` |
| `writing`         | a meal or model fails | `failed`  | generation               | `finish_day` |
| `ready`, `failed` | Retry or rewrite      | `pending` | compare and set          | `bump_day`   |

A finished day queues the next one. A provider outage stops that chain until the person presses Retry.

### 16.10 Planned meal (`status`, `job_generation`, `locked`, `cooked_at`)

States: `pending`, `writing`, `ready`, `failed`. `claim_meal` takes a meal for one job. `save_meal_ready`
saves only from `writing`. A locked or cooked meal is not rewritten.

### 16.11 Swap choice (`status` by generation)

States: `pending`, `writing`, `ready`, `failed`. A refused queue request sets `failed` at once. The
generation is shared with the safety check in 16.12, which causes F-16-3.

### 16.12 Safety of a planned meal per eater (`safety`)

States: `pending`, `pass`, `fail`.

| Invariant                                          | Enforced by                        |
| -------------------------------------------------- | ---------------------------------- |
| `pass` covers the eater's current Never serve list | nothing after planning. See F-16-4 |
| `pending` has a job that will settle it            | code only. See F-16-3 and F-16-6   |

| From      | Event                      | To               | Guard             | Where                       |
| --------- | -------------------------- | ---------------- | ----------------- | --------------------------- |
| any       | who eats this meal changes | `pending`        | none              | `modules/meals/src/swap.rs` |
| `pending` | safety job finishes        | `pass` or `fail` | newest generation | `swap.rs` `safety_recheck`  |
| any       | meal written or swapped    | `pass` or `fail` | generation        | meal writer                 |

### 16.13 Food log estimate (`estimate_state`, `revision`) and undo

Log states: `pending`, `estimated`, `needs_details`, `failed`. See F-16-1.
An undo record is used once, and it restores only what the write left. No further finding.

## 17. News, sports, briefings, weather and web research

Files: `modules/news/src`, `modules/sports/src`, `modules/briefings/src`, `modules/weather/src`,
`modules/web-research/src`.

### 17.1 News refresh (`state`, `requested_generation`, `compiled_generation`)

States: `idle`, `queued`, `running`, `failed`.

| Invariant                                                | Enforced by                                  |
| -------------------------------------------------------- | -------------------------------------------- |
| A page is saved only for the generation it was built for | compare and set, restarts up to 3 times      |
| A new request during a build leads to another build      | `requested_generation` stays ahead           |
| A lost job does not stop news for good                   | `ensure` queues one when an old page is read |

| From             | Event                                  | To        | Guard                | Where                                           |
| ---------------- | -------------------------------------- | --------- | -------------------- | ----------------------------------------------- |
| `idle`, `failed` | person asks, choices change, daily run | `queued`  | no waiting job       | `modules/news/src/refresh.rs` `request`, `bump` |
| `queued`         | job starts                             | `running` | generation           | `begin`                                         |
| `running`        | page saved                             | `idle`    | generation unchanged | `refresh.rs`                                    |
| `running`        | build fails                            | `failed`  | none                 | `refresh.rs`                                    |

The daily schedule exists only while the person has a source or topic.

### 17.2 News source and topic check (`validation_status`, `health_status`)

Validation: `approved`, `rejected`, `needs_revalidation`. Health: `healthy`, `temporarily_unavailable`,
`authentication_failed`. A fingerprint ties an approval to the exact address. `revalidate.rs` checks daily.
No finding.

### 17.3 Sports source (`health_state`, `recipe_status`, `preview_status`)

Health: `pending`, `healthy`, `failing`, `unsupported`, `auth_required`, `disabled`. Recipe: `ready`, `drift`,
`missing`. `modules/sports/src/sources.rs` works the health out again from the parts on every refresh, so it
has no blocked end state. A preview lives 10 minutes, is used once, and its confirm step checks that the
starting point has not changed. F-17-2 covers people with many sources.

### 17.4 Briefing run (`status`) and manual run

Stored: `succeeded`, `blocked`. A row is saved only when the run ends. Read states: `pending`, `ready`,
`failed`, not found. `modules/briefings/src/status.rs` works them out from the row or, for a manual run, its
queue job.

| Invariant                                          | Enforced by                            |
| -------------------------------------------------- | -------------------------------------- |
| One scheduled run per local day                    | run key by day                         |
| A manual run can be asked for again after it ended | key chain in `queue.rs` `start_manual` |
| A half-made briefing is never shown                | the whole run is one transaction       |

The module asks for a six-minute limit, but the host stops the call after 30 seconds. The run then rolls back
and is tried again. No wrong state follows.

### 17.5 Weather and web research

Weather keeps one shared cache entry for 30 minutes. Web research stores nothing. It only picks a search
engine (`gate.rs`). Neither has a state machine. The search covered status fields, stored keys, queues and
locks.

## 18. Tasks, commitments, goals, wellness and scratchpad

Files: `modules/tasks/src`, `modules/commitments/src`, `modules/goals/src`, `modules/wellness/src`,
`modules/scratchpad/src`.

### 18.1 Task (`app.tasks.status`, `completed_at`)

States: `suggested`, `todo`, `done`, `archived`.

| Invariant                                           | Enforced by                                   |
| --------------------------------------------------- | --------------------------------------------- |
| `completed_at` is set exactly when a task is `done` | code, in every status write                   |
| Closing a parent closes its children                | code, same transaction                        |
| A parent closes when its last child does            | code, same transaction, with an activity line |
| A list being deleted takes no new tasks             | lock on the lists                             |

| From | Event                             | To                  | Guard                   | Where                                                          |
| ---- | --------------------------------- | ------------------- | ----------------------- | -------------------------------------------------------------- |
| none | add, or suggestion from a meeting | `todo`, `suggested` | none                    | `modules/tasks/src/tasks.rs`                                   |
| any  | person or chat sets a status      | that status         | approval for chat tools | `tasks.rs`                                                     |
| any  | delayed status job                | that status         | task still exists       | `modules/tasks/src/jobs.rs`, `POST /tasks/:id/deferred-status` |

There is no check on the state before the change. The writes give the same result when repeated.

### 18.2 Repeating task (`recurrence`, `recurrence_series_id`)

| From           | Event                  | To                           | Guard                                         | Where                               |
| -------------- | ---------------------- | ---------------------------- | --------------------------------------------- | ----------------------------------- |
| live instance  | done                   | done, plus the next instance | unique series and date, a clash is ignored    | `tasks.rs` `generate_next`          |
| live, old date | nightly job, 03:00 UTC | same row on a later date     | `updated_at` compare and set, oldest live row | `modules/tasks/src/roll_forward.rs` |

F-18-4 covers a repeating task that is opened again.

### 18.3 Commitment suggestion (`app.commitment_candidates.status`)

States: `pending_review`, `accepted`, `rejected`, `snoozed`, `explicit_non_action`, `expired`. Nothing writes
`expired`. The `stale` flag exists, but every write sets it to false.

| Invariant                                         | Enforced by                                       |
| ------------------------------------------------- | ------------------------------------------------- |
| One suggestion per signature and per email thread | unique keys                                       |
| A rejected suggestion stays rejected              | upsert rule in `modules/commitments/src/store.rs` |
| A pending suggestion is still owed                | nothing. See F-18-2                               |
| Chat acts on the version the person saw           | approval version in `tools.rs`                    |

| From                  | Event                             | To                        | Guard | Where                                    |
| --------------------- | --------------------------------- | ------------------------- | ----- | ---------------------------------------- |
| none                  | promise found in a note or email  | `pending_review`          | none  | `extract.rs`, `judge.rs`                 |
| any                   | person decides                    | the four settable states  | none  | `candidates.rs`, `store.rs` `set_status` |
| `snoozed`             | snooze date passes                | reads as `pending_review` | none  | `candidates.rs`                          |
| `accepted`, `snoozed` | a newer email judgement says owed | `pending_review`          | none  | `store.rs` upsert                        |

### 18.4 Commitment reading (`app.commitment_extraction_state.last_extracted_at`)

This is a cursor per source. The job asks the notes module for text changed since the cursor, then moves the
cursor to its own start time. It moves even when the model could not be reached. See F-18-1.

### 18.5 Email thread judgement (`app.commitment_email_thread_judgements`)

Outcomes: `item`, `no_item`. The row holds the newest judged message, so the model is asked once per new
message. When the owner wrote last, the outcome is `no_item` without a model call. See F-18-2.

### 18.6 Goal and its copy in Memory (`status`, `memory_synced_goal_updated_at`, `memory_sync_error_class`)

Goal states: `active`, `paused`, `blocked`, `completed`, `archived`. Copy states: behind, in step, failed.

| From   | Event                | To      | Guard                    | Where                       |
| ------ | -------------------- | ------- | ------------------------ | --------------------------- |
| any    | goal saved           | behind  | job key per goal version | `modules/goals/src/sync.rs` |
| behind | job writes to Memory | in step | goal version unchanged   | `sync.rs`                   |
| behind | job fails 3 times    | failed  | none. See F-18-3         | `sync.rs`                   |

### 18.7 Medicine reminder (`app.wellness_medication_reminders.state`)

States: no slot waiting, slot waiting (with a key), sent for a slot. The code locks the medicine, then the
reminder. A job that does not match the waiting key does nothing. The daily maintenance job repairs a lost
job. No finding.

### 18.8 Therapy export (stored key)

States: `pending`, `building`, `ready`, `failed`, `expired`. A build that stops is treated as failed after a
time limit. No finding.

### 18.9 Scratchpad (`revision`)

Each save names the revision it started from. A mismatch gives 409, and the screen keeps both texts. An
append from elsewhere is one atomic write. No finding.

## 19. Screen states

Files: `rust-spike/shell/ui/src/*.rs`, `modules/*/ui/*.mjs`, `modules/connectors/ui/src`. The search covered
enums named Phase, Stage, State, Status, Mode or Step, string phases, busy flags and every timer.

### 19.1 Screens that load and show

States: `loading`, `ready`, `error` (some add `denied` or `notfound`). Used by weather, news, sports, memory,
backtrack, tasks, commitments, devices and notifications. A failed load offers a retry. A failed quiet refresh
keeps the old content. Search boxes drop late replies by number. No finding.

### 19.2 Chat drawer (`rust-spike/shell/ui/src/chat.rs`)

State: `waiting`, `thread`, `messages`, and `poll_gen`, which numbers the poll loop.

| From    | Event                            | To                        | Guard               |
| ------- | -------------------------------- | ------------------------- | ------------------- |
| idle    | send                             | waiting                   | not waiting already |
| waiting | poll says finished               | idle                      | poll number         |
| waiting | poll fails                       | waiting                   | the poll repeats    |
| waiting | send request fails               | idle                      | none. See F-19-6    |
| any     | another conversation chosen      | that conversation's state | poll number         |
| any     | first load after opening returns | that thread's state       | none. See F-19-6    |

### 19.3 Agent chat (`agent_chat.rs`)

State: `active` agent, `data`, `sending`, `poll_gen`. Changing the agent raises the poll number and clears the
data. The reply to a send does not check that the agent is still the same. See F-19-3.

### 19.4 Approval card (`chat_cards.rs`)

The card shows the server's state (`pending`, `approved`, `used`, `declined`, `timed_out`, `voided`). The
screen adds only a busy flag. The server decides, so a double click is safe. No finding.

### 19.5 Watched server work

| Screen                                                       | States                                                                                                         | When one status check fails                        |
| ------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| Email refresh (`email_refresh.rs`)                           | idle, running, done, failed                                                                                    | says failed and stops. See F-19-4                  |
| Agent sign-in (`agent_signin.rs`)                            | none, waiting, ready                                                                                           | shows an error and stops. See F-19-4               |
| Move from Herdr (`move_from_herdr.rs`)                       | none, running, finished                                                                                        | stops silently. See F-19-4                         |
| Briefing (`modules/briefings/ui/briefing.mjs`)               | loading, ready, pending run, failed                                                                            | says failed and stops. See F-19-4                  |
| Module install, update, removal (`module_install.rs` `poll`) | reviewed, queued, checking, downloading, verifying, setting up data, activating, installing, succeeded, failed | keeps the last state and offers Retry              |
| Server update (`server_updates.rs`)                          | idle, checking, installing, away, done, failed, unconfirmed                                                    | keeps trying for 10 minutes, then says unconfirmed |

Module install keeps the operation id in the address, so a reload carries on. It has no finding.

### 19.6 Recording panel (`modules/meetings/ui/capture.mjs`)

State: the server's grant, plus `op` (none, sending, retry) and `error` on the screen.

| From    | Event                                   | To                  | Guard                               |
| ------- | --------------------------------------- | ------------------- | ----------------------------------- |
| none    | Start, Pause, Resume, Stop              | sending             | none                                |
| sending | server accepts                          | none                | none                                |
| sending | server refuses                          | none, with an error | a definite status code              |
| sending | no clear answer                         | retry               | none                                |
| sending | 409 because the grant moved on          | sending             | same grant, new generation, 3 tries |
| retry   | the next check shows the command worked | retry               | nothing. See F-19-1                 |

### 19.7 Meeting title and notes (`modules/meetings/ui/record.mjs`)

Notes states: `idle`, `saving`, `failed`, `conflict`, with one pending request that keeps its key.

| From     | Event                     | To         | Guard                                    |
| -------- | ------------------------- | ---------- | ---------------------------------------- |
| `idle`   | 650 ms after typing stops | `saving`   | text changed                             |
| `saving` | saved                     | `idle`     | same meeting open, then saves newer text |
| `saving` | 409                       | `conflict` | same meeting open                        |
| `saving` | other failure             | `failed`   | same meeting open                        |
| `saving` | another meeting opens     | dropped    | nothing. See F-19-2                      |

### 19.8 Mac link dialog (`modules/meetings/ui/link.mjs`)

States: `idle`, `checking`, `ask`, `closed`, `declined`, `signin`, `failed`. The code stays in memory. The
server decides each answer once. No finding.

### 19.9 Google connection (`modules/connectors/ui/src/google.rs`)

States: `Credentials`, `Redirect`. Section 13 covers the server side. No finding on the
screen.

### 19.10 Launcher service state (`rust-spike/shell/launcher/src/service.rs`)

States: `Unregistered`, `Starting`, `Inactive`, `Failed`. The code reads the state from the operating system
each time and stores nothing. No finding.

## Not audited

- Agent vendor message parsing beyond session start, and the terminal screen code (`rust-spike/agents/src`).
- The TypeScript server's versions of these machines.

## Findings

CONFIRMED means an ignored test in the repository has failed on the described state. SUSPECTED means
the steps come from reading the code only. FIXED means the test now runs with the normal suite.

The proofs fail while their bugs exist. Run the ones that need a database only through
`scripts/run-gate.sh start --gate <gate>`, which makes a throwaway database.

| Findings                                                 | How to run                                                                                                                                   |
| -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| F-04, F-05, F-15-1, F-16-1                               | gate `test:rust-state-machines`                                                                                                              |
| F-10, F-11, F-12                                         | gate `test:rust-state-machines-accounts`                                                                                                     |
| F-14-1                                                   | gate `test:rust-memory` with `MEMORY_SUITE=state_machine_findings_c`                                                                         |
| F-06-1, F-07-2, F-07-5, F-07-9, F-08-1                   | `cargo test --test state_machine_findings -- --ignored` in `rust-spike/app-update`, `rust-spike/backup` and `rust-spike/keystore`            |
| F-06-2                                                   | `cargo test state_machine_findings -- --ignored` in `rust-spike/update-switch`                                                               |
| F-07-1, F-08-2                                           | `cargo test --test state_machine_findings -- --ignored` in `rust-spike/shell/launcher`                                                       |
| F-13                                                     | `cargo test --test execution -- --ignored` in `modules/calendar/src`                                                                         |
| F-14-2                                                   | `cargo test --lib reembed -- --ignored` in `modules/memory/src`                                                                              |
| F-14-3, F-14-4, F-15-3 to F-15-5, F-16-2 to F-16-4, F-18 | `cargo test --test state_machine_findings_c -- --ignored` in `src` of the `people`, `meetings`, `finance`, `meals` and `commitments` modules |
| F-19                                                     | `STATE_MACHINES=1 node --test --test-force-exit modules/meetings/ui/state_machine_findings_c.test.mjs`                                       |

Some proofs set up the starting state by hand. F-10-1 makes the database refuse the password row. F-12-4 and
F-12-5 write the old entries straight into the database. F-14-2 to F-14-4 and F-18 use in-memory stand-ins for the
queue and tables. F-11-1 uses a stand-in agent program behind the real runner.

### Confirmed

| Id     | What goes wrong                                                                                                                                                                                                                        | Steps                                                                                                                                                                                                                                                                                                                                                                         | Code                                                                                         | Test                                                                                                                                 |
| ------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| F-04-1 | A person can never export their data again                                                                                                                                                                                             | The export job has no retry. Moss stops while the row is `pending` or `building`. Nothing settles the row, and each new start returns it                                                                                                                                                                                                                                      | `host-jobs/src/export.rs`, `shell/app/src/data_export.rs`                                    | `export_interrupted_by_a_restart_does_not_block_later_exports`                                                                       |
| F-04-2 | An agent chat import stays `running` after a restart, and new imports are refused                                                                                                                                                      | The import job has no retry and nothing settles the run. Pause then Resume may clear it                                                                                                                                                                                                                                                                                       | `host-jobs/src/agents_import.rs`, `chat-store/src/agents.rs`                                 | `agent_import_interrupted_by_a_restart_does_not_stay_running`                                                                        |
| F-04-3 | Every host job stops until Moss restarts                                                                                                                                                                                               | The host queue holds one Postgres connection and never opens another. The database drops it once                                                                                                                                                                                                                                                                              | `platform/jobs/src/lib.rs` `Queue::connect`                                                  | `host_queue_works_again_after_its_connection_drops`                                                                                  |
| F-04-4 | A heartbeat message is saved but its notice is never sent                                                                                                                                                                              | The beat commits, then the notice fails to queue. The retry returns `NotDue` before it reaches the `Duplicate` branch that queues the notice again                                                                                                                                                                                                                            | `host-jobs/src/heartbeat.rs` `beat`, `beat_inner`                                            | `a_retried_check_in_still_queues_its_notification`                                                                                   |
| F-05-1 | An installed module's jobs stay paused until restart                                                                                                                                                                                   | `remove` or `activate` pauses the jobs, then the catalog write or the journal write fails. The error returns without a resume                                                                                                                                                                                                                                                 | `module-host/src/store.rs`, `activation.rs`                                                  | `failed_removal_resumes_jobs_of_the_still_installed_module`                                                                          |
| F-05-2 | Old module data returns after a committed change                                                                                                                                                                                       | The catalog commit lands but its reply is lost. `complete_change` treats every error as a rollback and restores the snapshot. Deleted data comes back, or new code runs on the old tables                                                                                                                                                                                     | `module-host/src/recovery.rs` `complete_change`                                              | `lost_commit_reply_does_not_roll_back_a_committed_change`                                                                            |
| F-05-3 | A module change leaves another module with a dependency it refuses                                                                                                                                                                     | Update and restore check only what the changed module needs. They never check the modules that need it. Calls to it then fail                                                                                                                                                                                                                                                 | `module-host/src/activation.rs`, `recovery.rs` `restore_snapshot`                            | `restore_keeps_dependent_modules_working`, `update_keeps_dependent_modules_working`                                                  |
| F-06-1 | Every later update check and install fails after one killed check                                                                                                                                                                      | 1. A check creates `update-seen.next`. 2. It is killed before the rename; the launcher kills checks at 90 s. 3. The next save uses `create_new` and gets "File exists". The test writes the leftover file by hand                                                                                                                                                             | `app-update/src/lib.rs:181`                                                                  | `app-update` `a_killed_update_check_does_not_block_the_next_one`                                                                     |
| F-06-2 | A release that failed once can never be installed                                                                                                                                                                                      | 1. `unpack` creates `versions/<version>`. 2. It stops part way, or a later step fails and rolls back. 3. Nothing removes the folder, so the next try says "Update version already exists". The test cuts the package file short                                                                                                                                               | `update-switch/src/download.rs:107`; `main.rs:328`                                           | `update-switch` `a_release_can_be_unpacked_again_after_a_failed_try`                                                                 |
| F-07-1 | A server cannot start after its restore was killed                                                                                                                                                                                     | 1. The restore writes `update-fenced` and `service-stopped`. 2. The worker is killed, so its undo guard never runs. 3. `service::run` returns at `service-stopped`, and Start refuses at the fence. 4. No code reads `restore-*/journal.jsonl`. A kill between the two renames also leaves no server folder in place. The test writes the files of the killed restore by hand | `shell/app/src/backup_restore.rs:379`, `:432`; `shell/launcher/src/service.rs:447`           | `shell/launcher` `a_server_starts_again_after_its_restore_was_killed`                                                                |
| F-07-2 | A backup folder move that was cut off can never be repeated to the same place                                                                                                                                                          | 1. The copy is renamed into place. 2. The process stops before the new folder is saved. 3. The retry returns `app_backup_folder_taken`. The test runs a full move, then puts the old settings file back                                                                                                                                                                       | `backup/src/settings.rs:335`                                                                 | `backup` `a_stopped_backup_folder_move_can_be_repeated`                                                                              |
| F-07-5 | A Docker import that started its server stays "starting" for good                                                                                                                                                                      | 1. `activate` saves `starting`, removes the fence and starts the server. 2. The process stops before `active` is saved. 3. Each retry returns `Activation`. The code asks for the start to be reconciled, but no code does it                                                                                                                                                 | `backup/src/import/activation.rs:105`                                                        | `backup` `a_stopped_import_activation_can_be_finished`                                                                               |
| F-07-9 | A good backup is deleted after a check that never read it                                                                                                                                                                              | 1. The only verified backup is checked while its file cannot be read. 2. `verify_inspecting` clears the verified mark on any error. 3. Retention no longer protects it, and prune deletes it once newer backups fill the daily and weekly places                                                                                                                              | `backup/src/drill.rs:117`; `retention.rs:43`                                                 | `backup` `a_check_that_could_not_run_does_not_cost_the_only_verified_backup`                                                         |
| F-08-1 | Key setup cannot be repeated, and a finished setup can lose its key                                                                                                                                                                    | 1. `prepare` writes the new bundle. 2. The process stops before the key reaches the key store. 3. On a first setup, the retry says setup cannot safely continue. On a second setup, the stored key no longer opens the bundle on disk                                                                                                                                         | `keystore/src/custody.rs` `prepare`                                                          | `keystore` `setup_can_be_retried_after_a_stop_between_bundle_and_key`, `a_stopped_second_setup_leaves_a_bundle_the_stored_key_opens` |
| F-08-2 | A database that exits under a running server stays down                                                                                                                                                                                | 1. The service starts the database, then the server. 2. The database exits. 3. The loop watches the server only, so nothing starts the database until the server exits. The test uses stand-in database and server programs                                                                                                                                                   | `shell/launcher/src/service.rs:492`                                                          | `shell/launcher` `a_database_that_exits_under_a_running_server_is_started_again`                                                     |
| F-10-1 | A new Moss can be left with an owner who has no password, and nobody can get in                                                                                                                                                        | The first person signs up. The owner row commits. Saving the password then fails, or the program stops there. A second sign-up with that email is refused as taken, sign-in has no password to check, and any other sign-up is refused because an owner exists. No screen or command repairs it                                                                               | `safety-core/src/auth.rs` `sign_up`, `bootstrap`, `insert_credential`                        | `a_failed_first_sign_up_leaves_a_way_to_become_the_owner`                                                                            |
| F-10-2 | A sign-up that is cut off blocks its email address                                                                                                                                                                                     | The account row commits first. The browser leaves, or the program stops, before the next step. The clean-up runs only when the next step returns an error. The email is now taken by an account with no password. An admin can only reject it                                                                                                                                 | `safety-core/src/auth.rs` `sign_up`                                                          | `sign_up_cut_off_half_way_can_be_tried_again`                                                                                        |
| F-11-1 | The agent forgets the conversation without telling anyone                                                                                                                                                                              | The agent stops between two messages. Causes are a changed sign-in or model, a shared model grant that ended after 15 idle minutes, or a runner restart. The next message goes to a new, empty agent. The server still thinks the old one is there, so it does not send the history                                                                                           | `shell/app/src/runner_start.rs:127`, `agents/src/runner.rs` `configure`, `agents/src/acp.rs` | `an_agent_restarted_between_messages_still_knows_the_conversation`                                                                   |
| F-11-2 | A model download never ends and never fails                                                                                                                                                                                            | The download address answers 200 with something of the wrong size, such as a sign-in page of a public network. Each full answer counts as progress, so the download starts again at once, for ever. The screen shows "downloading" and the network stays busy                                                                                                                 | `on-device/src/download.rs:198` `fetch_one`                                                  | `a_short_page_instead_of_the_model_ends_the_download`                                                                                |
| F-12-1 | Asking again does nothing after a model was briefly not ready                                                                                                                                                                          | The sort job saves `interrupted`, then the model answers "not ready". The job ends as done. "Model ready" looks only at `no_model`, and Retry is refused for 30 minutes                                                                                                                                                                                                       | `integrations/host/src/jobs.rs` `run`, `run_call`, `integrations/src/sort.rs` `attempt_live` | `a_sort_stopped_by_an_unready_model_runs_again_when_asked`                                                                           |
| F-12-2 | A connection shows the tools of its old address                                                                                                                                                                                        | A refresh of the old address is slow. The person changes the address and refreshes. The new tools are saved, then the slow refresh saves the old ones over them                                                                                                                                                                                                               | `integrations/host/src/routes.rs` `refresh`, `store.rs` `save_discovery`                     | `a_slow_refresh_does_not_replace_the_new_addresss_tools`                                                                             |
| F-12-3 | Tools keep showing "preparing" after a connection is switched back on, until someone refreshes it                                                                                                                                      | The connection is switched off before its prepare job runs, so the job ends as switched off. Switching it on queues nothing. A refresh queues a sort, and the sort queues the preparation                                                                                                                                                                                     | `integrations/host/src/routes.rs` `update`, `prepare_jobs.rs`                                | `switching_a_connection_back_on_prepares_its_tools`                                                                                  |
| F-12-4 | New tools are never sorted on a connection whose tools change a lot                                                                                                                                                                    | Sorts of tools that are gone are never removed. At 1000 saved sorts, a result for a new tool is dropped without a message                                                                                                                                                                                                                                                     | `integrations/src/sortmap.rs:384`                                                            | `sorts_of_tools_that_are_gone_leave_room_for_new_ones`                                                                               |
| F-12-5 | New tools are never prepared on such a connection                                                                                                                                                                                      | Same cause with a limit of 200. The tool fails with "too many tools" although few exist                                                                                                                                                                                                                                                                                       | `integrations/host/src/prepare.rs` `has_room`, `store.rs` `save_prepared_entry`              | `preparations_of_tools_that_are_gone_leave_room_for_new_ones`                                                                        |
| F-13-1 | A calendar day-plan removal can never be completed                                                                                                                                                                                     | The event is deleted, then the call is cut off and the item rolls back to `pending`. Recover finds no event and answers `provenance-mismatch` every time                                                                                                                                                                                                                      | `modules/calendar/src/execution.rs`                                                          | `a_removal_cut_off_after_the_delete_is_recovered`                                                                                    |
| F-13-2 | A calendar item that was applied stays `unknown` for good                                                                                                                                                                              | The draft is saved while a change is applied. The block loses its pending change, the revision update loses the race, and recover answers `block-changed` every time                                                                                                                                                                                                          | `modules/calendar/src/execution.rs` `mirror_applied_block`, `snapshot`                       | `an_item_whose_block_was_mirrored_can_still_be_settled`                                                                              |
| F-14-1 | A fact that was already replaced can be corrected or confirmed again. Correcting it leaves two live answers. Confirming it makes it live while it still names its replacement and an end date.                                         | 1. Correct fact A, which makes B. 2. Correct A again from an old screen, which makes C beside B. Or confirm A.                                                                                                                                                                                                                                                                | `modules/memory/host/src/lifecycle.rs` `correct`, `confirm`                                  | `correcting_a_replaced_fact_leaves_one_live_answer`, `confirming_a_replaced_fact_does_not_make_it_live`                              |
| F-14-2 | A search rebuild can stay `running` for a week without doing anything, unless someone cancels it. The replacement job has the same key as the job that ended, so it is not added until the queue deletes the old job after seven days. | 1. A rebuild runs. 2. The job that starts its next step fails on every try. 3. The 15 minute tick asks again with a key made from the staged count, which has not changed.                                                                                                                                                                                                    | `modules/memory/src/reembed.rs` `retry_missing`                                              | `a_rebuild_is_kicked_again_after_the_first_kick_also_failed`                                                                         |
| F-14-3 | Merging has no check on either person. A person merged into themselves disappears. Merging A into B and then B into A hides both.                                                                                                      | 1. Merge A into B. 2. Merge B into A from an old screen or a repeated chat request.                                                                                                                                                                                                                                                                                           | `modules/people/src/repository_mutations.rs` `merge`                                         | `a_person_cannot_be_merged_into_themselves`, `merging_back_the_other_way_leaves_one_person_visible`                                  |
| F-14-4 | Two people who share a source can never be merged. The move of the links breaks the unique index each time.                                                                                                                            | 1. Two people are both linked to the same email. 2. Merge them.                                                                                                                                                                                                                                                                                                               | same `merge`, index `uq_person_context_links_dedup`                                          | `two_people_who_share_a_source_can_be_merged`                                                                                        |
| F-15-1 | A ring recording can never be retried after its fourth failure                                                                                                                                                                         | `fail` adds one to `attempts` with no limit. The table refuses a value over 3, so the job dies and the row stays `queued`                                                                                                                                                                                                                                                     | `modules/meetings/src/ring_import.rs` `fail`                                                 | `a_voice_recording_can_always_be_retried_after_a_failure`                                                                            |
| F-15-3 | Opening a finished recording more than two hours after it started turns the grant from `complete` to `revoked`, and the screen says "Recording session expired".                                                                       | 1. Record, stop, let the Mac finish. 2. Wait until the grant's two hours are over. 3. Open the meeting.                                                                                                                                                                                                                                                                       | `modules/meetings/src/capture_status.rs` `browser_status`                                    | `a_complete_recording_stays_complete_after_its_grant_expires`                                                                        |
| F-15-4 | A Mac that reconnects while a stopped recording is still finishing revokes it. Its last clips are refused and the automatic summary is skipped as `capture-interrupted`.                                                               | 1. Stop. 2. The Mac app restarts before it reports that it finished. 3. It registers a new connection.                                                                                                                                                                                                                                                                        | `modules/meetings/src/capture_store.rs` `register`, `revoke_open`; `stop_summary.rs` `admit` | `a_reconnecting_mac_does_not_revoke_a_recording_that_was_stopped`                                                                    |
| F-15-5 | Audio is lost without a gap in the recording. The clip's receipt is closed, but the gap is only kept in memory and the refused request never saves it.                                                                                 | 1. A clip fails and may be retried. 2. A minute passes. 3. The next request is refused, for example Pause with an old generation. 4. Its receipt change is saved, the gap is not.                                                                                                                                                                                             | `modules/meetings/src/capture_receipts.rs` `reconcile_expired`; `capture_service.rs` `run`   | `an_expired_clip_leaves_a_gap_even_when_the_request_that_finds_it_is_refused`                                                        |
| F-16-1 | Retry on a waiting meal does nothing                                                                                                                                                                                                   | The estimate job ended without a result. Retry reuses its idempotency key, so the queue ignores the new job until it deletes the old one after seven days                                                                                                                                                                                                                     | `modules/meals/src/log.rs` `queue_estimate`, `reestimate`                                    | `retry_on_a_waiting_meal_queues_a_job_when_the_first_one_ended`                                                                      |
| F-16-2 | A bank stops syncing for good. A run that ended half way leaves its middle page saved, and the provider then refuses that page.                                                                                                        | 1. A sync saves page 1 and stops. 2. The bank's data changes. 3. The next run restarts from the saved middle page 3 times and marks the bank `error`. Every later run does the same. `pagination_start` is saved but never read.                                                                                                                                              | `modules/finance/src/sync.rs` `sync_item`                                                    | `a_bank_change_between_two_runs_restarts_from_the_first_page`                                                                        |
| F-16-3 | A safety check that is waiting is lost when the person asks for swap ideas. The meal stays `pending`.                                                                                                                                  | 1. A meal's safety check is queued. 2. The person asks for swap ideas, which raises the shared generation. 3. The check runs, sees a newer generation and saves nothing.                                                                                                                                                                                                      | `modules/meals/src/swap.rs` `safety_recheck`, `start_meal_job`                               | `a_waiting_safety_check_survives_a_request_for_swap_ideas`                                                                           |
| F-16-4 | Planned meals keep a passed safety check after a new Never serve entry. The screen still says nothing from the list was found.                                                                                                         | 1. Plan a week. 2. Add peanuts to an eater's Never serve list. 3. Open a planned meal with peanuts.                                                                                                                                                                                                                                                                           | `modules/meals/src/kitchen.rs` `update_member`                                               | `a_new_never_serve_entry_reopens_the_check_of_planned_meals`                                                                         |
| F-18-1 | Notes read while the model is down are never searched for promises. The cursor moves past them.                                                                                                                                        | 1. A note changes. 2. The job runs and the model call fails, which counts as a warning. 3. The cursor moves to the start of that run.                                                                                                                                                                                                                                         | `modules/commitments/src/extract.rs` `run`, `from_text`                                      | `notes_read_while_the_model_is_down_are_read_again`                                                                                  |
| F-18-2 | A suggestion stays open after the person has replied. The thread is judged as nothing owed, but its suggestion is not closed.                                                                                                          | 1. Someone asks for something by email. A suggestion appears. 2. The person replies. 3. The thread is judged `no_item`.                                                                                                                                                                                                                                                       | `modules/commitments/src/judge.rs` `run`; `store.rs`                                         | `replying_to_the_thread_closes_its_open_suggestion`                                                                                  |
| F-19-1 | The recording panel shows "Recording" and "The command is unconfirmed" together until another command is sent.                                                                                                                         | 1. Press Start. 2. The server starts, but the reply is lost. 3. The next check reports the recording. Nothing clears the old command.                                                                                                                                                                                                                                         | `modules/meetings/ui/capture.mjs` `send`, `refresh`                                          | `state_machine_findings_c.test.mjs` (F-19-1)                                                                                         |
| F-19-2 | Meeting notes typed during a save are lost when another meeting is opened.                                                                                                                                                             | 1. Type. A save starts. 2. Type more. 3. Open another meeting before the reply. The later text is never sent.                                                                                                                                                                                                                                                                 | `modules/meetings/ui/record.mjs` `saveNotes`, `start`                                        | `state_machine_findings_c.test.mjs` (F-19-2)                                                                                         |

### Suspected

| Id      | What could go wrong                                                                                                                                              | Steps                                                                                                                                                                                                                                                                                       | Code                                                                                                                                            |
| ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| F-03-1  | A queued chat message is never sent                                                                                                                              | Its job gives up after 100 tries 5 seconds apart. A turn may run longer. Moss restarts before that turn ends, so `finish_turn` never picks up the message                                                                                                                                   | `chat_background_jobs.rs`, `runner_data.rs` `finish_turn`                                                                                       |
| F-03-2  | Queued chat messages run out of order                                                                                                                            | The turn ends. The job of the second message claims the free chat before `finish_turn` starts the first                                                                                                                                                                                     | `runner_data.rs` `finish_turn`                                                                                                                  |
| F-03-3  | A chat stays busy until restart                                                                                                                                  | A panic in `run_turn` or `finish_turn` ends the turn thread. No drop guard clears `State.turn`                                                                                                                                                                                              | `runner_start.rs`, `runner_data.rs`                                                                                                             |
| F-03-4  | A finished reply is lost                                                                                                                                         | The save in `finish_turn` fails once. The error is logged, the turn is cleared and the reply is dropped                                                                                                                                                                                     | `runner_data.rs` `finish_turn`                                                                                                                  |
| F-03-5  | A question is saved twice                                                                                                                                        | The question is saved, then `mark_sent` fails and the person sees an error. Their retry saves it again                                                                                                                                                                                      | `runner_start.rs` `start_turn`                                                                                                                  |
| F-03-6  | An old "running" marker stays in a saved chat                                                                                                                    | Moss restarts while another saved chat is current. Only the current thread is settled                                                                                                                                                                                                       | `chat_saved.rs` `reconcile_restarted_jobs`                                                                                                      |
| F-04-5  | The chat search index misses a turn                                                                                                                              | The job names a message but reads the latest two. A new question before the job runs changes the pair                                                                                                                                                                                       | `host-jobs/src/model_jobs.rs` `embed_turn`                                                                                                      |
| F-05-4  | An approved module install stays unfinished for good, and its install request cannot be approved or declined                                                     | Moss restarts during the install. `resume_pending` and `operation` resume only removals and restores. `cancel` refuses installs. Approve and decline both answer 409 for the request. A direct install can be reviewed again                                                                | `shell/app/src/module_lifecycle.rs` `resume_pending`, `cancel`, `module_install_requests.rs` `approve`                                          |
| F-06-3  | A finished update whose first start is slow is reported as failed                                                                                                | 1. The update records activation. 2. The new server takes more than 210 s to be ready, so `launch_consumers` errors. 3. Recovery returns `Activated`, whose code is `app_update_recovery_needed`. 4. The owner is told recovery is needed although the new version is selected              | `update-switch/src/main.rs:181`, `:221`; `recovery.rs:18`                                                                                       |
| F-06-4  | A server that was down, but not stopped by its owner, no longer starts at sign-in after an update                                                                | 1. The server is not running and has no `service-stopped`, so `resume` is false. 2. `fence_instance` writes `service-stopped`. 3. The branch for `resume` false removes `update-fenced` only. 4. `service::run` sees `service-stopped` and returns                                          | `update-switch/src/main.rs:93`, `:375`; `recovery.rs:77`                                                                                        |
| F-06-5  | An install that finds another update running says recovery is needed instead of busy                                                                             | 1. A check holds `update.lock`. 2. `apply` cannot take the lock. 3. `main` maps the unknown text to `app_update_recovery_needed`; only `check` uses `app_update_busy`                                                                                                                       | `update-switch/src/main.rs:243`, `:419`, `:490`                                                                                                 |
| F-06-6  | Disk use grows with each update                                                                                                                                  | 1. An update pins its snapshot. 2. It keeps the old data in `retained`. 3. The updater never unpins the snapshot or removes the retained copy                                                                                                                                               | `update-switch/src/generation.rs:42`, `:109`; `backup/src/drill.rs:148`                                                                         |
| F-07-3  | A cut-off backup leaves files that are never listed or removed                                                                                                   | 1. `capture` writes `<id>.partial` or renames the archive. 2. The process is killed before the ledger row is added. 3. `prune` walks ledger rows only                                                                                                                                       | `backup/src/capture.rs:117`; `ledger.rs:157`                                                                                                    |
| F-07-4  | A full backup is taken every hour                                                                                                                                | 1. The daily capture succeeds. 2. `prune` fails, for example on an archive it cannot delete. 3. `problem` is set, so `last_day` is not. 4. The next hour is a new attempt and captures again                                                                                                | `shell/app/src/backups.rs:552` to `:576`                                                                                                        |
| F-07-6  | A released or restarted old Docker copy cannot be resumed after a cut-off                                                                                        | 1. `release` or `start_again` starts the old database. 2. The process is killed. 3. The next run calls `check_fence`, which refuses because a container runs. `reconcile::prepare` has the same order                                                                                       | `backup/src/rollback.rs:291`, `:355`; `reconcile.rs:335`                                                                                        |
| F-07-7  | A restore to a new folder, or an import, cannot reuse its name after a cut-off                                                                                   | 1. The key is saved in the OS key store. 2. The process is killed before the folder is renamed into place. 3. The retry finds a key for that name and refuses                                                                                                                               | `backup/src/restore.rs:248`; `import/mod.rs:515`                                                                                                |
| F-07-8  | A finished restore is reported as damaged                                                                                                                        | 1. The data is switched and the fence removed. 2. The server takes more than 210 s to be ready. 3. The failure code saved is the damaged-backup one                                                                                                                                         | `shell/app/src/backup_restore.rs:440` onwards                                                                                                   |
| F-08-3  | The service starts a server against a database that is not ready                                                                                                 | 1. A supervisor is starting, migrating or stopping. 2. `moss-db status` gives its process number. 3. `ensure_database_inner` returns success without waiting for `ready`                                                                                                                    | `shell/launcher/src/database.rs:75`                                                                                                             |
| F-09-2  | Nobody can reach the server until it restarts                                                                                                                    | 1. A sharing change closes every socket. 2. The rebind fails. 3. The rebind back fails too, for example because another program took the port. 4. No socket is left to receive a retry                                                                                                      | `network/src/tls.rs:281` to `:306`                                                                                                              |
| F-09-3  | Sharing reads as on but devices cannot connect                                                                                                                   | 1. The firewall record is confirmed and not paused. 2. The owner removes the rule by hand. 3. Sharing is turned on; `open` trusts the record and does not check the live rule                                                                                                               | `network/src/firewall.rs` `open`                                                                                                                |
| F-09-4  | A device is told its link is closed just as it is approved                                                                                                       | 1. A poll's UPDATE finds the attempt `pending`. 2. The owner approves it. 3. `explain` reads `approved`, which falls into the unknown arm, so the device gets 404                                                                                                                           | `modules/meetings/host/src/pairing.rs:243`, `:357`                                                                                              |
| F-09-5  | A server does not start after its keys are moved while it runs                                                                                                   | 1. A server runs with `credentials.json` named in its memory copy of the config. 2. `moss-server migrate-keys` points `network.json` at the bundle and deletes the file. 3. A sharing change in the running server writes the old config back. 4. The next start looks for the deleted file | `shell/app/src/main.rs:311`; `network/src/web.rs:743`                                                                                           |
| F-09-6  | A saved "sharing on" choice is lost                                                                                                                              | 1. A paused firewall makes the start keep sharing off in memory while the file says on. 2. Resume fails at the socket switch. 3. The undo saves the memory value, off                                                                                                                       | `network/src/web.rs:771`                                                                                                                        |
| F-10-3  | A sign-in code is marked as sent but never sent                                                                                                                  | `submitted` is set and the code is typed. The request drops in the 400 ms before Enter. Every new try gets 409 until cancel or 10 minutes pass                                                                                                                                              | `shell/app/src/agent_signin.rs` `submit`                                                                                                        |
| F-10-4  | A finished Claude sign-in is lost                                                                                                                                | The token is read and the screen text cleared. The request drops while the token is being saved. The flow then ends without a login and the person starts over                                                                                                                              | `shell/app/src/agent_signin.rs`                                                                                                                 |
| F-10-5  | A sign-in is refused although none is open                                                                                                                       | Finished sign-ins stay in the list for 10 minutes and count toward the limit of 8                                                                                                                                                                                                           | `shell/app/src/agent_signin.rs:416`                                                                                                             |
| F-10-6  | The shared Codex login stops working                                                                                                                             | Two running copies hold the same refresh token. Both refresh at once. The vendor accepts one and may cancel the other                                                                                                                                                                       | `shell/app/src/codex_shared.rs`                                                                                                                 |
| F-10-7  | A person gets two rows for one provider                                                                                                                          | Two first sign-ins for the same agent finish together. Each finds no row to lock and adds one                                                                                                                                                                                               | `shell/app/src/agent_signin.rs` `persist`                                                                                                       |
| F-11-3  | A new message loses its agent                                                                                                                                    | The person stops a turn and sends again at once. The old socket's clean-up runs `stop` without the turn lock, after the new turn took it                                                                                                                                                    | `agents/src/bin/moss-runner.rs`, `agents/src/runner.rs` `stop`                                                                                  |
| F-11-5  | A model shows "downloading" until restart                                                                                                                        | The download thread panics. Nothing sets the phase back                                                                                                                                                                                                                                     | `on-device/src/lib.rs:180`                                                                                                                      |
| F-11-6  | The task service stays disconnected after a start                                                                                                                | The database refuses the one link lookup at start. Nothing looks again                                                                                                                                                                                                                      | `shell/app/src/agents_backend.rs` `connect_on_startup`                                                                                          |
| F-11-7  | The old link's connection replaces the new one                                                                                                                   | The retry loop reads the owner and starts to connect. A new link is made meanwhile. The retry then installs its own connection without a second check                                                                                                                                       | `shell/app/src/agents_backend.rs` `connect_on_startup`                                                                                          |
| F-12-7  | A slow job undoes a newer sort                                                                                                                                   | A job runs past 30 minutes. A retry sorts the tool. The first job then fails and saves its failure over the good sort. "Send without asking" is lost                                                                                                                                        | `integrations/host/src/jobs.rs`, `integrations/src/sortmap.rs`                                                                                  |
| F-12-8  | Tools stay unsorted after the key store is set up                                                                                                                | The job finds that saved sign-ins cannot be opened yet and ends as done. Nothing queues it again                                                                                                                                                                                            | `integrations/host/src/jobs.rs`, `prepare_jobs.rs` `CredentialsPaused`                                                                          |
| F-12-9  | A connection keeps the old address's tools and error                                                                                                             | Changing the address or the sign-in fetches nothing. The old tools stay offered, and are called at the new address, until a refresh                                                                                                                                                         | `integrations/host/src/routes.rs` `update`                                                                                                      |
| F-12-10 | A preparation stopped by an unready model cannot be tried again for 30 minutes                                                                                   | Same shape as F-12-1, in the prepare job                                                                                                                                                                                                                                                    | `integrations/host/src/prepare_jobs.rs` `run`                                                                                                   |
| F-13-3  | An email refresh blocks later ones                                                                                                                               | The refresh job starts before the row is marked `dispatched`, so the mark is skipped. The job then dies for good. The sweep settles only `dispatched` rows                                                                                                                                  | `modules/connectors/host/src/refresh.rs` `sweep`                                                                                                |
| F-13-4  | A sync shows the result of an older run                                                                                                                          | A run is taken over after 840 seconds. The first run then finishes and overwrites the status. No run token is compared                                                                                                                                                                      | `google_sync.rs`, `imap_sync.rs`                                                                                                                |
| F-14-5  | Accepting the same person suggestion twice adds the alias twice.                                                                                                 | 1. Accept. 2. Accept again from an old screen or a repeated request. The state is not checked.                                                                                                                                                                                              | `modules/people/src/review.rs` `accept_candidate`                                                                                               |
| F-15-2  | A ring recording stays `queued` or `transcribing`                                                                                                                | Every retry of its job ends with a host error, so `fail` never runs. Retry is refused                                                                                                                                                                                                       | `modules/meetings/src/ring_import.rs`                                                                                                           |
| F-15-6  | A ring recording for a meeting that failed with "may retry" can never be retried.                                                                                | 1. The model is down during import. 2. State is `failed`, `retryable` true. 3. Retry only finds voice recordings, and a new upload of the same recording returns the old row.                                                                                                               | `modules/meetings/src/ring_voice_routes.rs` `retry`, `voice_rows`; `ring_upload.rs` `reserve`                                                   |
| F-15-7  | The clean-up of an unfinished upload can delete a recording that was just finished.                                                                              | 1. The clean-up job reads `ready` false. 2. Finalize, which started before the limit, commits `ready` true. 3. The job deletes files, import and meeting. The job takes no lock.                                                                                                            | `modules/meetings/src/ring_import.rs` `abandoned`                                                                                               |
| F-15-8  | One screen text that Memory always refuses blocks indexing of every later one. The job returns an error, which also rolls back the marks of the texts before it. | 1. Memory refuses the oldest unindexed text. 2. Each run starts with it and fails.                                                                                                                                                                                                          | `modules/backtrack/src/index.rs` `run`                                                                                                          |
| F-15-9  | A recording that ends at the two-hour limit, or because the Mac went away, gets no automatic summary, although its transcript is there.                          | The check job revokes the grant and never plans a summary.                                                                                                                                                                                                                                  | `modules/meetings/src/capture_maintenance.rs` `step`                                                                                            |
| F-16-5  | A planned day can wait for good, and the page has no Retry for it.                                                                                               | 1. One day is one job call with several model calls and a 30 second limit. 2. All tries run over. Each one undoes the meals it finished. 3. The day stays `pending`. Chat can still restart it.                                                                                             | `modules/meals/src/plans.rs`, `estimate.rs`, `store.rs` `finish_day`                                                                            |
| F-16-6  | A safety check whose model call fails on every try leaves the meal `pending` for good.                                                                           | No later job looks for old `pending` checks.                                                                                                                                                                                                                                                | `modules/meals/src/swap.rs` `safety_recheck`                                                                                                    |
| F-16-7  | One transaction the code cannot read puts the bank in `error` on every run.                                                                                      | The page fails as a whole and its cursor does not move.                                                                                                                                                                                                                                     | `modules/finance/src/sync.rs` `sync_item`                                                                                                       |
| F-16-8  | A finished bank sign-in can be undone and tried again until its session ends.                                                                                    | The first sync runs inside the call that saves the connection. A database failure or the 30 second limit there undoes both.                                                                                                                                                                 | `modules/finance/src/connect.rs`                                                                                                                |
| F-17-1  | Adding a news source can fail while a refresh runs, although the code says a refresh never fails the write.                                                      | 1. The refresh job locks the state row and keeps it through web and model calls. 2. The person adds a source, which waits for that row. 3. The wait passes the call limit and the new source is undone.                                                                                     | `modules/news/src/refresh.rs` `run`, `request`, `bump`                                                                                          |
| F-17-2  | A person who follows many sports sources always sees some marked as failing.                                                                                     | One refresh makes at most 30 requests. The rest are saved as `failing` with `request_budget_exceeded`.                                                                                                                                                                                      | `modules/sports/src`, `MAX_REQUESTS`                                                                                                            |
| F-18-3  | An archived goal can stay in Memory.                                                                                                                             | 1. The copy job fails on every try. 2. Nothing queues it again until the goal is saved.                                                                                                                                                                                                     | `modules/goals/src/sync.rs`                                                                                                                     |
| F-18-4  | Opening a finished repeating task again leaves two live copies.                                                                                                  | 1. Finish it, which makes the next one. 2. Set the finished one back to `todo`.                                                                                                                                                                                                             | `modules/tasks/src/tasks.rs` `generate_next`; `roll_forward.rs`                                                                                 |
| F-19-3  | An agent's messages can show under another agent's name, and the next message goes to the other agent.                                                           | 1. Send to agent A. 2. Choose agent B before the reply. 3. The reply loads A's thread with a new poll number. If the send fails, A's text lands in B's message box.                                                                                                                         | `rust-spike/shell/ui/src/agent_chat.rs` `send`                                                                                                  |
| F-19-4  | One failed status check ends the watch while the work goes on.                                                                                                   | The email refresh says it failed. The agent sign-in offers Try again, which starts a new sign-in and wastes the approved code. The Herdr move stays on "running". The briefing says it failed.                                                                                              | `email_refresh.rs` `poll`, `agent_signin.rs` `poll`, `move_from_herdr.rs` `schedule_import_poll`, `modules/briefings/ui/briefing.mjs` `openRun` |
| F-19-5  | Changing the briefing kind quickly can show the wrong briefing.                                                                                                  | 1. A run is being fetched. 2. Choose another kind. 3. The old reply sets the detail, and a pending one polls with the new kind's id.                                                                                                                                                        | `modules/briefings/ui/briefing.mjs` `openRun`                                                                                                   |
| F-19-6  | The chat drawer can jump back to an old conversation. A message whose reply was lost can be sent twice.                                                          | 1. Open the drawer on a slow line and choose a conversation. The first load then replaces it. 2. For the second case, the server took the message but the screen says it did not send and puts the text back.                                                                               | `rust-spike/shell/ui/src/chat.rs`                                                                                                               |

### Fixed

| Id     | What went wrong                                                                 | Fix                                                                                                   | Files                                                                                                           | Tests                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ------ | ------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| F-01-1 | A module job ran before the rows it needs were saved, and its work was lost     | The job is saved in the transaction of the call                                                       | `module-host/src/jobs.rs`, `transactional_database.rs`                                                          | `a_meal_gets_its_estimate_when_the_worker_starts_before_the_save_ends` (gate `test:rust-meals`), `a_retried_recording_is_transcribed_when_the_worker_starts_before_the_save_ends` (gate `test:rust-meetings`)                                                                                                                                                                                                               |
| F-01-2 | A module job cut off by an update never ran again                               | A version change also rebinds `running` rows                                                          | `module-host/src/jobs.rs` `reconcile`                                                                           | `a_job_cut_off_by_an_update_runs_on_the_new_version` (gate `test:rust-module-host-database`)                                                                                                                                                                                                                                                                                                                                |
| F-01-3 | A deferred job was lost when Moss stopped or the queue refused after the commit | The job is saved in the transaction of the call                                                       | `module-host/src/jobs.rs`, `application_extended.rs`                                                            | `a_deferred_job_commits_with_its_rows_even_when_the_producer_connection_is_broken` (gate `test:rust-module-host-database`)                                                                                                                                                                                                                                                                                                  |
| F-12-6 | Tools were never sorted or prepared after a refused or interrupted job          | The job is saved with the change and retries. Start-up queues a sort for connections that lost theirs | `integrations/host/src/routes.rs`, `jobs.rs`, `prepare_jobs.rs`, `manifest.rs`, `shell/app/src/integrations.rs` | `connection_changes_commit_sort_and_prepare_jobs_in_the_same_transaction`, `an_interrupted_sort_job_runs_again_and_sorts_its_tools`, `an_interrupted_model_ready_sort_runs_again_and_sorts_its_tools` and `an_interrupted_model_ready_preparation_runs_again` (gate `test:rust-integrations`). `the_start_sweep_queues_a_sort_for_a_connection_that_lost_its_job` covers the sweep, and no test covers the call at start-up |
