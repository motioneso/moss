# Phone-Glance Chat Polish: Reply Chips, Tapbacks, Record Links, Point-First Replies

- **Status:** **Draft design spec for Ben's approval.** No product code is written here.
- **Task:** JS-741
- **Date:** 2026-12-21
- **Repo:** `~/Jarv1s`, verified against `main` at `cb771cac7`
- **References:**
  - 2026-12-20 Claude Duet capabilities survey, "Interaction design" (coordinator notes, not in repo)
  - `docs/superpowers/specs/2026-12-21-editable-draft-cards-and-autonomy-ladder-design.md` (JS-739)
  - `docs/superpowers/specs/2026-12-21-memory-provenance-and-confirmation-design.md` (JS-738)
  - `docs/superpowers/specs/2026-12-21-rationed-proactivity-and-reply-watches-design.md` (JS-737)
  - `docs/superpowers/specs/2026-12-16-moss-chat-like-claude-code-design.md` §5 (chat screens)
- **Scope:** Rust Moss chat only (`rust-spike/shell`, `rust-spike/chat-store`,
  `rust-spike/module-host`, `rust-spike/usefulness-rules`), the Tasks and Meetings modules for the
  first record links, and app map declarations. No legacy TypeScript server work.

Every code claim carries a mark: **read in code** (seen at `cb771cac7`), **stated** (in a repo
doc), or **searched, not found**. A path that starts with `shell/` or `chat-store/` is under
`rust-spike/`; a bare file name is the file of that name cited in full elsewhere in this spec.

---

## 1. What Ben gets

Moss chat works at a glance on the phone. A reply puts the answer in its first line. Under the
latest reply sit up to three short buttons for the likely next thing to say, and one tap sends it.
Each reply has a thumbs up and a thumbs down. Thumbs down asks what to change and offers a few
fixed choices, and picking one makes Moss try again. When Moss mentions a task, meeting or other
record, the name is a link that opens that record in its screen.

Out of scope: draft cards for messages sent in Ben's name (JS-739), place maps, new card types,
voice, and anything that changes what Moss is allowed to do.

## 2. What exists today

| Piece                       | Where                                                                                                                                | Mark                | What it does now                                                                                                                                |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------ | ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Reply style rule            | `rust-spike/shell/app/src/chat_instructions.rs:65-71` (`AnswerStyle::rule`), used at `:261`                                          | read in code        | One line per style. Balanced says "Answer short and plain. Lead with the result". Nothing about the first line, paragraph length or filler.     |
| Instruction word budget     | `chat_instructions.rs:612-633`                                                                                                       | read in code        | A test caps added tool guidance at 150 words. No test covers the style lines.                                                                   |
| Reply renderer              | `rust-spike/shell/ui/src/chat_md.rs:354-376`, link view `:115-116`                                                                   | read in code        | Turns `[label](url)` into a link only for `http://` and `https://`, opened in a new tab. Anything else stays as raw text.                       |
| Meetings link in chat       | `modules/meetings/src/recording_reading.rs:192`                                                                                      | read in code        | Writes `[recording](/meetings?id=…)` into a chat reply. The renderer rejects the relative address, so Ben sees the raw brackets.                |
| Address handed to a module  | `rust-spike/shell/ui/src/frame.rs:94-102` (`focus_of`), iframe address `:672-683`                                                    | read in code        | The frame passes only `focus=<short word>` into a module screen. A record id in the address never reaches the module.                           |
| Frame bridge script         | `rust-spike/shell/assets/module-frame.js:10,107`                                                                                     | read in code        | Reads `focus` from the outer address and copies it into the module screen address after a shape check. Nothing else is copied.                  |
| Module manifest navigation  | `rust-spike/module-host/src/manifest.rs:72` (`navigation: Vec<Value>`), `requiresMoss` `:54,392`                                     | read in code        | Navigation entries are untyped JSON. There is no field for record kinds.                                                                        |
| Navigation list for the UI  | `shell/ui/src/api.rs:31-36` (`ModuleNav`), served `shell/app/src/modules.rs:888`; `NavLink` `shell/contract/src/lib.rs:25`           | read in code        | The UI gets module id, label, path and icon per enabled module. No record kinds.                                                                |
| Host chat tools             | `rust-spike/shell/app/src/chat_tools.rs:127-129`, reserved names `:152-160`                                                          | read in code        | Two host tools (current time, mute). Module tools may not take a reserved name.                                                                 |
| Tasks launch address        | `modules/tasks/ui/focus.mjs:32-34` (`launchFocus`)                                                                                   | read in code        | Reads `focus` only. No "open this task" address.                                                                                                |
| Agent board addresses       | `rust-spike/shell/ui/src/agents_pages.rs:115` (`/agents/space/<id>`)                                                                 | read in code        | Spaces have addresses. Single agent tasks do not.                                                                                               |
| Message shape               | `rust-spike/shell/contract/src/lib.rs:146-164` (`ChatMessage`), `:366-373` (`SendMessage`)                                           | read in code        | Text, attachments, steps, job, mute result. No suggested replies, no feedback mark. Sending carries text and attachments only.                  |
| Saved tool result precedent | `rust-spike/chat-store/src/lib.rs:132-138` (`insert_mute_result`), read back `:374-376`                                              | read in code        | The mute tool's result is saved in the message's `tool_metadata` and returned on `ChatMessage.mute` (`shell/app/src/chat_saved.rs:228`).        |
| Choice buttons precedent    | `rust-spike/shell/ui/src/chat_mute.rs:23-52`                                                                                         | read in code        | "Which one should I stop?" shows `jds-btn--chip` buttons. Each tap calls a route by id, never sends text.                                       |
| Per-reply actions           | `rust-spike/shell/ui/src/chat.rs:1091` (`MessageRow`)                                                                                | read in code        | An assistant reply is a bubble with no actions under it.                                                                                        |
| Chat message feedback rules | `rust-spike/usefulness-rules/src/feedback.rs:9-10,41,75`                                                                             | read in code        | `chat_message` targets allow `more_like_this`, `not_useful` and `remember_this`. The first two only record.                                     |
| Feedback reason             | `feedback.rs:175-186`; `packages/usefulness-feedback/sql/0201_story_relevance_feedback.sql:86-89`                                    | read in code        | A reason is allowed only on `less_like_this`. The database check refuses a reason on any other kind.                                            |
| Feedback rows               | `packages/usefulness-feedback/sql/0120_usefulness_feedback_signals.sql:28,35-37`; undo route `/api/me/usefulness-feedback/{id}/undo` | read in code        | One active row per owner, target and kind. Undo is by row id. `metadata_json` must be a JSON object.                                            |
| Chat feedback in Rust       | `rust-spike/module-host/src/usefulness_feedback.rs:109-111`, refusal `:207-209`                                                      | read in code        | A `chat_message` target never verifies, so the route answers 404 "Feedback target not found". The old app's chat feedback menu was not ported.  |
| Old app feedback menu       | `apps/web/src/chat/message-row.tsx:298-320`                                                                                          | read in code        | "More like this", "Not useful", "Remember this" in a menu on each reply.                                                                        |
| Outside-content mark        | `shell/app/src/chat_provenance.rs:228-230`; routing `rust-spike/agents/src/approvals.rs:227-243`                                     | read in code        | Mail and notes reads mark the conversation. With YOLO off, every write then asks. With YOLO on, writes run anyway; sends and deletes still ask. |
| Module notice buttons       | `packages/chat/sql/0342_chat_module_notices.sql:13,48`; `chat-store/src/lib.rs:202-216`                                              | read in code        | Notices reserve up to four `actions`, always written empty. Notice-only, so not a seam for reply chips.                                         |
| Suggested replies           | `rust-spike/shell`, `rust-spike/agents`                                                                                              | searched, not found | Nothing.                                                                                                                                        |

## 3. Design

### 3.1 Point-first replies

The style rule gains one shared line for all three answer lengths:

> Write for a phone glance. Put the answer or result in the first line. Keep paragraphs to two or
> three sentences. No openers that restate the question, no closing offers or summaries.

Brief, Balanced and Detailed keep their own length line. Detailed still leads with the result, then
adds context. Ben's own standing instructions still come after Moss's and can override this.

Model prose cannot be checked by a rule, so this phase is measured, not gated (§5, Phase 1).

### 3.2 Tapbacks

- Each finished, successful assistant reply shows a quiet thumbs up and thumbs down under the
  bubble. The chosen one stays filled. Tapping it again clears it.
- **Thumbs up** records `more_like_this` on the message. Nothing else happens.
- **Thumbs down** records `not_useful`. On the newest reply it then shows "What should change?"
  with fixed host-written choices: **Shorter**, **Wrong**, **Missed the point**, **Something
  else**. On an older reply it only records, because a redo there would answer out of order.
  - The first three are sent by the server, not typed by the client. A tap posts
    `SendMessage { tap: Change { message_id, change } }`, and the server saves a fixed message
    that refers to the last reply, such as "Try your last answer again, shorter." It goes through
    the same locked tap send as a chip (§3.4), so it works once, only on the newest reply, and
    never while a turn runs. The wording lives in host code, so it is never model text, and the
    message carries origin `feedback_choice` (Invariant 1). Because the text is the host's, the
    outside-content mark does not block it.
  - **Something else** focuses the composer with "Change that reply: " filled in. Ben types the
    rest and sends it himself, so it is his own message.
- **One chat-owned route holds the thumb:** `PUT /api/chat/messages/{id}/feedback` with
  `{ mark: "up" | "down" | "none" }`.
  - In one transaction it undoes the other active thumb on that message and creates the new one.
    The existing one-active-row rule keeps a double tap from making two rows.
  - It verifies the message is an assistant reply in a thread the signed-in person owns, read
    through `chat-store` under row-level security. Another person's message id gets 404.
  - It writes through a new usefulness-feedback function, `record_chat_feedback`, which takes a
    message id the chat route has already verified in the same transaction and a kind. It skips
    the generic target lookup, which still refuses `chat_message` (`usefulness_feedback.rs:109`),
    so the public feedback routes still cannot write chat rows. The usefulness-feedback code
    never reads chat tables. Rows stay in one table, so the existing undo and export paths keep
    working.
  - `ChatMessage` gains `feedback: Option<"up" | "down">`, so the client never holds a row id.
- **The picked choice is stored, not free text.** The tap send also sets the active `not_useful`
  row's `metadata_json` to `{"change":"shorter"}` through the same new function, from a fixed
  allow-list in `usefulness-rules`. That column already accepts any JSON object, so no migration
  and no widened reason check. Typed "Something else" text is never stored on the row.
- **Something reads the signals.** A deterministic check, not the model, counts recent "Shorter"
  picks. After three in 30 days, while answers are not already Brief, the next reply shows a
  host-written offer: "Make answers brief?" with **Yes** and **Not now**. Yes saves Brief through
  the existing assistant setting (`PUT /api/me/assistant`), so the change is Ben's own choice. Not
  now saves a date in the same chat settings preference that holds `responseStyle`
  (`rust-spike/shell/app/src/assistant_settings.rs:166`) and hides the offer for 30 days. Nothing
  else turns feedback into a lasting preference; a rule still needs Ben's own words under JS-738.

### 3.3 Record links

The model never writes an address. It writes a typed reference, and the shell resolves it.

- **Reference form:** `[label](moss:<kind>/<id>)`, for example `[Book the vet](moss:task/3f1c…)`.
  `kind` is a short lowercase word. `id` is up to 64 letters, digits and hyphens.
- **Who declares kinds:** a module manifest gains a typed top-level field,
  `recordKinds: [{ "kind": "task", "path": "/tasks" }]`. `manifest.rs` validates it on install:
  the kind is a short lowercase word, the path is one of the module's own navigation paths, and no
  two enabled modules claim the same kind. A manifest using the field raises its `requiresMoss`
  to the release that reads it. Tasks declares `task`; Meetings declares `meeting`. Older packages
  without the field simply get plain-text labels.
- **How the chat learns the kinds:** `/api/modules/navigation` adds `opens: Vec<String>` to each
  `ModuleNav` entry, filled from `recordKinds` of enabled modules. The renderer resolves a kind
  from that list. The shell never reads module tables.
- **Rendering:** `chat_md.rs` parses `moss:` links into a new `Inline::RecordLink { label, kind,
id }`. If the kind is not in the list, or the id fails the shape check, the label shows as plain
  text. The label is plain text only; brackets or markdown inside it render as literal characters.
  External links keep today's behaviour.
- **Opening:** a tap runs the shell's own `navigate` to `<path>?open=<id>` in the same window. On a
  phone the chat drawer closes first, because it covers the screen.
- **Handing the id over:** two hops change. `frame.rs` passes `open` into the iframe address, and
  `module-frame.js` copies `open` into the module screen address beside `focus`
  (`module-frame.js:107` copies only `focus` today). Both apply the id shape check, and both pass
  `open` only to a module that declares a record kind.
- **The module opens it:** the module reads the record through its own API under row-level
  security. A wrong or foreign id shows the module's normal "not found" state.
- **Teaching the model:** module tools that return records add a `ref` field (`moss:task/<id>`).
  The standing instructions gain one line, shown only when some enabled module declares a kind:
  "When you mention a record a tool returned, link it with its ref."
- **Meetings fix:** `recording_reading.rs` switches from `/meetings?id=` to `moss:meeting/<id>`,
  which also ends today's raw-brackets text.
- **Agent board tasks** need a per-task address on `/agents`, which does not exist yet. They follow
  in a later step once Q1 is answered.

### 3.4 Suggested reply chips

- **Where they come from:** a host chat tool, `chat_suggestReplies`, takes one to three plain
  strings. The model calls it at the end of a turn when an obvious next message exists. Tools work
  through Moss's own gateway as an ordinary tool, so chips need no provider feature.
- **Registration:** the tool joins the host list at `chat_tools.rs:127-129` beside the mute tool,
  and its wire name joins the reserved list at `:152-160` so no module tool can take it. Its risk
  class is Read, so it never raises an approval. Phase 4's live proof runs it on two agent kinds.
- **Host checks:** each chip is 1 to 40 characters on one line, with no links, markdown or control
  characters. At most three are kept, and duplicates are dropped. Only the last call in a turn
  counts. A failed or empty reply keeps no chips.
- **Storage:** the runner reads the tool reply the way it reads a mute result
  (`rust-spike/shell/app/src/runner_data.rs:1263`), but keeps the cleaned list on the open turn instead of saving it at
  once. When `finish_turn` saves the reply, `chat-store` writes the list into that reply's
  `tool_metadata` as `replyTapsV1: {chips: [{id, text}], usedAt: null}`. Every successful reply
  gets this key from Phase 2 on, with an empty chip list until Phase 4, because thumbs-down
  choices use the same `usedAt`. A reply saved before Phase 2 has no key, so the conditional
  update matches nothing and a tap on it is refused with 409; such replies show no taps. The chat-store read
  query names its `tool_metadata` keys (`chat-store/src/lib.rs:374`), so it gains this key beside
  `heartbeatMuteV1`. `ChatMessage` gains `suggested_replies`, filled only for the newest assistant
  message and only while `usedAt` is null. A cancelled, steered or failed turn keeps no chips.
- **Sending:** a tap posts `SendMessage { tap: Chip { message_id, chip_id } }` with no text.
  Chips and thumbs-down choices share this tap send. Under the owner's thread lock
  (`lock_thread_selection`, `chat-store/src/lib.rs:20-28`) the server, in one transaction:
  1. refuses with 409 if a turn is running;
  2. for a chip, rechecks the outside-content mark on the conversation and refuses with 409 if it
     is set;
  3. consumes every tap on that reply at once with one conditional update. It sets the reply's
     `usedAt` only where the message is still the newest assistant reply, the chip id exists (for
     a chip) and `usedAt` is null, and refuses with 409 if no row changed;
  4. saves the user message with the stored chip text or fixed choice text and an origin in
     `model_metadata`, such as
     `{"origin":{"version":1,"kind":"reply_chip","messageId":…,"chipId":…}}`. Readers tell it
     from a module notice origin by `kind`, as they do today.
     The turn then starts as normal. Two quick taps on the same or different chips, or two
     devices, cannot both send.
- **Typing also uses them up:** any user message saved while a reply's `usedAt` is null sets it in
  the same transaction, so a typed message followed by a stale chip tap is refused.
- **Display:** chips sit in one row under the newest reply, above the composer. They disappear as
  soon as Ben sends anything. They stay hidden while a turn runs or an approval card is open.
- **Outside content:** a marked conversation is not offered the tool, a turn that becomes marked
  keeps no chips at save time, and send time checks again (step 2 above). Chips written after the
  model read an email could carry an attacker's words. With YOLO on, a turn they start could run
  writes without a card. Ben always sees the exact chip text before he taps it, and sends and
  deletes still ask under YOLO, so the remaining exposure is a write Ben chose to start by tapping
  visible text.

## 4. Invariants

1. **A tap is not Ben's words.** A user message whose origin is `reply_chip` or `feedback_choice`
   never counts as text Ben wrote. It never satisfies JS-739's exact-text fast path, and it never counts as
   `user_chat_clean` under JS-738's Invariant I1, so it can create no standing rule or confirmed
   goal. The turn flag that marks it is set on the server, never by the client or the model.
2. **Chips never approve.** A chip only starts a turn. It cannot decide an approval card, and chips
   are hidden while one is pending. Every action a chip-started turn takes goes through the same
   approval routing as a typed message.
3. **The server sends stored chip text.** The client sends ids only. Text in the request is
   ignored. Only the newest reply's taps can be sent, and the first one sent uses up all of
   them in one atomic update.
4. **No chips after outside content.** A conversation with the outside-content mark gets no model
   chips, checked when chips are offered, saved and sent. The fixed thumbs-down choices are host
   text and stay available.
5. **Links are typed and allow-listed.** The renderer opens only declared kinds of enabled modules,
   in the same window, through the shell's navigation. It never renders a model-written relative
   or `javascript:` address as a link.
6. **Module isolation holds.** The shell resolves a kind from manifests only. Only the owning
   module reads its records, under row-level security.
7. **Feedback is private.** Feedback rows are owner-only. Message text never enters job payloads,
   logs or the feedback row. The row carries the message id and, at most, one picked choice from
   the fixed list. Typed text is never stored on it.
8. **Provider-agnostic.** No feature depends on a provider's structured-output mode. Chips and
   record refs travel as ordinary tool calls and tool results.
9. **Instructions stay plain.** The new standing lines carry no model or provider names and fit the
   existing word-budget test.

## 5. Phased build and verification

Each phase is one pull request, merged only after live proof on the dev instance at phone width
with `herdr-browser`.

### Phase 0: Mockups

- Phone-width and desktop mockups of: a point-first reply, the thumbs pair, the thumbs-down
  follow-up, a record link, chips under the newest reply, and chips hidden while a card is open.
- Built from the existing chat drawer with the design system skill. Ben agrees them before any UI
  code in Phases 2 to 4.

### Phase 1: Point-first replies (no UI)

- Change: `chat_instructions.rs` style lines.
- Tests: unit test that every answer style renders the glance line; a new test caps the glance
  line at about 40 words. The existing 150-word test covers only tool guidance, so it does not
  cover this line.
- Measurement: run 20 fixed prompts on dev before and after. A small checker counts first lines
  over 140 characters, filler openers ("Great question", "Sure", "I'd be happy") and filler
  closers ("Let me know if"). Recorded on the PR, not a CI gate. The bar to merge is no filler
  opener or closer in the 20 replies and fewer long first lines than before; short of that, the
  line is revised and measured again.
- App map: update `rust-chat-standing-instructions` in `packages/shared/src/app-map-rust-chat.ts`
  to describe the glance rule.

### Phase 2: Tapbacks

- Change: the `PUT /api/chat/messages/{id}/feedback` route and `record_chat_feedback`;
  `feedback` on `ChatMessage`; `replyTapsV1` on every reply; the locked tap send for `Change`; the thumbs pair and follow-up choices in
  `MessageRow`; the `feedback_choice` origin; the "Make answers brief?" offer and its count.
- Tests, each observed failing with its guard removed:
  - thumbs on another account's message returns 404;
  - switching up to down leaves exactly one active row, and `none` leaves none;
  - a follow-up choice sends the fixed host text and carries the `feedback_choice` origin;
  - a second follow-up tap on the same reply, or one sent while a turn runs, is refused with 409;
  - the public feedback routes still refuse a `chat_message` target;
  - older replies show no follow-up choices;
  - the brief offer appears after the third "Shorter" pick, not the second, and not when answers
    are already Brief.
- Live proof: thumbs down on a real reply, pick Shorter, see Moss answer shorter; reload and see
  the mark kept.
- App map: new `rust-chat-reply-feedback` entry (thumbs, follow-up choices, the brief offer, the
  404 case).

### Phase 3: Record links

- Change: `recordKinds` in `manifest.rs` with install checks; `opens` on `ModuleNav`;
  `Inline::RecordLink` in `chat_md.rs`; `open` forwarding in `frame.rs` and `module-frame.js`;
  Tasks and Meetings declare kinds, raise `requiresMoss` and open a record from `open`; tool
  results carry `ref`; the instructions line; the Meetings link fix.
- Tests: install refuses a bad kind, a path outside the module, and a kind two modules claim;
  renderer refuses unknown kinds, bad ids, `javascript:` and relative addresses; a label holding
  brackets or markdown renders as literal text; both frame hops forward `open` only for declaring
  modules and only in the id shape; a foreign task id opens to "not found".
- Live proof: ask "what's on my list today", tap a task link on phone width, the drawer closes and
  the task opens.
- App map: new `rust-chat-record-links` entry; the Tasks and Meetings manifests describe opening a
  record from chat in `navigation` or `features`.

### Phase 4: Suggested reply chips

- Change: `chat_suggestReplies` registered at `chat_tools.rs:127-129` and reserved at `:152-160`,
  risk class Read; the held list on the open turn; save and read in `chat-store`;
  `suggested_replies` on `ChatMessage`; `tap: Chip` on `SendMessage` with the locked, conditional
  consume through the tap send from Phase 2; the `reply_chip` origin; the chip row in the
  drawer.
- Tests, each observed failing with its guard removed:
  - request text sent with a chip id is ignored;
  - a chip from an older reply is refused with 409;
  - two concurrent taps on the same or different chips of one reply start exactly one turn;
  - a chip tap after a typed message is refused with 409;
  - a send while a turn runs is refused with 409;
  - a marked conversation is offered no tool and keeps no chips, and a chip sent after the mark
    lands is refused;
  - a module tool named `chat_suggestReplies` is refused;
  - a chip-started turn carries the `reply_chip` flag, and JS-738 and JS-739 checks, where built,
    treat it as not Ben's words;
  - chips stay hidden while an approval card is pending.
- Live proof: a reply with chips on phone width, on two agent kinds; one tap starts the turn and
  the chips disappear.
- App map: new `rust-chat-reply-chips` entry, including the "no chips after outside content" rule
  and the 409 case.

Order: Phase 1 is cheapest and needs no screens. Phase 2 restores a lost feature. Phase 3 fixes a
live defect. Phase 4 carries the most risk, so it goes last.

## 6. Open questions for Ben

1. **Which tasks get links first?** Tasks module to-dos, the `/agents` board's agent tasks, or
   both. Recommended: Tasks and Meetings records now, agent tasks in a later step, since they need
   a per-task address first.
2. **What does thumbs down do?** Offer fixed choices that make Moss try again right away, or only
   record it. Recommended: offer the choices, as in §3.2.
3. **Chips after Moss reads mail or notes?** Hide them, or show them and force an approval on every
   write that turn starts. Recommended: hide them (§3.4).
4. **Check-ins and alerts?** Should JS-737's check-ins and alert messages get thumbs and chips?
   Recommended: thumbs yes, chips no for now.
5. **Thumbs on every reply or only the newest?** Recommended: thumbs on every finished reply,
   follow-up choices only on the newest (§3.2). Confirmed in the Phase 0 mockups.
6. **Should repeated "Shorter" picks offer to switch answers to Brief?** Recommended: yes, after
   three in 30 days, as a host-written offer Ben accepts or dismisses (§3.2). The alternative is to
   only record the picks for now.

## 7. Not proven

- That the glance line shortens replies across every agent kind. Phase 1 measures it.
- That every agent kind calls `chat_suggestReplies` reliably. With no call, Moss simply shows no
  chips.
- That Tasks and Meetings can open one record from an address without new screens; both need a
  small change to their launch code.
- That three "Shorter" picks in 30 days is the right point to offer Brief answers. It is a starting
  guess to tune after use.
- That a module can declare record kinds without a host release first; `recordKinds` needs the
  shell change from Phase 3 to land before any module raises `requiresMoss` for it.
