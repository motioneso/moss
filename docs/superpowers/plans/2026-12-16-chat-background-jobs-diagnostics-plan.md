# F124: Moss chat step 4, background jobs and read-only diagnostics - plan

Tracking: Herdr task JS-692.
Spec: `docs/superpowers/specs/2026-12-16-moss-chat-like-claude-code-design.md` (3.1 option 6, 3.3 wave two, 3.6 step 4; Ben's 2026-12-16 rulings 1a no shell and 3a no time cap with stop button and warning).
Mockups: `docs/superpowers/specs/mockups/moss-chat-like-claude-code/2-job-card.html`, `chat.html`, `mockups.css`.
Related prior work: `docs/superpowers/specs/2026-11-03-moss-runs-itself-design.md` (piece 1), `docs/superpowers/specs/2026-10-29-chat-mid-turn-steering-design.md`, and Steps 1–3 already merged on `main`.

## Today

- `RunnerShellData` (`rust-spike/shell/app/src/runner_data.rs`) runs one turn per account on a background thread holding the runner socket. It enforces a hard 15-minute `TURN_LIMIT` (300s idle) and returns `409 Conflict` (`ChatError::Busy`) if a second message arrives while a turn runs.
- `ChatDrawer` (`rust-spike/shell/ui/src/chat.rs`) already shows live steps, streamed text, approval cards, and a Stop button (`POST /api/chat/stop`). However, its `Effect` only loads `/api/chat/thread` when `thread` is `None`, so closing and reopening the drawer can miss updates or fail to resume polling.
- `moss_queue.jobs` (`rust-spike/platform/jobs/`) already enforces metadata-only payloads via `ParamSchema` (`Uuid`, `Int`, `Enum`, `Boolean` — no free text) and `FORCE ROW LEVEL SECURITY` (`job_actor` policy on `actor_user_id` for `jarvis_app_runtime`).
- Rust Moss already migrates and owns `app.jarvis_error_log`, `app.jarvis_action_audit_log`, `app.moss_model_activity_log`, `app.connector_accounts` (with sync health columns from `0099` and `0215`), `app.preferences` (Outlook health), and `app.diagnostic_log_records` + `app.read_diagnostic_log` (`0357`/`0358`), as well as `app.notifications` and `chat_jobs::notify`. None of these are exposed as read-only chat diagnostic tools in Rust yet.

## Design forks (ranked)

### 1. Where a promoted turn executes vs. what `moss_queue.jobs` carries

1. **Recommended:** Keep the active turn running on `RunnerShellData`'s per-account thread (already decoupled from HTTP requests and drawer lifecycle, holding the live runner socket for streaming steps and interactive approvals). Use `moss_queue.jobs` for durable metadata-only lifecycle jobs:
   - `chat.job-notify` — enqueued when a promoted background job finishes, stops/fails, or raises an approval card; payload carries IDs + fixed enum only (`actorUserId`, `kind`, `threadId`, `turnId`, `noticeKind` in `["finished", "stopped", "failed", "approval_needed"]`). Worker opens `DataContext`, saves an in-app notification in `app.notifications` (using `chat_jobs::notify`), and queues push delivery.
   - `chat.queued-turn` — enqueued when the user chooses **Queue for next** while a job is running; payload carries IDs only (`actorUserId`, `kind`, `threadId`, `messageId`). Worker loads the pending message via `DataContext` and starts it when the account is free.
   - Job card state (title, promoted status, elapsed/started time, warnings, summary, steps) lives on `OpenTurn` while running and persists into `chat_messages.tool_metadata->'job'` on finish/stop so the card survives drawer close and full page reloads.
2. **Alternative (rejected):** Move the runner socket loop itself into a `moss_host_jobs` worker job. Rejected because a turn is already mid-flight with open approvals and live streaming when it crosses the promotion threshold; migrating an open Unix socket across processes adds complexity and hurts interactive approval latency.

### 2. How "steer the running job" works across Claude, Codex, and OpenCode

1. **Recommended:** Server-side **cancel-and-continue** (`POST /api/chat/steer`) as the uniform path across all three agent kinds: cleanly stops the running turn (voiding pending approvals and recording steps completed so far), saves the steering message in the same conversation, and immediately starts a continuation turn in that conversation with the steering instruction and prior context so work already done stands. Works identically for Claude, Codex, and OpenCode with no protocol-specific mid-turn stdin races.
2. **Alternative (deferred):** Native mid-turn protocol injection (`_session/steering`, `turn/steer`) in `moss-runner` + all 3 drivers with cancel-and-continue fallback. Requires per-CLI kill-gate verification and is tracked by its own 5-slice spec (`2026-10-29-chat-mid-turn-steering-design.md`).

### 3. Read-only diagnostics tool shape and privacy boundary

1. **Recommended:** Three focused read-only server tools on `_moss` (offered to every agent kind via `chat_tools.rs`):
   - `app_readJobHistory`: reads the asking person's own recent runs and per-queue summaries from `moss_queue.jobs` through `DataContext` (RLS `job_actor`). Projects only metadata columns (`queue`, `state`, `attempts`, `failure_code`, `run_at`, `finished_at`, `lease_until`, `payload->>'kind'`), never raw payload blobs.
   - `app_readRecentErrors`: reads the asking person's own recent errors from `app.jarvis_error_log` plus own failed rows from `app.jarvis_action_audit_log` through `DataContext` (all owner-only RLS; `app.moss_model_activity_log` is intentionally excluded because it is admin-wide with no `owner_user_id` column). Every string passes `safety_core::redact::redact_text` / `redact_json` and fixed size caps (default 10, max 20 rows, <= 16 KB total). Never returns raw log lines or another person's rows (even for admins).
   - `app_readConnectionHealth`: reads the asking person's own rows from `app.connector_accounts` (owner-only RLS, never selecting `encrypted_secret` or raw `last_sync_error` text) and Outlook browser health from `app.preferences` (owner-only RLS), mapping sync state to Piece 1's fixed status/error labels (`packages/connectors/src/connection-diagnostics.ts`).
2. **Alternative:** One combined `app_readDiagnostics` tool that also queries `app.read_diagnostic_log` for admins. Less aligned with the JS-692 requirement ("Owner-only, with RLS applying. Never return secrets, tokens or raw logs with private content"), since `app.read_diagnostic_log` is admin-gated and includes other accounts' rows as metadata-only.

### 4. Costly-job warning signal (provider-agnostic)

1. **Recommended:** Emit mid-turn `AgentEvent::Usage { input_tokens, output_tokens }` from `claude.rs` (`stream_event` usage) and `codex.rs` (`thread/tokenUsage/updated`), with a character-based estimate fallback (`chars / 4`) for OpenCode/ACP. Warn on both long duration (default 2 hours) and high estimated usage/cost (default ~500k tokens / ~$5 estimated model time), both configurable in `Limits` so tests and live proof can exercise them cleanly. Clicking **Keep going** (`POST /api/chat/job/keep-going`) acknowledges the current warning and advances the next checkpoint without stopping the job.
2. **Alternative (rejected):** Duration warning only. Rejected because agreed mockup `2-job-card.html` explicitly specifies both long-running and costly warning states.

### 5. Queued message storage

1. **Recommended:** Store a queued user message in `app.chat_messages` with `status = 'pending'` and `tool_metadata = {"queued": true}` (reusing the existing `chat_message_status` enum and owner-only RLS; zero new SQL migration). Filter pending-queued rows out of `chat-store::messages()`, replay, and recall, and expose them via a dedicated `queued_messages` query; promote to `stored` when dispatched or delete on discard.
2. **Alternative:** New `app.chat_queued_messages` table migration. Unnecessary schema churn when `app.chat_messages` already has `status = 'pending'` and owner-only RLS.

## Proposed two slices

This work naturally splits into two clean slices. Both can land in one PR (Slice 1 commit, then Slice 2 commit) or as two consecutive PRs if you prefer smaller reviews — please confirm which you want.

### Slice 1 — Background jobs, job card UI, notifications, and queue-or-steer

1. **No hard time cap (`runner_data.rs`, `agents/src/{claude,codex,acp}.rs`):**
   - Make `Limits.turn: Option<Duration>` default to `None` (no time limit). Keep idle stall detection only when no tool call is in flight and no approval is waiting; allow drivers to stay alive while tools run.
   - Add configurable thresholds to `Limits`: `job_promote_after` (default 2 min), `long_job_warn_after` (default 2 h), `costly_job_warn_tokens` (default 500k tokens), plus an optional debug/env override for live proof.
   - Emit mid-turn usage updates (`AgentEvent::Usage`) across runner IPC so cost warnings work across agents.
2. **Job promotion, warnings, stop, and persistence (`moss_shell_contract`, `runner_data.rs`, `chat_saved.rs`, `chat-store`):**
   - Add `ChatJob` (`id`, `title`, `state`: `running | stopped | done | failed`, `elapsed_secs`, `steps_done`, `current_step`, `warning`: `Option<JobWarning>`, `summary`) and `QueuedMessage` (`id`, `text`) to `ChatThread` and `ChatMessage`.
   - Promote any running turn past `job_promote_after` into a `ChatJob` with a plain-word title derived from the user's ask.
   - `POST /api/chat/job/keep-going` dismisses the active warning and advances the next warning checkpoint.
   - `POST /api/chat/stop` ends the job, voids/declines every pending approval card for that turn, saves the stopped `ChatJob` card with completed steps, and enqueues no finish notification.
   - Persist running job markers (`bootId`, title, steps) and completed/stopped `ChatJob` metadata in `chat_messages.tool_metadata` so the card stays in the thread after drawer close and reload. If the server restarts while a job is running (stale `bootId` with no matching reply), opening/reading the thread settles the job card immediately as `"Stopped: Moss restarted"` instead of spinning forever.
3. **Metadata-only queue jobs & notifications (`rust-spike/host-jobs/`, `rust-spike/shell/app/`):**
   - Register `chat.job-notify` and `chat.queued-turn` in `host-jobs::KINDS` with strict `Param::Uuid` / `Param::Enum` schemas (IDs only — never prompt text, tool output, private content, or secrets).
   - Enqueue `chat.job-notify` when a promoted job finishes/fails or raises an approval card; worker writes an owner-only notification to `app.notifications` via `chat_jobs::notify` and queues push delivery.
   - Enqueue `chat.queued-turn` when the user queues a follow-up while a job is running; wake it when the running job ends so it runs automatically (one running job per account).
4. **Queue vs. steer in composer & routes (`shell_routes.rs`, `route_catalog_shell.rs`, `chat.rs`, `shell-extra.css`, `icons.rs`):**
   - Add `POST /api/chat/queue`, `DELETE /api/chat/queue/{id}`, `POST /api/chat/steer`, and `POST /api/chat/job/keep-going`; classify all four as `Blocked(InternalTransport)` in `route_catalog_shell.rs`.
   - Fix `ChatDrawer` in `chat.rs` so reopening the drawer always refreshes `/api/chat/thread` and resumes polling while `running == true`.
   - Implement the job card UI matching `2-job-card.html` and `mockups.css` tokens (`chatd-job*`, `ALERT` and `STOP` icons) and an inline "Steer running job / Queue for next" prompt when sending while a turn/job runs, plus a queued-message chip with Discard.

### Slice 2 — Read-only diagnostics, instructions, app map, release note, and proof

1. **Read-only diagnostic tools (`rust-spike/shell/app/src/chat_diagnostics.rs`, `chat_tools.rs`):**
   - Implement `app_readJobHistory`, `app_readRecentErrors`, and `app_readConnectionHealth` under `DataContext` (owner-only RLS), reusing Piece 1's schemas, fixed error labels, row caps, 16 KB output cap, and `safety_core::redact` cleaning.
   - Wire into `chat_tools::InstalledTools` for all agent kinds and reserve wire names against module collision.
   - Update `chat_instructions.rs` to mention the diagnostic tools so Moss inspects job history, recent errors, and connection health before answering why something failed.
2. **App map & release note:**
   - Update `packages/shared/src/app-map-rust-chat.ts` with `rust-chat-background-jobs` and `rust-chat-diagnostics` entries (and remediations); run `tests/unit/app-map-integrity.test.ts`.
   - Add PR release note (`Added`): "Long Moss chats now keep working in the background as a job card with a stop button and alerts, and Moss can check your own job history, recent errors, and connection health when you ask why something broke."

## Verification plan

- **Unit & DB integration tests:**
  1. Job survives drawer close (turn continues after client disconnects/re-polls; `ChatDrawer` refresh-on-reopen check).
  2. Stop ends the job, marks the job card `Stopped`, and voids/declines every pending approval for that turn.
  3. Queue payloads (`chat.job-notify`, `chat.queued-turn`) hold IDs/enums only — negative control test explicitly observed failing when payload schema/key guard is removed.
  4. Diagnostics (`app_readJobHistory`, `app_readRecentErrors`, `app_readConnectionHealth`) never return another user's rows (even when called by an instance admin) and never leak secrets/tokens/raw private logs — negative control observed failing if RLS/owner scoping or secret redaction is removed.
  5. Queue-vs-steer behavior: one running job per account; queuing stores pending text outside the queue payload and runs next; steering cleanly stops and continues; long/costly warnings appear and **Keep going** dismisses without stopping.
- **Live proof (throwaway Moss instance on a `devports` port, scratch under the work folder, deleted at the end):**
  - Real browser (`herdr-browser`) screenshots of: running job card (including after closing and reopening the drawer), long/costly warning + Keep going, queue-vs-steer prompt, stopped job card clearing approvals, notification on completion/approval, and a real chat turn using the read-only diagnostics tools.
- **Scope guardrails:** Do not touch Settings UI code (JS-691), never touch port 1533 or the live dev database, and keep all committed files free of local paths, hostnames, or personal data.
