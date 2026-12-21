# Explicit Provenance, Confirmation States, and Corrections for Moss Memory, Facts, and Goals

- **Status:** **Draft design spec for Ben's approval.** No product code is written here.
- **Task:** JS-738
- **Date:** 2026-12-21
- **Repo:** `~/Jarv1s` (verified against `main` at `3aca550c6`)
- **References:**
  - 2026-12-20 Claude Duet capabilities survey (Memory & Trust model sections, coordinator notes)
  - 2026-12-20 Muse capabilities survey (Memory, Goals & Trust sections, coordinator notes)
  - `docs/DEVELOPMENT_STANDARDS.md` (App Map Truthfulness, Claims About Security Properties, Live-Path Gate, Design System Guardrails, Prompt-Cache Discipline)
- **Scope:** Rust Moss (`rust-spike/`), `modules/memory/`, `modules/goals/`, module SQL migrations, `packages/shared/src/app-map-*.ts`, and verification gates. No legacy TypeScript server expansion, with one narrow exemption: updating column lists in `packages/settings/src/data-export-queries.ts` solely because `rust-spike/host-jobs/tools/gen_export_sql.py` generates `rust-spike/host-jobs/src/export_sql.rs` from those queries (**read in code**).

Every code or security claim below carries a verification mark: **read in code** (verified in `~/Jarv1s` at `3aca550c6`), **stated** (in reference notes or repo docs), **searched, not found** (confirmed absent in `~/Jarv1s`), or **proposed**.

---

## 1. Problem & Why Today's Seams Leak

Moss already has strong pieces of a provenance-aware memory system — `app.memory_facts`, `app.memory_episodes`, `app.memory_candidates`, `app.chat_conversation_provenance` (durable conversation taint), and `SelfAuthority` route blocks in `route_catalog_shell.rs`. However, reading the live Rust implementation reveals eight concrete gaps where inferred or outside-sourced claims can masquerade as confirmed user truth, or where corrections lose provenance:

1. **Model-supplied provenance, pin, and source metadata are trusted directly (`read in code`):** `modules/memory/src/graph.rs:236-263,324-360` (`remember` / `remember_tool`) and `modules/memory/moss.module.json:768-804` let the model pass `provenance: "confirmed"`, `pinned: true`, and arbitrary `sourceKind`/`sourceRef`/`sourceLabel` directly on `memory.remember` (and via `app_callAction` to `POST /graph/facts`, `chat.class: "write"` at `modules/memory/moss.module.json:209`). No server check verifies whether the turn is clean or whether the user actually stated or confirmed the claim.
2. **User-authority memory lifecycle routes are callable by chat (`read in code`):** `POST /graph/facts/:id/confirm` (`:227`), `POST /graph/facts/:id/correct` (`:236` — saves a new `confirmed` fact at `modules/memory/host/src/lifecycle.rs:286-310`), `POST /graph/facts/:id/status` (`:245`), `POST /graph/facts/:id/supersede` (`:263`), `POST /graph/facts/:id/pin` (`:218`), `PATCH /graph/facts/:id` (`:350`), `POST /candidates/:id/accept` (`:323`), and `POST /memories` (`:290`) are all declared `chat.class: "write"` in `modules/memory/moss.module.json`. Ordinary writes run without a card in clean chats (`rust-spike/shell/app/src/app_actions.rs:170-180`) and under YOLO, allowing an agent to self-confirm or "correct" an inferred fact into a `confirmed` one without the user's own word.
3. **Background fact extraction ignores conversation taint and trusts model labels (`read in code`):** `rust-spike/host-jobs/src/extract_facts.rs:889-978` forces `volunteered = false` on `surface = 'agent'` threads (good), **but never queries `app.chat_conversation_provenance` (`tainted_at IS NOT NULL`) for regular chats**. Worse, `decide()` (`extract_facts.rs:404-448`) trusts the model's `provenance: "volunteered"` label (`:276,375`) without verifying that `source_excerpt` actually came from `read.user` rather than `read.assistant`, and stores the combined user+assistant transcript (`:871-880`).
4. **Goals have zero provenance or confirmation state, and chat can create or rewrite them (`read in code`):** `app.moss_goals` (`packages/goals/sql/0123_long_running_goals.sql:1-24`, renamed in `0182_moss_rename_goals.sql`) has no confirmation state, origin, source link, or supersession column. `goals.create` and `goals.update` are plain `risk: "write"` tools (`modules/goals/moss.module.json:274-330`) and `POST /goals` / `PATCH /goals/:id` are plain `chat.class: "write"` routes (`:61-86`). Module tools always receive `confirm_under_yolo: false` (`rust-spike/shell/app/src/chat_tools.rs:180`), so in a clean chat or under YOLO (even in a tainted chat!), an agent can immediately insert or rewrite an `active` goal that syncs into Memory as `pinned: true` (`modules/goals/src/sync.rs:164`) and appears on Today (`modules/goals/ui/view.mjs:17-36`).
5. **Corrections lose dated provenance and break supersession chains (`read in code`):**
   - `modules/memory/host/src/lifecycle.rs:286-360` (`correct()`) creates a replacement `confirmed` fact, **drops `correctionReason`** (validated in `modules/memory/src/lifecycle.rs:138` then omitted from the host call), **omits `last_confirmed_at = now()`**, and reuses the old fact's `first_episode` instead of creating a new dated correction episode linking _when_ and _where_ the correction happened.
   - `modules/memory/host/src/dashboard.rs:343-418` (`accept()`) creates an empty-excerpt `'dashboard-review'` episode and **drops the candidate's original `episode_id`** instead of preserving original source provenance alongside the confirmation event, and omits `last_confirmed_at`.
   - `rust-spike/host-jobs/src/extract_facts.rs:593-610,682-694` supersedes an old fact **without setting `superseded_by_fact_id`**, and inserts the episode (`:878-880`) with only `thread.to_string()` (no `user_message_id` anchor).
6. **Standing rules can be smuggled via memory constraints, pinned facts, or goals (`read in code`):** While `PUT /api/me/assistant/instructions`, `PUT /api/me/ask-first/*`, `/api/me/yolo*`, and `POST /api/modules/policy` are properly `Blocked(SelfAuthority)` (`rust-spike/shell/app/src/route_catalog_shell.rs:147-168,345-351,488`), a model or prompt injection can write behavioral rules into `app.memory_facts` (`predicate = 'has_constraint'`, `pinned = true`, `provenance = 'confirmed'`) or into `app.moss_goals` (`desired_outcome`).
7. **Core profile query admits unconfirmed facts through two bypasses (`read in code`):** `modules/memory/host/src/store.rs:157-158` (`core()`) admits any active fact matching `(f.pinned = true AND f.confidence >= 0.70) OR f.provenance = 'confirmed' OR f.confidence >= 0.80` — letting both high-confidence `inferred` rows and `pinned` `inferred` rows enter core profile memory.
8. **Chat recall and Memory UI erase the distinction (`read in code`):**
   - `rust-spike/chat-store/src/lib.rs:960-968` (`active_facts`, called by `rust-spike/shell/app/src/chat_saved.rs:449`) still injects bare unlabelled strings from legacy `app.chat_memory_facts`, ignoring `app.memory_facts` and all provenance marks.
   - `modules/memory/ui/view.mjs:46-55` collapses every non-confirmed fact into `"Unconfirmed"`, hiding `inferred` vs `proposed` vs `confirmed`, omitting `lastConfirmedAt`, source excerpts/links, and supersession history.

---

## 2. Unified State Model (Proposed)

Following `docs/DEVELOPMENT_STANDARDS.md` (Structural Standard: separate orthogonal concepts so invalid states become unrepresentable), separate **authoritative confirmation state** from **immutable origin / source provenance** across facts, preferences, constraints/rules, and goals.

### 2.1 Authoritative Confirmation State (`confirmation_state`)

`confirmation_state` (`TEXT NOT NULL CHECK (confirmation_state IN ('inferred', 'proposed', 'confirmed'))`) is the **single source of truth** for epistemic authority across `app.memory_facts`, `app.memory_candidates`, and `app.moss_goals`:

| Mark            | Meaning                                                                                                                                                                                                   | Where rows live & appear                                                                                                                                                                                                                                                                                                             | Allowed as standing rule or active Focus goal? |
| :-------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------- |
| **`inferred`**  | Moss noticed a hunch from background extraction, a tainted chat, mail/web/notes, recordings, or agent output.                                                                                             | Pending review rows in `app.memory_candidates` (**To review** tab, badged **Inferred** + source); existing/recording/backfilled inferred rows in `app.memory_facts` (**Saved memories**, badged **Inferred**, excluded from `memory.core`); inferred rows in `app.moss_goals` (**Proposed goals** strip, excluded from Today Focus). | **Never.**                                     |
| **`proposed`**  | Actively proposed for the owner's decision (from a clean chat tool/extraction, ungrounded correction, or goal/rule proposal).                                                                             | Pending review rows in `app.memory_candidates` (**To review** tab, badged **Proposed** + source) and proposed rows in `app.moss_goals` (**Proposed goals** strip with **Confirm / Edit & confirm / Dismiss**).                                                                                                                       | **Never.**                                     |
| **`confirmed`** | Explicitly adopted by the owner's own verified words (direct UI save/Confirm/Accept/Correct, approved one-use confirmation card, or verified clean-chat user command for low-risk non-rule facts per Q1). | Active rows in `app.memory_facts` (**Saved memories**, badged **Confirmed** with confirmation date and source link) and confirmed rows in `app.moss_goals` (**Today Focus** + pinned `goals-memory-sync`).                                                                                                                           | **Yes** (within active validity window).       |

**Legacy `provenance` compatibility invariant (single source of truth):**

- `app.memory_facts.confirmation_state` is authoritative; legacy `provenance` is retained solely as a synchronized compatibility mirror enforced in Postgres by:
  `CHECK ((confirmation_state = 'confirmed') = (provenance = 'confirmed'))`
  so SQL rejects any drift between the two columns.
- Derived mirror mapping on write: `confirmed -> 'confirmed'`; `origin_kind = 'imported' -> 'imported'`; `origin_kind = 'user_chat_clean' AND confirmation_state <> 'confirmed' -> 'volunteered'`; all others -> `'inferred'`.
- **Every writer of `app.memory_facts` updated in lockstep:** `modules/memory/host/src/store.rs` (`create_fact`), `modules/memory/host/src/lifecycle.rs` (`confirm`, `correct`), `modules/memory/host/src/dashboard.rs` (`accept`), `modules/memory/host/src/recording/apply.rs` (`create_fact` — always `origin_kind = 'recording'`, `confirmation_state = 'inferred'`), and `rust-spike/host-jobs/src/extract_facts.rs` (`create_fact`, `promote`).

**Monotonic transitions & immutable retirement:**

- `inferred -> proposed -> confirmed` (or `inferred -> confirmed` via direct owner Confirm/Correct).
- `confirmed -> superseded` (via dated correction/replacement), `stale`, `expired`, `rejected`, or `archived`/`completed` (for goals).
- **Never** `superseded -> active` (`modules/memory/host/src/lifecycle.rs:188-193`, **read in code**) and **never** automatic promotion to `confirmed` without an owner-authority act.

### 2.2 Immutable Origin & Dated Source Links (`origin_kind` + `memory_episodes`)

Server-stamped `origin_kind` (`TEXT NOT NULL`, never taken from model tool arguments) records where a claim entered:

- `user_direct` — direct owner browser/UI submission (`POST /memories`, `POST /goals`, `POST /confirm`, `POST /correct`, `POST /accept`) or approved one-use confirmation card.
- `user_chat_clean` — verified user-authored text in a clean thread (`app.chat_conversation_provenance.tainted_at IS NULL`, `surface <> 'agent'`, verbatim excerpt match in `role = 'user'` message).
- `chat_tainted` — derived from a chat turn where `tainted_at IS NOT NULL` (or missing provenance row, failing closed per `chat_provenance.rs:123`, **read in code**).
- `agent_output` — derived from a herdr/agent chat (`surface = 'agent'` / `agent_space_id IS NOT NULL`) or subagent/coordinator output.
- `email` / `web` / `note` / `calendar` / `attachment` / `recording` / `imported` — derived from outside or imported data.

**Dated source links (`app.memory_episodes` & `app.moss_goals`):**

- Respect `packages/memory/sql/0377_agent_chat_memory.sql:7-8` (**read in code**): **keep `app.memory_episodes.source_kind = 'chat'` for agent-chat episodes** and distinguish them via `origin_kind = 'agent_output'` + `chat_threads.surface = 'agent'` (do not add `'agent_chat'` to `memory_episodes.source_kind`). Widen `memory_episodes.source_kind` only for genuinely missing non-chat kinds: `'web'`, `'attachment'`, `'correction'`.
- Add `origin_kind`, `source_message_id` (nullable `UUID` anchor to `app.chat_messages.id`), and `source_url` (nullable validated internal Moss route or `http`/`https` URL — never `javascript:`/`data:`) on `app.memory_episodes`.
- Canonical `source_ref` format for chat turns: `chat:<thread_id>#msg:<user_message_id>` (replacing bare `thread_id`), with `occurred_at` always populated and `excerpt` redacted via `safety_core::redact`.

---

## 3. Hard Invariants

Every invariant below is enforced **server-side in Rust and SQL**, never by prompt wording alone, and must have a negative-control test observed **failing** with the guard removed (`docs/DEVELOPMENT_STANDARDS.md` → Claims About Security Properties).

1. **Invariant I1 — Only the user's own verified words create standing rules or confirmed goals.**
   - **Covered targets:**
     1. Standing assistant instructions (`PUT /api/me/assistant/instructions` — `Blocked(SelfAuthority)` at `route_catalog_shell.rs:168`, **read in code**).
     2. Autonomy & approval policy switches (`PUT /api/me/ask-first/*`, `/api/me/yolo*`, `POST /api/modules/policy` — `Blocked(SelfAuthority)` at `route_catalog_shell.rs:150-155,345-351,488`, **read in code**).
     3. Standing rules / behavioral constraints in Memory (`app.memory_facts` where `predicate = 'has_constraint'` or `record_kind = 'constraint'`, plus any future standing-rule store).
     4. Confirmed goals (`app.moss_goals` where `confirmation_state = 'confirmed'`, and `app.memory_facts` where `predicate = 'has_goal'` or `record_kind = 'goal'`).
   - **Clean boundary between direct UI routes and chat (`eliminates front-door seam ambiguity`):**
     - `InternalFrontDoorMark` (`rust-spike/safety-core/src/act_as.rs:23`, **read in code**) is only checked in `rust-spike/network/src/web.rs:388` and does **not** reach module handlers today. Rather than piping front-door flags into module HTTP handlers, **block every user-authority memory and goal mutation route from `app_callAction` as `chat.class: "blocked"`, `blockedBecause: "self_authority"`**:
       - Memory (`modules/memory/moss.module.json`): `POST /graph/facts`, `POST /graph/facts/:id/confirm`, `POST /graph/facts/:id/correct`, `POST /graph/facts/:id/supersede`, `POST /graph/facts/:id/status`, `POST /graph/facts/:id/pin`, `PATCH /graph/facts/:id`, `POST /candidates/:id/accept`, `POST /memories`.
       - Goals (`modules/goals/moss.module.json`): `POST /goals`, `PATCH /goals/:id`, `POST /goals/:id/confirm`, `POST /goals/:id/supersede`, `POST /goals/:id/evidence`.
     - Result: those HTTP endpoints are **exclusively** direct owner browser/UI actions (`origin_kind = 'user_direct'`), while chat interacts **only** through explicit chat tools under the gateway/approval policy.
   - **Server-side verification of "the user's own words" (zero model self-labeling):**
     - **`chat.extract-facts` (`rust-spike/host-jobs/src/extract_facts.rs`):**
       - Query `app.chat_conversation_provenance` (fail closed if row absent) and `surface`.
       - If tainted OR `surface = 'agent'`: force `confirmation_state = 'inferred'`, `origin_kind = 'chat_tainted' | 'agent_output'`, and **never** auto-promote (filed in `app.memory_candidates` as pending `inferred` only).
       - Even in a **clean** user thread: auto-promotion to `confirmed` (for low-risk non-rule/non-goal facts per Q1) is permitted **only** when ALL four server checks pass: (a) `tainted_at IS NULL` and `surface <> 'agent'`; (b) `read.user` (never `read.assistant`) matches `MEMORY_COMMAND` (or `CORRECTION` for grounded supersession); (c) normalized `c.source_excerpt` appears verbatim inside `read.user` (never only in `read.assistant`); and (d) `record_kind NOT IN ('goal', 'constraint')`. Anything else is filed as pending `proposed` (clean) or `inferred` (tainted) — never auto-promoted. Store `read.user` (bounded, secret-cleaned) as the primary quote on user-statement episodes instead of blending user+assistant prose (`:871-880`).
     - **`memory.remember` chat tool (`modules/memory` + host chat-tool runner):**
       - Ignore/re-stamp model-supplied `provenance`, `pinned`, `sourceKind`, `sourceRef`, and `sourceLabel`. The host stamps `sourceKind = 'chat'`, `sourceRef = chat:<thread_id>#msg:<latest_user_message_id>`, and checks the thread's taint + latest `role = 'user'` message.
       - If `predicate IN ('has_goal', 'has_constraint')` OR thread is tainted OR latest user message fails `MEMORY_COMMAND` + verbatim `excerpt` match: never write a `confirmed` fact; file a pending candidate (`proposed` if clean, `inferred` if tainted) in `app.memory_candidates` instead.
     - **Goals chat tools (`modules/goals` + `rust-spike/module-host` + `rust-spike/shell/app`):**
       - Add an optional `confirmUnderYolo: bool` (default `false`) field to `moss_module_host::manifest::Tool` and wire it in `rust-spike/shell/app/src/chat_tools.rs:180` (replacing hardcoded `confirm_under_yolo: false`).
       - Split proposing from confirming so each tool has one static, unambiguous policy:
         - **`goals.propose`** (`risk: "write"`, `confirmUnderYolo: false`, non-executing proposal): saves a row in `app.moss_goals` with `confirmation_state = 'proposed'` (or `'inferred'` when thread is tainted) and host-stamped `origin_kind` + source link. Never appears on Today Focus and never syncs as pinned memory.
         - **`goals.create`** (creates a `confirmed` goal) and **`goals.update`** (edits a `confirmed` goal's title, outcome, priority, cadence, target, or status): declared with `confirmUnderYolo: true` + `card: "prepareChatAction"`. In a **clean** chat, always requires an explicit one-use approval card (even under YOLO). In a **tainted** chat, **refused** before card creation with a deterministic message directing Moss to call `goals.propose` instead — so untrusted mail/web/agent content can never create or rewrite a confirmed goal, even under YOLO.
         - **`PATCH /goals/:id`** (direct UI only) never accepts `confirmationState`; only `POST /goals/:id/confirm` promotes `inferred`/`proposed` -> `confirmed`.
         - **`goals.addEvidence`** appends observation rows (`app.moss_goal_evidence`) with host-stamped `origin_kind` (never altering `title`, `desired_outcome`, `status`, or `confirmation_state`, and refusing closed or unconfirmed goals if policy restricts it; evidence from tainted chats is marked `inferred`).

2. **Invariant I2 — Corrections supersede old claims with dated provenance and source links.**
   - Correcting a fact or goal **never** mutates the old claim in place and **never** deletes its history.
   - Atomically in one owner-scoped RLS transaction (`modules/memory/host/src/lifecycle.rs:286`, `modules/goals`):
     1. Insert a new dated **`correction`** episode (`source_kind = 'correction'` for UI or `'chat'` with `origin_kind = 'user_chat_clean'` for verified chat corrections, `occurred_at = now()`, `source_ref` pointing to `ui:memory-correction:<old_id>` or `chat:<thread>#msg:<user_msg>`, `source_label`, optional `source_url`, and redacted `excerpt` capturing replacement + `correction_reason`).
     2. Insert the replacement fact (or goal) with `confirmation_state = 'confirmed'`, `provenance = 'confirmed'`, `origin_kind`, `last_confirmed_at = now()`, and `correction_reason`, linking **both** the new dated correction episode (newest/primary) **and** carried historical source episodes.
     3. Update the old fact (and conflict-group siblings) to `status = 'superseded'`, `superseded_by_fact_id = <new_id>`, `valid_to = COALESCE(valid_to, now())`, and set its `memory_search_documents` status to `'inactive'`.
   - Fix `extract_facts.rs:593-610,682-694` (**read in code**): create the replacement fact first (only when all four I1 clean-chat + verbatim user-quote + `CORRECTION` checks pass on non-rule/non-goal facts; otherwise file as a pending `proposed` supersession candidate), then set `superseded_by_fact_id = <new_id>` in the same transaction.
   - Preserve non-reactivation invariant: superseded facts cannot be reactivated (`modules/memory/host/src/lifecycle.rs:188-193`, **read in code**).

3. **Invariant I3 — Unconfirmed claims never silently enter core prompt authority, and prompt caching stays intact.**
   - `modules/memory/host/src/store.rs:145-166` (`core()`) MUST filter strictly by `f.confirmation_state = 'confirmed'` — removing **both** bypasses at `:157-158` (`f.pinned = true AND f.confidence >= 0.70` and `f.confidence >= 0.80`).
   - `rust-spike/shell/app/src/chat_saved.rs:444-490` (`memory_block`) switches from bare `app.chat_memory_facts` strings to provenance-tagged `app.memory_facts` lines (`[confirmed · YYYY-MM-DD · source]` vs `[inferred · YYYY-MM-DD · source]`), with explicit framing that `inferred` / `proposed` items are unverified context, never standing rules.
   - **Prompt-cache discipline (`docs/DEVELOPMENT_STANDARDS.md`):** Dynamic memory facts, provenance dates, and goals stay in the per-turn recall/context turn — **never** injected into `chat_instructions.rs`'s byte-stable standing-instructions prefix (`render_base` / `render`).
   - **Recalled memory taint preserved:** `memory_recall` and `app_searchAgentChats` continue marking the conversation tainted (`chat_provenance.rs:212-238`, **read in code**), preventing an old inferred memory from bootstrapping itself into a standing rule or confirmed goal.

4. **Invariant I4 — Owner-only RLS, metadata-only jobs, and zero secret leakage.**
   - Every new column and table keeps `ENABLE` + `FORCE ROW LEVEL SECURITY` scoped to `owner_user_id = app.current_actor_user_id()` (`jarvis_app_runtime`, `jarvis_worker_runtime`), with no admin private-data bypass (`CLAUDE.md`).
   - All free-text provenance fields (`source_label`, `excerpt`, `correction_reason`, `source_url`) pass validation and secret redaction (`safety_core::redact`) before storage and display.
   - Background jobs (`chat.extract-facts`, `goals-memory-sync`) carry IDs/metadata only (`CLAUDE.md`).
   - Account export & delete (`modules/memory/host/src/account.rs`, `packages/settings/src/data-export-queries.ts` → regenerated `rust-spike/host-jobs/src/export_sql.rs` via `gen_export_sql.py`) cover all new provenance, confirmation, and supersession fields for both Memory and Goals without exposing vectors or secrets.

---

## 4. Existing Rust & SQL Seams (Verified in Code)

| Area                              | Existing File & Verified Behaviour (`main` @ `3aca550c6`)                                                                                                                                                                                                                                      | Proposed Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| :-------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Memory SQL & packaging**        | `packages/memory/sql/0118`, `0119`, `0121`, `0377`; new module SQL lives in `modules/memory/sql/` with pinned SHA-256 digests in `modules/memory/host/src/package.rs:152-182` and `modules/memory/moss.module.json:69-96` (**read in code**).                                                  | Add `modules/memory/sql/<next>_memory_provenance_marks.sql` (pinned in `package.rs` + manifest): add `confirmation_state`, `origin_kind`, `correction_reason` + `CHECK ((confirmation_state = 'confirmed') = (provenance = 'confirmed'))` on `app.memory_facts`; `confirmation_state` + `origin_kind` on `app.memory_candidates`; `origin_kind`, `source_message_id`, `source_url` on `app.memory_episodes`; widen `memory_episodes.source_kind` for `'web'`, `'attachment'`, `'correction'` (keeping `'chat'` for agent chats per `0377`).                                                                                                      |
| **Memory guest & host**           | `modules/memory/src/graph.rs:236-263,324-360`; `modules/memory/src/lifecycle.rs:138`; `modules/memory/host/src/store.rs:145-166,227-295`; `modules/memory/host/src/lifecycle.rs:174-360`; `modules/memory/host/src/dashboard.rs:57-149,343-418`; `modules/memory/host/src/recording/apply.rs`. | Strip/re-stamp model `provenance`/`pinned`/`source` on `memory.remember`; filter `core()` strictly by `confirmation_state = 'confirmed'`; pass `correctionReason` from guest to host `correct()`, create dated correction episode, set `last_confirmed_at = now()`, link both correction & old episodes; preserve original `episode_id` + add confirmation episode + `last_confirmed_at` in `accept()`; update all 5 writers including `recording/apply.rs`; add `confirmationState` filter and supersession metadata to `memory.facts`.                                                                                                         |
| **Memory manifest**               | `modules/memory/moss.module.json:209-350,768-804,880` (`chatDefaults.content: "outside"`).                                                                                                                                                                                                     | Mark `POST /graph/facts`, `confirm`, `correct`, `supersede`, `status`, `pin`, `PATCH /graph/facts/:id`, `POST /candidates/:id/accept`, and `POST /memories` as `chat.class: "blocked"`, `blockedBecause: "self_authority"`. Remove caller-settable `provenance` and `pinned` from `memory.remember` tool schema.                                                                                                                                                                                                                                                                                                                                 |
| **Background fact extraction**    | `rust-spike/host-jobs/src/extract_facts.rs:276,375,404-448,593-695,871-978`.                                                                                                                                                                                                                   | Query `app.chat_conversation_provenance` (fail closed); force tainted/agent threads to `inferred` + `Pending`; verify verbatim `source_excerpt` in `read.user` + `MEMORY_COMMAND`/`CORRECTION` before clean-chat auto-promotion (never for `has_goal`/`has_constraint`); store `read.user` quote + `chat:<thread>#msg:<user_msg>` + `source_message_id`; set `superseded_by_fact_id` atomically.                                                                                                                                                                                                                                                 |
| **Goals SQL, guest & sync**       | `packages/goals/sql/0123`, `0182`, `0300`; `modules/goals/host/src/package.rs:29-38` (legacy-only SQL check today); `modules/goals/src/{goals,input,tools,chat,sync}.rs` (`sync.rs:164` sets `pinned`); `modules/goals/moss.module.json`.                                                      | Extend `modules/goals/host/src/package.rs` like `memory`'s `package.rs` to pin `modules/goals/sql/<next>_goals_provenance.sql` (`confirmation_state`, `origin_kind`, source fields, `confirmed_at`, `superseded_by_goal_id`, `supersession_reason`). Add `POST /goals/:id/confirm`, `POST /goals/:id/supersede`, and `goals.propose` tool; block `POST /goals`, `PATCH /goals/:id`, `confirm`, `supersede`, `evidence` as `self_authority` from `app_callAction`; set `confirmUnderYolo: true` on `goals.create`/`goals.update` and refuse them in tainted chats; filter `goals::today` and `sync::write` to `confirmation_state = 'confirmed'`. |
| **Module host & shell approvals** | `rust-spike/module-host/src/manifest.rs`; `rust-spike/agents/src/approvals.rs:157-244`; `rust-spike/shell/app/src/{chat_tools.rs:180,chat_provenance.rs:207-360,chat_saved.rs:444-490,chat_instructions.rs:210-300}`.                                                                          | Add `confirmUnderYolo` to manifest `Tool` and pass into `ToolFacts` at `chat_tools.rs:180`; pass verified turn context (thread id, latest user message id/text, taint) into `memory.remember` / `goals.*` tool resolution; switch `chat_saved.rs` recall to provenance-marked `app.memory_facts`; keep `chat_instructions.rs` byte-stable (one static rule line, zero dynamic memory).                                                                                                                                                                                                                                                           |
| **Export & Delete**               | `modules/memory/host/src/account.rs:33-112`; `packages/settings/src/data-export-queries.ts:464,483,551,771` → `rust-spike/host-jobs/tools/gen_export_sql.py` → `export_sql.rs:397,644`.                                                                                                        | Export all new provenance, confirmation, and supersession columns for both Memory (`memory_facts`, `memory_episodes`, `memory_candidates`) and Goals (`moss_goals`, `moss_goal_evidence`); regenerate `export_sql.rs`.                                                                                                                                                                                                                                                                                                                                                                                                                           |
| **Memory & Goals UI**             | `modules/memory/ui/{view.mjs,app.mjs,api.mjs,memory.css}`; `modules/goals/ui/{view.mjs,today.mjs,today.css}`.                                                                                                                                                                                  | Distinct **Inferred** / **Proposed** / **Confirmed** badges, provenance filter, confirmation date, clickable safe source link + excerpt, supersession chain ("Replaced by / Replaces" with date and reason), and a quiet **Proposed goals** strip (hidden when empty).                                                                                                                                                                                                                                                                                                                                                                           |

---

## 5. App Map Truthfulness & Design System Plan

Per `CLAUDE.md`, `AGENTS.md`, and `docs/DEVELOPMENT_STANDARDS.md`, every product PR must keep Moss's app map truthful **in the same PR**:

- **`modules/memory/moss.module.json`:** Update `description`, `routes` (`self_authority` blocks on all user-authority memory mutations), `tools` (`memory.remember` schema and behavior), and `features` (`memory.screen`, `memory.remember`, `memory.recall`, `memory.lifecycle`, `memory.chat-tools`, `memory.account`) with exact confirmation marks, provenance rules, errors, and remediations.
- **`modules/goals/moss.module.json`:** Update `description`, `routes` (`POST /goals/:id/confirm`, `POST /goals/:id/supersede`, `self_authority` blocks), `tools` (`goals.propose`, `goals.create`, `goals.update`, `goals.addEvidence`), and `features` (`goals.list-create-change-close`, `goals.evidence`, `goals.chat-tools`, `goals.memory-sync`, `goals.today-data`, `goals.today-screen`).
- **`packages/shared/src/app-map-rust-chat.ts`:** Update `rust-chat-standing-instructions` and `rust-chat-acts-through-app` to document that user-authority memory/goal mutation routes are blocked as self-authority from chat, that YOLO does not bypass the confirmed-goal/standing-rule invariant, and that recalled facts carry confirmation marks and dates.
- **`packages/shared/src/app-map-rust-agents.ts`:** Keep the P7 agent-memory note aligned with the unified `inferred` / `proposed` / `confirmed` marks.
- **Verification:** Run `tests/unit/app-map-integrity.test.ts` and rebuild the Rust app map (`scripts/build-app-map.ts --rust` → gitignored `dist/rust-app-map.json`, never committed) before integration tests.
- **Design System & Mockup Gate (`docs/DEVELOPMENT_STANDARDS.md`, Ben's 2026-09-05 ruling):** Static HTML mockups using `@moss/ui` `jds-*` primitives and `tokens.css` tokens (covering populated, empty, loading, error, and supersession states for both the Memory screen and the Proposed Goals strip) MUST be reviewed and approved by Ben **before any UI-bearing phase (Phase 2+) begins**, and `pnpm check:design-tokens` + `pnpm check:ui-classes` must pass on UI PRs.

---

## 6. Open Questions for Ben

1. **Q1 — Clean-chat `"remember I prefer X"` auto-confirm vs always-propose:**
   In an **untainted** chat where your own user message matches an explicit memory command and contains the quoted claim verbatim, should low-risk **facts and preferences** save directly as `confirmed` (with `origin_kind = 'user_chat_clean'` and a message link), while **goals (`has_goal` / `moss_goals`) and standing rules (`has_constraint`)** ALWAYS require an explicit confirmation card or UI click?
   - _Recommendation:_ **Yes.** Keeps everyday preference capture effortless while enforcing strict user-word verification and hard confirmation on every goal and standing rule.
2. **Q2 — Where should `proposed` / `inferred` goals live?**
   Store them directly in `app.moss_goals` with `confirmation_state IN ('inferred', 'proposed', 'confirmed')` (keeping Today Focus strictly filtered to `confirmed`, and rendering a collapsible **Proposed goals** strip only when non-empty), OR hold proposed goals in `app.memory_candidates` until accepted?
   - _Recommendation:_ **Directly in `app.moss_goals`** with `confirmation_state`. Keeps typed goal fields (`desired_outcome`, `priority`, `target_at`, `evidence`) in one table with one Confirm / Edit & confirm / Dismiss / Supersede lifecycle.
3. **Q3 — Behavior of `goals.create` / `goals.update` under YOLO and in tainted chats:**
   Split `goals.propose` (always writes `proposed`/`inferred`, runs without a card) from `goals.create` / `goals.update` (`confirmUnderYolo: true`, always raises a card in clean chat, and **refused** in tainted chat with guidance to call `goals.propose`)?
   - _Recommendation:_ **Yes.** Zero hidden per-call policy switches and guarantees mail/web/agent output can never create or rewrite a confirmed goal even under YOLO.
4. **Q4 — Retire legacy `app.chat_memory_facts` from Rust chat recall?**
   Switch `rust-spike/shell/app/src/chat_saved.rs:449` to read provenance-marked `app.memory_facts` (after verifying idempotent backfill via `app.memory_legacy_fact_migrations`) instead of bare strings from `app.chat_memory_facts`?
   - _Recommendation:_ **Yes.** Gives every recalled fact one canonical mark, date, and source link.
5. **Q5 — Backfill of existing `provenance = 'volunteered'` rows:**
   Old `volunteered` rows were saved before taint and user-quote verification existed. On migration, should existing `provenance = 'volunteered'` facts backfill conservatively to `confirmation_state = 'inferred'` (demoting unverified historical guesses out of `memory.core` until confirmed) OR `confirmation_state = 'confirmed'` (preserving current recall for existing accounts)?
   - _Recommendation:_ **Backfill existing `volunteered` -> `'inferred'`** (with `origin_kind = 'chat_inferred'`), keeping only existing `provenance = 'confirmed'` rows as `confirmation_state = 'confirmed'`, so `memory.core` is trustworthy from day one.

---

## 7. Phased Build & Verification Plan

Each phase lands as its own small PR after Ben approves this spec and answers Q1–Q5, honoring `CLAUDE.md` and `AGENTS.md` Rust gate notes (`cargo +1.95.0 fmt` on touched files only, task-owned `CARGO_TARGET_DIR`, `-j 1 --test-threads=1` on memory-limited boxes, byte-identical package digests).

### Phase 0 — UI Mockups & Sign-Off (Before Screen-Facing Code)

- **Build:** Author static HTML mockups in `docs/superpowers/specs/` using `@moss/ui` `jds-*` primitives and `tokens.css` tokens for:
  1. Updated **Memory & context** screen (**Inferred** / **Proposed** / **Confirmed** badges, provenance filter, detail sheet with confirmation date, safe clickable source link + excerpt, and supersession chain with dated reason).
  2. **Proposed goals** strip (on Goals / Today, hidden when empty) with origin badge, source link, Confirm, Edit & confirm, and Dismiss actions.
- **Gate:** Ben approves mockups before Phases 2–3 start, locking exact copy, routes, and states (`docs/DEVELOPMENT_STANDARDS.md`, Ben's 2026-09-05 ruling).

### Phase 1 — Memory Schema, Provenance Authority, Corrections & Extraction Hardening

- **Build:**
  - Add `modules/memory/sql/<next>_memory_provenance_marks.sql` (pinned in `modules/memory/host/src/package.rs` + `moss.module.json`) with `confirmation_state`, `origin_kind`, `correction_reason`, SQL consistency `CHECK ((confirmation_state = 'confirmed') = (provenance = 'confirmed'))`, and `memory_episodes` source link columns (`origin_kind`, `source_message_id`, `source_url`). Backfill per Q5.
  - Update all five `app.memory_facts` writers (`store.rs`, `lifecycle.rs`, `dashboard.rs`, `recording/apply.rs`, `extract_facts.rs`) and `modules/memory/src/{graph,lifecycle,dashboard,score}.rs`:
    - Strip/re-stamp model-supplied `provenance`, `pinned`, and `source` fields on `memory.remember`; enforce server-side clean-thread + `MEMORY_COMMAND` + verbatim user-message quote verification (non-rule/non-goal only) or downgrade to `app.memory_candidates`.
    - Restrict `memory.core` (`store.rs:157-158`) strictly to `f.confirmation_state = 'confirmed'` (removing both `pinned` and `confidence >= 0.80` bypasses).
    - Fix `correct()` (`lifecycle.rs:286`) to persist `correction_reason`, create a dated correction episode, set `last_confirmed_at = now()`, link both correction and historical episodes, and set `superseded_by_fact_id`.
    - Fix `accept()` (`dashboard.rs:343`) to preserve original `episode_id`, add a dated confirmation episode, and set `last_confirmed_at = now()`.
  - Update `rust-spike/host-jobs/src/extract_facts.rs`: check `app.chat_conversation_provenance` (fail closed), verify verbatim quote in `read.user` (never `read.assistant`), never auto-confirm `has_goal`/`has_constraint`, store `chat:<thread>#msg:<user_msg>` + `source_message_id`, and set `superseded_by_fact_id` atomically.
  - Update `modules/memory/moss.module.json` (`self_authority` blocks on `POST /graph/facts`, `confirm`, `correct`, `supersede`, `status`, `pin`, `PATCH /graph/facts/:id`, `accept`, `memories`; updated app-map features/errors), `modules/memory/host/src/account.rs`, and `packages/settings/src/data-export-queries.ts` → regenerated `export_sql.rs`.
- **Verification:**
  - **Negative-control security proofs** (observed failing with guard removed):
    1. Model calling `memory.remember` with `provenance: "confirmed"` / `pinned: true` in a tainted chat cannot create a `confirmed` fact or standing constraint.
    2. Assistant text (not user text) containing `"remember I prefer tea"` in a clean chat cannot produce a `confirmed` fact via either `extract_facts` or `memory.remember`.
    3. `chat.extract-facts` on a thread tainted by mail/web/attachment/agent-chat never auto-promotes any fact, preference, rule, or goal.
    4. `app_callAction` calling `POST /graph/facts`, `confirm`, `correct`, `supersede`, `status`, `pin`, `PATCH /graph/facts/:id`, `accept`, or `POST /memories` is deterministically refused as `self_authority`.
    5. A pinned `inferred` fact (`pinned = true, confidence = 0.95, confirmation_state = 'inferred'`) is excluded from `memory.core`.
  - Correction chain proof (`superseded_by_fact_id` non-null, dated correction episode + reason + `last_confirmed_at` + historical source preserved, reactivation refused) and cross-user RLS isolation tests.
  - Run `modules/memory` host/Wasm/package tests, `rust-spike/host-jobs` DB tests, and `tests/unit/app-map-integrity.test.ts`.

### Phase 2 — Goals Provenance, `confirmUnderYolo`, Shell Approval Seam & Chat Recall

- **Build:**
  - Add `confirmUnderYolo` to `moss_module_host::manifest::Tool` and wire it in `rust-spike/shell/app/src/chat_tools.rs:180`.
  - Extend `modules/goals/host/src/package.rs` for pinned module SQL and add `modules/goals/sql/<next>_goals_provenance.sql` (`confirmation_state`, `origin_kind`, source fields, `confirmed_at`, `superseded_by_goal_id`, `supersession_reason`).
  - Update `modules/goals/src/{goals,input,tools,chat,sync}.rs` and `modules/goals/moss.module.json`:
    - Add `POST /goals/:id/confirm`, `POST /goals/:id/supersede`, and `goals.propose` tool; block `POST /goals`, `PATCH /goals/:id`, `confirm`, `supersede`, and `evidence` as `self_authority` from `app_callAction`; strip `confirmationState` from `PATCH /goals/:id`.
    - Set `confirmUnderYolo: true` on `goals.create` and `goals.update`; refuse both in tainted chats with guidance to call `goals.propose`.
    - Filter `GET /goals/today` and pinned `goals-memory-sync` strictly to `status = 'active' AND confirmation_state = 'confirmed'`.
    - Stamp `origin_kind` on `goals.addEvidence` rows without mutating goal state.
  - Update `rust-spike/shell/app/src/{chat_provenance.rs,chat_saved.rs,chat_instructions.rs}`: switch `chat_saved.rs` recall to provenance-marked `app.memory_facts` (per Q4), keeping `chat_instructions.rs` byte-stable (prompt-cache discipline).
  - Update `packages/settings/src/data-export-queries.ts` (`moss_goals`, `moss_goal_evidence`) → regenerated `export_sql.rs`, `packages/shared/src/app-map-rust-chat.ts`, `packages/shared/src/app-map-rust-agents.ts`, and rebuild `dist/rust-app-map.json`.
- **Verification:**
  - **Negative-control security proofs** (observed failing with guard removed):
    1. Tainted chat with YOLO **on** calling `goals.create`, `goals.update`, or `app_callAction POST /goals` / `PATCH /goals/:id` cannot create or mutate a `confirmed` goal or affect `GET /goals/today`.
    2. Clean chat calling `goals.create` or `goals.update` with YOLO **on** still raises an approval card (`YoloConfirm`).
    3. Prompt-cache test asserting `chat_instructions::render` is byte-identical across turns as `app.memory_facts` changes.
  - Run `modules/goals` tests (`cargo test`, `goals_server`), `rust-spike/agents` (`approvals`), `rust-spike/shell/app` (`chat_provenance`, `runner_recall_tests`), and `tests/unit/app-map-integrity.test.ts`.

### Phase 3 — Memory & Goals UI, Export Parity & Live-Path Gate

- **Build:**
  - Implement approved Phase 0 mockups in `modules/memory/ui/{view.mjs,app.mjs,api.mjs,memory.css}` and `modules/goals/ui/{view.mjs,today.mjs,today.css}` (layout-only CSS + `@moss/ui` `jds-*` tokens).
  - Verify export/delete round-trip covers every new provenance, confirmation, and supersession field on both Memory and Goals.
- **Verification:**
  - Run `pnpm lint`, `pnpm format:check`, `pnpm check:file-size`, `pnpm typecheck`, `pnpm check:design-tokens`, `pnpm check:ui-classes`, `modules/memory/ui/view.test.mjs`, `modules/goals/ui/view.test.mjs`, and `tests/unit/app-map-integrity.test.ts`.
  - **Live-path E2E gate (`docs/DEVELOPMENT_STANDARDS.md`):** Exercise on a live dev Rust Moss instance against real Postgres data (no faked responses): (1) read outside content in chat → verify extracted candidate stays `inferred` and never creates a confirmed goal or standing rule (even with YOLO on); (2) confirm a proposed fact and proposed goal through the real UI → verify `Confirmed` mark, date, and source link; (3) correct a confirmed fact → verify old claim moves to History as `Superseded` linked to the new dated claim with reason and source link.
