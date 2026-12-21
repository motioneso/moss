# Explicit Provenance, Confirmation States, and Corrections for Moss Memory, Facts, and Goals

- **Status:** **Draft design spec for Ben's approval.** No product code is written here.
- **Task:** JS-738
- **Date:** 2026-12-21
- **Repo:** `~/Jarv1s` (verified against `main` at `3aca550c6`)
- **References:**
  - 2026-12-20 Claude Duet capabilities survey (Memory & Trust model sections, coordinator notes)
  - 2026-12-20 Muse capabilities survey (Memory, Goals & Trust sections, coordinator notes)
  - `docs/DEVELOPMENT_STANDARDS.md` (App Map Truthfulness, Claims About Security Properties, Live-Path Gate, Design System Guardrails, Prompt-Cache Discipline)
- **Scope:** Rust Moss (`rust-spike/`), `modules/memory/`, `modules/goals/`, module SQL migrations, `packages/shared/src/app-map-*.ts`, and verification gates. No legacy TypeScript server expansion.

Every code or security claim below carries a verification mark: **read in code** (verified in `~/Jarv1s` at `3aca550c6`), **stated** (in reference notes or repo docs), **searched, not found** (confirmed absent in `~/Jarv1s`), or **proposed**.

---

## 1. Problem & Why Today's Seams Leak

Moss already has strong pieces of a provenance-aware memory system — `app.memory_facts`, `app.memory_episodes`, `app.memory_candidates`, `app.chat_conversation_provenance` (durable conversation taint), and `SelfAuthority` route blocks in `route_catalog_shell.rs`. However, reading the live Rust implementation reveals seven concrete gaps where inferred or outside-sourced claims can masquerade as confirmed user truth, or where corrections lose provenance:

1. **Model-supplied provenance is trusted directly (`read in code`):** `modules/memory/src/graph.rs:236-263,324-360` (`remember` / `remember_tool`) and `modules/memory/moss.module.json:776-780` let the model pass `provenance: "confirmed"` directly on `memory.remember` (and via `app_callAction` to `POST /graph/facts`, `chat.class: "write"` at `modules/memory/moss.module.json:197-205`). No server check verifies whether the turn is clean or whether the user actually confirmed it.
2. **User-authority confirmation routes are callable by chat (`read in code`):** `POST /graph/facts/:id/confirm`, `POST /candidates/:id/accept`, and `POST /memories` are declared `chat.class: "write"` in `modules/memory/moss.module.json:214-350`. In a clean chat or under YOLO, an agent calling `app_callAction` can self-confirm an inferred fact or self-accept a pending candidate without the user's own word.
3. **Background fact extraction ignores conversation taint (`read in code`):** `rust-spike/host-jobs/src/extract_facts.rs:889-990` forces `volunteered = false` on `surface = 'agent'` threads (good), **but never queries `app.chat_conversation_provenance` (`tainted_at IS NOT NULL`) for regular chats**. A tainted chat (one that read mail, web pages, attachments, or agent chats) can still auto-promote `prefers`, `has_goal`, `has_constraint`, `decided`, and `supersession` candidates (`extract_facts.rs:342-389`).
4. **Goals have zero provenance or confirmation state (`read in code`):** `app.moss_goals` (`packages/goals/sql/0123_long_running_goals.sql:1-24`, renamed in `0182_moss_rename_goals.sql`) has no confirmation state, origin, source link, or supersession column. `goals.create` and `goals.update` are plain `risk: "write"` tools (`modules/goals/moss.module.json:274-330`) with no `confirm_under_yolo` or confirmation gate: in a clean chat or under YOLO (even in a tainted chat!), an agent can immediately insert an `active` goal that syncs into Memory as `pinned: true` (`modules/goals/src/sync.rs:146-152`) and appears on Today (`modules/goals/ui/view.mjs:17-36`).
5. **Corrections lose dated provenance and break supersession chains (`read in code`):**
   - `modules/memory/host/src/lifecycle.rs:297-335` (`correct()`) creates a replacement `confirmed` fact, **drops `correctionReason`** (validated then discarded by `modules/memory/src/lifecycle.rs:148-159`), **omits `last_confirmed_at = now()`**, and reuses the old fact's `first_episode` instead of creating a new dated correction episode linking _when_ and _where_ the correction happened.
   - `modules/memory/host/src/dashboard.rs:413-432` (`accept()`) creates an empty-excerpt `'dashboard-review'` episode and **drops the candidate's original `episode_id`** instead of preserving original source provenance alongside the confirmation event, and omits `last_confirmed_at`.
   - `rust-spike/host-jobs/src/extract_facts.rs:593-610,682-694` supersedes an old fact **without setting `superseded_by_fact_id`**, and stores only `thread_id` (no `user_message_id` anchor) on the episode (`:875`).
6. **Standing rules can be smuggled via memory constraints or goals (`read in code`):** While `PUT /api/me/assistant/instructions`, `PUT /api/me/ask-first/*`, `/api/me/yolo*`, and `POST /api/modules/policy` are properly `Blocked(SelfAuthority)` (`rust-spike/shell/app/src/route_catalog_shell.rs:147-168,345-351,488`), a model or prompt injection can write behavioral rules into `app.memory_facts` (`predicate = 'has_constraint'`, `pinned = true`, `provenance = 'confirmed'`) or into `app.moss_goals` (`desired_outcome`), and `core()` (`modules/memory/host/src/store.rs:155-158`) admits any active fact with `confidence >= 0.80` even when `provenance = 'inferred'`.
7. **Chat recall and Memory UI erase the distinction (`read in code`):**
   - `rust-spike/chat-store/src/lib.rs:960-968` (`active_facts`, called by `rust-spike/shell/app/src/chat_saved.rs:449`) still injects bare unlabelled strings from legacy `app.chat_memory_facts`, ignoring `app.memory_facts` and all provenance marks.
   - `modules/memory/ui/view.mjs:46-55` collapses every non-confirmed fact into `"Unconfirmed"`, hiding `inferred` vs `proposed` vs `confirmed`, omitting `lastConfirmedAt`, source excerpts/links, and supersession history.

---

## 2. Unified State Model (Proposed)

Following `docs/DEVELOPMENT_STANDARDS.md` (Structural Standard: separate orthogonal concepts so invalid states become unrepresentable), split **epistemic confirmation state** from **immutable origin / source provenance** across facts, preferences, constraints/rules, and goals.

### 2.1 Confirmation Marks (Mutable Lifecycle State)

Every memory fact/preference/constraint (`app.memory_facts`), pending suggestion (`app.memory_candidates`), and long-running goal (`app.moss_goals`) carries one of three explicit, user-visible confirmation marks:

| Mark            | Meaning                                                                                                                                                                                            | Allowed to act as standing rule or active Focus goal? | Recall & UI treatment                                                                                                                                                              |
| :-------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`inferred`**  | Moss noticed a hunch from background extraction, a tainted conversation, mail/web/notes, recordings, or agent output.                                                                              | **Never.**                                            | Shown with **Inferred** badge and source; excluded from default `memory.core` profile and Today Focus; labeled `[inferred, <date>, <source>]` when returned by explicit search.    |
| **`proposed`**  | Actively surfaced for the owner's decision (pending `memory_candidates`, proposed goal, proposed standing rule, or downgraded write from an untrusted context).                                    | **Never.**                                            | Shown in **To review** (Memory) or **Proposed goals** (Goals/Today) with source excerpt/link and deterministic **Confirm / Edit & confirm / Dismiss / Never suggest** controls.    |
| **`confirmed`** | Explicitly adopted by the owner's own words (direct UI save, explicit Confirm/Accept/Correct action, approved confirmation card, or clean-chat direct command for low-risk non-rule facts per Q1). | **Yes** (within its kind and active validity window). | Shown with **Confirmed** badge, confirmation date (`confirmed_at` / `last_confirmed_at`), and source link; eligible for `memory.core`, Today Focus, and standing-rule enforcement. |

**State transitions (monotonic promotion, immutable retirement):**

- `inferred -> proposed -> confirmed` (or `inferred -> confirmed` via direct owner Confirm/Correct).
- `confirmed -> superseded` (via dated correction/replacement), `stale`, `expired`, `rejected`, or `archived`/`completed` (for goals).
- **Never** `superseded -> active` (`modules/memory/host/src/lifecycle.rs:193-197`, **read in code**) and **never** automatic promotion from `inferred`/`proposed` to `confirmed` without an owner-authority act.

### 2.2 Origin & Source Provenance (Immutable Evidence)

Keep `provenance` backward-compatible where legacy contracts read it, while adding explicit, server-stamped origin metadata (never accepted blindly from model tool arguments):

- **`origin_kind`** (`TEXT`, server-derived):
  - `user_direct` — direct owner form submission on a Moss UI screen (`POST /memories`, `POST /goals`, `POST /confirm`, `POST /correct`, `POST /accept`) or approved one-use confirmation card.
  - `user_chat_clean` — extracted or invoked during a chat turn where `app.chat_conversation_provenance.tainted_at IS NULL`, `surface <> 'agent'`, and the source text is the owner's own `role = 'user'` message.
  - `chat_tainted` — derived from a chat turn whose thread has `tainted_at IS NOT NULL` (or missing provenance row, failing closed per `chat_provenance.rs:123`, **read in code**).
  - `agent_output` — derived from a herdr/agent chat (`surface = 'agent'` / `agent_space_id IS NOT NULL`) or background subagent/coordinator output.
  - `email` / `web` / `note` / `calendar` / `attachment` / `recording` / `imported` — derived from outside or imported data.
- **Dated source links (`app.memory_episodes` & `app.moss_goals`):**
  - Every fact, candidate, correction, and goal links to at least one dated source record carrying:
    - `source_kind` (widened to include `'web'`, `'agent_chat'`, `'attachment'`, `'correction'`),
    - `source_ref` (canonical stable target: e.g. `chat:<thread_id>#msg:<user_message_id>`, `agent:<space_id>/<thread_id>#msg:<message_id>`, `email:<message_id>`, `goal:<goal_id>`, `ui:memory-screen`, or validated `https://` URL for web),
    - `source_label` (human-readable label, redacted via `safety_core::redact`),
    - `source_url` (nullable safe internal app route or validated `http`/`https` link — never `javascript:`/`data:` — so the UI renders a real clickable link only when a valid link exists),
    - `occurred_at` (`TIMESTAMPTZ NOT NULL DEFAULT now()` on new writes),
    - `excerpt` (bounded, secret-cleaned quote from the source).

---

## 3. Hard Invariants

Every invariant below is enforced **server-side in Rust and SQL**, never by prompt instructions alone, and must have a negative-control test observed failing with the guard removed (`docs/DEVELOPMENT_STANDARDS.md` → Claims About Security Properties).

1. **Invariant I1 — Only the user's own words create standing rules or confirmed goals.**
   - **Covered targets:**
     1. Standing assistant instructions (`PUT /api/me/assistant/instructions` — already `Blocked(SelfAuthority)` at `route_catalog_shell.rs:168`, **read in code**).
     2. Autonomy & approval policy switches (`PUT /api/me/ask-first/*`, `/api/me/yolo*`, `POST /api/modules/policy` — already `Blocked(SelfAuthority)` at `route_catalog_shell.rs:150-155,345-351,488`, **read in code**).
     3. Standing rules / behavioral constraints in Memory (`app.memory_facts` where `predicate = 'has_constraint'` or `record_kind = 'constraint'`, plus any future standing-rule store).
     4. Confirmed goals (`app.moss_goals` with `confirmation_state = 'confirmed'`, and `app.memory_facts` where `predicate = 'has_goal'` or `record_kind = 'goal'`).
   - **Enforcement rules:**
     - Content originating from `email`, `web`, `note`, `calendar`, `attachment`, `recording`, `agent_output`, `imported`, or `chat_tainted` can **NEVER** create or transition any covered target to `confirmed` — **not even when YOLO (`Auto-approve actions`) is on**.
     - `chat.extract-facts` (`rust-spike/host-jobs/src/extract_facts.rs`) MUST query `app.chat_conversation_provenance` (`tainted_at IS NULL`, failing closed if absent) and `surface`:
       - If tainted OR `surface = 'agent'`: **all** extracted candidates are forced to `confirmation_state = 'inferred'`, `origin_kind = 'chat_tainted' | 'agent_output'`, and **never** auto-promoted (`Pending` only).
       - Even in a **clean** chat: `has_goal` and `has_constraint` candidates are **never** auto-promoted to `confirmed`; they are filed as `proposed` for explicit owner confirmation.
     - Chat tools (`memory.remember`, `goals.create`, `goals.update`):
       - **Server strips/ignores caller-claimed `confirmed` status.** The host/module sets `confirmation_state` and `origin_kind` from the verified call context (clean vs tainted, card-approved vs policy-auto), never from model arguments.
       - Promoting or creating a **confirmed goal** or **confirmed constraint/rule** from chat requires a one-use, exact-field approval card with `confirm_under_yolo: true` (see Q3); if the model calls `goals.create` without card approval (or in a tainted chat as a non-blocking suggestion), the server may only save `confirmation_state = 'proposed'` (or refuse confirmation and raise a card).
     - `app_callAction` route catalog (`modules/memory/moss.module.json`, `modules/goals/moss.module.json`):
       - Mark user-authority confirmation endpoints — `POST /graph/facts/:id/confirm`, `POST /candidates/:id/accept`, `POST /memories`, and the new `POST /goals/:id/confirm` — as `chat.class: "blocked"`, `blockedBecause: "self_authority"` so an agent can never confirm its own proposals via `app_callAction`.
       - For `POST /graph/facts` and `POST /goals` when reached through `app_callAction` (internal front-door grant), force server-side chat-origin downgrade (never `user_direct`) so `app_callAction` cannot bypass the tool-level invariant.

2. **Invariant I2 — Corrections supersede old claims with dated provenance and source links.**
   - Correcting a fact or goal **never** mutates the old claim in place and **never** deletes its history.
   - Atomically in one owner-scoped RLS transaction:
     1. Insert a new **`correction`** episode (`source_kind = 'correction'` or `'chat'`/`'manual'` with `occurred_at = now()`, `source_ref` pointing to the UI correction or exact `chat:<thread>#msg:<user_msg>`, `source_label`, optional `source_url`, and bounded `excerpt` carrying the correction text + `correction_reason`).
     2. Insert the replacement fact (or goal) with `confirmation_state = 'confirmed'`, `origin_kind = 'user_direct' | 'user_chat_clean'`, `last_confirmed_at = now()`, `supersedes_fact_id` / `correction_reason`, linking **both** the new dated correction episode (as primary/newest source) **and** carried historical source episodes so original context is preserved without hiding when the correction happened.
     3. Update the old fact (and any conflict-group siblings) to `status = 'superseded'`, `superseded_by_fact_id = <new_id>`, `valid_to = COALESCE(valid_to, now())`, and mark its `memory_search_documents` row `'inactive'`.
   - Fix `extract_facts.rs:593-610,682-694` (**read in code**): create the new fact first (only allowed on untainted explicit user corrections of non-rule facts, otherwise filed as a `proposed` supersession candidate!), then set `superseded_by_fact_id = <new_id>` atomically in the same transaction.
   - Preserve existing invariant: a superseded fact cannot be reactivated (`lifecycle.rs:193-197`, **read in code**); a new confirmed fact must be created instead.

3. **Invariant I3 — Untrusted or inferred claims never silently enter core prompt authority, and prompt caching stays intact.**
   - `modules/memory/host/src/store.rs:145-166` (`core()`) MUST require `confirmation_state = 'confirmed'` (removing the `OR confidence >= 0.80` bypass that currently admits high-confidence `inferred` rows into core memory).
   - `rust-spike/shell/app/src/chat_saved.rs:444-490` (`memory_block`) switches from bare `app.chat_memory_facts` strings to provenance-tagged `app.memory_facts` lines (`[confirmed · YYYY-MM-DD · source]` vs `[inferred · YYYY-MM-DD · source]`), with explicit framing telling the model that `inferred` / `proposed` items are unverified context, never standing rules.
   - **Prompt-cache discipline (`docs/DEVELOPMENT_STANDARDS.md`):** Dynamic memory facts, provenance dates, and goals MUST stay in the per-turn recall/context turn — **never** injected into `chat_instructions.rs`'s cached standing-instructions prefix (`render_base` / `render`).
   - **Recalled memory taint preserved:** Reading recalled memory (`memory_recall`, `app_searchAgentChats`) continues to mark the conversation tainted (`chat_provenance.rs:212-238`, **read in code**), so an old inferred memory recalled into a new chat cannot bootstrap itself into a standing rule or confirmed goal.

4. **Invariant I4 — Owner-only RLS, metadata-only jobs, and zero secret leakage.**
   - Every new column and table keeps `ENABLE` + `FORCE ROW LEVEL SECURITY` scoped to `owner_user_id = app.current_actor_user_id()` (`jarvis_app_runtime`, `jarvis_worker_runtime`) with no admin private-data bypass (`CLAUDE.md`).
   - All free-text provenance fields (`source_label`, `excerpt`, `correction_reason`) pass secret redaction (`safety_core::redact`) and sensitive-text checks before storage and before UI/recall display.
   - Background jobs (`chat.extract-facts`, `goals-memory-sync`) remain metadata/ID-only (`CLAUDE.md`).
   - Account export & delete (`modules/memory/host/src/account.rs`, `rust-spike/host-jobs/tools/gen_export_sql.py` → regenerated `export_sql.rs`) include all new provenance/confirmation/correction columns without leaking vectors or secrets.

---

## 4. Existing Rust & SQL Seams (Verified in Code)

| Area                                    | Existing File & Verified Behaviour (`main` @ `3aca550c6`)                                                                                                                                                                                                                                        | Proposed Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| :-------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Memory SQL & packaging**              | `packages/memory/sql/0118`, `0119`, `0121`, `0377`; new module SQL lives in `modules/memory/sql/` with pinned SHA-256 digests in `modules/memory/host/src/package.rs:152-182` and `modules/memory/moss.module.json:69-96` (**read in code**).                                                    | Add new migration in `modules/memory/sql/<next>_memory_provenance_marks.sql` (plus `package.rs` hash pin + manifest list): add `confirmation_state`, `origin_kind`, `correction_reason` on `app.memory_facts`; `origin_kind` + `confirmation_state` (`'proposed'`) on `app.memory_candidates`; `source_url`, `source_message_id`, `origin_kind` on `app.memory_episodes`; widen `source_kind` CHECK for `'web'`, `'agent_chat'`, `'attachment'`, `'correction'`. Never edit applied migrations.                                                                                                            |
| **Memory guest & host write paths**     | `modules/memory/src/graph.rs:236-263,324-360` accepts model `provenance`; `modules/memory/host/src/store.rs:145-166,227-295` (`core`, `create_fact`); `modules/memory/host/src/lifecycle.rs:254-363` (`confirm`, `correct`); `modules/memory/host/src/dashboard.rs:365-432` (`accept`, `facts`). | Derive `confirmation_state` + `origin_kind` server-side from trusted call context (strip model `confirmed` claims); restrict `core()` to `confirmed`; record dated correction episode + `correction_reason` + `last_confirmed_at` in `correct()`; preserve original candidate `episode_id` + add confirmation episode + `last_confirmed_at` in `accept()`; add `confirmationState` filter to `memory.facts` and return `supersedes` / `supersededBy` summary in detail.                                                                                                                                    |
| **Memory manifest & chat routes**       | `modules/memory/moss.module.json:197-350,745-810` marks `confirm`, `accept`, `memories` as `chat.class: "write"` and exposes `provenance` on `memory.remember`.                                                                                                                                  | Block `confirm`, `accept`, `memories` from `app_callAction` (`blockedBecause: "self_authority"`); remove `confirmed` from `memory.remember` tool schema (or replace with read-only server stamping); require approval card (`confirm_under_yolo: true`) for `has_constraint`/`has_goal` or downgrade to `proposed`.                                                                                                                                                                                                                                                                                        |
| **Background fact extraction**          | `rust-spike/host-jobs/src/extract_facts.rs:342-389,593-695,889-990` checks `agent_space_id` only; skips `chat_conversation_provenance`; drops `superseded_by_fact_id`; uses `thread.to_string()` as `source_ref`.                                                                                | Query `app.chat_conversation_provenance` (fail closed if missing): tainted or agent threads force `inferred` + `Pending` only; clean threads never auto-confirm `has_goal` or `has_constraint` (`proposed` only); write `chat:<thread>#msg:<user_msg>` + `source_message_id` on episodes; set `superseded_by_fact_id` atomically when superseding.                                                                                                                                                                                                                                                         |
| **Goals SQL, guest & sync**             | `packages/goals/sql/0123`, `0182`, `0300`; `modules/goals/host/src/package.rs:29-38` (legacy-only SQL check today); `modules/goals/src/{goals,input,tools,chat,sync}.rs`; `modules/goals/moss.module.json`.                                                                                      | Extend `modules/goals/host/src/package.rs` like `memory`'s `package.rs` to support pinned module SQL in `modules/goals/sql/<next>_goals_provenance.sql`: add `confirmation_state` (`inferred`/`proposed`/`confirmed`), `origin_kind`, `source_kind`, `source_ref`, `source_label`, `source_url`, `source_excerpt`, `confirmed_at`, `superseded_by_goal_id`, `supersession_reason`. Add `POST /goals/:id/confirm` (`self_authority` blocked from chat) and `POST /goals/:id/supersede`. Update `goals::today` and `sync::write` so only `confirmed` active goals appear as confirmed Focus / pinned memory. |
| **Chat approval & taint seam**          | `rust-spike/agents/src/approvals.rs:157-244` (`ToolFacts.confirm_under_yolo` already exists, **read in code**); `rust-spike/shell/app/src/chat_provenance.rs:207-360`; `rust-spike/shell/app/src/chat_tools.rs:150-245`; `rust-spike/shell/app/src/app_actions.rs`.                              | Propagate trusted caller context (direct UI vs chat clean vs chat tainted vs card-approved) across the tool/front-door seam; set `confirm_under_yolo: true` on confirming goals or standing rules so YOLO never bypasses I1; ensure `app_callAction` internal front-door pass carries a chat-origin marker (`InternalFrontDoorMark` already exists at `app_actions.rs:17`, **read in code**) so routes distinguish direct UI clicks from agent calls.                                                                                                                                                      |
| **Chat recall & standing instructions** | `rust-spike/chat-store/src/lib.rs:960-968` (`active_facts` reads legacy `app.chat_memory_facts`); `rust-spike/shell/app/src/chat_saved.rs:444-490`; `rust-spike/shell/app/src/chat_instructions.rs:210-300`.                                                                                     | Switch `chat_saved.rs` recall to provenance-marked `app.memory_facts` (`[confirmed]` / `[inferred]`, dated, sourced); keep `chat_instructions.rs` byte-stable (add one static sentence stating the rule that only the person's own words confirm goals or standing rules; zero dynamic memory in the persona prefix).                                                                                                                                                                                                                                                                                      |
| **Memory & Goals UI**                   | `modules/memory/ui/{view.mjs,app.mjs,api.mjs,memory.css}`; `modules/goals/ui/{view.mjs,today.mjs,today.css}`.                                                                                                                                                                                    | Show distinct `Inferred` / `Proposed` / `Confirmed` badges (replacing `"Unconfirmed"`), confirmation date, source label + clickable safe source link + excerpt, supersession chain ("Replaced by / Replaces" with date and reason), provenance filter, and a quiet **Proposed goals** strip (hidden when empty).                                                                                                                                                                                                                                                                                           |
| **Export & Delete**                     | `modules/memory/host/src/account.rs:33-112`; `rust-spike/host-jobs/tools/gen_export_sql.py` → `export_sql.rs`.                                                                                                                                                                                   | Export all new provenance, confirmation, and supersession fields; regenerate `export_sql.rs` via `gen_export_sql.py` (never hand-edit).                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |

---

## 5. App Map Truthfulness & Design System Plan

Per `CLAUDE.md`, `AGENTS.md`, and `docs/DEVELOPMENT_STANDARDS.md`, every product PR must keep Moss's app map truthful **in the same PR**:

- **`modules/memory/moss.module.json`:** Update `description`, `routes` (`self_authority` blocks on confirm/accept/memories), `tools` (`memory.remember` schema and description), and `features` (`memory.screen`, `memory.remember`, `memory.recall`, `memory.lifecycle`, `memory.chat-tools`, `memory.account`) with exact confirmation marks, provenance rules, new errors (e.g., `memory-untrusted-confirmation-refused`), and remediations.
- **`modules/goals/moss.module.json`:** Update `description`, `routes` (new `POST /goals/:id/confirm`, `POST /goals/:id/supersede`), `tools` (`goals.create`, `goals.update`), and `features` (`goals.list-create-change-close`, `goals.chat-tools`, `goals.memory-sync`, `goals.today-data`, `goals.today-screen`) explaining confirmed vs proposed/inferred goals, errors, and remediations.
- **`packages/shared/src/app-map-rust-chat.ts`:** Update `rust-chat-standing-instructions` and `rust-chat-acts-through-app` to document that memory/goal confirmation routes are blocked as self-authority from chat, that YOLO does not bypass the confirmed-goal/standing-rule invariant, and that recalled facts carry confirmation marks and dates.
- **`packages/shared/src/app-map-rust-agents.ts`:** Keep the P7 agent-memory note aligned with the unified `inferred` / `proposed` / `confirmed` states.
- **`tests/unit/app-map-integrity.test.ts` & `dist/app-map.json`:** Update expected Rust route declarations if any core route changes, rebuild `dist/app-map.json`, and run `tests/unit/app-map-integrity.test.ts` in the same PR.
- **Design System & Mockup Gate:** Before Phase 4 UI implementation begins, produce static HTML mockups (using `@moss/ui` `jds-*` primitives and `tokens.css` tokens, covering populated, empty, loading, error, and supersession states) for the updated Memory screen and Proposed Goals strip, get Ben's sign-off, and run `pnpm check:design-tokens` and `pnpm check:ui-classes`.

---

## 6. Open Questions for Ben

1. **Q1 — Clean-chat `"remember I prefer X"` auto-confirm vs always-propose:**
   In an **untainted** chat where you directly say `"remember I prefer dark roast coffee"`, should low-risk **facts and preferences** still save directly as `confirmed` (with `origin_kind = 'user_chat_clean'` and a source link to that exact message), while **goals (`has_goal` / `moss_goals`) and standing rules (`has_constraint`)** ALWAYS require an explicit confirmation card or UI click?
   - _Recommendation:_ **Yes.** Keeps everyday preference capture effortless while enforcing hard confirmation on every goal and standing rule.
2. **Q2 — Where should `proposed` / `inferred` goals live?**
   Store them directly in `app.moss_goals` with `confirmation_state IN ('inferred', 'proposed', 'confirmed')` (keeping Today's Focus strictly filtered to `confirmed`, and rendering a collapsible **Proposed goals** strip only when non-empty), OR keep proposed goals in `app.memory_candidates` until accepted?
   - _Recommendation:_ **Directly in `app.moss_goals`** with `confirmation_state`. Preserves typed goal fields (`desired_outcome`, `priority`, `target_at`, `evidence`) and allows one clean Confirm / Edit & confirm / Dismiss / Supersede lifecycle.
3. **Q3 — Hard invariant under YOLO (`Auto-approve actions` on):**
   Should creating a **confirmed goal** or **confirmed standing rule/constraint** override YOLO (`confirm_under_yolo: true`), or automatically downgrade to `proposed` when invoked from a tainted chat?
   - _Recommendation:_ **Both.** Never allow silent `confirmed` creation under YOLO: clean-chat explicit confirmation raises a card even under YOLO (`confirm_under_yolo: true`), and tainted-chat / outside-sourced invocations can only file `proposed` (or `inferred`), never `confirmed`.
4. **Q4 — Retire legacy `app.chat_memory_facts` from Rust chat recall?**
   Switch `rust-spike/shell/app/src/chat_saved.rs:449` to read provenance-marked `app.memory_facts` (after verifying idempotent backfill via `app.memory_legacy_fact_migrations`) rather than dual-reading bare strings from `app.chat_memory_facts`?
   - _Recommendation:_ **Yes — switch to `app.memory_facts`** so every recalled line carries a single canonical mark, date, and source link.
5. **Q5 — Keep `provenance` backward-compatible alongside `confirmation_state` + `origin_kind`?**
   Add `confirmation_state ('inferred' | 'proposed' | 'confirmed')` and `origin_kind` as orthogonal columns while keeping legacy `provenance` mapped cleanly (`confirmed -> confirmed`, `proposed/inferred -> inferred`, `user_chat_clean -> volunteered`) so existing module oracles and exports migrate without breakage?
   - _Recommendation:_ **Yes.** Cleanest separation of state vs origin with zero breaking churn on existing tables.

---

## 7. Phased Build & Verification Plan

Each phase lands as its own small PR (after Ben approves this spec and answers Q1–Q5), respecting `CLAUDE.md` and `AGENTS.md` Rust gate notes (`cargo +1.95.0 fmt` on touched files only, task-owned `CARGO_TARGET_DIR`, `-j 1 --test-threads=1` on memory-limited boxes, byte-identical package digests).

### Phase 1 — Schema, Provenance Model & Server-Side Invariant Core (Memory + Extraction)

- **Build:**
  - Add `modules/memory/sql/<next>_memory_provenance_marks.sql` (and pin digest in `modules/memory/host/src/package.rs` + `moss.module.json`). Backfill existing `confirmed` facts -> `confirmation_state = 'confirmed'`, `volunteered` -> `'confirmed'` or `'proposed'` (per Q1/Q5), `inferred`/`imported` -> `'inferred'`.
  - Update `modules/memory/src/{graph,lifecycle,dashboard,score}.rs` and `modules/memory/host/src/{store,lifecycle,dashboard,account}.rs`:
    - Strip model-supplied `confirmed` provenance; derive `confirmation_state` + `origin_kind` from trusted host call context.
    - Restrict `memory.core` to `confirmation_state = 'confirmed'`.
    - Fix `correct()` to create a dated correction episode, persist `correction_reason`, set `last_confirmed_at = now()`, link both correction and historical episodes, and set `superseded_by_fact_id`.
    - Fix `accept()` to keep original candidate `episode_id`, add dated confirmation episode, and set `last_confirmed_at = now()`.
  - Update `rust-spike/host-jobs/src/extract_facts.rs`:
    - Query `app.chat_conversation_provenance` (fail closed); force tainted and agent threads to `inferred` + `Pending`.
    - Never auto-confirm `has_goal` or `has_constraint` even in clean chats (`proposed` only).
    - Record `chat:<thread>#msg:<user_message_id>` + `source_message_id`; set `superseded_by_fact_id` atomically on grounded clean-chat supersessions.
  - Update `modules/memory/moss.module.json` (`self_authority` blocks on `confirm`/`accept`/`memories`, updated app-map features/errors) and `gen_export_sql.py` → `export_sql.rs`.
- **Verification:**
  - Unit + DB integration tests in `modules/memory/host/tests/` and `rust-spike/host-jobs/tests/`:
    - **Negative-control security proofs** (observed failing with guard removed): (a) model calling `memory.remember` with `provenance: "confirmed"` in a tainted chat cannot create a `confirmed` fact or standing constraint; (b) `chat.extract-facts` on a thread tainted by email/web/attachment/agent-chat never auto-promotes any fact or goal; (c) `app_callAction` calling `POST /graph/facts/:id/confirm` or `POST /candidates/:id/accept` is deterministically refused as `self_authority`.
    - Correction chain proof: old fact becomes `superseded` with non-null `superseded_by_fact_id`, new fact carries dated correction episode + `correction_reason` + `last_confirmed_at` + historical source link, old fact stays excluded from recall and refuses reactivation.
  - Cross-user RLS test (Account B cannot read, confirm, or correct Account A's facts/episodes/candidates).
  - Run `modules/memory` host/Wasm/package tests, `rust-spike/host-jobs` DB tests, and `tests/unit/app-map-integrity.test.ts`.

### Phase 2 — Goals Provenance, Confirmation States & Shell Approval Seam

- **Build:**
  - Extend `modules/goals/host/src/package.rs` for pinned module SQL and add `modules/goals/sql/<next>_goals_provenance.sql` (`confirmation_state`, `origin_kind`, source fields, `confirmed_at`, `superseded_by_goal_id`, `supersession_reason`).
  - Update `modules/goals/src/{goals,input,tools,chat,sync}.rs`:
    - Add `POST /goals/:id/confirm` (blocked as `self_authority` from chat) and `POST /goals/:id/supersede` (creates replacement goal + dated supersession link).
    - Enforce server-derived `confirmation_state`: direct UI `POST /goals` -> `confirmed`; chat `goals.create` in tainted chat -> `proposed` only; confirming a goal from clean chat requires an approval card with `confirm_under_yolo: true`.
    - Filter `GET /goals/today` and pinned `goals-memory-sync` to `status = 'active' AND confirmation_state = 'confirmed'`.
  - Update `rust-spike/shell/app/src/{chat_provenance.rs,chat_tools.rs,app_actions.rs,chat_saved.rs,chat_instructions.rs}`:
    - Propagate chat-origin / taint context across `InternalFrontDoorMark` and module tool calls.
    - Enforce `confirm_under_yolo: true` on standing-rule / confirmed-goal mutations (per Q3).
    - Switch `chat_saved.rs` recall to provenance-marked `app.memory_facts` (`[confirmed · date · source]` / `[inferred · date · source]`) while keeping `chat_instructions.rs` byte-stable (prompt-cache discipline).
  - Update `modules/goals/moss.module.json`, `packages/shared/src/app-map-rust-chat.ts`, `packages/shared/src/app-map-rust-agents.ts`, and rebuild `dist/app-map.json`.
- **Verification:**
  - **Negative-control security proofs** (observed failing with guard removed): (a) tainted chat with YOLO **on** calling `goals.create` or `app_callAction POST /goals` cannot produce a `confirmed` goal or appear on `GET /goals/today`; (b) clean chat calling `goals.create` with YOLO **on** still requires confirmation card (`YoloConfirm`) for a confirmed goal; (c) prompt-cache test asserting `chat_instructions::render` is byte-identical across turns as memory facts change.
  - Run `modules/goals` tests (`cargo test`, `goals_server`), `rust-spike/agents` (`approvals` tests), `rust-spike/shell/app` (`chat_provenance`, `runner_recall_tests`), and `tests/unit/app-map-integrity.test.ts`.

### Phase 3 — UI Mockups & Approval Gate

- **Build:**
  - Author static HTML mockups in `docs/superpowers/specs/` using `@moss/ui` `jds-*` tokens/primitives for:
    1. Updated **Memory & context** screen (`Inferred` / `Proposed` / `Confirmed` badges, provenance filter, detail sheet with confirmation date, clickable source link + excerpt, and supersession chain with dated reason).
    2. **Proposed goals** strip (on Goals / Today, hidden when empty) with origin badge, source link, Confirm, Edit & confirm, and Dismiss actions.
  - Get Ben's explicit sign-off on the mockups before starting Phase 4.

### Phase 4 — Memory & Goals UI, Export Parity, and Live-Path Proof

- **Build:**
  - Implement approved UI updates in `modules/memory/ui/{view.mjs,app.mjs,api.mjs,memory.css}` and `modules/goals/ui/{view.mjs,today.mjs,today.css}` (layout-only CSS + `jds-*` tokens).
  - Verify export/delete round-trip covers every new provenance & supersession field.
- **Verification:**
  - Run `pnpm lint`, `pnpm format:check`, `pnpm check:file-size`, `pnpm typecheck`, `pnpm check:design-tokens`, `pnpm check:ui-classes`, `modules/memory/ui/view.test.mjs`, `modules/goals/ui/view.test.mjs`, and `tests/unit/app-map-integrity.test.ts`.
  - **Live-path E2E gate (`docs/DEVELOPMENT_STANDARDS.md`):** Exercise on a live dev Rust Moss instance against real Postgres data (no faked responses): (1) read outside content in chat → verify extracted candidate stays `inferred`/`proposed` and never creates a confirmed goal or standing rule; (2) confirm a proposed fact/goal through the real UI → verify `Confirmed` mark, date, and source link; (3) correct a confirmed fact → verify old claim moves to History as `Superseded` linked to the new dated claim with reason and source link.
