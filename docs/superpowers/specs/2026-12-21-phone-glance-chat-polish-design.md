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
doc), or **searched, not found**.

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

| Piece                       | Where                                                                                             | Mark                | What it does now                                                                                                                                |
| --------------------------- | ------------------------------------------------------------------------------------------------- | ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Reply style rule            | `rust-spike/shell/app/src/chat_instructions.rs:65-71` (`AnswerStyle::rule`), used at `:261`       | read in code        | One line per style. Balanced says "Answer short and plain. Lead with the result". Nothing about the first line, paragraph length or filler.     |
| Instruction word budget     | `chat_instructions.rs:612-633`                                                                    | read in code        | A test caps added tool guidance at 150 words. No test covers the style lines.                                                                   |
| Reply renderer              | `rust-spike/shell/ui/src/chat_md.rs:354-376`, link view `:115-116`                                | read in code        | Turns `[label](url)` into a link only for `http://` and `https://`, opened in a new tab. Anything else stays as raw text.                       |
| Meetings link in chat       | `modules/meetings/src/recording_reading.rs:192`                                                   | read in code        | Writes `[recording](/meetings?id=…)` into a chat reply. The renderer rejects the relative address, so Ben sees the raw brackets.                |
| Address handed to a module  | `rust-spike/shell/ui/src/frame.rs:94-102` (`focus_of`), iframe address `:672-683`                 | read in code        | The frame passes only `focus=<short word>` into a module screen. A record id in the address never reaches the module.                           |
| Tasks launch address        | `modules/tasks/ui/focus.mjs:32-34` (`launchFocus`)                                                | read in code        | Reads `focus` only. No "open this task" address.                                                                                                |
| Agent board addresses       | `rust-spike/shell/ui/src/agents_pages.rs:115` (`/agents/space/<id>`)                              | read in code        | Spaces have addresses. Single agent tasks do not.                                                                                               |
| Message shape               | `rust-spike/shell/contract/src/lib.rs:146-164` (`ChatMessage`), `:366-373` (`SendMessage`)        | read in code        | Text, attachments, steps, job, mute result. No suggested replies, no feedback mark. Sending carries text and attachments only.                  |
| Saved tool result precedent | `rust-spike/chat-store/src/lib.rs:132-138` (`insert_mute_result`), read back `:374-376`           | read in code        | The mute tool's result is saved in the message's `tool_metadata` and returned on `ChatMessage.mute` (`shell/app/src/chat_saved.rs:228`).        |
| Choice buttons precedent    | `rust-spike/shell/ui/src/chat_mute.rs:23-52`                                                      | read in code        | "Which one should I stop?" shows `jds-btn--chip` buttons. Each tap calls a route by id, never sends text.                                       |
| Per-reply actions           | `rust-spike/shell/ui/src/chat.rs:1091` (`MessageRow`)                                             | read in code        | An assistant reply is a bubble with no actions under it.                                                                                        |
| Chat message feedback rules | `rust-spike/usefulness-rules/src/feedback.rs:9-10,41,75`                                          | read in code        | `chat_message` targets allow `more_like_this`, `not_useful` and `remember_this`. The first two only record.                                     |
| Feedback reason             | `feedback.rs:175-186`; `packages/usefulness-feedback/sql/0201_story_relevance_feedback.sql:86-89` | read in code        | A reason is allowed only on `less_like_this`. The database check refuses a reason on any other kind.                                            |
| Chat feedback in Rust       | `rust-spike/module-host/src/usefulness_feedback.rs:109-111`, refusal `:207-209`                   | read in code        | A `chat_message` target never verifies, so the route answers 404 "Feedback target not found". The old app's chat feedback menu was not ported.  |
| Old app feedback menu       | `apps/web/src/chat/message-row.tsx:298-320`                                                       | read in code        | "More like this", "Not useful", "Remember this" in a menu on each reply.                                                                        |
| Outside-content mark        | `shell/app/src/chat_provenance.rs:228-230`; routing `rust-spike/agents/src/approvals.rs:227-243`  | read in code        | Mail and notes reads mark the conversation. With YOLO off, every write then asks. With YOLO on, writes run anyway; sends and deletes still ask. |
| Module notice buttons       | `packages/chat/sql/0342_chat_module_notices.sql:13,48`; `chat-store/src/lib.rs:202-216`           | read in code        | Notices reserve up to four `actions`, always written empty. Notice-only, so not a seam for reply chips.                                         |
| Suggested replies           | `rust-spike/shell`, `rust-spike/agents`                                                           | searched, not found | Nothing.                                                                                                                                        |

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
- **Thumbs down** records `not_useful`, then shows "What should change?" under the reply with fixed
  host-written choices: **Shorter**, **Wrong**, **Missed the point**, **Something else**.
  - The first three send a normal user message that names the reply, such as "Try that again,
    shorter." Moss answers it as an ordinary turn. The wording is fixed in host code, so it is
    never model text.
  - **Something else** focuses the composer with "Change that reply: " filled in. Ben types the
    rest and sends it himself.
- The reason is not stored on the feedback row. The follow-up is Ben's own chat message, so no
  database check needs widening and nothing hidden steers later replies.
- Nothing becomes a lasting preference by itself. If Ben wants one, he says so and the memory tool
  saves it under JS-738's rules.
- The server verifies a `chat_message` target as an assistant message in a thread the signed-in
  person owns, read through `chat-store` under row-level security. Another person's message id
  gets 404.

### 3.3 Record links

The model never writes an address. It writes a typed reference, and the shell resolves it.

- **Reference form:** `[label](moss:<kind>/<id>)`, for example `[Book the vet](moss:task/3f1c…)`.
  `kind` is a short lowercase word. `id` is up to 64 letters, digits and hyphens.
- **Who declares kinds:** a module manifest lists the record kinds its screen can open, each with
  its screen path. Tasks declares `task` on `/tasks`. Meetings declares `meeting` on `/meetings`.
  The shell already loads each module's screen path for navigation (`NavLink`,
  `shell/contract/src/lib.rs:25`); it adds the declared kinds to
  the same list. The shell never reads module tables.
- **Rendering:** `chat_md.rs` parses `moss:` links into a new `Inline::RecordLink { label, kind,
id }`. If the kind is not declared by an enabled module, or the id fails the shape check, the
  label shows as plain text. External links keep today's behaviour.
- **Opening:** a tap runs the shell's own `navigate` to `<screen path>?open=<id>` in the same
  window. On a phone the chat drawer closes first, because it covers the screen.
- **Handing the id over:** the frame forwards `open=<id>` into the module iframe address only when
  that module declares a record kind, with the same shape check as above.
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
  strings. The model calls it at the end of a turn when an obvious next message exists. It has no
  effect beyond saving the list, so it never raises an approval. Tools work through Moss's own
  gateway as an ordinary tool, so chips need no provider feature.
- **Host checks:** each chip is 1 to 40 characters on one line, with no links, markdown or control
  characters. At most three are kept, and duplicates are dropped. Only the last call in a turn
  counts. A failed or empty reply keeps no chips.
- **Storage:** saved in the reply's `tool_metadata` as `suggestedRepliesV1: [{id, text}]`, the same
  way the mute result is saved. `ChatMessage` gains `suggested_replies`, filled only for the newest
  assistant message in the thread.
- **Sending:** a tap posts `SendMessage { chip: { message_id, chip_id } }` with no text. The
  server looks up the stored text by id. It refuses with 409 if that reply is no longer the newest
  in the thread, if the chip id is unknown, or if a turn is running. It then starts a normal turn
  with the stored text and marks the user message's origin as `reply_chip` in `model_metadata`.
- **Display:** chips sit in one row under the newest reply, above the composer. They disappear as
  soon as Ben sends anything. They stay hidden while a turn runs or an approval card is open.
- **Outside content:** once a conversation carries the outside-content mark, the tool is not
  offered and any chips saved by that turn are dropped. Chips written after the model read an
  email could carry an attacker's words, and with YOLO on the turn they start could run writes
  without a card.

## 4. Invariants

1. **A chip is not Ben's words.** A user message whose origin is `reply_chip` never counts as text
   Ben wrote. It never satisfies JS-739's exact-text fast path, and it never counts as
   `user_chat_clean` under JS-738's Invariant I1, so it can create no standing rule or confirmed
   goal. The turn flag that marks it is set on the server, never by the client or the model.
2. **Chips never approve.** A chip only starts a turn. It cannot decide an approval card, and chips
   are hidden while one is pending. Every action a chip-started turn takes goes through the same
   approval routing as a typed message.
3. **The server sends stored chip text.** The client sends ids only. Text in the request is
   ignored. Only the newest reply's chips can be sent, and each once.
4. **No chips after outside content.** A conversation with the outside-content mark gets no model
   chips. The fixed thumbs-down choices are host text and stay available.
5. **Links are typed and allow-listed.** The renderer opens only declared kinds of enabled modules,
   in the same window, through the shell's navigation. It never renders a model-written relative
   or `javascript:` address as a link.
6. **Module isolation holds.** The shell resolves a kind from manifests only. Only the owning
   module reads its records, under row-level security.
7. **Feedback is private.** Feedback rows are owner-only. Message text never enters job payloads,
   logs or the feedback row; the row carries the message id only.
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
- Tests: unit test that every answer style renders the glance line; word-budget test extended to
  the style lines.
- Measurement: run 20 fixed prompts on dev before and after. A small checker counts first lines
  over 140 characters, filler openers ("Great question", "Sure", "I'd be happy") and filler
  closers ("Let me know if"). Recorded on the PR, not a CI gate.
- App map: update `rust-chat-standing-instructions` in `packages/shared/src/app-map-rust-chat.ts`
  to describe the glance rule.

### Phase 2: Tapbacks

- Change: verify `chat_message` targets in `usefulness_feedback.rs`; add the feedback mark to
  `ChatMessage`; add the thumbs pair and follow-up choices to `MessageRow`.
- Tests: thumbs down on another account's message returns 404 (observed failing with the owner
  check removed); clearing a thumb removes the mark; a follow-up choice sends the fixed text.
- Live proof: thumbs down on a real reply, pick Shorter, see Moss answer shorter; reload and see
  the mark kept.
- App map: new `rust-chat-reply-feedback` entry (thumbs, follow-up choices, the 404 case).

### Phase 3: Record links

- Change: manifest record kinds (Tasks, Meetings); `Inline::RecordLink` in `chat_md.rs`; `open=`
  forwarding in `frame.rs`; Tasks and Meetings open a record from `open`; tool results carry
  `ref`; the instructions line; the Meetings link fix.
- Tests: renderer refuses unknown kinds, bad ids, `javascript:` and relative addresses; frame
  forwards `open` only for declaring modules; a foreign task id opens to "not found".
- Live proof: ask "what's on my list today", tap a task link on phone width, the drawer closes and
  the task opens.
- App map: new `rust-chat-record-links` entry; the Tasks and Meetings manifests describe opening a
  record from chat in `navigation` or `features`.

### Phase 4: Suggested reply chips

- Change: `chat_suggestReplies` host tool; save and read in `chat-store`; `suggested_replies` on
  `ChatMessage`; `chip` on `SendMessage` with the server-side lookup; the `reply_chip` origin; the
  chip row in the drawer.
- Tests, each observed failing with its guard removed:
  - request text sent with a chip id is ignored;
  - a chip from an older reply is refused with 409;
  - a marked conversation is offered no tool and keeps no chips;
  - a chip-started turn carries the `reply_chip` flag, and JS-738 and JS-739 checks, where built,
    treat it as not Ben's words;
  - chips stay hidden while an approval card is pending.
- Live proof: a reply with chips on phone width, one tap starts the turn, the chips disappear.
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
5. **Thumbs on every reply or only the newest?** Recommended: every finished reply, decided in the
   Phase 0 mockups.

## 7. Not proven

- That the glance line shortens replies across every agent kind. Phase 1 measures it.
- That every agent kind calls `chat_suggestReplies` reliably. With no call, Moss simply shows no
  chips.
- That Tasks and Meetings can open one record from an address without new screens; both need a
  small change to their launch code.
