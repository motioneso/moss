# Moss Agent Harness Stage 1 (P5–P7) Amendment: Suggested Tasks, Board Polish, and One-Voice Main Chat

- **Status:** **Draft amendment for Ben's approval.** No product code is written here.
- **Task:** JS-743
- **Date:** 2026-12-21
- **Repo:** `~/Jarv1s` (verified against `main` at `b5125a4ac`)
- **Amends:**
  - `docs/superpowers/specs/2026-12-18-moss-harness-stage1-spec.md` (§6.1–6.2, §7.1–7.2, §7.4, §8, §9)
  - `docs/superpowers/plans/2026-12-18-moss-harness-stage1-plan.md` (P5–P7, queued as `JS-756`–`JS-758`)
- **Aligns with:**
  - `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design.md` and its approved mockups (`docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design/index.html`)
  - `docs/superpowers/plans/2026-12-21-moss-daily-work-cutover-plan.md` (Phase A steps A0/A4 and Phase C)
  - 2026-12-20 Claude Duet capabilities survey (coordinator notes)
- **Scope:** Design amendment only, covering Rust Moss (`rust-spike/`), `packages/chat/sql`, `packages/shared/src/app-map-rust-agents.ts`, `packages/shared/src/app-map-rust-chat.ts`, and verification gates. No changes to herdr core or its service.

Every security or runtime claim carries a verification mark: **read in code** (verified in `~/Jarv1s` on 2026-12-21), **stated** (documented in a spec or external note), **searched, not found** (confirmed absent in `rust-spike/`), **assumed**, or **proposed**.

---

## 1. Ask & Scope

Stage 1 P1–P4 are merged on `main` (**read in code**): the `AgentBackend` seam, herdr adapter, owner-only SQL tables (`0374`, `0375`), server backend holder, live chat keeper, and history/notes importer all exist. P5–P7 (`JS-756` drawer/chat, `JS-757` `/agents` board/pages, `JS-758` memory/search) have not shipped yet (`agents_drawer.rs`, `agent_chat.rs`, and `agents_pages.rs` do not exist in `rust-spike/shell/ui/src/` today — **searched, not found**).

The 2026-12-20 Claude Duet capabilities survey highlighted three high-leverage patterns that fit Moss's P5–P7 surface without expanding Stage 1 into a full coordinator or backend rewrite:

1. **Agent-suggested tasks on the shared board** that the user can **Add** or **Dismiss** with one click.
2. **Clear task states, summaries, and linked resources** on board cards and in a task detail view, grounded strictly in live backend data.
3. **One-voice orchestration cues in Main chat** that hide multi-agent plumbing (`p:` keys, `/worker` suffixes, pane jargon) behind a single assistant voice while keeping direct per-space inspection one click away.

### Explicitly out of scope for this amendment

- Silent dispatch from Main chat to coordinators (`agents_dispatchToSpace`), deterministic dispatch ledgers (`app.coordinator_dispatches`), and rationed proactive check-in jobs (`agents.coordinator-relay`) — these belong to Stage 2B / Phase C (`docs/superpowers/plans/2026-12-21-moss-daily-work-cutover-plan.md` §4).
- New `AgentBackend` v2 write actions (`task_add`, `task_mutate`, `stop`, `delete`, artifact recipe rendering) and SSE streams — these belong to Stage 2A-1 / Phase B1.
- Approved Devices (`Talk` access level) — Stage 2A-2 / Phase B2 closes Stage 1's Orders exception (§7.6).
- Any change to herdr core, herdr's local service, or the personal `Tasks` module.

---

## 2. Design Delta (Three Additions to P5–P7)

### 2.1 Agent-Suggested Tasks (Shared Board Add / Dismiss)

A user-and-agent board works best when agents can propose next work without silently mutating the queue. Moss already uses a suggested-item Add/Dismiss pattern on Today for morning-briefing follow-ups (`packages/shared/src/app-map-core.ts:95`, **read in code**). This amendment brings the same deterministic hand-off to `/agents`.

- **Storage (`packages/chat/sql/<next>_agent_suggested_tasks.sql`):**
  New owner-only table `app.agent_suggested_tasks` (**proposed**):

  ```sql
  CREATE TABLE app.agent_suggested_tasks (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
    space_id text NOT NULL,
    title text NOT NULL CHECK (char_length(btrim(title)) BETWEEN 1 AND 200),
    summary text NOT NULL DEFAULT '' CHECK (char_length(summary) <= 2000),
    resources_json jsonb NOT NULL DEFAULT '[]'::jsonb,
    suggested_by text NOT NULL CHECK (suggested_by IN ('moss', 'coordinator', 'user')),
    source_thread_id uuid REFERENCES app.chat_threads(id) ON DELETE SET NULL,
    from_outside_content boolean NOT NULL DEFAULT false,
    state text NOT NULL DEFAULT 'suggested'
      CHECK (state IN ('suggested', 'adding', 'added', 'dismissed')),
    created_task_ref text,
    created_at timestamptz NOT NULL DEFAULT now(),
    decided_at timestamptz
  );
  CREATE INDEX agent_suggested_tasks_owner_space_state
    ON app.agent_suggested_tasks (owner_user_id, space_id, state, created_at DESC);
  ```

  - `ENABLE` and `FORCE ROW LEVEL SECURITY` with owner-only policies for `jarvis_app_runtime` and `jarvis_worker_runtime` (same pattern as `packages/chat/sql/0374_agent_chats.sql:40-114`, **read in code**).
  - `resources_json` holds a bounded array (at most 10 entries) of typed items `{ "kind": "artifact" | "chat" | "link" | "doc", "label": string (<=120 chars), "target": string (<=512 chars) }`, validated in Rust before insert.
  - All free-text fields (`title`, `summary`, resource `label`) pass `safety_core::redact::redact_text` before storage.
  - `from_outside_content` is stamped server-side from `provenance.is_tainted(source_thread_id)` at creation time (never taken from model arguments), so prompt-injected text cannot hide behind a clean-looking suggestion.
  - `app.agent_suggested_tasks` is added to `rust-spike/host-jobs/tools/gen_export_sql.py` so account exports include it (and `export_sql.rs` is regenerated, never hand-edited).

- **How suggestions are created:**
  - Main Moss gets one non-executing built-in tool, `agents_suggestTask`, offered only when herdr is linked to the signed-in owner. It validates `space_id` against known spaces (live overview or `app.agent_spaces`), sanitizes fields, records `from_outside_content = provenance.is_tainted(thread_id)`, inserts one `suggested` row, and returns `{ id, space_id, title, state: "suggested", from_outside_content }`.
  - **Explicit approval exemption (closing the `approvals::route` seam):** Today, with YOLO off, `rust-spike/agents/src/approvals.rs:236-243` (**read in code**) routes **every** non-read tool to `Route::Confirm` once `call.tainted == true`. To let `agents_suggestTask` save a `suggested` row in a tainted chat without weakening any other write tool, add a narrow `non_executing_proposal: bool` field to `ToolFacts` (default `false`, set `true` **only** on `agents_suggestTask` — never masquerading as `Risk::Read`, never bypassing `call.force_confirm`), and check `if call.tainted && !tool.non_executing_proposal { return Route::Confirm; }` in `approvals::route`.
  - Because a tainted chat can still inject hostile prose into a suggestion's title, summary, or resource links — which **Add** would then forward to a coding agent — any row with `from_outside_content = true` displays a prominent **"From outside content — review before adding"** warning badge and shows its full title, summary, and resource targets beside the **Add** button before Ben confirms.
  - Direct UI creation (`POST /api/agents/suggestions`) is also available to the linked owner if needed; see Open Question Q2 on whether space coordinators should emit suggestions in Stage 1.

- **How Ben acts on suggestions (Add / Dismiss) — double-click and partial-failure safe:**
  - On `/agents` (each space's Tasks tab), a **Suggested** strip appears above the board columns whenever `state IN ('suggested', 'adding')` rows exist for that space (hidden when empty, avoiding empty placeholder panels as illustrated by the Workshop example in `docs/DEVELOPMENT_STANDARDS.md:210-217`). Each item shows title, summary, resource chips, any `from_outside_content` warning badge, and two deterministic buttons: **Add** and **Dismiss** (with an inline **Undo** on Dismiss before reload).
  - Optionally, when Main Moss calls `agents_suggestTask`, Main chat renders a compact inline suggestion card with the same warning badge and **Add** / **Dismiss** buttons (see Open Question Q3).
  - **Add in Stage 1 vs Stage 2 (claim-before-send state machine):** Stage 1 `AgentBackend` v1 exposes 7 methods (`health`, `overview`, `chat`, `watch`, `changes`, `send`, `accept`) and has **no** `task_add` method (`rust-spike/agent-backend/src/lib.rs:167-179`, **read in code**). Because a backend send cannot join a Postgres transaction, `POST /api/agents/suggestions/{id}/add` uses a strict three-step state machine:
    1. **Claim in Postgres first:** Verify `require_linked_owner`, confirm a connected backend and a live `coordinator` key in `AgentBackend::overview` (never parsing key text), and run an atomic conditional update:
       `UPDATE app.agent_suggested_tasks SET state = 'adding' WHERE owner_user_id = app.current_actor_user_id() AND id = $1 AND state = 'suggested' RETURNING ...`
       Commit immediately. If 0 rows matched (already `adding`, `added`, or `dismissed`), return `409 Conflict` without calling the backend.
    2. **Send once:** In Stage 1, call `AgentBackend::send` with a deterministic task-request line containing the title, summary, and validated resources (upgrading seamlessly to `AgentBackend::task_add` in Stage 2A-1; see Open Question Q1).
    3. **Finalize, roll back, or hold for manual resolution:**
       - On backend `Ok`: update `state = 'added', decided_at = now()` (leaving `created_task_ref` `NULL` in Stage 1 because `AgentBackend::send` returns `()`, `rust-spike/agent-backend/src/lib.rs:172`, **read in code**; Stage 2A-1's `task_add` populates `created_task_ref`) and write a fixed-sentence `server_log::record` entry. If this post-send DB commit fails, the row stays in `'adding'` rather than reverting to `'suggested'`, so a retry can never silently double-send.
       - On pre-write errors proven not to have transmitted bytes (`BackendError::NotLinked`, `BackendError::WrongOwner`, or `BackendError::NotFound` from `herdr/mod.rs:360-363`, **read in code**): revert `state = 'suggested'` in Postgres and return `403`/`404`/`409`.
       - On uncertain errors (`BackendError::Down` or `BackendError::Refused`): `HttpActions::call` (`rust-spike/agent-backend/src/herdr/actions.rs:35-51, :62-65`, **read in code**) returns `Down` for both connect failures and post-write reply drops, and `Refused` for non-2xx replies after write. Therefore treat `Down` and `Refused` after claim as **uncertain delivery** — leave the row in `'adding'` (surfacing _"Send outcome uncertain — check coordinator chat, then mark added or reset to retry"_ via an explicit manual resolve route, never auto-retrying). Separating connect-vs-reply errors in `BackendError` is deferred to Stage 2A-1 (`AgentBackend` v2) so Stage 1's trait stays untouched.
  - **Dismiss:** `POST /api/agents/suggestions/{id}/dismiss` runs a conditional update `suggested -> dismissed` (`decided_at = now()`) in Postgres only; it never touches the backend. `POST /api/agents/suggestions/{id}/restore` (optional undo) transitions `dismissed -> suggested` while owned by the linked account.

- **Space boundary:** Agent suggestions live under `/agents` and never mix into the personal `Tasks` module (preserving approved mockup decision #1 in `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design/index.html`, **read in code**).

### 2.2 Clear Task States, Summaries, and Resources (P5–P6 Board Polish)

Stage 1's existing `Overview` already fetches more task detail than the brief drawer row shows (`rust-spike/agent-backend/src/lib.rs:60-82` and `herdr/snapshot.rs:79-112`, **read in code**). This polish surfaces it cleanly without inventing states or calling a model.

- **Clear, canonical task states:**
  - Preserve herdr's exact 8 `Status` variants (`ToDo`, `Queued`, `OnHold`, `Working`, `NeedsYou`, `Ready`, `Merging`, `Done`) and Ben's approved steady status-dot tokens (`--jds-task-working` yellow, `--jds-task-needs-you` red, `--jds-task-ready` green for both `Ready` and `Merging` with an explicit `Merging` pill, `--jds-task-waiting` grey for `ToDo`/`Queued`/`OnHold`). Nothing pulses.
  - On `/agents` (space Tasks tab), group columns plainly with deterministic counts: **Needs you**, **Ready** (including `Merging` with its label), **Working**, **Up next** (`ToDo`, `Queued`, `OnHold` — each card badged with its exact status word), and **Done** (herdr's 7-day window). Done tasks stay off the drawer list, as already ruled.
- **Deterministic task summaries:**
  - Board cards show key, title, steady status dot/word, `status_line`, progress bar when `progress` is `Some(0..=100)`, and a clamped 2-line preview of `Task.summary` (herdr's `facts` line, mapped at `herdr/snapshot.rs:99-100`, **read in code**) or `Task.needs` when `NeedsYou`.
  - Clicking a card opens an inline **Task detail** drawer/panel on `/agents` showing full `summary`, `needs`, `status_line`, timestamps (`updated_at`, `done_at`), and **Accept** (for `Ready` tasks, linked owner only).
  - Moss **never** asks a model to invent or rewrite a task summary. When `summary` is `None`, the summary block is simply omitted.
- **Linked resources (strictly from real Stage 1 data):**
  - Each task detail view assembles a deterministic **Resources** list from data already served in Stage 1:
    1. **Artifacts** from `Overview.artifacts` matching the same `space` whose `by` starts with or contains the task ref (e.g. `"T-1 agent"` in `fixtures/herdr/frames.jsonl:2`, **read in code**) or whose `title` names the task ref;
    2. **Task chat** link when `Task.chat` is `Some(...)` (opens the read-only **Look only** agent chat);
    3. **Space folder** (read-only path label when `Space.folder` is `Some(...)` on this machine);
    4. **Carried suggestion resources** (when `created_task_ref` matches a row in `app.agent_suggested_tasks`, Stage 2+).
  - **Honest Stage 1 limit:** Herdr's snapshot does not include per-task step checklists or arbitrary PR links (`herdr/snapshot.rs:79-101`, **read in code**). Those are absent in Stage 1 rather than stubbed or scraped from folders, and arrive with Stage 2A-1 (`task_show`) and Stage 3 (Moss-owned task records).
- **Design-system & mockup gate:**
  - Every new UI block (Suggested strip, Task detail panel, inline suggestion card) uses `@moss/ui` `jds-*` primitives and tokens (`docs/design-system.md`).
  - Per `docs/DEVELOPMENT_STANDARDS.md` (Design System Guardrails), a small static mockup delta extending `07-tasks--board.html` and `01-conversations.html` must be reviewed and approved by Ben before Slice 2 UI code begins.

### 2.3 One-Voice Main Chat (Hiding Multi-Agent Seams in P5 & P7)

Duet's defining ergonomic win is that the main chat feels like **one chief of staff**: background work happens in task threads, while Main chat speaks in one voice and relays only what needs the user's attention. Stage 1 can deliver the read/recall/suggest half of this cleanly without breaking Stage 1's determinism boundary.

- **UI seam cleanup (extends P5's new `agents_drawer.rs` and `agent_chat.rs`):**
  - Never display raw backend keys (`p:space-1`, `T-902/worker`) in user-facing labels, breadcrumbs, or Main-chat tool citations; map them to plain space names and task refs/titles.
  - Note: P5 (`JS-756`) already owns the JS-723 display filter stripping herdr's coordinator bootstrap header block in `agent_chat.rs` (`docs/superpowers/plans/2026-12-21-moss-daily-work-cutover-plan.md:100`, **read in code**). Slice 2 verifies that behavior stays intact rather than re-implementing it.
- **Byte-stable one-voice standing guidance (extends P7):**
  - Add one boolean flag `has_agent_tools: bool` to `StandingContext` (`rust-spike/shell/app/src/chat_instructions.rs:14-29`, **read in code**), set only when `agents_*` tools are in the turn's offered tool list (linked owner only).
  - When `true`, `render_base` appends three static, byte-stable bullets:
    - Speak as one assistant across the person's spaces; translate agent work into plain language, leading with what needs their decision.
    - Keep internal routing details (raw chat keys, thread IDs, backend names) out of replies unless the person asks for them.
    - When proposing follow-up work for a space, save it as a suggested task with `agents_suggestTask` so the person can Add or Dismiss it; never claim to have started or accepted a task yourself.
  - **Prompt-Cache Discipline (`docs/DEVELOPMENT_STANDARDS.md:257-269`):** Never embed live task lists, space counts, or timestamps in `StandingContext`. All dynamic agent state enters strictly through turn-level tool calls so provider prefix caching stays intact.
- **Clean read vs tainted read tool split (closes a real taint hole found in code):**
  - Reading `rust-spike/shell/app/src/route_catalog_shell.rs:668-677` and `rust-spike/shell/app/src/chat_provenance.rs:206-241` uncovered an existing safety gap on `main`:
    1. `GET /api/agents/overview` and `GET /api/agents/threads/{id}/messages` are currently declared with `read(...)` instead of `read_outside(...)`, even though both return untrusted free-text prose from coding agents (`status_line`, `needs`, `summary`, `artifacts[].title`, and raw agent chat turns).
    2. `tool_admits_outside_content` returns `None` for any `APP_MODULE_ID` tool except attachments and `app_callAction`. If P7 (`JS-758`) adds its agent-chat search tool under `APP_MODULE_ID` without updating `chat_provenance.rs`, recalling untrusted agent chats will **not** mark the conversation tainted.
  - **Precondition fix (Slice 0 — never deferred behind P7):**
    1. Add `OutsideSource::AgentContent` (`"agent.content"`) to `chat_provenance.rs:20-41` for direct built-in agent-text read tools.
    2. Change `GET /api/agents/overview` and `GET /api/agents/threads/{id}/messages` in `route_catalog_shell.rs:668-677` to `read_outside(...)` (which marks turns via the existing `OutsideSource::OutsideAppRoute` branch at `chat_provenance.rs:217-219`, **read in code**).
    3. Fix the wire name of P7's "search agent chats" tool (`2026-12-18-moss-harness-stage1-plan.md:491`, which names no wire id) as `agents_searchChats` (matching `2026-12-21-moss-daily-work-cutover-plan.md:107`), classify `agents_searchChats` in `tool_admits_outside_content` (`chat_provenance.rs:206-241`) as returning `Some(OutsideSource::AgentContent)`, and add a fail-closed test requiring every `agents_*` built-in tool to be explicitly classified there.
  - **Main-chat agent tool set after P7 + Slice 3** (offered only to the linked owner, each description under 150 words; P7 builds the `agents_searchChats` implementation per `2026-12-18-moss-harness-stage1-plan.md:491`, while Slice 3 adds `agents_listStatus` and `agents_suggestTask` and polishes `agents_searchChats` citations):

    | Tool Wire Name       | Origin                                                                                 | Risk / Tier                                              | Taints Turn?                                           | Tainted-Turn Behavior                                                                                             | What It Returns / Does                                                                                                                                                                     |
    | -------------------- | -------------------------------------------------------------------------------------- | -------------------------------------------------------- | ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
    | `agents_listStatus`  | New (Slice 3)                                                                          | `Read` / `TrustedAuto`                                   | **No** (IDs, names, enums, progress ints, counts only) | Runs (`Risk::Read`)                                                                                               | Live spaces, coordinator running flag, open task refs + titles + `Status` enums + `progress`, and `suggested` count. Omits free-text prose (`status_line`, `needs`, `summary`, artifacts). |
    | `agents_searchChats` | P7 (`JS-758`, wire name fixed here), classified in Slice 0, citation polish in Slice 3 | `Read` / `TrustedAuto`                                   | **Yes** (`OutsideSource::AgentContent`)                | Runs (`Risk::Read`), marks thread tainted                                                                         | Semantic/text search over `agent_chat` chunks, returning redacted short excerpts with plain space/task labels and `/agents` deep links (no raw `ChatKey`s).                                |
    | `agents_suggestTask` | New (Slice 3)                                                                          | `Write` / `TrustedAuto` (`non_executing_proposal: true`) | N/A                                                    | Exempted from `call.tainted -> Route::Confirm` in `approvals::route`; server stamps `from_outside_content = true` | Validates & redacts a suggested task and inserts a `suggested` row in `app.agent_suggested_tasks`. Never sends to herdr or starts an agent.                                                |

  - All other write tools in a tainted turn continue to hit `Route::Confirm` in `approvals::route` (`approvals.rs:242-243`) with zero change.

- **Direct access stays intact:** Hiding seams in Main chat is a presentation layer, never a wall. Expanding any space in the docked drawer or opening `/agents` still gives Ben direct coordinator chat, read-only task chats, and the full board.

---

## 3. Hard Invariants

| Invariant                                  | Enforcement                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Mark                                                                                                          |
| ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| **Owner-only RLS, no admin bypass**        | `app.agent_suggested_tasks` enables & forces RLS with `owner_user_id = app.current_actor_user_id()` for `jarvis_app_runtime` and `jarvis_worker_runtime`; routes check `require_linked_owner`; non-linked accounts get `403` and zero `agents_*` chat tools                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Proposed; pattern read in `0374_agent_chats.sql:40-114`, `agents_routes.rs:179-197`                           |
| **Human click only for Add and Accept**    | `POST /api/agents/suggestions/{id}/{add,dismiss,restore}`, `POST /api/agents/chats/{key}/send`, and `POST /api/agents/tasks/{ref}/accept` are `blocked(..., SelfAuthority)` in `route_catalog_shell.rs`. No chat tool can send orders or accept tasks in Stage 1                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Proposed; pattern read in `route_catalog_shell.rs:661-686`                                                    |
| **No double-send on Add**                  | `POST /api/agents/suggestions/{id}/add` claims `suggested -> adding` in Postgres before calling `AgentBackend::send`, reverts `adding -> suggested` only on proven pre-write errors (`NotLinked`/`WrongOwner`/`NotFound`), and keeps `'adding'` on uncertain errors (`Down`/`Refused`/post-send DB error) for explicit manual resolution                                                                                                                                                                                                                                                                                                                                                                           | Proposed; `HttpActions::call` read in `herdr/actions.rs:35-51, :62-65`; `herdr/mod.rs:360-363`                |
| **Outside-content taint integrity**        | `agents_searchChats` marks the thread `OutsideSource::AgentContent`, and `read_outside` agent routes reached via `app_callAction` mark it `OutsideSource::OutsideAppRoute` (`chat_provenance.rs:217-219`). `agents_listStatus` carries structured enums/IDs/counts only. `agents_suggestTask` uses `ToolFacts.non_executing_proposal = true` and server-stamps `from_outside_content = true` on suggestions made in tainted threads; every other write tool still hits `Route::Confirm` (`approvals.rs:242-243`)                                                                                                                                                                                                   | Proposed; gap read in `chat_provenance.rs:206-241`, `route_catalog_shell.rs:668-677`, `approvals.rs:242-243`  |
| **Determinism boundary**                   | Statuses, steady dots, progress bars, `Task.summary`, resource matches, and Add/Dismiss transitions render strictly from `AgentBackend` and Postgres rows — never LLM prose                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Proposed; seam read in `agent-backend/src/lib.rs:60-82`                                                       |
| **Secret redaction & safe resource links** | Suggestion titles, summaries, and labels pass `safety_core::redact::redact_text`; resource `target` allows only `https://`, `http://`, or normalized Moss-internal `/agents/...` paths (rejecting `javascript:`, `data:`, `file://`, and `..` segments); server logs write fixed sentences only                                                                                                                                                                                                                                                                                                                                                                                                                    | Proposed; redaction read in `agents_keep.rs:22, :165`, server log in `agents_routes.rs:386, :446, :491, :712` |
| **Prompt-cache discipline**                | `StandingContext` carries only a static `has_agent_tools: bool` flag; zero dynamic task lists, counts, or timestamps enter standing instructions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Proposed; seam read in `chat_instructions.rs:14-29`, `:215-315`                                               |
| **Metadata-only job payloads**             | No new job payloads carry prompts, summaries, or free text (UUIDs/enums only)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Read in `host-jobs/src/lib.rs:65-75`, `agents_keep.rs:84-89`                                                  |
| **Migration hygiene & file size**          | Never edit applied migrations. `packages/connectors/sql/0376_connector_account_delete.sql` is already merged on `main` (**read in code**), while `docs/superpowers/plans/2026-12-18-moss-harness-stage1-plan.md:484` still names `packages/memory/sql/0376_agent_chat_memory.sql`; P7 (`JS-758`) must allocate `>= 0377` in `packages/memory/sql/` and amend that plan line in its PR, and this amendment allocates `>= 0378` in `packages/chat/sql/` via `pnpm check:migration-numbers`. New suggestion store/route code lives in sibling files (`agents_suggestions.rs`, `agents_suggestions_routes.rs`) instead of growing `agents_routes.rs` (1,426 lines) or pushing `agents.rs` (852 lines) over 1,000 lines | Read in code                                                                                                  |
| **Honest Stage 1 security boundary**       | Clicking **Add** in Stage 1 (via `AgentBackend::send`) inherits Stage 1's Orders exception (§7.6: any signed-in session of the linked account) until Stage 2A-2 ships Approved Devices (`Talk` level). Until Stage 4 separates `moss-server` from the owner's OS account, a compromised server can still read herdr's token file                                                                                                                                                                                                                                                                                                                                                                                   | Stated; `HerdrConfig::from_herdr_defaults` read in `agent-backend/src/herdr/mod.rs:50`                        |

---

## 4. Verified Existing Rust Seams

All locations below were **read in code** in `~/Jarv1s` on 2026-12-21.

| Seam                                    | File & Lines                                                                                                                                     | Current State                                                                                                                                                                                      | How This Amendment Uses or Fixes It                                                                                                                                                    |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Backend trait & `Task`/`Artifact` types | `rust-spike/agent-backend/src/lib.rs:13-179` (`AgentBackend` at `:167-179`)                                                                      | 8 `Status` variants; `Task` has `status_line`, `progress`, `needs`, `chat`, `updated_at`, `done_at`, `summary`; `Artifact` has `id`, `title`, `space`, `at`, `by`; 7 trait methods (no `task_add`) | Drives board states, summaries, and resource matching with zero backend-trait changes in Stage 1                                                                                       |
| Herdr snapshot parser                   | `rust-spike/agent-backend/src/herdr/snapshot.rs:17-115` (`summary` at `:99-100`)                                                                 | Maps 8 exact status words, `facts` -> `Task.summary`, `report.progress`, `agent.chat`, `artifacts`                                                                                                 | Confirms `Task.summary` and `Artifact.by` are already populated; confirms no per-task steps exist yet                                                                                  |
| Herdr chat frame parser                 | `rust-spike/agent-backend/src/herdr/chat.rs:23-62`                                                                                               | Detects `p:` coordinator keys and `settled` messages                                                                                                                                               | Raw `ChatKey`s stay internal; P5/Slice 2 UI maps them to space/task labels                                                                                                             |
| Agent SQL migrations                    | `packages/chat/sql/0374_agent_chats.sql:5-303` (RLS from `:40`), `0375_agent_import.sql`; highest on `main`: `0376_connector_account_delete.sql` | Forced RLS, owner policies, `app.agent_link_owner()`, share-block trigger                                                                                                                          | New `app.agent_suggested_tasks` follows the 0374 RLS/grant pattern at migration `>= 0378` (after P7 takes `>= 0377`)                                                                   |
| Chat-store agent API                    | `rust-spike/chat-store/src/agents.rs:1-250` (852 lines total)                                                                                    | `link_owner`, `spaces`, `ensure_thread`, `store_message`                                                                                                                                           | Add sibling `rust-spike/chat-store/src/agents_suggestions.rs` to keep both files well under 1,000 lines                                                                                |
| Server backend holder & keeper          | `rust-spike/shell/app/src/agents_backend.rs:1-514`                                                                                               | Holds `Option<Arc<dyn AgentBackend>>`; 2s coalescing `ChatThrottle`, 30s watch rotation                                                                                                            | Reused as-is by `agents_listStatus` and suggestion Add handler                                                                                                                         |
| Agent HTTP routes & mount               | `rust-spike/shell/app/src/agents_routes.rs:1-850` (1,426 lines total; `server_log::record` at `:386, :446, :491, :712`), `shell_routes.rs:15-24` | `require_linked_owner`, `overview_payload`, `offline_overview_payload`, fixed server-log entries                                                                                                   | Mount new `/api/agents/suggestions*` handlers from sibling `agents_suggestions_routes.rs`                                                                                              |
| Route catalog                           | `rust-spike/shell/app/src/route_catalog_shell.rs:22-45`, `:661-686`                                                                              | `GET /api/agents/overview` (`:668-672`) and `GET /api/agents/threads/{id}/messages` (`:674-678`) currently use `read(...)`                                                                         | **Slice 0 fix:** change both to `read_outside(...)`; Slice 1 adds `GET /api/agents/suggestions` as `read_outside` and suggestion writes as `blocked(..., SelfAuthority)`               |
| Built-in chat tools & approval router   | `rust-spike/shell/app/src/chat_tools.rs:94-175`, `:360-445`; `chat_diagnostics.rs:1-120`; `rust-spike/agents/src/approvals.rs:205-245`           | `InstalledTools` registers built-in `ToolDef`s with collision guard; `approvals::route` forces `Route::Confirm` for every non-read tool when `call.tainted == true`                                | Add `ToolFacts.non_executing_proposal` (only for `agents_suggestTask`); register `agents_listStatus` & `agents_suggestTask` for linked owner only, alongside P7's `agents_searchChats` |
| Conversation taint & provenance         | `rust-spike/shell/app/src/chat_provenance.rs:20-41`, `:206-241`; `runner_data.rs:1010-1024`                                                      | `tool_admits_outside_content` returns `None` for non-attachment `APP_MODULE_ID` tools                                                                                                              | **Slice 0 fix:** add `OutsideSource::AgentContent` and classify `agents_searchChats` as admitting outside content before P7 merges                                                     |
| Standing instructions                   | `rust-spike/shell/app/src/chat_instructions.rs:14-29`, `:215-315`                                                                                | `StandingContext` builds byte-stable persona text previewed at `/api/me/assistant/told`                                                                                                            | Add static `has_agent_tools: bool` + concise one-voice rules                                                                                                                           |
| P7 memory & archive seams               | `rust-spike/host-jobs/src/agents_keep.rs:22, :36-56, :165`, `archive_job.rs:285-305`, `extract_facts.rs:617-635`, `tools/gen_export_sql.py:1-80` | `AgentMessageHook` ready for P7; redaction at `:165`; archive filters `mtg-%`; generator writes `export_sql.rs`                                                                                    | Keep P7 hook intact; add `app.agent_suggested_tasks` to `gen_export_sql.py`                                                                                                            |
| Chat drawer & inline cards              | `rust-spike/shell/ui/src/chat.rs:1-120`, `chat_cards.rs:1-100` (`agents_drawer.rs`, `agent_chat.rs`, `agents_pages.rs` created by P5/P6)         | Leptos drawer and `jds-card` action cards                                                                                                                                                          | Reuse `jds-card` patterns for inline suggestion cards (if Q3a)                                                                                                                         |
| App map & integrity test                | `packages/shared/src/app-map-rust-agents.ts:1-13`, `app-map-rust-chat.ts:1-108`, `tests/unit/app-map-integrity.test.ts:119-165`                  | `rust-agents` registered at `/agents`; Rust route integrity test verifies every surface                                                                                                            | Updated in the same PR for every slice that ships user-visible behavior                                                                                                                |

---

## 5. Phased Build, App Map, and Verification Plan

### Slice 0 — Security Precondition: Agent Outside-Content Taint Fix (Independent of Q4)

This closes the existing taint gap on `main` and prevents P7 (`JS-758`) from ever shipping an untainted agent-chat search path. Ship it either as its own tiny PR immediately or as a mandatory precondition inside `JS-758` (P7) before P7 merges — never deferred behind P7.

- **Builds:**
  - `rust-spike/shell/app/src/route_catalog_shell.rs:668-678`: change `GET /api/agents/overview` and `GET /api/agents/threads/{id}/messages` from `read(...)` to `read_outside(...)` (so `app_callAction` marks turns `OutsideSource::OutsideAppRoute` via `chat_provenance.rs:217-219`).
  - `rust-spike/shell/app/src/chat_provenance.rs:20-41, :206-241`: add `OutsideSource::AgentContent` (`"agent.content"`), classify the fixed wire name `agents_searchChats` as returning `Some(OutsideSource::AgentContent)`, and require P7 (`JS-758`) to register that exact wire name.
- **App map update (same PR):** Note in `packages/shared/src/app-map-rust-agents.ts` and `packages/shared/src/app-map-rust-chat.ts` that reading agent overviews or agent chat messages marks the conversation as holding outside content.
- **Checks & negative control (`EXIT=0`):**
  - `cargo test --manifest-path rust-spike/shell/Cargo.toml`: calling `GET /api/agents/threads/{id}/messages` or `GET /api/agents/overview` through `app_callAction` marks `is_tainted(thread) == true` (`OutsideSource::OutsideAppRoute`), and calling `agents_searchChats` (once P7 wires it) marks `OutsideSource::AgentContent` — observed failing with the `read_outside` / `OutsideSource::AgentContent` rule removed; plus an exhaustive classification guard failing if any `agents_*` `APP_MODULE_ID` tool is omitted from `tool_admits_outside_content`.
  - `npx vitest run tests/unit/app-map-integrity.test.ts`.

### Feature Slices (Sequenced per Q4 — Recommended After P5–P7 Land)

#### Slice 1 — Suggested-Task Storage, Claim-Safe Add/Dismiss Routes & Export

- **Builds:**
  - Migration `packages/chat/sql/<next>_agent_suggested_tasks.sql` (`>= 0378`, checked via `pnpm check:migration-numbers`; P7 must first claim `>= 0377` in `packages/memory/sql/` and amend `docs/superpowers/plans/2026-12-18-moss-harness-stage1-plan.md:484`) creating `app.agent_suggested_tasks` with forced owner-only RLS, `from_outside_content`, and `state IN ('suggested', 'adding', 'added', 'dismissed')`.
  - `rust-spike/chat-store/src/agents_suggestions.rs`: `create`, `list`, `claim_for_add` (`suggested -> adding`), `mark_added` (`adding -> added`), `release_add_claim` (`adding -> suggested`), `mark_dismissed`, `restore` (with redaction and strict resource-target validation).
  - `rust-spike/shell/app/src/agents_suggestions_routes.rs` mounted in `shell_routes.rs`:
    - `GET /api/agents/suggestions` (`?space=&state=`, linked owner only)
    - `POST /api/agents/suggestions` (linked owner only)
    - `POST /api/agents/suggestions/{id}/add` (linked owner only; checks connected backend + live `Overview` coordinator key; claims `suggested -> adding` in Postgres before calling `AgentBackend::send`; finalizes `added` + fixed `server_log::record` on `Ok` with `created_task_ref = NULL` in Stage 1; reverts `adding -> suggested` only on pre-write `NotLinked`/`WrongOwner`/`NotFound`; leaves `'adding'` on `Down`, `Refused`, or post-send DB failure)
    - `POST /api/agents/suggestions/{id}/resolve` (linked owner only; resolves an uncertain `'adding'` row to `'added'` or back to `'suggested'` after Ben checks coordinator chat — never calls `send`)
    - `POST /api/agents/suggestions/{id}/dismiss` and `POST /api/agents/suggestions/{id}/restore` (linked owner only)
  - `rust-spike/shell/app/src/route_catalog_shell.rs`: register `GET /api/agents/suggestions` as `read_outside(...)` and all suggestion write routes as `blocked(..., SelfAuthority)`.
  - `rust-spike/host-jobs/tools/gen_export_sql.py`: add `app.agent_suggested_tasks` and regenerate `rust-spike/host-jobs/src/export_sql.rs`.
- **App map update (same PR):** Update `packages/shared/src/app-map-rust-agents.ts` to describe the suggested-task routes, Add/Dismiss ownership rules, uncertain-send resolution, and `from_outside_content` tracking truthfully (noting UI arrives in Slice 2 if not yet merged).
- **Checks & negative controls (each expected `EXIT=0`):**
  - `pnpm check:migration-numbers`
  - `cargo test --manifest-path rust-spike/chat-store/Cargo.toml` (RLS cross-account isolation observed failing with policy dropped; `javascript:`/`file://` resource URL rejection; redaction test)
  - `cargo test --manifest-path rust-spike/shell/Cargo.toml`:
    - **Double-click race test:** two concurrent `POST /api/agents/suggestions/{id}/add` calls against one `suggested` row invoke `AgentBackend::send` **exactly once** while the second returns `409 Conflict`.
    - **Uncertain-delivery & pre-write failure tests:** a fake backend that accepts the send and then drops the connection (`BackendError::Down`) leaves the row in `'adding'` and a retry returns `409 Conflict` with zero second send; the same holds for `BackendError::Refused` and post-send DB finalization failure; a pre-write `BackendError::NotFound` rolls `adding -> suggested` cleanly so retry succeeds.
    - Non-linked `403`, `SelfAuthority` refusal via `app_callAction`, unknown/stale coordinator key refusal, manual `/resolve` transitions, and Dismiss/Restore transitions.
  - `python3 -I rust-spike/host-jobs/tools/gen_export_sql.py && git diff --exit-code rust-spike/host-jobs/src/export_sql.rs`
  - `npx vitest run tests/unit/app-map-integrity.test.ts`

#### Slice 2 — Shared Board Polish & Suggested Tasks UI (Mockup-Gated; Builds on P5 & P6 Files)

- **Prerequisites:** P5 (`JS-756`) creates `agents_drawer.rs` and `agent_chat.rs`; P6 (`JS-757`) creates `agents_pages.rs`; Ben approves a small static mockup delta under `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design/` showing the **Suggested** strip (Add / Dismiss / Undo + `from_outside_content` warning) and **Task detail** drawer (state, progress, summary, matched resources, empty/unreachable states).
- **Builds:**
  - `rust-spike/shell/ui/src/agents_pages.rs` (created in P6; add a focused helper module if approaching size limits):
    - Space Tasks tab columns (`Needs you`, `Ready`, `Working`, `Up next`, `Done`) with canonical status badges and steady dot tokens.
    - **Suggested** strip above columns (hidden when empty) with deterministic **Add**, **Dismiss**, Undo on Dismiss, and **"From outside content — review before adding"** warning badge when `from_outside_content = true`.
    - **Task detail** panel displaying `Task.summary`, `needs`, `status_line`, `progress`, timestamps, **Accept** (when `Ready`), and deterministic **Resources** (matched `Overview.artifacts`, task chat link, local space folder).
  - `rust-spike/shell/ui/src/agents_drawer.rs` & `agent_chat.rs` (created in P5): ensure raw `ChatKey`s (`p:...`, `.../worker`) never render in user-visible labels; **verify only** that P5's JS-723 setup-prefix display filter remains intact.
- **App map update (same PR):** Update `packages/shared/src/app-map-rust-agents.ts` to describe the live `/agents` board columns, task summaries/resources detail view, and Suggested tasks Add/Dismiss workflow (and update `tests/unit/app-map-integrity.test.ts` if any new route or error code is introduced).
- **Checks:** `pnpm check:design-tokens`, `pnpm check:ui-classes`, `cargo test --manifest-path rust-spike/shell/Cargo.toml`, `npx vitest run tests/unit/app-map-integrity.test.ts`, plus Playwright layout assertions on desktop and phone widths.

#### Slice 3 — One-Voice Main Chat Tools, Exemption & Standing Guidance (Extends P7)

- **Builds:**
  - `rust-spike/agents/src/approvals.rs:205-245`: add `non_executing_proposal: bool` (default `false`) to `ToolFacts` and update `approvals::route` so `if call.tainted && !tool.non_executing_proposal { return Route::Confirm; }`.
  - `rust-spike/shell/app/src/chat_tools.rs` (plus focused `agents_chat_tools.rs` helper):
    - Add `agents_listStatus` (untainted structured overview: IDs, names, enums, progress ints, suggested count — no free text).
    - Add `agents_suggestTask` (`Risk::Write`, `non_executing_proposal: true`, server-stamping `from_outside_content = provenance.is_tainted(thread_id)`).
    - Polish P7's existing `agents_searchChats` tool output format so citations carry plain space/task labels and `/agents` links with zero raw `ChatKey`s (without rebuilding P7's search backend).
    - Offer all three tools **only** for the linked owner and include all three wire names in the built-in collision guard.
  - `rust-spike/shell/app/src/chat_instructions.rs`: add `has_agent_tools: bool` to `StandingContext` and the three static one-voice lines in `render_base`.
  - `rust-spike/shell/ui/src/chat_cards.rs` (if Q3a approved): compact inline Suggested Task card with `from_outside_content` warning badge and Add / Dismiss buttons backed by the Slice 1 HTTP routes.
- **App map update (same PR):** Update `packages/shared/src/app-map-rust-chat.ts` (`rust-chat-standing-instructions` and a truthful agent-tools feature description covering `agents_listStatus`, `agents_searchChats`, `agents_suggestTask`, `OutsideSource::AgentContent`, and `from_outside_content` warnings) and `packages/shared/src/app-map-rust-agents.ts`.
- **Checks & negative controls (each expected `EXIT=0`):**
  - `cargo test --manifest-path rust-spike/agents/Cargo.toml` & `cargo test --manifest-path rust-spike/shell/Cargo.toml`:
    - **Taint & exemption negative controls:** calling `agents_searchChats` marks the thread tainted (`OutsideSource::AgentContent`) so a normal write tool hits `Route::Confirm` (observed failing with the provenance branch removed); `agents_listStatus` leaves a clean thread untainted; `agents_suggestTask` succeeds in a tainted thread only via `non_executing_proposal` (observed failing with the flag set `false`), persists `from_outside_content = true`, and never invokes `AgentBackend::send` or `accept`.
    - **Non-linked negative control:** a second signed-in account sees zero `agents_*` tools in `InstalledTools::list()` and zero one-voice lines in `/api/me/assistant/told`.
    - **Prompt-cache stability test:** `chat_instructions::render_base` produces byte-identical output across two runs with different live task snapshots.
  - `npx vitest run tests/unit/app-map-integrity.test.ts` and the full local gate (`scripts/run-gate.sh start` / `wait --follow` via `verify-gate`).

### Live-Path Gate (Required Before Marking Done)

Run on a disposable dev instance linked to herdr (never prod port `1533`), recording executable command output and database/herdr record diffs (never screenshots alone, per `docs/DEVELOPMENT_STANDARDS.md:112`):

1. **One-voice status & recall:** In Main Moss chat as the linked owner, ask _"What tasks are open across my spaces?"_ -> verify `agents_listStatus` returns structured status without tainting the thread and the reply uses plain space/task names with zero `p:` or `/worker` keys. Ask about a line from a scratch coordinator chat -> verify `agents_searchChats` taints the thread and quotes it with an `/agents` link.
2. **Suggested task Add & Dismiss (clean and tainted):** Ask Main Moss to suggest two follow-up tasks for a scratch space (one after reading a scratch agent chat so `from_outside_content = true`) -> verify both `suggested` rows appear in `app.agent_suggested_tasks` and render in `/agents` with the outside-content badge on the tainted one. Click **Dismiss** on one (row transitions to `dismissed`, zero herdr send) and **Add** on the other (row claims `adding` -> `added`, scratch coordinator chat receives exactly one structured task request in herdr).
3. **Task detail summary & resources:** Open a scratch task card on `/agents` with a `facts` summary, matched artifact, and task chat -> verify all three render from live `Overview` data, and non-linked account requests return `403`.

---

## 6. Open Questions for Ben

Each question puts the **Recommended** option first. Note: **Slice 0 (the outside-content taint fix) is a security precondition and is not held on any question below.**

1. **Q1 — What should clicking "Add" on a suggested task do during Stage 1 (before Stage 2A-1 adds `AgentBackend::task_add`)?**
   - **(a) Recommended:** Claim the row (`suggested -> adding`), send one deterministic task-request message to that space's coordinator via `AgentBackend::send` (validating the live coordinator key and linked owner), and finalize `added`; upgrade **Add** seamlessly to direct `AgentBackend::task_add` in Stage 2A-1.
   - **(b)** Hold the **Add** button (or hold Slices 1–2) until Stage 2A-1 ships `AgentBackend::task_add`, so **Add** creates a `To do` task directly with `created_task_ref` from day one.
   - **(c)** Let **Add** create an item in the personal `Tasks` module instead of the agent board (not recommended — blurs the approved separation between personal tasks and `/agents`).

2. **Q2 — Who may create rows in `app.agent_suggested_tasks` in Stage 1?**
   - **(a) Recommended:** Main Moss via `agents_suggestTask` (plus manual creation by the linked owner on `/agents`); space coordinators keep using normal chat until Stage 2B/3 adds structured coordinator suggestions.
   - **(b)** Also parse a structured suggestion block from settled coordinator messages in `agents.keep-chat` so space coordinators can populate the **Suggested** strip during Stage 1.

3. **Q3 — Should `agents_suggestTask` also render an inline Add/Dismiss card in Main chat?**
   - **(a) Recommended:** Yes — render a compact inline card in Main chat (reusing `chat_cards.rs` `jds-card` patterns, carrying the `from_outside_content` warning when applicable) backed by the same `/api/agents/suggestions/{id}/{add,dismiss}` endpoints, so Ben can accept or dismiss a suggestion without leaving Main chat.
   - **(b)** Show suggested tasks on `/agents` only in Stage 1 (with a link from Main chat) to keep the P5 chat-drawer surface smaller.

4. **Q4 — How should the new feature slices (Slices 1–3) sequence with `JS-756` (P5), `JS-757` (P6), and `JS-758` (P7)?** (Matches `docs/superpowers/plans/2026-12-21-moss-daily-work-cutover-plan.md` §9 Q1; Slice 0 taint fix lands before or inside P7 regardless.)
   - **(a) Recommended:** Ship P5, P6, and P7 first against the already-approved Stage 1 spec, then land Slices 1–3 right behind them as small additive PRs.
   - **(b)** Pause P5–P7 and fold Slices 1–3 directly into their PRs once this spec and the mockup delta are approved.

---

## 7. Assumed, Not Proven

- Matching `Overview.artifacts` to a task by `space` plus task ref in `Artifact.by` or `Artifact.title` covers most Stage 1 proof artifacts; artifacts whose `by`/`title` omit the task ref stay visible on the space's Artifacts tab rather than guessing.
- Herdr's `facts` line (`Task.summary`) is concise enough to display directly on task cards with 2-line clamping; full text displays in the task detail view.
- Upgrading **Add** from `AgentBackend::send` (Stage 1) to `AgentBackend::task_add` (Stage 2A-1) requires no change to `app.agent_suggested_tasks` or the UI because `created_task_ref` is already a nullable column on the table.

---

## Rulings Ledger

| Finding (Review Round 1, Claude medium)                                                                                                                                      | Level | Verdict | Action Taken                                                                                                                                                                                       |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----- | ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Taint fix for `overview`, `threads/{id}/messages`, and P7 search deferred behind P7 under Q4a                                                                                | Major | Fixed   | Split out **Slice 0** as a security precondition before/inside P7 (`JS-758`), independent of Q4                                                                                                    |
| Contradiction between `approvals::route` tainted writes and `agents_suggestTask` succeeding in tainted chat; prompt-injected suggestions could reach coding agents unflagged | Major | Fixed   | Specified explicit `ToolFacts.non_executing_proposal` exemption in `approvals.rs:236-243`, added server-stamped `from_outside_content` column + UI warning badge, and added negative-control tests |
| `POST /api/agents/suggestions/{id}/add` could double-send on double-click or post-send DB error                                                                              | Major | Fixed   | Added `'adding'` state + atomic claim-before-send (`suggested -> adding`), rollback on confirmed send failure, no silent retry on post-send DB failure, and a concurrent-Add race test             |
| Six inaccurate line-number/label citations (`snapshot.rs`, `DEVELOPMENT_STANDARDS.md`, `agents_routes.rs`, `agents_keep.rs`, `0374_agent_chats.sql`, Workshop example)       | Minor | Fixed   | Verified every line against source and corrected all six                                                                                                                                           |
| `agents_drawer.rs`, `agent_chat.rs`, and `agents_pages.rs` described as existing; JS-723 filter duplicated P5                                                                | Minor | Fixed   | Marked all three as created by P5/P6 (**searched, not found** today) and marked the JS-723 setup-prefix filter **verify only** in Slice 2                                                          |
| Slice 3 rebuilt P7's agent-chat search tool                                                                                                                                  | Minor | Fixed   | Credited `agents_searchChats` to P7 (`JS-758`), classified it in Slice 0, and scoped Slice 3 to citation polish + `agents_listStatus` + `agents_suggestTask`                                       |
| Knock-on edit needed for `0376_agent_chat_memory.sql` in Stage 1 plan                                                                                                        | Minor | Fixed   | Flagged `2026-12-18-moss-harness-stage1-plan.md:485` explicitly for P7 (`JS-758`) to update to `>= 0377`                                                                                           |
| Header `Amends` range was vague (`§3, §5–9`)                                                                                                                                 | Minor | Fixed   | Named exact subsections (`§6.1–6.2, §7.1–7.2, §7.4, §8, §9`)                                                                                                                                       |

| Finding (Review Round 2, Claude medium)                                                                                                                     | Level | Verdict | Action Taken                                                                                                                                                                               |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ----- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Reverting `adding -> suggested` on `Down`/`Refused` can still double-send because `herdr/actions.rs:46-51, :62-65` returns them after writing request bytes | Major | Fixed   | Reverted only on proven pre-write errors (`NotLinked`/`WrongOwner`/`NotFound`); kept `'adding'` on `Down`/`Refused`/post-send DB error with manual `/resolve` and added dropped-reply test |
| `read_outside` agent routes mark `OutsideSource::OutsideAppRoute` (`chat_provenance.rs:217-219`), not `AgentContent`                                        | Minor | Fixed   | Distinguished `OutsideAppRoute` (for `app_callAction` routes) from `AgentContent` (for direct `agents_searchChats`)                                                                        |
| Stage 1 plan P7 migration is line `:484` in `packages/memory/sql/`                                                                                          | Minor | Fixed   | Updated citations to `:484` and named `packages/memory/sql/0376_agent_chat_memory.sql`                                                                                                     |
| Tainted-chat check in `approvals.rs` is `:242-243`, not `:239-241`                                                                                          | Minor | Fixed   | Updated both citations to `approvals.rs:242-243`                                                                                                                                           |
| Wire name `agents_searchChats` is fixed by this spec, not the Stage 1 plan                                                                                  | Minor | Fixed   | Stated this spec fixes `agents_searchChats` for P7 and added an exhaustive `agents_*` classification guard test in Slice 0                                                                 |
| Stage 1 `AgentBackend::send` returns `()` so `created_task_ref` stays `NULL`                                                                                | Minor | Fixed   | Clarified `created_task_ref` stays `NULL` in Stage 1 and fills in Stage 2A-1 (`task_add`)                                                                                                  |
