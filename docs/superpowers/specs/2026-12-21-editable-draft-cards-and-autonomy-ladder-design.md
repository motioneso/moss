# Editable Draft Cards and Per-Task-Kind Autonomy Ladder — Design (JS-739)

- **Status:** Draft for Ben's approval. No product code written. Implementation starts only after
  Ben approves this spec, settles the open questions ([§8](#8-open-questions-for-ben)), and
  approves the Phase 0 static UI mockups ([§6.1](#61-design-system--mockup-gate)).
- **Task:** JS-739
- **Date:** 2026-12-21
- **Repo:** `~/Jarv1s` (all file and line citations below are pinned to this branch's base commit,
  `main` at `22b3514b3`)
- **Builds on:**
  - `docs/superpowers/specs/2026-12-19-gmail-calendar-full-control-design.md` (F162 / JS-728,
    shipped across JS-730, JS-750, JS-751, JS-752)
  - Batch approvals (JS-732) and existing Rust approval cards
  - 2026-12-20 Claude Duet capabilities survey (coordinator notes — Interaction design & Trust
    model)
- **Coordinates with:** JS-753 (Gmail compose/send/forward/reply-all tools — **proposed / not yet
  on `main`**), JS-735 (BYO payment and checkout connectors — payments remain strictly outside this
  ladder).
- **Scope:** Core Rust host (`rust-spike/agents`, `rust-spike/module-host`,
  `rust-spike/shell/{contract,app,ui}`), `modules/email`, `modules/calendar`, `modules/connectors`,
  owning-package Postgres SQL (`packages/ai/sql/`), export query source
  (`packages/settings/src/data-export-queries.ts`), and Rust app-map metadata (`packages/shared/`).
  Design only in this PR.

Every security or runtime claim carries a verification mark per `docs/DEVELOPMENT_STANDARDS.md`:
**read in code** (verified in `~/Jarv1s` at `22b3514b3`), **searched, not found**, or
**proposed**.

---

## 1. Problem & Goal

Today Moss already has per-action **Ask me first** binary switches for Gmail and Calendar (JS-730 /
JS-750 / JS-751 / JS-752, **read in code**) and exact-text approval cards (`approvalVersion`,
**read in code**). Two usability and trust gaps remain:

1. **Read-only send cards.** When Moss drafts an email reply, the approval card displays the text
   read-only (`rust-spike/shell/ui/src/chat_cards.rs:76-94`, **read in code**). Fixing a single
   word requires rejecting the card and asking Moss to try again. Meanwhile, even when the user
   typed the exact message and recipient word-for-word in a clean chat, Moss has no verified way to
   distinguish verbatim user text from model-reworded text.
2. **Binary, settings-only autonomy.** JS-730's switches represent only `ask = true` (ask first)
   or `ask = false` (auto-run). There is no **"Keep it"** level (Moss never runs or queues this
   action), and because every `PUT .../ask-first/...` route is `BlockedReason::SelfAuthority`,
   Moss cannot offer a one-tap card in chat to widen a standing rule when the user asks for it.

**Goal:** Deliver two tightly integrated capabilities by **extending JS-730's existing seams**
rather than building a parallel permission system:

1. **Editable draft cards** for anything sent in the user's name: the user edits message text
   directly on the card and clicks **Send**; the server validates locked routing fields, re-mints
   `approvalVersion` over the edited text while asserting locked fields did not drift, and executes
   without passing edits back through the agent. Clean-chat, bare-address exact user-authored text
   may optionally skip the draft card under strict server verification; any reworded text (and any
   reply requiring mail reads) always uses an editable draft card.
2. **A 3-level per-task-kind autonomy ladder** (`keep_it` / `draft_it` / `just_do_it`) that
   subsumes JS-730's binary `ask-first` switches cleanly, defaults to `draft_it`, and **widens
   only when the user accepts an explicit standing-rule card** (or edits their own Settings page).

### Explicitly out of scope

- Payments/purchases (JS-735 stays completely outside this ladder with its own `ApprovalKind::Purchase`
  and `force_confirm` floor), auth/credentials, or `SelfAuthority` HTTP routes.
- Letting the user edit locked reply routing (`To`, thread ID, account ID) on a reply card.
- Changing Calendar's scheduled day-plan time-block `Auto` mode (JS-728 Q5 keeps scheduled
  writebacks separate from chat switches).
- Building new messaging connectors (Slack, SMS) — this spec defines the manifest/card contract so
  future outbound modules opt in cleanly.

---

## 2. Hard Invariants

Violating any invariant below is a blocker.

1. **Server-side edits only; locked fields stay pinned; `approvalVersion` stays unbroken.** Only
   fields declared editable by the module's trusted `prepareChatAction` card builder may be edited
   from the card (never internal IDs, account IDs, or fixed reply recipients). On submit, the
   server applies validated edits to a clone of the stored parameters, re-runs `prepareChatAction`
   synchronously, asserts that `title`, `target`, and every non-editable row in `fields` remain
   **byte-equal** to the pending card the user saw (returning `409 Conflict` with the card still
   open if any locked field drifted), mints a fresh `approvalVersion` over the exact edited text,
   and executes `run_approved` with those server-held parameters (**proposed**). Edited bytes never
   return to `moss-runner` or the agent process before execution (**proposed**).
2. **Verbatim fast-path is server-verified, clean-chat + single-span + empty-subject + exact
   bare-address only, and fail-closed.** Whether a message matches exact user-authored text is
   computed strictly by the Moss server against the current open turn's raw user message
   (`question` at `rust-spike/shell/app/src/runner_start.rs:108`, before any replay, steer, or
   memory prefix — **read in code**), never from a model-supplied flag or previous turn. It
   requires a **clean** (untainted) conversation, `!is_voice`, **exactly one** quoted span in the
   entire user message (bound as the body) directly preceded by an imperative send directive,
   byte-for-byte body match after identical normalization on both sides, an **empty or absent
   subject** (any non-empty subject or multiple quoted spans forces an editable draft card), **and**
   exact set equality between the tool's resolved `To` recipient addresses (with `Cc`/`Bcc` empty)
   and the bare email addresses written in the send-directive clause **outside** the quoted span
   (**proposed**). Because `chat_provenance.rs:225-227` (**read in code**) marks any chat calling
   an `email` tool as holding outside content — and display names cannot prevent wrong-thread or
   sender-spoofing mismatches — **email replies always raise an editable draft card under
   `draft_it`**; the verbatim fast-path applies only to clean-chat, explicit-bare-address sends
   (such as JS-753's `email.sendNew` or future direct-address messaging tools, **proposed**).
3. **Preserve the real turn-grant guard in `modules/connectors/src/chat.rs` during migration.**
   `modules/connectors/src/email_writes.rs:226` emits `"content": "user_authored"` (**read in
   code**), which is dead because `modules/connectors/src/chat.rs:28-36` (**read in code**)
   unconditionally overwrites `card["content"]` with the `"Reply"` row removed from `fields` (and
   deletes `"content"` if no `"Reply"` row exists). Today, `record.content.is_none()` populated by
   `connectors/src/chat.rs:33` is the **only** guard keeping `email.sendReply` out of `turn_grants`
   (`chat_approvals.rs:116`), `decide_for_turn` (`:155`), and `allow_for_turn` (`:435`, **read in
   code**). Moving `body` from `fields` into `editableFields` would cause `chat.rs:34-36` to drop
   `content` and re-open turn grants unless `ApprovalKind::Draft` (**proposed**) and explicit
   draft-card exclusions land in the **same commit**, verified by a negative-control test through
   the `connectors/src/chat.rs` path (**proposed**).
4. **One canonical autonomy ladder, backwards-compatible with JS-730.** JS-730's `ask: true` maps
   to `draft_it`, `ask: false` maps to `just_do_it`, missing choices read as `draft_it`, and
   `keep_it` adds the third state (**proposed**). No second policy engine or conflicting precedence
   layer is introduced.
5. **Widening requires explicit user acceptance — never silent, never self-authorized.**
   `PUT /api/me/ask-first/...` and `PUT /api/m/{module}/ask-first/...` are blocked with
   `BlockedReason::SelfAuthority` at `rust-spike/shell/app/src/route_catalog.rs:313-317` (**read in
   code**); `PUT /api/me/autonomy/...` will be added to that same floor and to
   `route_catalog_shell.rs` (**proposed**). From chat, Moss may only _propose_ a change through a
   server-owned tool (`autonomy_proposeLevel`, **proposed**) that sets
   `CallFacts.force_confirm = true` (`approvals.rs:209`, **read in code** — immune to YOLO and
   auto-run inside `approvals::route`) and raises a dedicated `ApprovalKind::AutonomyChange`
   (**proposed**) card whose separate kind-match exclusions in `chat_approvals.rs` (`add_or_cover`,
   `decide_for_turn`, `single_view`, `group_key`, `decide_batch`) make it immune to `turn_grants`
   and batching (**proposed**). Approving an ordinary draft card never widens the standing rule; no
   pre-checked checkbox or automatic promotion after N approvals is allowed (**proposed**).
6. **Hard safety floors cannot be widened away.**
   - JS-730 Row 3 holds at `just_do_it`: `open_recipients && tainted` always drops back to an
     editable draft card (`approvals.rs:200-206`, **read in code**).
   - `keep_it` deterministically refuses execution before any card or provider call (**proposed**).
   - Task kinds declaring `maxLevel: "draft_it"` (for example, future permanent-delete tools with
     no trash such as `notes.delete`) reject widening to `just_do_it` at manifest validation and
     API levels, and clamp any stored higher level to `draft_it` on read (**proposed**).
   - Draft cards (`ApprovalKind::Draft`, **proposed**) and autonomy cards
     (`ApprovalKind::AutonomyChange`, **proposed**) never offer `allow_for_turn` and never group
     into batched approval cards (`group_key` returns `None`, `decide_batch` returns
     `ChatError::Closed`) (**proposed**).
   - Laddered task kinds ignore YOLO, matching JS-730 Q3 (`approvals.rs:217-226`, **read in code**).
7. **Owner-only isolation, metadata-only audit log, zero new env vars, and prompt-cache
   discipline.** Autonomy rules belong solely to the signed-in account (admins cannot view or edit
   another user's rules; Postgres tables use `FORCE ROW LEVEL SECURITY` with
   `owner_user_id = app.current_actor_user_id()`). Every autonomy execution, refusal, and
   standing-rule change logs metadata only to `app.moss_action_audit_log` — never draft or message
   text (`rust-spike/shell/app/src/chat_tools.rs:322-367`, **read in code**; explicit row shape and
   `source_surface` migration defined in §5.3). Per `docs/DEVELOPMENT_STANDARDS.md`, per-task
   autonomy levels are never interpolated into `StandingContext` (`chat_instructions.rs`); static
   standing guidance stays byte-stable per user (**proposed**).

---

## 3. Audit of Existing Rust Seams

All paths and line numbers below were **read in code** in `~/Jarv1s` at `main` = `22b3514b3`.

| Seam                                         | Verified Location                                                                                                                                                                                                                   | What Exists Today                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Delta for JS-739                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| -------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Policy & switched routing**                | `rust-spike/agents/src/approvals.rs:34-70,200-246`                                                                                                                                                                                  | `SwitchFacts { key, open_recipients, open_recipients_field }`, `route_switched(ask_first, open_recipients, tainted)` (`:200-206`), `CallFacts.force_confirm` evaluated first (`:209`).                                                                                                                                                                                                                                                                                                                                                        | Generalize `ask_first: Option<bool>` to `autonomy: Option<AutonomyLevel>` + `exact_user_text: bool`; clamp stored levels to `max_level`; refuse `keep_it` deterministically in `resolve_turn_call`.                                                                                                                                                                                                                                                    |
| **Manifest switch declaration**              | `rust-spike/module-host/src/manifest.rs:221-248,358-385`                                                                                                                                                                            | `Tool.approval_switch: Option<ApprovalSwitch>` (`#[serde(deny_unknown_fields)]` at `:236`), `Tool.approval_version: bool`; `validate_switches()` enforces safe keys and shared labels.                                                                                                                                                                                                                                                                                                                                                        | Add optional `max_level`, `draft_card` metadata on `ApprovalSwitch`; validate consistency across tools sharing a key. Modules declaring these fields must bump `requiresMoss` so older hosts refuse cleanly.                                                                                                                                                                                                                                           |
| **Host tool execution & card normalization** | `rust-spike/module-host/src/chat_tools.rs:44-105,309-458`                                                                                                                                                                           | `ApprovalCardRecord` (read-only `fields`, `content`, `version`, `danger`), `run_switch_off_chat_tool` (`:309`) re-reads switch + mints `prepared_version`.                                                                                                                                                                                                                                                                                                                                                                                    | Add `editable_fields` and `approve_label` to `ApprovalCardRecord` / `normalize_card`; generalize `ChatApproval::SwitchOff` to autonomy check; add `ChatApproval::VerbatimExact` (**proposed**) for Phase 3's host re-check.                                                                                                                                                                                                                            |
| **Switch storage & legacy migration**        | `rust-spike/module-host/src/services.rs:34-40,314-365`; `chat_services.rs:17-115`                                                                                                                                                   | `SwitchState { key, label, ask }`, stored per-module per-account in `ServicePorts` `"ask-first"` file; `migrate_email_ask_first` (`services.rs:320-322`) and `ensure_email_draft_policy_folded` (`ask_first_routes.rs:124,154`, `shell/app/src/chat_tools.rs:284`).                                                                                                                                                                                                                                                                           | Extend to 3-level `AutonomyLevel` behind `AutonomyPort` in Postgres (`packages/ai/sql/`, see §5.3 & Q6), running the autonomy fold **after** both existing email migrations on both HTTP and chat-tool paths.                                                                                                                                                                                                                                          |
| **Ask-first HTTP routes & security floor**   | `rust-spike/shell/app/src/ask_first_routes.rs:30-168`; `route_catalog.rs:313-317`; `route_catalog_shell.rs:342-351,780-781`                                                                                                         | `/api/me/ask-first/{module}[/{key}]` and `/api/m/{module}/ask-first[/{key}]`; PUTs and `/api/chat/approvals/*` blocked with `SelfAuthority`.                                                                                                                                                                                                                                                                                                                                                                                                  | Accept `{"level": "keep_it"\|"draft_it"\|"just_do_it"}` (refusing legacy `{"ask": bool}` with `409` on a `keep_it` row); add `/api/me/autonomy` read + `PUT /api/me/autonomy/{module}/{key}` `SelfAuthority` floor in both `route_catalog.rs` and `route_catalog_shell.rs`.                                                                                                                                                                            |
| **In-memory approval book**                  | `rust-spike/shell/app/src/chat_approvals.rs:18-45,106-294,336-353,425-458`                                                                                                                                                          | `Record` holds `action: Option<Action>` (`parameters`, `version`); `Book::consume` matches exact `(actor, turn, module, tool, parameters)` once; `allow_for_turn` (`:432-437`) guards `danger`/`batch`/`content`/`tainted`. **Existing gap on `main`:** `group_key` (`:444-458`) and `decide_batch` (`:233-294`) ignore `content` and `danger`, so two pending `email.sendReply` calls in one turn group today.                                                                                                                               | In Phase 1, immediately exclude `r.content.is_some() \|\| r.danger` from `group_key` and `decide_batch` (also file a standalone tracking issue for `main`). In Phases 2 & 4, store `editable_fields`, `effective_parameters`, `effective_version`, and `autonomy_proposal` on `Record`, and exclude `ApprovalKind::Draft` and `ApprovalKind::AutonomyChange` (**proposed**) from `allow_for_turn`, `decide_for_turn`, `group_key`, and `decide_batch`. |
| **Turn lifecycle & policy resolution**       | `rust-spike/shell/app/src/runner_start.rs:108-115`; `runner_data.rs:114-140,572-595,932-1195,1750-1805`; `chat_provenance.rs:225-227,244-345`                                                                                       | `start_turn` captures `question = message.text.clone()` (`runner_start.rs:108`) before prefixes; `OpenTurn` (`runner_data.rs:114`) tracks active turn; `chat_provenance::resolve_turn_call` (`:244`, called from `runner_data.rs:935,967`) resolves live policy; `email` tools taint the thread (`chat_provenance.rs:225-227`).                                                                                                                                                                                                               | Retain `raw_user_text` + `is_voice` on `OpenTurn`; run verbatim + bare-address check in `chat_provenance::resolve_turn_call`; handle `DecideApproval.edits` in `runner_data::decide` via synchronous `card_with_taint` + locked-field equality check; execute `AutonomyChange` directly in server on approve.                                                                                                                                          |
| **Gateway & runner wire protocol**           | `rust-spike/agents/src/gateway.rs:267-342`; `agents/src/bin/moss-runner.rs:95-100,456-464`; `agents/src/tool_bridge.rs:46-55`                                                                                                       | `call_tool` (`gateway.rs:267-320`) resolves, confirms, and runs `ToolHost::call` (returning `Result<String, String>`); separate free function `model_text` (`:323-338`) prepends `[Approval: ...]` from `approved`/`policy`.                                                                                                                                                                                                                                                                                                                  | No edit text sent through runner; extend `Op::ToolResult` and `ToolHost::call` return type (`ToolReply { text, edited, verbatim }`, **proposed**) so `call_tool` passes `"edited"` / `"verbatim"` into `model_text`.                                                                                                                                                                                                                                   |
| **Shell contract & chat UI**                 | `rust-spike/shell/contract/src/lib.rs:245-336`; `shell/ui/src/chat.rs:49,672-681`; `shell/ui/src/chat_cards.rs:9-125`; `shell/ui/src/api.rs:355-375`                                                                                | `ApprovalKind::{Action, Permission}`, `DecideApproval` (`lib.rs:323`), read-only `ApprovalCard`, `unticked_approvals` signal (`chat.rs:49`), `<For>` keyed by `(id, state, items.len())` (`chat.rs:672-681`).                                                                                                                                                                                                                                                                                                                                 | Add `ApprovalKind::{Draft, AutonomyChange}` (**proposed**), `EditableCardField`, `approve_label`, `DecideApproval.edits`; store in-progress edits in a parent `RwSignal` in `chat.rs` beside `unticked_approvals` so `/api/chat/thread` polls never clobber typing.                                                                                                                                                                                    |
| **Email, Calendar & Connectors tools / UI**  | `modules/email/moss.module.json:380-570`; `modules/calendar/moss.module.json:695-910`; `modules/connectors/src/chat.rs:14-36`; `modules/connectors/src/email_writes.rs:130-141,221-281`; `modules/{email,calendar}/ui/src/views.rs` | 6 Email switches + 4 Calendar switches (`jds-switch` rows in `AskFirstSection`); `connectors/src/chat.rs:14-18` accepts only `sendReply`/`draftReply` and `:28-36` moves the `Reply` row into `card["content"]` (overwriting `email_writes.rs:226`); `email_writes.rs` hashes `(to, subject, thread, body)` into `version`.                                                                                                                                                                                                                   | Update `connectors/src/chat.rs` (in the same commit as `ApprovalKind::Draft` exclusions) to emit `editableFields` for `body` (plus `subject` on JS-753 compose tools, which also need routing added in `chat.rs:14-18`); upgrade `AskFirstSection` from binary switches to 3-way `Segmented` rows (`you_assistant.rs:227` already uses `Segmented`).                                                                                                   |
| **Audit log**                                | `packages/ai/sql/0127_...`, `0129_...`, `0206_...`, `0211_...`, `0356_...`; `rust-spike/shell/app/src/chat_tools.rs:322-367`                                                                                                        | `app.moss_action_audit_log` enforces `approval_mode IN ('auto','yolo','confirmed','rejected','cancelled','timeout')` (`0129:6`), `outcome IN ('success','failed','denied','cancelled','invalid','conflict','suppressed','refused')` (`0211:8`), `action_kind IN ('write','outbound','destructive')` (`0206:9`), `source_surface IN ('chat','proactive','scheduled','unknown','module_page')` (`0356:6`). `record_switched` (`:322-367`) inserts `tool_module_id = module`, `action_family_id = key` and returns early for non-switched tools. | Add mandatory migration `packages/ai/sql/<next>_autonomy_audit_surface.sql` adding `'settings'` to `source_surface`; add dedicated host writer `record_autonomy_event` (**proposed**) for standing-rule changes and `keep_it` refusals (deliberately reusing `0211`'s `'refused'` outcome).                                                                                                                                                            |

---

## 4. Editable Draft Cards

### 4.1 What gets an editable draft card

Any module chat tool that speaks in the user's name declares `"draftCard": true` on its
`approvalSwitch` entry in `moss.module.json` and returns an optional `editableFields` array from
its trusted `prepareChatAction` API:

```json
{
  "title": "Send this reply?",
  "approveLabel": "Send reply",
  "target": "bob@example.com",
  "fields": [
    { "label": "Action", "value": "Send reply" },
    { "label": "To", "value": "Bob <bob@example.com>" },
    { "label": "Subject", "value": "Re: Thursday lunch" }
  ],
  "editableFields": [
    {
      "paramKey": "body",
      "label": "Reply",
      "value": "Sounds good, see you at noon.",
      "multiline": true,
      "maxLength": 4000,
      "required": true
    }
  ],
  "version": "<sha256 over to, subject, thread, body>"
}
```

- **Initial coverage:** `email.sendReply` and `email.draftReply` (**read in code** in
  `modules/email/moss.module.json:380-440`), plus `email.sendNew`, `email.replyAll`,
  `email.forward`, and `email.draftNew` (**proposed — JS-753 dependency; searched, not found in
  `modules/email/moss.module.json`**; also require extending `modules/connectors/src/chat.rs:14-18`).
- **Locked vs. editable fields:**
  - Reply / reply-all: `To`, `Cc`, `Subject`, thread ID, and account ID are **read-only** rows
    derived from the cached message (`email_writes.rs:1-4`, **read in code**). Only `body` is
    editable.
  - New email / forward (JS-753, **proposed**): `body` (or forward note) and `subject` (for new
    email) are editable; `To` / `Cc` stay read-only on the card (so edits never introduce
    unverified recipient syntax or bypass Row 3 recipient checks; changing recipients means
    rejecting and asking Moss).
  - `normalize_card` (`rust-spike/module-host/src/chat_tools.rs:60-105`) validates that every
    `paramKey` is a declared top-level string property of the tool's `inputSchema` that declares an
    explicit `maxLength` (refusing editable fields with no schema `maxLength`), caps
    `editableFields` to at most 4 entries, enforces `maxLength <= min(schema.maxLength, 16_000)`,
    and constrains `approveLabel` to a short server-validated string (defaulting to `"Send"` for
    `outbound`, `"Save draft"` for draft switches, `"Approve"` otherwise).

### 4.2 Server-side edit, re-prepare, and send flow

```text
Browser (chat_cards.rs)                 Moss Server (runner_data.rs)           Module Host + Module
  │ 1. User edits Reply textarea                │                                      │
  │    (edits held in chat.rs RwSignal          │                                      │
  │     so polls never wipe typing)             │                                      │
  │ 2. Clicks "Send reply"                      │                                      │
  │    POST /api/chat/approvals/{id}            │                                      │
  │    { decision: "approve", edits: {body} } ──▶                                      │
  │                                             │ 3. Check id, actor, Pending, TTL     │
  │                                             │ 4. Validate edits ⊆ editable_fields  │
  │                                             │    (unknown key -> 400; card stays)  │
  │                                             │ 5. Clone params + apply edits        │
  │                                             │ 6. Re-prepare card ──────────────────▶ prepareChatAction(edited)
  │                                             │ ◀──────────────────────────────────── fresh card + approvalVersion
  │                                             │    Assert locked title, target, and  │
  │                                             │    non-editable fields == stored     │
  │                                             │    card (drift or error -> 409;      │
  │                                             │    card stays Pending with edits)    │
  │                                             │ 7. Store effective_params + version  │
  │                                             │    + edited flag on Record; Approved │
  │                                             │ 8. send_line({op:"answer",allow:true})
  │                                             │    (runner gets NO edited text)      │
  │                                             │ 9. Runner sends tool_call(orig_args) │
  │                                             │10. Book::consume matches orig_args,  │
  │                                             │    returns effective_params+version  │
  │                                             │11. run_approved(effective, version) ─▶ verifies version(&reply)
  │ ◀─ Thread poll shows quiet settled line ────┤                                      │  sends exact edited text
  │    "Sent (edited) · Send this reply?"       │12. Op::ToolResult sets edited: true  │
  │    + DoneRow receipt with exact sent text   │    -> gateway model_text notes edit  │
```

Key edge cases handled by this flow:

- **Polling resilience:** `chat.rs` holds
  `draft_edits: RwSignal<HashMap<String, BTreeMap<String, String>>>` alongside `unticked_approvals`
  (`chat.rs:49,676`, **read in code**). Polls never overwrite in-progress edits; entries clear only
  when the card settles as `Approved`/`Used`/`Declined`.
- **Timeout / void recovery:** If the 10-minute `APPROVAL_TTL` expires while the user is still
  editing, the settled outcome row detects non-empty local edits in `draft_edits` and offers a
  **"Copy your edits"** button so carefully written text is never lost.
- **No agent tampering & accurate model provenance:** Because `Book::consume` substitutes
  `effective_parameters` and `effective_version` inside the Moss server, the agent process cannot
  alter the user's text between clicking Send and the Gmail/IMAP send call. On completion,
  `runner_data.rs` includes `"edited": true` (**proposed**) on `Op::ToolResult`, which
  `ToolBridge` (`rust-spike/agents/src/tool_bridge.rs:46-55`) returns via an updated
  `ToolHost::call` result (`ToolReply { text, edited }`, **proposed**) to `gateway.rs:call_tool`
  (`:267-320`), setting `reply["approval"] = "edited"` so the separate free function
  `gateway.rs::model_text` (`:323-338`) emits
  `[Approval: the person edited the draft on its card and approved sending it.]` above the
  secret-sanitized sent receipt.
- **Draft-card error states:** Empty required field shows inline validation before submit;
  server-side `409` (original email removed or locked fields drifted) keeps the card `Pending` and
  preserves the user's text with the safe error message shown under the actions.

### 4.3 Exact user-authored text vs. reworded text

Because `chat_provenance.rs:225-227` (**read in code**) marks a conversation tainted as soon as any
`email` read tool runs — and locating a `cacheMessageId` for a reply requires reading mail, while
display-name matching cannot disambiguate threads or block spoofed sender names — **email replies
always raise an editable draft card under `draft_it`**.

The verbatim fast-path (**proposed**, Phase 3, gated on Q1) therefore applies **only** to
clean-chat, direct-address sends where the user supplies both the exact recipient address and the
exact quoted message in the same turn (e.g.,
`Email bob@example.com: "Running 10 minutes late, start without me."` via JS-753's `email.sendNew`
or future direct-address messaging tools):

1. **Source of truth:** `OpenTurn` (`runner_data.rs:114`, **read in code**) stores
   `raw_user_text: String` (the exact `question` captured at `runner_start.rs:108` before replay,
   steer, or memory injection — **read in code**) and `is_voice: bool` (`Begin::Voice`).
2. **Deterministic matching rule (fail-closed):**
   - **Clean conversation only:** If `tainted == true`, `exact_user_text` is immediately `false`.
   - **No voice ASR bypass:** If `is_voice == true`, `exact_user_text` is `false`.
   - **Single quoted span + explicit send directive:** Require **exactly one** quoted span (straight
     double quotes `"..."`, curly quotes `“...”`, or a fenced block) in the entire `raw_user_text`
     — zero spans or two or more spans immediately fail closed to an editable draft card. The
     clause immediately preceding that single quote must contain an explicit imperative send verb
     (`send`, `email`, `message`) and must **not** contain a negation or review/question framing
     (`don't`, `do not`, `should I`, `what do you think`, `draft`, `review`, `?`). Unquoted text
     and open-ended `say:` prefixes are never matched.
   - **Identical normalization & empty-subject rule:** Apply the exact same canonicalizer (`\r\n`
     and `\r` -> `\n`, then `.trim()`) to **both** the single extracted quoted span and the
     proposed `body`. `exact_user_text` requires a **byte-for-byte** match of the non-empty
     normalized body (zero added greeting, zero added signature, zero word or punctuation changes)
     and an **empty or absent `subject`** — any non-empty subject (whether model-written or
     multi-quoted) forces an editable draft card so no subject text can be invented or swapped with
     the body.
   - **Exact `To`-only bare-address set outside the quote:** Extract bare email addresses from the
     preceding send-directive clause **strictly outside** the quoted body span. (Postfix phrasing
     such as `Send "Running late" to bob@example.com` intentionally falls back to an editable draft
     card so the matcher stays simple and fail-safe.) The tool's `Cc` and `Bcc` lists must be
     empty, and the set of resolved `To` addresses (lowercased) must be non-empty and **equal** to
     the extracted set — an address appearing only inside the quoted body, or any extra/substituted
     recipient, fails closed and forces an editable draft card.
3. **Host re-check door & accurate model provenance:** When Row 5 of §5.2 fires, the server invokes
   a dedicated host entry `Installer::run_verbatim_chat_tool` using `ChatApproval::VerbatimExact`
   (**proposed**, beside `ChatApproval::SwitchOff` in
   `rust-spike/module-host/src/chat_tools.rs:309-390`). The module host verifies the tool declares
   `draftCard: true` and `level != keep_it`, then mints `prepared_version` from `prepareChatAction`
   before execution — never requiring `just_do_it` and never accepting a model-supplied version.
   On completion, `runner_data.rs` sets `"verbatim": true` on `Op::ToolResult`, carried through
   `ToolReply { text, edited, verbatim }` (**proposed**) to `gateway.rs::call_tool`, which sets
   `reply["approval"] = "verbatim"` so `gateway.rs::model_text` emits
   `[Approval: sent the exact text the person quoted.]` instead of the settings-based `"policy"`
   line.
4. **Never overrides `keep_it`:** If the task kind is `keep_it`, execution is still refused before
   any card or send.

---

## 5. Per-Task-Kind Autonomy Ladder & Coordination With JS-730

### 5.1 Three-level ladder superseding JS-730's binary switch

Every tool declaring `approvalSwitch` (today's 6 Email switches + 4 Calendar switches, **read in
code**; plus JS-753's **proposed** `send_new` and `forward` switches; plus any future module
adopting the field) moves onto one canonical `AutonomyLevel` (**proposed**):

| Level (`wire` value)                      | JS-730 equivalent | Default?                              | Behavior in chat                                                                                                                                                                                                   | Behavior in proactive / background flows                                                 |
| ----------------------------------------- | ----------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------- |
| **`keep_it`** ("Keep it")                 | _(new)_           | No                                    | Host deterministically refuses the tool before any card (`ResolvedToolCall.refusal`); Moss hands the user plain text/steps to act on themselves, or proposes an `AutonomyChange` card if asked to change the rule. | Never runs and never raises an unsolicited card.                                         |
| **`draft_it`** ("Draft it" / "Ask first") | `ask = true`      | **Yes** (missing choice = `draft_it`) | Raises an editable draft card (for `draftCard` tools) or standard/red approval card (for non-message actions). Optional clean-chat bare-address verbatim fast-path per §4.3 & Q1.                                  | Raises a card in chat (matching JS-728 §3.5); never runs silently.                       |
| **`just_do_it`** ("Just do it")           | `ask = false`     | No                                    | Runs directly via host's verified execution path and emits a `DoneRow` receipt — **except** `open_recipients && tainted`, which still forces a card (JS-730 Row 3).                                                | Runs within the module's existing job/schedule rules (respecting Row 3 and `max_level`). |

### 5.2 Unified decision table (`approvals::route` + `chat_provenance::resolve_turn_call`)

Before evaluation, the stored level is clamped on read:
`effective_level = min(stored_level.unwrap_or(DraftIt), manifest_max_level)` (so a manifest update
capping `maxLevel: "draft_it"` immediately overrides a previously saved `just_do_it`). Evaluated
top-to-bottom; first matching row wins (preserving JS-728 §3.2):

| #   | Condition                                                                                                                                                                                                                          | Result                                                                                                                                                                                                       |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | No working connection / prerequisite (checked in module prepare/run)                                                                                                                                                               | Deterministic refusal with plain reason                                                                                                                                                                      |
| 2   | `effective_level == keep_it` (enforced in `resolve_turn_call`, `module-host::run_chat`, and background/proactive paths)                                                                                                            | Deterministic refusal (`ResolvedToolCall.refusal` / host error, audit `approval_mode = 'auto'`, `outcome = 'refused'`); no card (even if `gateway.rs:278-285` falls back when `host.resolve` returns `None`) |
| 3   | `effective_level == just_do_it` and `open_recipients && tainted`                                                                                                                                                                   | **Card** (editable draft card if `draftCard`, else normal card) — JS-730 Row 3                                                                                                                               |
| 4   | `effective_level == just_do_it`                                                                                                                                                                                                    | **AutoRun** via `ChatApproval::SwitchOff` host re-check + `DoneRow` receipt                                                                                                                                  |
| 5   | `effective_level == draft_it` and full §4.3 verbatim check passes (`!tainted`, `!is_voice`, single quoted span matching body, empty/absent subject, exact outside-quote `To`-only address set) and verbatim fast-path enabled (Q1) | **AutoRun** via `ChatApproval::VerbatimExact` host re-check + `DoneRow` receipt (`approval_mode = 'auto'`)                                                                                                   |
| 6   | `effective_level == draft_it` (the default)                                                                                                                                                                                        | **Card** (editable draft card if `draftCard`, else normal/red card), even under YOLO                                                                                                                         |

### 5.3 Manifest, storage, audit shape & backwards compatibility with JS-730

- **Manifest (`rust-spike/module-host/src/manifest.rs`):** Keep the existing `approvalSwitch` JSON
  key so every existing manifest stays valid on the new host, adding two optional fields:
  - `maxLevel`: `"draft_it" | "just_do_it"` (default `"just_do_it"`; `validate_switches()` enforces
    all tools sharing a key declare the same `label` and `maxLevel`).
  - `draftCard`: `bool` (default `false`; requires `card` API and `approvalVersion: true` when
    `risk == "outbound"`).
  - **Forward-compatibility note:** `ApprovalSwitch` uses `#[serde(deny_unknown_fields)]`
    (`manifest.rs:236`, **read in code**), so registry modules declaring `maxLevel` or `draftCard`
    must bump `requiresMoss` to the host version shipping Phase 1 so older hosts refuse cleanly.
- **Task-kind identity:** Canonical key is the pair `(module_id, task_kind)` where `task_kind` is
  the bare switch key (e.g., `("email", "send_reply")`, `("calendar", "add_event")`). This aligns
  1:1 with `app.moss_action_audit_log.(tool_module_id, action_family_id)`
  (`rust-spike/shell/app/src/chat_tools.rs:341-344`, **read in code**) with zero breaking change to
  existing audit rows.
- **Storage, owning SQL package & migration (see Q6):**
  - **Recommended:** Add an owner-only Postgres table `app.autonomy_levels` in
    **`packages/ai/sql/<next>_autonomy_levels.sql`** (the owning package for AI/approval tables,
    never `infra/postgres/migrations/`):
    - Columns: `owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE`,
      `module_id text NOT NULL`, `task_kind text NOT NULL` (`PRIMARY KEY (owner_user_id, module_id, task_kind)`),
      `level text NOT NULL CHECK (level IN ('keep_it', 'draft_it', 'just_do_it'))`,
      `changed_via text NOT NULL CHECK (changed_via IN ('settings', 'card', 'migration'))`,
      `approval_card_id uuid`, `declined_widen_until timestamptz`,
      `updated_at timestamptz NOT NULL DEFAULT now()`.
    - **Grants & RLS policy shape:** `GRANT SELECT, INSERT, UPDATE, DELETE ON app.autonomy_levels TO jarvis_app_runtime`
      and `GRANT SELECT ON app.autonomy_levels TO jarvis_worker_runtime` (background flows only
      read levels; account deletion cleans up via `ON DELETE CASCADE`). `ENABLE` and
      `FORCE ROW LEVEL SECURITY` with one `FOR ALL` owner-only policy for `jarvis_app_runtime` and
      one `FOR SELECT` owner-only policy for `jarvis_worker_runtime` checking
      `app.current_actor_user_id() IS NOT NULL AND owner_user_id = app.current_actor_user_id()`
      (following the `FOR ALL` pattern in `packages/chat/sql/0374_agent_chats.sql:40-114`, **read
      in code**, tightened to `SELECT`-only for the worker role). No admin bypass.
    - Exposed to `moss-module-host` through an `AutonomyPort` (**proposed**) trait on `ServicePorts`
      (mirroring `Feedback` and `Approvals` at `services.rs:27-28`, **read in code**).
    - **Ordered one-time JS-730 fold:** An idempotent helper copies any saved `ServicePorts`
      `"ask-first"` booleans (`false -> just_do_it`, `true -> draft_it`) into `app.autonomy_levels`
      once per `(owner, module)` behind a done marker stored in `ServicePorts` under
      `"autonomy-migrated-v1": true` (matching `"ask-first-migrated-draft-policy"` in
      `rust-spike/module-host/src/chat_services.rs:69,101`, **read in code**), invoked from both
      HTTP list/save and chat-tool resolution — **explicitly running after**
      `migrate_email_ask_first` (`services.rs:320-322`) and `ensure_email_draft_policy_folded`
      (`ask_first_routes.rs:124,154`, `shell/app/src/chat_tools.rs:284`, **read in code**).
    - **Account export:** Add `autonomyLevelsQuery` in
      `packages/settings/src/data-export-queries.ts` (the source read by
      `rust-spike/host-jobs/tools/gen_export_sql.py:55-58`, **read in code**) and regenerate
      `rust-spike/host-jobs/src/export_sql.rs`.
  - **Alternative:** Extend `ServicePorts`'s existing per-module JSON file (reading both legacy
    `bool` and `{"level": ...}` objects). Simpler migration, but cannot hold core-host task kinds
    or `declined_widen_until` / `changed_via` provenance cleanly in SQL.
- **Audit log row shape & mandatory migration:**
  - Add **`packages/ai/sql/<next>_autonomy_audit_surface.sql`** widening
    `moss_action_audit_log_source_surface_check` (`0356_module_page_activity_surface.sql:6`, **read
    in code**) to include `'settings'` alongside `'chat'`, `'proactive'`, `'scheduled'`,
    `'unknown'`, `'module_page'`.
  - Add a dedicated host helper `record_autonomy_event` (**proposed** — separate from
    `InstalledTools::record_switched` at `rust-spike/shell/app/src/chat_tools.rs:322-367`, which
    skips non-switched tools):
    - Standing-rule change (from card or Settings): `tool_module_id = target_module`,
      `tool_name = "autonomy.setLevel"`, `action_family_id = task_kind`, `action_kind = "write"`,
      `approval_mode = "confirmed"` (card accept) | `"rejected"` (card decline) | `"auto"` (direct
      Settings save), `outcome = "success"` | `"denied"`, `source_surface = "chat"` |
      `"module_page"` (`/settings/email`, `/settings/calendar`) | `"settings"`
      (`/settings/assistant`). Phase 1 also updates
      `rust-spike/shell/app/src/chat_diagnostics.rs:413-471` (**read in code**, which currently
      reads `approval_mode` without `source_surface`) to select `source_surface` so direct
      Settings saves are labelled as user settings edits, never as automatic Moss actions.
    - `keep_it` refusal: `tool_module_id = module`, `tool_name = tool`, `action_family_id = key`,
      `action_kind = risk`, `approval_mode = "auto"`, `outcome = "refused"` (deliberate reuse of
      `0211`'s `'refused'` outcome alongside request-budget refusals), `source_surface = "chat"`.
    - Zero draft or message text ever enters `app.moss_action_audit_log`.
- **Route compatibility:**
  - `GET /api/me/ask-first/{module}` and `GET /api/m/{module}/ask-first` return
    `{ key, label, level, maxLevel, ask }` (keeping `ask: level != "just_do_it"` while module UIs
    upgrade).
  - `PUT /api/me/ask-first/{module}/{key}` and `PUT /api/m/{module}/ask-first/{key}` accept
    `{"level": "keep_it"|"draft_it"|"just_do_it"}` (rejecting any level above `maxLevel` with
    `400`), or legacy `{"ask": bool}` **except** when the stored level is `keep_it`, where legacy
    `{"ask": bool}` returns `409 Conflict` so an older client cannot silently loosen `keep_it` to
    `draft_it`.
  - Add `GET /api/me/autonomy` (read-only list across all enabled modules) and
    `PUT /api/me/autonomy/{module}/{key}` (strictly `BlockedReason::SelfAuthority` in both
    `route_catalog.rs` and `route_catalog_shell.rs`).

### 5.4 Widening only when the user accepts a card

- **Built-in server tool `autonomy_proposeLevel`** (**proposed**, module `_moss`, offered whenever
  any installed module declares laddered task kinds):
  - Inputs: `{ module, key, proposedLevel, reason }`.
  - Validates `(module, key)` exists in the account's enabled modules and
    `proposedLevel <= maxLevel`.
  - **Widening** (`keep_it -> draft_it`, `keep_it -> just_do_it`, `draft_it -> just_do_it`):
    - Always sets `CallFacts.force_confirm = true` (`approvals::route` returns `Route::Confirm`)
      and raises `ApprovalKind::AutonomyChange` (**proposed**, excluded from `turn_grants` and
      batching in `chat_approvals.rs`).
    - If `declined_widen_until > now()`, deterministically refuses the proposal and tells Moss to
      direct the user to Settings if they want to change it sooner (no fragile prose-parsing
      bypass).
    - Card shows server-authored fields only: **Task kind** (from manifest label), **Current**
      (`Keep it` / `Draft it`), **Proposed** (`Draft it` / `Just do it`), **What changes** (fixed
      server sentence per level transition), and outside-content handling per Q5.
    - Clicking **Save rule** updates `app.autonomy_levels` with `changed_via = 'card'` and
      `approval_card_id = record.id`, writes a `record_autonomy_event` row, and returns a settled
      confirmation line.
    - Clicking **Keep current rule** upserts `app.autonomy_levels` (inserting `level = 'draft_it'`
      if no row existed yet, preserving the current level otherwise, with `changed_via = 'card'` and
      `declined_widen_until = now() + interval '30 days'`) and writes a `rejected` / `denied` audit
      row so Moss does not repeatedly nag. A later explicit save from Settings clears
      `declined_widen_until = NULL`.
  - **Tightening** (`just_do_it -> draft_it`, `draft_it -> keep_it`, `just_do_it -> keep_it`):
    - Also raises `ApprovalKind::AutonomyChange` (**proposed**) by default so the model cannot
      silently disable a workflow the user chose (see Q7 for allowing direct clean-chat tightening).
- **Standing instructions (`chat_instructions.rs`):** Add one static, byte-stable bullet gated on a
  new `has_autonomy_tools: bool` (**proposed**) field on `StandingContext`: _"Never claim you
  changed a hand-off level unless the person accepted the rule card; when a task kind is set to
  Keep it, write the suggested message or steps in chat instead of trying to run it."_ Never embed
  current autonomy levels in `StandingContext`.

### 5.5 Settings UI coordination

- **Email (`/settings/email`) and Calendar (`/settings/calendar`):** Upgrade the existing
  `"Ask me first"` section (`modules/email/ui/src/views.rs:23-56`,
  `modules/calendar/ui/src/views.rs:130-175`, **read in code**) from binary `jds-switch` toggles to
  3-option `@moss/ui` `Segmented` controls (one row per task kind, preserving existing loading,
  empty, error-rollback, and 44px mobile touch-target contracts from JS-728 §4).
- **Assistant (`/settings/assistant`):** Add a standalone, **always-visible** **"Hand-off levels"**
  `<section>` on `/settings/assistant` (placed **outside** the
  `yolo.get().is_some_and(|v| v.own.allowed)` `<Show>` gate at
  `rust-spike/shell/ui/src/you_assistant.rs:273-274`, **read in code**, so every signed-in account
  sees their hand-off levels regardless of YOLO permission) grouped by enabled module, backed by
  `/api/me/autonomy` (see Q3).

---

## 6. Design System, Mockup Gate & App Map Truthfulness

### 6.1 Design system & mockup gate

Per `docs/DEVELOPMENT_STANDARDS.md` (Design System Guardrails), **Phase 0 produces static HTML
mockups in `docs/superpowers/specs/draft-cards-autonomy-mockup/` for Ben's approval before any UI
code is written**. Every surface uses existing `@moss/ui` / `jds-*` tokens and primitives (no new
design tokens, no serif fonts, no invented utility classes):

1. **Editable Draft Card (pending, editing, validation error, sending, expired-with-copy, settled
   "Sent (edited)")** — built from `jds-card`, `action-request-fields`, `jds-textarea`,
   `jds-btn--primary` ("Send reply"), `jds-btn--secondary` ("Reject"), and `jds-hint--error`.
2. **Autonomy Change Card (`ApprovalKind::AutonomyChange`, proposed)** — clearly distinguishing a
   standing-rule change from a one-off action.
3. **3-level Hand-off Settings rows** — desktop and phone (`<= 920px`) views for Email settings,
   Calendar settings, and the standalone Assistant Hand-off levels section, using `jds-segmented`
   (`Segmented`), showing loading, empty, and save-failure rollback states.

### 6.2 App Map Truthfulness plan

Every product PR that ships a phase must update Moss's app map in the **same PR** (and pass
`tests/unit/app-map-integrity.test.ts` and `pnpm build:app-map`). Because
`buildAppMap({ runtime: "rust" })` filters strictly on `runtime: "rust"`
(`scripts/build-app-map.ts:40-43,77-79`, **read in code**; non-Rust entries like
`assistant-approvals` in `app-map-core.ts:326` are excluded from the Rust map):

| File                                                                   | Exact update required in the shipping PR                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `packages/shared/src/app-map-rust-chat.ts`                             | Add `runtime: "rust"` feature entries for editable draft cards (inline edit before Send, locked reply recipients, locked-field drift check, timeout edit-copy recovery, optional Phase 3 clean-chat bare-address verbatim send) and autonomy-change cards (`keep_it` / `draft_it` / `just_do_it`, widened only by accepting a card); update `rust-chat-batched-approvals` and `rust-chat-acts-through-app` (adding `/api/me/autonomy/*` to blocked routes) plus remediations for edit validation and `keep_it` refusals. |
| `packages/shared/src/app-map-rust-settings.ts`                         | Update `rust-assistant` (`path: "/settings/assistant"`) if the always-visible Hand-off levels section is added there (Q3), documenting that hand-off levels override Auto-approve actions for laddered task kinds.                                                                                                                                                                                                                                                                                                       |
| `modules/email/moss.module.json` & `modules/calendar/moss.module.json` | Update `features` (`email.ask-first`, `email.settings`, `email.mail-actions`, `calendar.*`), `settings`, `errors`, and `remediations` to describe the 3-level hand-off controls (`Keep it` / `Draft it` / `Just do it`) and inline draft editing instead of binary switches.                                                                                                                                                                                                                                             |
| `tests/unit/app-map-integrity.test.ts`                                 | Run the suite on every PR. No new shell page URL is added by this design (it extends existing `/settings/email`, `/settings/calendar`, `/settings/assistant`, and chat drawer), so the expected Rust screen route list stays unchanged unless Q3 introduces a new standalone route — in which case that PR must add it here too.                                                                                                                                                                                         |

---

## 7. Phased Build & Verification Plan

### Phases

- **Phase 0 — Design & Mockup Sign-off (gate before code):**
  Ben approves this spec, settles Q1–Q8 (§8), and approves static HTML mockups in
  `docs/superpowers/specs/draft-cards-autonomy-mockup/`. Open a GitHub `task` issue to build
  against (`CLAUDE.md` process gate), plus a separate tracking issue for the existing `main` gap
  where `group_key` / `decide_batch` ignore `content` and `danger`.
- **Phase 1 — Autonomy Ladder Core & JS-730 Coordination:**
  Add `AutonomyLevel`, `maxLevel`, and `draftCard` to `manifest.rs` and `approvals.rs` (with
  read-time clamping to `maxLevel`); add `packages/ai/sql/<next>_autonomy_levels.sql` (`FORCE RLS`,
  worker `SELECT`-only), `packages/ai/sql/<next>_autonomy_audit_surface.sql` (`'settings'`
  surface), `AutonomyPort`, the ordered JS-730 fold (running after `migrate_email_ask_first` and
  `ensure_email_draft_policy_folded`, with `"autonomy-migrated-v1"` done marker in `ServicePorts`),
  and `autonomyLevelsQuery` in `packages/settings/src/data-export-queries.ts` (regenerating
  `export_sql.rs`); extend `ask_first_routes.rs` (with `409` on legacy `ask` PUT against `keep_it`)
  and add `GET /api/me/autonomy` and `PUT /api/me/autonomy/{module}/{key}` with matching
  `SelfAuthority` entries in **both** `route_catalog.rs:313-317` and `route_catalog_shell.rs`;
  enforce `keep_it` refusal across `chat_provenance.rs`, `module-host::run_chat` (protecting
  against `gateway.rs:278-285` fallback), and background/proactive paths; enforce `draft_it` card
  and `just_do_it` with Row 3 taint guard; add `record_autonomy_event` and update
  `chat_diagnostics.rs:413-471` to project `source_surface`; guard `group_key` and `decide_batch`
  in `chat_approvals.rs` on `r.content.is_some() || r.danger` immediately; update app-map entries
  for the new routes, `keep_it` refusals, and `409` legacy save guard.
- **Phase 2 — Editable Draft Cards (Server + Chat UI + Email Tools):**
  Add `EditableCardField` (requiring explicit schema `maxLength`, host ceiling 16,000),
  `approve_label`, `ApprovalKind::Draft` (**proposed**), and `DecideApproval.edits` to
  `shell/contract`, `module-host`, `chat_approvals.rs`, `runner_data.rs` (server-side edit
  validation, synchronous `card_with_taint` re-prepare, locked-field equality check, fresh
  `approvalVersion`, `Book::consume` substitution), and `Op::ToolResult` / `ToolHost::call`
  `ToolReply { text, edited, verbatim }` return type -> `gateway.rs::model_text`. In the **same
  commit** that adds `ApprovalKind::Draft` exclusions to `add_or_cover`, `decide_for_turn`,
  `single_view`, `group_key`, and `decide_batch`, update `modules/connectors/src/chat.rs` (moving
  `body` from `fields`/`content` into `editableFields`, plus routing JS-753 compose/forward tools
  once merged) and clean up `email_writes.rs:226`. Build polling-safe editable draft card UI in
  `chat_cards.rs` / `chat.rs`. Update app map.
- **Phase 3 — Exact User-Authored Text Fast-Path (gated on Q1):**
  Store `raw_user_text` and `is_voice` on `OpenTurn`; implement deterministic clean-chat,
  single-quoted-span, empty-subject, exact outside-quote `To`-only bare-address matcher in
  `chat_provenance::resolve_turn_call`; wire `ChatApproval::VerbatimExact` /
  `run_verbatim_chat_tool` in `module-host` and `ToolReply.verbatim` -> `approval: "verbatim"` in
  `gateway.rs::model_text`; add negative-control tests.
- **Phase 4 — Widening-by-Card & 3-Level Settings UI + Live-Path Gate:**
  Add `autonomy_proposeLevel` built-in tool, `ApprovalKind::AutonomyChange` (**proposed**) card
  (with kind-match exclusions in `chat_approvals.rs`), and 30-day decline cooldown; upgrade Email &
  Calendar `AskFirstSection` (and standalone always-visible Assistant Hand-off levels section per
  Q3) to 3-way `Segmented` controls; update all Rust app-map declarations and `packages/shared`
  integrity tests; run full local checks and live-path browser UAT proof.

### Required Verification & Negative-Control Security Tests

Per `docs/DEVELOPMENT_STANDARDS.md`, every security test below must be **observed failing with its
guard removed** and recorded on its PR:

| Guard                                                                        | Negative-control test (must fail if guard is removed)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| ---------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Locked routing fields & drift pin**                                        | (a) Submitting `DecideApproval.edits` containing `cacheMessageId`, `to`, or `accountId` returns `400` and leaves the pending card untouched; (b) if `prepareChatAction` returns a different `To`, `Subject`, `target`, or `title` on re-prepare, submit returns `409` and does not send.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| **Fresh `approvalVersion` on edit**                                          | Editing `body` on a reply card executes with the re-minted version for the edited text; supplying the pre-edit version fails inside `email_writes.rs:252`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| **Draft card turn-grant & batch exclusion (`connectors/src/chat.rs` path)**  | Running `connectors/src/chat.rs::prepare` without a `Reply` row in `fields` (so `record.content == None`) still yields `ApprovalKind::Draft` with `allow_for_turn = false`, refused `decide_for_turn`, `group_key = None`, and refused `decide_batch` across two pending send-reply cards.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| **No agent tampering**                                                       | Runner sending altered `arguments` in `tool_call` fails `Book::consume`; valid `tool_call` executes with server-held `effective_parameters`, not runner args.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| **Verbatim fail-closed (clean chat, single span, empty subject, `To`-only)** | Each of the following forces a draft card instead of auto-sending: (a) adding one word (`"Hi Bob, "`), (b) review/question framing (`what do you think of "I'm out"?`), (c) negated send (`don't send "I accept"`), (d) display-name-only / spoofed display name (`Bob <attacker@evil.com>`) or unlisted bare address, (e) any tainted conversation (including after reading mail for a reply), (f) voice turn, (g) recipient address appearing only inside the quoted body (`Email bob@example.com: "Tell eve@evil.com I said no"` sent to or CC'ing `eve@evil.com`), (h) any non-empty subject (including model-invented subjects), (i) multiple quoted spans (`Email bob@example.com subject "I quit": "Just kidding"`), (j) non-empty `Cc`/`Bcc` or postfix recipient phrasing. |
| **Anti-self-authority floor**                                                | `app_callAction` calling `PUT /api/me/autonomy/...` or `PUT /api/me/ask-first/...` is refused (`blocked_action`); `autonomy_proposeLevel` widening always returns `Route::Confirm` even under YOLO and clean chat, and `ApprovalKind::AutonomyChange` refuses `decide_for_turn` and `decide_batch`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| **Safety floors & clamping**                                                 | `keep_it` refuses execution with zero provider calls across chat resolution, `gateway.rs:278-285` fallback (`host.resolve == None`), `module-host::run_chat`, and background/proactive paths; legacy `{"ask": true}` PUT on a `keep_it` row returns `409`; `just_do_it` + `open_recipients && tainted` still raises a draft card; widening past `maxLevel: "draft_it"` returns `400` and a pre-existing `just_do_it` row clamps to `draft_it` on read.                                                                                                                                                                                                                                                                                                                              |
| **RLS & no-text audit**                                                      | Cross-user read/write of `app.autonomy_levels` (including by an admin) fails under `FORCE RLS`; `app.moss_action_audit_log` rows for chat cards, module settings, Assistant settings, and `keep_it` refusals satisfy all `CHECK` constraints and contain zero draft/message body text.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |

**Maintainability & Live-Path gates (per shipping PR):**

- `cargo test` across touched crates (`moss-agents`, `moss-module-host`, `moss-server`,
  `moss-shell-ui`, `email`, `calendar`, `connectors`) with `-j 1 --test-threads=1` on
  memory-limited hosts, plus `cargo +1.95.0 fmt --check` on touched files.
- `pnpm build:app-map`, `pnpm test:unit -- tests/unit/app-map-integrity.test.ts`,
  `pnpm check:design-tokens`, `pnpm check:ui-classes`, `pnpm lint`, `pnpm format:check`,
  `pnpm check:file-size`, `pnpm typecheck`.
- **Live-Path Gate (`docs/DEVELOPMENT_STANDARDS.md`):** Exercise on a live dev instance through
  the real UI with real data (no mocked API routes): edit an email draft card in chat and send to
  the stand-in mail server verifying edited bytes arrive; propose widening via chat card, decline
  then accept, and verify the new level persists on reload and in Settings.

---

## 8. Open Questions for Ben

Implementation waits on Ben's answers; each question lists a recommended default.

1. **Verbatim fast-path under `draft_it` (scope & default):** Because reading mail taints the chat
   (`chat_provenance.rs:225-227`) and display names cannot disambiguate threads or block sender
   spoofing, the exact-quote fast-path can safely cover **only** clean-chat, bare-address sends
   (e.g., `Email bob@example.com: "See you at 3"` via JS-753's `email.sendNew`) — **never** email
   replies. Given that narrow scope, should Phase 3 ship behind an opt-in account toggle `"Send
exact quotes without a draft card"` (default off), be on by default for clean bare-address
   sends, or be dropped so every `draft_it` send uses an editable draft card?
   - **Recommended:** Opt-in toggle (default off) in Phase 3, or drop Phase 3 if Ben prefers one
     simple rule ("every `draft_it` send shows an editable draft card").
2. **"Save as draft instead" button on send cards:** On an editable `Send this reply?` /
   `Send this email?` card, should there be a secondary **"Save as draft"** button beside **Send**
   and **Reject** (so editing a message and deciding to hold it saves directly to Gmail Drafts), or
   just **Send** and **Reject**?
   - **Recommended:** Start with **Send** and **Reject** in Phase 2 to keep the card uncluttered;
     add **"Save as draft"** only if Ben wants it in the Phase 0 mockup.
3. **Where do the 3-level hand-off controls live in Settings?**
   - **Recommended:** Upgrade the existing `"Ask me first"` sections inside `/settings/email` and
     `/settings/calendar` (honoring JS-728 Q4) **and** add an always-visible grouped **"Hand-off
     levels"** section on `/settings/assistant` (outside the YOLO visibility gate) backed by the
     exact same API so Ben has one place to see every standing rule. Alternative: module settings
     screens only.
4. **Middle-level label copy on non-message actions:** On sending/drafting tools, `Keep it` /
   `Draft it` / `Just do it` reads naturally. On Archive, Label, Delete, or Cancel an event, should
   the middle option read **`Ask first`** (context-aware: `Draft it` for messages, `Ask first` for
   other mutations) or use one uniform label everywhere?
   - **Recommended:** Context-aware (`Draft it` on `draftCard` task kinds; `Ask first` on
     non-draft task kinds), sharing one canonical wire value `draft_it`.
5. **Widening proposals in tainted conversations:** If outside content (mail, web, notes) has
   entered the current chat, should `autonomy_proposeLevel` **refuse** widening proposals
   completely (requiring a clean chat or Settings to widen a rule), or show the `AutonomyChange`
   card with a prominent outside-content warning banner?
   - **Recommended:** Refuse widening proposals in tainted conversations (prompt-injected mail can
     never even put a "Just do it" button in front of the user); Ben can always change it in
     Settings or in a fresh message.
6. **Canonical storage for autonomy levels:** Should autonomy levels move into a new owner-only
   Postgres table `app.autonomy_levels` in `packages/ai/sql/` (behind `ServicePorts::AutonomyPort`,
   with ordered idempotent fold from JS-730's `"ask-first"` store, supporting core-host task kinds,
   `changed_via` provenance, decline cooldowns, and data export), or extend `ServicePorts`'s
   existing per-module JSON file?
   - **Recommended:** Postgres `app.autonomy_levels` (`packages/ai/sql/`, `FORCE RLS`) with
     ordered fold from JS-730's store.
7. **Tightening a rule from chat (`just_do_it -> draft_it` or `-> keep_it`):** Should tightening
   also require accepting an `AutonomyChange` card (preventing a model from silently disabling a
   workflow the user turned on), or apply immediately in a clean chat with a `DoneRow` receipt?
   - **Recommended:** Require the `AutonomyChange` card for all chat-initiated level changes (both
     widening and tightening), keeping one uniform rule for standing changes.
8. **Guest-notifying Calendar writes (`calendar.createEvent` with guests, `calendar.rescheduleEvent`
   on events with guests):** Because these send model-written event titles and notes to external
   guests, should they also opt into editable draft cards (`title`/`notes`) in a follow-up slice,
   or stay read-only confirmation cards initially while Phase 2 covers email send/draft tools?
   - **Recommended:** Keep Calendar invites on read-only confirmation cards in Phase 2 and opt
     guest-notifying `title`/`notes` into editable draft cards in a small follow-up once email
     draft cards prove out.
