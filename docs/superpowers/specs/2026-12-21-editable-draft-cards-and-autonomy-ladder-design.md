# Editable Draft Cards and Per-Task-Kind Autonomy Ladder — Design (JS-739)

- **Status:** Draft for Ben's approval. No product code written. Implementation starts only after
  Ben approves this spec, settles the open questions ([§8](#8-open-questions-for-ben)), and
  approves the Phase 0 static UI mockups ([§6.1](#61-design-system--mockup-gate)).
- **Task:** JS-739
- **Date:** 2026-12-21
- **Repo:** `~/Jarv1s` (verified against `main` at `22b3514b3`)
- **Builds on:**
  - `docs/superpowers/specs/2026-12-19-gmail-calendar-full-control-design.md` (F162 / JS-728,
    shipped across JS-730, JS-750, JS-751, JS-752)
  - Batch approvals (JS-732) and existing Rust approval cards
  - 2026-12-20 Claude Duet capabilities survey (coordinator notes — Interaction design & Trust
    model)
- **Coordinates with:** JS-753 (Gmail compose/send/forward/reply-all tools), JS-735 (BYO payment
  and checkout connectors — payments remain non-widenable and outside this ladder).
- **Scope:** Core Rust host (`rust-spike/agents`, `rust-spike/module-host`,
  `rust-spike/shell/{contract,app,ui}`), `modules/email`, `modules/calendar`, `modules/connectors`,
  owning-package Postgres SQL (`packages/ai/sql/` per Q6), and shared app-map metadata
  (`packages/shared/`). Design only in this PR.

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
   typed the exact message word-for-word in chat, Moss has no verified way to distinguish verbatim
   user text from model-reworded text.
2. **Binary, settings-only autonomy.** JS-730's switches represent only `ask = true` (ask first)
   or `ask = false` (auto-run). There is no **"Keep it"** level (Moss never runs or queues this
   action), and because every `PUT .../ask-first/...` route is `BlockedReason::SelfAuthority`,
   Moss cannot offer a one-tap card in chat to widen a standing rule when the user asks for it.

**Goal:** Deliver two tightly integrated capabilities by **extending JS-730's existing seams**
rather than building a parallel permission system:

1. **Editable draft cards** for anything sent in the user's name: the user edits message text
   directly on the card and clicks **Send**; the server validates locked routing fields, re-mints
   `approvalVersion` over the edited text, and executes without passing edits back through the
   agent. Exact user-authored text may skip the draft card under strict server verification; any
   reworded text always uses a draft card.
2. **A 3-level per-task-kind autonomy ladder** (`keep_it` / `draft_it` / `just_do_it`) that
   subsumes JS-730's binary `ask-first` switches cleanly, defaults to `draft_it`, and **widens
   only when the user accepts an explicit standing-rule card** (or edits their own Settings page).

### Explicitly out of scope

- Loosening payments/purchases (JS-735 stays `force_confirm` / non-widenable), auth/credentials,
  or `SelfAuthority` HTTP routes.
- Letting the user edit locked reply routing (`To`, thread ID, account ID) on a reply card.
- Changing Calendar's scheduled day-plan time-block `Auto` mode (JS-728 Q5 keeps scheduled
  writebacks separate from chat switches).
- Building new messaging connectors (Slack, SMS) — this spec defines the manifest/card contract so
  future outbound modules opt in cleanly.

---

## 2. Hard Invariants

Violating any invariant below is a blocker.

1. **Server-side edits only; exact-text `approvalVersion` stays unbroken.** Only fields declared
   editable by the module's trusted `prepareChatAction` card builder may be edited from the card
   (never internal IDs, account IDs, or fixed reply recipients). On submit, the server applies
   validated edits to a clone of the stored parameters, re-runs `prepareChatAction` synchronously
   to mint a fresh `approvalVersion` over the exact edited text, and executes `run_approved` with
   those server-held parameters (**proposed**). Edited bytes never return to `moss-runner` or the
   agent process before execution (**proposed**).
2. **Verbatim fast-path is server-verified and fail-closed — never model-claimed.** Whether a
   message matches exact user-authored text is computed strictly by the Moss server against the
   current open turn's raw user message (`question` in `runner_start.rs:108`, before any replay,
   steer, or memory prefix — **read in code**), never from a model-supplied flag or previous turn.
   It requires a **clean** (untainted) conversation, an explicit send directive tied to a quoted
   span, byte-for-byte match after identical normalization on both sides, **and** verification that
   the resolved recipient (including the cached thread sender on replies) appears in the user's raw
   text (**proposed**). Any added greeting, sign-off, paraphrase, wrong thread, taint, or review
   question fails the match and forces an editable draft card (**proposed**).
3. **Preserve existing turn-grant guard during migration.** `modules/connectors/src/email_writes.rs:226`
   currently emits `"content": "user_authored"` (**read in code**). That field is **not** a
   no-op placeholder: today `record.content.is_none()` is the only guard keeping `email.sendReply`
   cards out of `turn_grants` (`chat_approvals.rs:116`), `decide_for_turn` (`:155`), and
   `allow_for_turn` (`:435`, **read in code**). That literal must never be removed until
   `ApprovalKind::Draft` (**proposed**) and explicit draft-card exclusions land in the **same**
   change, verified by a negative-control test (**proposed**).
4. **One canonical autonomy ladder, backwards-compatible with JS-730.** JS-730's `ask: true` maps
   to `draft_it`, `ask: false` maps to `just_do_it`, missing choices read as `draft_it`, and
   `keep_it` adds the third state (**proposed**). No second policy engine or conflicting precedence
   layer is introduced.
5. **Widening requires explicit user acceptance — never silent, never self-authorized.** All HTTP
   routes that write autonomy levels (`PUT /api/me/ask-first/...`, `PUT /api/m/{module}/ask-first/...`,
   and `PUT /api/me/autonomy/...`) remain `BlockedReason::SelfAuthority` in
   `rust-spike/shell/app/src/route_catalog.rs:313-317` (**read in code**). From chat, Moss may
   only _propose_ a change through a server-owned tool that raises a dedicated
   `ApprovalKind::AutonomyChange` (**proposed**) card with `CallFacts.force_confirm = true`
   (evaluated first in `approvals::route` at `approvals.rs:209`, **read in code** — immune to YOLO,
   `turn_grants`, and `decide_batch`). Approving an ordinary draft card never widens the standing
   rule; no pre-checked checkbox or automatic promotion after N approvals is allowed (**proposed**).
6. **Hard safety floors cannot be widened away.**
   - JS-730 Row 3 holds at `just_do_it`: `open_recipients && tainted` always drops back to an
     editable draft card (`approvals.rs:200-206`, **read in code**).
   - `keep_it` deterministically refuses execution before any card or provider call (**proposed**).
   - Task kinds declaring `maxLevel: "draft_it"` (e.g., permanent delete with no trash, payments)
     reject widening to `just_do_it` at manifest validation, API, and route levels (**proposed**).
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
   text (`chat_tools.rs:322-367`, **read in code**). Per `docs/DEVELOPMENT_STANDARDS.md`, per-task
   autonomy levels are never interpolated into `StandingContext` (`chat_instructions.rs`); static
   standing guidance stays byte-stable per user (**proposed**).

---

## 3. Audit of Existing Rust Seams

All paths and line numbers below were **read in code** in `~/Jarv1s` at `main` = `22b3514b3`.

| Seam                                         | Verified Location                                                                                                                                                                           | What Exists Today                                                                                                                                                                                                                                                                                                                                                                                                            | Delta for JS-739                                                                                                                                                                                                                                                                                                                                                                   |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Policy & switched routing**                | `rust-spike/agents/src/approvals.rs:34-70,200-246`                                                                                                                                          | `SwitchFacts { key, open_recipients, open_recipients_field }`, `route_switched(ask_first, open_recipients, tainted)` (`:200-206`), `CallFacts.force_confirm` evaluated first (`:209`).                                                                                                                                                                                                                                       | Generalize `ask_first: Option<bool>` to `autonomy: Option<AutonomyLevel>` + `exact_user_text: bool`; refuse `keep_it` deterministically in `resolve_turn_call`.                                                                                                                                                                                                                    |
| **Manifest switch declaration**              | `rust-spike/module-host/src/manifest.rs:221-248,358-385`                                                                                                                                    | `Tool.approval_switch: Option<ApprovalSwitch>`, `Tool.approval_version: bool`; `validate_switches()` enforces safe keys and shared labels.                                                                                                                                                                                                                                                                                   | Add optional `max_level`, `draft_card` metadata on `ApprovalSwitch` / `Tool`; validate consistency across tools sharing a key.                                                                                                                                                                                                                                                     |
| **Host tool execution & card normalization** | `rust-spike/module-host/src/chat_tools.rs:44-105,342-458`                                                                                                                                   | `ApprovalCardRecord` (read-only `fields`, `content`, `version`, `danger`), `run_switch_off_chat_tool` re-reads switch + mints `prepared_version`.                                                                                                                                                                                                                                                                            | Add `editable_fields` and `approve_label` to `ApprovalCardRecord` / `normalize_card`; generalize switch-off check to autonomy-level check (plus verified verbatim path).                                                                                                                                                                                                           |
| **Switch storage & legacy migration**        | `rust-spike/module-host/src/services.rs:34-40,314-365`; `chat_services.rs:17-115`                                                                                                           | `SwitchState { key, label, ask }`, stored per-module per-account in `ServicePorts` `"ask-first"` file; one-time fold from legacy `email_drafts` triggered in `ask_first_routes.rs:124,154` and `chat_tools.rs:285`.                                                                                                                                                                                                          | Extend to 3-level `AutonomyLevel` behind `AutonomyPort` in Postgres (`packages/ai/sql/`, see §5.3 & Q6), folding legacy `"ask-first"` booleans from both HTTP routes and chat-tool resolution.                                                                                                                                                                                     |
| **Ask-first HTTP routes & security floor**   | `rust-spike/shell/app/src/ask_first_routes.rs:30-168`; `route_catalog.rs:313-317`; `route_catalog_shell.rs:342-351,780-781`                                                                 | `/api/me/ask-first/{module}[/{key}]` and `/api/m/{module}/ask-first[/{key}]`; PUTs and `/api/chat/approvals/*` blocked with `SelfAuthority`.                                                                                                                                                                                                                                                                                 | Accept `{"level": "keep_it"\|"draft_it"\|"just_do_it"}` (keeping `{"ask": bool}` compat during migration); keep all PUTs `BlockedReason::SelfAuthority`.                                                                                                                                                                                                                           |
| **In-memory approval book**                  | `rust-spike/shell/app/src/chat_approvals.rs:18-45,106-294,336-353,425-458`                                                                                                                  | `Record` holds `action: Option<Action>` (`parameters`, `version`); `Book::consume` matches exact `(actor, turn, module, tool, parameters)` once; `allow_for_turn` (`:432-437`) guards `danger`/`batch`/`content`/`tainted`. **Gap:** `group_key` (`:444-458`) and `decide_batch` (`:234-294`) ignore `content` and `danger`, so two pending `email.sendReply` calls in one turn would group today.                           | Store `editable_fields`, `effective_parameters`, `effective_version`, and `autonomy_proposal` on `Record`; match `original_parameters` in `consume` and return `effective_parameters` + `effective_version`; explicitly exclude `ApprovalKind::Draft` and `ApprovalKind::AutonomyChange` (**proposed**) from `allow_for_turn`, `decide_for_turn`, `group_key`, and `decide_batch`. |
| **Turn lifecycle & policy resolution**       | `rust-spike/shell/app/src/runner_start.rs:108-115`; `runner_data.rs:114-140,572-595,900-1195,1750-1805`; `chat_provenance.rs:244-345`                                                       | `start_turn` captures `question = message.text.clone()` (`runner_start.rs:108`) before prefixes; `OpenTurn` (`runner_data.rs:114`) tracks active turn; `chat_provenance::resolve_turn_call` (`:244`, called from `runner_data.rs:902,944`) resolves live policy.                                                                                                                                                             | Retain `raw_user_text` + `is_voice` on `OpenTurn`; run verbatim + recipient check in `chat_provenance::resolve_turn_call`; handle `DecideApproval.edits` in `runner_data::decide` via synchronous `card_with_taint`; execute `AutonomyChange` directly in server on approve.                                                                                                       |
| **Gateway & runner wire protocol**           | `rust-spike/agents/src/gateway.rs:267-342`; `agents/src/bin/moss-runner.rs:95-100,456-464`                                                                                                  | `call_tool` (`:267`) resolves, confirms, runs `host.call`, prepends `[Approval: ...]` via `model_text`.                                                                                                                                                                                                                                                                                                                      | No edit text sent through runner; surface edited provenance in tool-result text / `[Approval: ...]` line so the model knows the person edited before sending.                                                                                                                                                                                                                      |
| **Shell contract & chat UI**                 | `rust-spike/shell/contract/src/lib.rs:245-320`; `shell/ui/src/chat.rs:49,672-681`; `shell/ui/src/chat_cards.rs:9-125`; `shell/ui/src/api.rs:355-375`                                        | `ApprovalKind::{Action, Permission}`, read-only `ApprovalCard`, `unticked_approvals` signal (`chat.rs:49`), `<For>` keyed by `(id, state, items.len())` (`chat.rs:672-681`).                                                                                                                                                                                                                                                 | Add `ApprovalKind::{Draft, AutonomyChange}` (**proposed**), `EditableCardField`, `approve_label`, `DecideApproval.edits`; store in-progress edits in a parent `RwSignal` in `chat.rs` beside `unticked_approvals` so `/api/chat/thread` polls never clobber typing.                                                                                                                |
| **Email & Calendar tools / UI**              | `modules/email/moss.module.json:380-570`; `modules/calendar/moss.module.json:695-910`; `modules/connectors/src/email_writes.rs:130-141,221-281`; `modules/{email,calendar}/ui/src/views.rs` | 6 Email switches + 4 Calendar switches (`jds-switch` rows in `AskFirstSection`); `email_writes.rs:226` sets `"content": "user_authored"` and hashes `(to, subject, thread, body)` into `version`.                                                                                                                                                                                                                            | Mark send/draft tools as draft cards (returning `editableFields` for `body`, plus `subject` on new mail); upgrade `AskFirstSection` from binary switches to 3-way `Segmented` rows (`you_assistant.rs:227` already uses `Segmented`).                                                                                                                                              |
| **Audit log**                                | `packages/ai/sql/0127_...`, `0129_...`, `0206_...`, `0211_...`; `shell/app/src/chat_tools.rs:322-367`                                                                                       | `app.moss_action_audit_log` enforces `approval_mode IN ('auto','yolo','confirmed','rejected','cancelled','timeout')` (`0129:6`), `outcome IN ('success','failed','denied','cancelled','invalid','conflict','suppressed','refused')` (`0211:8`), `action_kind IN ('write','outbound','destructive')` (`0206:9`). Inserts store `tool_module_id = module` and `action_family_id = key` (bare switch key, `chat_tools.rs:344`). | Use existing valid values (`approval_mode = 'auto'` + `outcome = 'refused'` for `keep_it`; `'confirmed'` for approved/edited cards; `'auto'` for `just_do_it`/verbatim). If distinct `verbatim` or `edited` `approval_mode` values are wanted later, a **mandatory** migration in `packages/ai/sql/` must widen `0129`'s `CHECK` constraint first.                                 |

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

- **Initial coverage:** `email.sendReply`, `email.draftReply`, and JS-753's `email.sendNew`,
  `email.replyAll`, `email.forward`, `email.draftNew`.
- **Locked vs. editable fields:**
  - Reply / reply-all: `To`, `Cc`, `Subject`, thread ID, and account ID are **read-only** rows
    derived from the cached message (`email_writes.rs:1-4`, **read in code**). Only `body` is
    editable.
  - New email / forward (JS-753): `body` (or forward note) and `subject` (for new email) are
    editable; `To` / `Cc` stay read-only on the card (so edits never introduce unverified recipient
    syntax or bypass Row 3 recipient checks; changing recipients means rejecting and asking Moss).
  - `normalize_card` (`module-host/src/chat_tools.rs:60-105`) validates that every `paramKey` is a
    declared top-level string property of the tool's `inputSchema`, caps `editableFields` to at
    most 4 entries, enforces `maxLength <= schema.maxLength`, and constrains `approveLabel` to a
    short server-validated string (defaulting to `"Send"` for `outbound`, `"Save draft"` for draft
    switches, `"Approve"` otherwise).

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
  │                                             │ ◀──────────────────────────────────── fresh approvalVersion
  │                                             │    (if prepare fails -> 409; card    │
  │                                             │     stays Pending with user's edits) │
  │                                             │ 7. Store effective_params + version  │
  │                                             │    on Record; set state = Approved   │
  │                                             │ 8. send_line({op:"answer",allow:true})
  │                                             │    (runner gets NO edited text)      │
  │                                             │ 9. Runner sends tool_call(orig_args) │
  │                                             │10. Book::consume matches orig_args,  │
  │                                             │    returns effective_params+version  │
  │                                             │11. run_approved(effective, version) ─▶ verifies version(&reply)
  │ ◀─ Thread poll shows quiet settled line ────┤                                      │  sends exact edited text
  │    "Sent (edited) · Send this reply?"       │12. Tool reply notes edited_by_user   │
  │    + DoneRow receipt with exact sent text   │    so model knows final text sent    │
```

Key edge cases handled by this flow:

- **Polling resilience:** `chat.rs` holds
  `draft_edits: RwSignal<HashMap<String, BTreeMap<String, String>>>` alongside `unticked_approvals`
  (`chat.rs:49,676`, **read in code**). Polls never overwrite in-progress edits; entries clear only
  when the card settles as `Approved`/`Used`/`Declined`.
- **Timeout / void recovery:** If the 10-minute `APPROVAL_TTL` expires while the user is still
  editing, the settled outcome row detects non-empty local edits in `draft_edits` and offers a
  **"Copy your edits"** button so carefully written text is never lost.
- **No agent tampering:** Because `Book::consume` substitutes `effective_parameters` and
  `effective_version` inside the Moss server, the agent process cannot alter the user's text
  between clicking Send and the Gmail/IMAP send call. The tool result returned to the model
  prepends `[Approval: the person edited the draft on its card and approved sending it.]` and
  includes the sent receipt text (already secret-sanitized) so the model stays accurate in later
  turns.
- **Draft-card error states:** Empty required field shows inline validation before submit;
  server-side `409` (e.g., original email removed) keeps the card `Pending` and preserves the
  user's text with the safe `CardBuildError.message` shown under the actions.

### 4.3 Exact user-authored text vs. reworded text

When the user explicitly writes the exact words to send (e.g.,
`Reply to Bob: "Running 10 minutes late, start without me."`), a strict server-side check computes
`call.exact_user_text`:

1. **Source of truth:** `OpenTurn` (`runner_data.rs:114`, **read in code**) stores
   `raw_user_text: String` (the exact `question` captured at `runner_start.rs:108` before replay,
   steer, or memory injection — **read in code**) and `is_voice: bool` (`Begin::Voice`).
2. **Deterministic matching rule (fail-closed):**
   - **Clean conversation only:** If `tainted == true` (any outside content entered this chat,
     including reading the email being replied to in the same thread), `exact_user_text` is
     immediately `false` so injected mail can never steer which thread or recipient a verbatim
     reply targets.
   - **No voice ASR bypass:** If `is_voice == true`, `exact_user_text` is `false` (speech
     recognition can mishear words).
   - **Explicit send directive + explicit quote:** Extract quoted spans enclosed in straight double
     quotes `"..."`, curly quotes `“...”`, or a fenced block from `raw_user_text` **only when**
     the clause immediately preceding the quote contains an explicit imperative send verb (`send`,
     `reply`, `email`, `forward`, `tell <recipient>`) and does **not** contain a negation or
     review/question framing (`don't`, `do not`, `should I`, `what do you think`, `draft`,
     `review`, `?`). Unquoted text and open-ended `say:` prefixes are never matched.
   - **Identical normalization on both sides:** Apply the exact same canonicalizer (`\r\n` and `\r`
     -> `\n`, then `.trim()`) to **both** the extracted quoted span and the proposed `body` (and
     `subject`, if present). `exact_user_text` requires a **byte-for-byte** match of the non-empty
     normalized string (zero added greeting, zero added signature, zero word or punctuation
     changes).
   - **Recipient verification (including fixed-thread replies):** Because the model chooses
     `cacheMessageId` (`modules/email/moss.module.json:392-403`, **read in code**), the server must
     verify the recipient for **every** tool before allowing the fast path:
     - For fixed-thread replies (`!open_recipients`): resolve the target thread's sender via
       `prepareChatAction` (which returns `target` = bare email address and `To` field = display
       name + address) and require that either the sender's bare email address or full display
       token (case-insensitive word-boundary match) appears in `raw_user_text`. If the model picked
       a different person's thread, the match fails closed and raises an editable draft card.
     - For open-recipient sends (`open_recipients`): every target address must appear verbatim
       (case-insensitive) in `raw_user_text`.
3. **Never overrides `keep_it`:** If the task kind is `keep_it`, execution is still refused before
   any card or send.
4. **Behavior under `draft_it` (see Q1):** Under `draft_it`, any reworded or Moss-composed message
   **always** raises an editable draft card. Whether a server-verified `exact_user_text` message
   goes straight out automatically under `draft_it` (with a `DoneRow` receipt) or requires an
   opt-in account toggle is **Open Question Q1**.

---

## 5. Per-Task-Kind Autonomy Ladder & Coordination With JS-730

### 5.1 Three-level ladder superseding JS-730's binary switch

Every tool declaring `approvalSwitch` (today's 6 Email switches + 4 Calendar switches, plus JS-753's
`send_new` and `forward`, and any future module adopting the field) moves onto one canonical
`AutonomyLevel` (**proposed**):

| Level (`wire` value)                      | JS-730 equivalent | Default?                              | Behavior in chat                                                                                                                                                                                                   | Behavior in proactive / background flows                                                 |
| ----------------------------------------- | ----------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------- |
| **`keep_it`** ("Keep it")                 | _(new)_           | No                                    | Host deterministically refuses the tool before any card (`ResolvedToolCall.refusal`); Moss hands the user plain text/steps to act on themselves, or proposes an `AutonomyChange` card if asked to change the rule. | Never runs and never raises an unsolicited card.                                         |
| **`draft_it`** ("Draft it" / "Ask first") | `ask = true`      | **Yes** (missing choice = `draft_it`) | Raises an editable draft card (for `draftCard` tools) or standard/red approval card (for non-message actions). Optional verbatim fast-path per Q1.                                                                 | Raises a card in chat (matching JS-728 §3.5); never runs silently.                       |
| **`just_do_it`** ("Just do it")           | `ask = false`     | No                                    | Runs directly via host's verified execution path and emits a `DoneRow` receipt — **except** `open_recipients && tainted`, which still forces a card (JS-730 Row 3).                                                | Runs within the module's existing job/schedule rules (respecting Row 3 and `max_level`). |

### 5.2 Unified decision table (`approvals::route` + `chat_provenance::resolve_turn_call`)

Evaluated top-to-bottom for every laddered tool; first matching row wins (preserving JS-728 §3.2):

| #   | Condition                                                                                                                                         | Result                                                                                                             |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| 1   | No working connection / prerequisite (checked in module prepare/run)                                                                              | Deterministic refusal with plain reason                                                                            |
| 2   | `level == keep_it`                                                                                                                                | Deterministic refusal (`ResolvedToolCall.refusal`, audit `approval_mode = 'auto'`, `outcome = 'refused'`); no card |
| 3   | `level == just_do_it` and `open_recipients && tainted`                                                                                            | **Card** (editable draft card if `draftCard`, else normal card) — JS-730 Row 3                                     |
| 4   | `level == just_do_it` (and `max_level == just_do_it`)                                                                                             | **AutoRun** via host re-checked path + `DoneRow` receipt                                                           |
| 5   | `level == draft_it` and `!tainted` and `exact_user_text` verified (including resolved recipient/thread match) and verbatim fast-path enabled (Q1) | **AutoRun** via host re-checked path + `DoneRow` receipt (`approval_mode = 'auto'`)                                |
| 6   | `level == draft_it` (the default)                                                                                                                 | **Card** (editable draft card if `draftCard`, else normal/red card), even under YOLO                               |

### 5.3 Manifest, storage & backwards compatibility with JS-730

- **Manifest (`rust-spike/module-host/src/manifest.rs`):** Keep the existing `approvalSwitch` JSON
  key so every deployed manifest stays valid, adding two optional fields:
  - `maxLevel`: `"draft_it" | "just_do_it"` (default `"just_do_it"`; `validate_switches()` enforces
    all tools sharing a key declare the same `label` and `maxLevel`).
  - `draftCard`: `bool` (default `false`; requires `card` API and `approvalVersion: true` when
    `risk == "outbound"`).
- **Task-kind identity:** Canonical key is the pair `(module_id, task_kind)` where `task_kind` is
  the bare switch key (e.g., `("email", "send_reply")`, `("calendar", "add_event")`). This aligns
  1:1 with `app.moss_action_audit_log.(tool_module_id, action_family_id)`
  (`rust-spike/shell/app/src/chat_tools.rs:341-344`, **read in code**) with zero breaking change to
  existing audit rows.
- **Storage, owning SQL package & migration (see Q6):**
  - **Recommended:** Add a dedicated owner-only Postgres table `app.autonomy_levels` in
    **`packages/ai/sql/<next>_autonomy_levels.sql`** (the owning package for AI/approval tables
    such as `app.moss_action_audit_log`, never `infra/postgres/migrations/`):
    - Columns: `(owner_user_id uuid, module_id text, task_kind text)` PK,
      `level text NOT NULL CHECK (level IN ('keep_it', 'draft_it', 'just_do_it'))`,
      `changed_via text NOT NULL CHECK (changed_via IN ('settings', 'card', 'migration'))`,
      `approval_card_id uuid`, `declined_widen_until timestamptz`,
      `updated_at timestamptz NOT NULL DEFAULT now()`.
    - **RLS policy shape:** `ENABLE` and `FORCE ROW LEVEL SECURITY`, with owner-only `SELECT`,
      `INSERT`, `UPDATE`, and `DELETE` policies for `jarvis_app_runtime` and `jarvis_worker_runtime`
      checking `app.current_actor_user_id() IS NOT NULL AND owner_user_id = app.current_actor_user_id()`
      (matching `packages/ai/sql/0127_jarvis_action_audit_log.sql` and
      `packages/chat/sql/0374_agent_chats.sql`, **read in code**). No admin bypass.
    - Exposed to `moss-module-host` through an `AutonomyPort` (**proposed**) trait on `ServicePorts`
      (mirroring `Feedback` and `Approvals` at `services.rs:27-28`, **read in code**).
    - **One-time JS-730 fold:** Following the exact pattern of `ensure_email_draft_policy_folded`
      (invoked from both HTTP routes at `ask_first_routes.rs:124,154` and the chat-tool read path
      at `chat_tools.rs:285`, **read in code**), an idempotent helper copies any saved
      `ServicePorts` `"ask-first"` booleans (`false -> just_do_it`, `true -> draft_it`) into
      `app.autonomy_levels` once per `(owner, module)` behind a done marker, called on both HTTP
      list/save and chat-tool resolution paths.
    - Register `app.autonomy_levels` in `rust-spike/host-jobs/tools/gen_export_sql.py` (and
      regenerate `export_sql.rs`).
  - **Alternative:** Extend `ServicePorts`'s existing per-module JSON file (reading both legacy
    `bool` and `{"level": ...}` objects). Simpler migration, but cannot hold core-host task kinds
    or `declined_widen_until` / `changed_via` provenance cleanly in SQL.
- **Route compatibility:**
  - `GET /api/me/ask-first/{module}` and `GET /api/m/{module}/ask-first` return
    `{ key, label, level, maxLevel, ask }` (keeping `ask: level != "just_do_it"` while module UIs
    upgrade).
  - `PUT /api/me/ask-first/{module}/{key}` and `PUT /api/m/{module}/ask-first/{key}` accept either
    `{"level": "keep_it"|"draft_it"|"just_do_it"}` or legacy `{"ask": bool}` (rejecting any level
    above `maxLevel` with `400`).
  - Add `GET /api/me/autonomy` (read-only list across all enabled modules for Assistant settings
    and chat read access) and `PUT /api/me/autonomy/{module}/{key}` (strictly
    `BlockedReason::SelfAuthority` in `route_catalog.rs`).

### 5.4 Widening only when the user accepts a card

- **Built-in server tool `autonomy_proposeLevel`** (**proposed**, module `_moss`, offered whenever
  any installed module declares laddered task kinds):
  - Inputs: `{ module, key, proposedLevel, reason }`.
  - Validates `(module, key)` exists in the account's enabled modules and
    `proposedLevel <= maxLevel`.
  - **Widening** (`keep_it -> draft_it`, `keep_it -> just_do_it`, `draft_it -> just_do_it`):
    - Always routes with `CallFacts.force_confirm = true` (`Route::Confirm`).
    - If `declined_widen_until > now()`, deterministically refuses the proposal and tells Moss to
      direct the user to Settings if they want to change it sooner (no fragile prose-parsing
      bypass).
    - Raises `ApprovalKind::AutonomyChange` (**proposed**) with server-authored fields only:
      **Task kind** (from manifest label), **Current** (`Keep it` / `Draft it`), **Proposed**
      (`Draft it` / `Just do it`), **What changes** (fixed server sentence per level transition),
      and outside-content handling per Q5.
    - Clicking **Save rule** updates `app.autonomy_levels` with `changed_via = 'card'` and
      `approval_card_id = record.id`, logs an audit row, and returns a settled confirmation line.
    - Clicking **Keep current rule** records `declined_widen_until = now() + interval '30 days'` so
      Moss does not repeatedly nag.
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
- **Assistant (`/settings/assistant`):** Under `Approvals` (beside YOLO in
  `rust-spike/shell/ui/src/you_assistant.rs:274-322`, **read in code**), add a **"Hand-off
  levels"** summary grouped by enabled module so the user can inspect and adjust every standing
  rule in one place while keeping per-module settings cog access intact (see Q3).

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
2. **Autonomy Widening Card (`ApprovalKind::AutonomyChange`, proposed)** — clearly distinguishing a
   standing-rule change from a one-off action.
3. **3-level Hand-off Settings rows** — desktop and phone (`<= 920px`) views for Email settings,
   Calendar settings, and the optional Assistant summary, using `jds-segmented` (`Segmented`),
   showing loading, empty, and save-failure rollback states.

### 6.2 App Map Truthfulness plan

Every product PR that ships a phase must update Moss's app map in the **same PR** (and pass
`tests/unit/app-map-integrity.test.ts` and `pnpm build:app-map`). Because
`buildAppMap({ runtime: "rust" })` filters strictly on `runtime: "rust"`
(`scripts/build-app-map.ts:40-43,77-79`, **read in code**):

| File                                                                   | Exact update required in the shipping PR                                                                                                                                                                                                                                                                                                                    |
| ---------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `packages/shared/src/app-map-rust-chat.ts`                             | Add/update `runtime: "rust"` feature entries for editable draft cards (inline edit before Send, locked reply recipients, timeout edit-copy recovery, exact-text rule once Phase 3 lands) and autonomy-change cards (`keep_it` / `draft_it` / `just_do_it`, widened only by accepting a card), plus remediations for edit validation and `keep_it` refusals. |
| `packages/shared/src/app-map-rust-settings.ts`                         | Update `rust-assistant` (`path: "/settings/assistant"`) if the Hand-off levels section is added there (Q3), documenting that hand-off levels override Auto-approve actions for laddered task kinds.                                                                                                                                                         |
| `packages/shared/src/app-map-core.ts`                                  | Keep `assistant-approvals` wording aligned where shared approval semantics are described.                                                                                                                                                                                                                                                                   |
| `modules/email/moss.module.json` & `modules/calendar/moss.module.json` | Update `features` (`email.ask-first`, `email.settings`, `email.mail-actions`, `calendar.*`), `settings`, `errors`, and `remediations` to describe the 3-level hand-off controls (`Keep it` / `Draft it` / `Just do it`) and inline draft editing instead of binary switches.                                                                                |
| `tests/unit/app-map-integrity.test.ts`                                 | Run the suite on every PR. No new shell page URL is added by this design (it extends existing `/settings/email`, `/settings/calendar`, `/settings/assistant`, and chat drawer), so the expected Rust screen route list stays unchanged unless Q3 introduces a new standalone route — in which case that PR must add it here too.                            |

---

## 7. Phased Build & Verification Plan

### Phases

- **Phase 0 — Design & Mockup Sign-off (gate before code):**
  Ben approves this spec, settles Q1–Q7 (§8), and approves static HTML mockups in
  `docs/superpowers/specs/draft-cards-autonomy-mockup/`. Open a GitHub `task` issue to build
  against (`CLAUDE.md` process gate).
- **Phase 1 — Autonomy Ladder Core & JS-730 Coordination:**
  Add `AutonomyLevel`, `maxLevel`, and `draftCard` to `manifest.rs` + `approvals.rs`; add
  `packages/ai/sql/<next>_autonomy_levels.sql` (`FORCE RLS`) + `AutonomyPort` + idempotent JS-730
  fold invoked from both HTTP routes and chat-tool resolution; extend `ask_first_routes.rs` and
  `/api/me/autonomy` with `SelfAuthority` floor in `route_catalog.rs`; enforce `keep_it` refusal,
  `draft_it` card, and `just_do_it` + Row 3 taint guard in `chat_provenance.rs`, `runner_data.rs`,
  and `module-host`. Update `group_key` and `decide_batch` in `chat_approvals.rs` to never group
  draft or autonomy cards. Update audit logging using valid `0129`/`0211` values.
- **Phase 2 — Editable Draft Cards (Server + Chat UI + Email Tools):**
  Add `EditableCardField`, `approve_label`, `ApprovalKind::Draft` (**proposed**), and
  `DecideApproval.edits` to `shell/contract`, `module-host`, `chat_approvals.rs`, and
  `runner_data.rs` (server-side edit validation, synchronous `card_with_taint` re-prepare + fresh
  `approvalVersion`, `Book::consume` substitution, `model_text` edited provenance). In the **same**
  change that adds `ApprovalKind::Draft` guards to `add_or_cover`, `decide_for_turn`, `single_view`,
  `group_key`, and `decide_batch`, update `email_writes.rs` (replacing `"content": "user_authored"`
  with `editableFields`) and JS-753 compose/forward cards. Build polling-safe editable draft card UI
  in `chat_cards.rs` / `chat.rs`. Update app map.
- **Phase 3 — Exact User-Authored Text Fast-Path:**
  Store `raw_user_text` and `is_voice` on `OpenTurn`; implement deterministic explicit-quote +
  send-directive + resolved-recipient matcher in `chat_provenance::resolve_turn_call`; wire into
  `approvals::route` per Q1; add comprehensive negative-control tests.
- **Phase 4 — Widening-by-Card & 3-Level Settings UI + Live-Path Gate:**
  Add `autonomy_proposeLevel` built-in tool, `ApprovalKind::AutonomyChange` (**proposed**) card,
  and 30-day decline cooldown; upgrade Email & Calendar `AskFirstSection` (and Assistant pane per
  Q3) to 3-way `Segmented` controls; update all app-map declarations and `packages/shared`
  integrity tests; run full local checks and live-path browser UAT proof.

### Required Verification & Negative-Control Security Tests

Per `docs/DEVELOPMENT_STANDARDS.md`, every security test below must be **observed failing with its
guard removed** and recorded on its PR:

| Guard                                                     | Negative-control test (must fail if guard is removed)                                                                                                                                                                                                                                                                                                                                 |
| --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Locked routing fields**                                 | Submitting `DecideApproval.edits` containing `cacheMessageId`, `to`, or `accountId` returns `400` and leaves the pending card untouched.                                                                                                                                                                                                                                              |
| **Fresh `approvalVersion` on edit**                       | Editing `body` on a reply card executes with the re-minted version for the edited text; supplying the pre-edit version fails inside `email_writes.rs:252`.                                                                                                                                                                                                                            |
| **Draft card turn-grant & batch exclusion**               | With `record.content = None`, `ApprovalKind::Draft` still sets `allow_for_turn = false`, refuses `decide_for_turn`, returns `group_key = None`, and refuses `decide_batch` across two pending send-reply cards.                                                                                                                                                                       |
| **No agent tampering**                                    | Runner sending altered `arguments` in `tool_call` fails `Book::consume`; valid `tool_call` executes with server-held `effective_parameters`, not runner args.                                                                                                                                                                                                                         |
| **Verbatim fail-closed (content, intent, thread, taint)** | Each of the following forces a draft card instead of auto-sending: (a) adding one word (`"Hi Bob, "`), (b) review/question framing (`what do you think of "I'm out"?`), (c) negated send (`don't send "I accept"`), (d) wrong thread (`Reply to Bob: "I quit"` where model picks Alice's `cacheMessageId`), (e) tainted fixed-thread reply or tainted open recipient, (f) voice turn. |
| **Anti-self-authority floor**                             | `app_callAction` calling `PUT /api/me/autonomy/...` or `PUT /api/me/ask-first/...` is refused (`blocked_action`); `autonomy_proposeLevel` widening always returns `Route::Confirm` even under YOLO and clean chat.                                                                                                                                                                    |
| **Safety floors**                                         | `keep_it` refuses execution with zero provider calls; `just_do_it` + `open_recipients && tainted` still raises a draft card; widening past `maxLevel: "draft_it"` returns `400`; `allow_for_turn` / `decide_batch` refuse autonomy cards.                                                                                                                                             |
| **RLS & no-text audit**                                   | Cross-user read/write of `app.autonomy_levels` (including by an admin) fails under `FORCE RLS`; `app.moss_action_audit_log` rows satisfy existing `CHECK` constraints and contain zero draft/message body text.                                                                                                                                                                       |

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

1. **Verbatim fast-path default under `draft_it`:** When a task kind is at `draft_it` (the default)
   and the user writes an exact quoted send directive in a clean chat (e.g.,
   `Reply to Bob: "See you at 3"`), should it go straight out by default (closer to Claude Duet) or
   stay behind an opt-in account toggle `"Send exact quotes without a draft card"` (default off,
   preserving JS-730's "every send asks first by default")?
   - **Recommended:** Opt-in toggle (default off) for Phase 3, or enabled by default if Ben prefers
     Duet's zero-friction exact-quote send out of the box.
2. **"Save as draft instead" button on send cards:** On an editable `Send this reply?` /
   `Send this email?` card, should there be a secondary **"Save as draft"** button beside **Send**
   and **Reject** (so editing a message and deciding to hold it saves directly to Gmail Drafts), or
   just **Send** and **Reject**?
   - **Recommended:** Start with **Send** and **Reject** in Phase 2 to keep the card uncluttered;
     add **"Save as draft"** only if Ben wants it in the Phase 0 mockup.
3. **Where do the 3-level hand-off controls live in Settings?**
   - **Recommended:** Upgrade the existing `"Ask me first"` sections inside `/settings/email` and
     `/settings/calendar` (honoring JS-728 Q4) **and** add a grouped **"Hand-off levels"** view
     under `/settings/assistant` (beside Auto-approve actions) backed by the exact same API so Ben
     has one place to see every standing rule. Alternative: module settings screens only.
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
   with idempotent fold from JS-730's `"ask-first"` store, supporting core-host task kinds,
   `changed_via` provenance, decline cooldowns, and data export), or extend `ServicePorts`'s
   existing per-module JSON file?
   - **Recommended:** Postgres `app.autonomy_levels` (`packages/ai/sql/`, `FORCE RLS`) with
     one-time fold from JS-730's store.
7. **Tightening a rule from chat (`just_do_it -> draft_it` or `-> keep_it`):** Should tightening
   also require accepting an `AutonomyChange` card (preventing a model from silently disabling a
   workflow the user turned on), or apply immediately in a clean chat with a `DoneRow` receipt?
   - **Recommended:** Require the `AutonomyChange` card for all chat-initiated level changes (both
     widening and tightening), keeping one uniform rule for standing changes.
