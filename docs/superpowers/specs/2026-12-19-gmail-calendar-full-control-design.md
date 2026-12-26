# Moss Does Everything in Gmail and Google Calendar — Design (F162)

**Date:** 2026-12-19
**Status:** Draft, awaiting Ben's approval. Building may start on the recommended answers in
[Open questions](#9-open-questions-for-ben).
**Task:** JS-728. A GitHub `task` issue is still to be opened (plan-build gate).
**Plan:** `docs/superpowers/plans/2026-12-19-gmail-calendar-full-control.md`
**Mockups:** [`gmail-calendar-ask-first-mockup/`](gmail-calendar-ask-first-mockup/index.html)
**Builds on:** `2026-12-17-gmail-connect-and-push-options.md` (F144, Path A and Path B),
`2026-12-17-email-on-arrival-design.md` (F141), `2026-06-27-explicit-action-permission-tiers.md`,
`2026-06-29-admin-yolo-auto-approval-mode.md`.
**Runs beside:** JS-727 (F160, connection Delete and the live mail fallback for generic IMAP),
JS-729 (F161, the Personal Google app connection, merged) and JS-740 (the guided Google setup,
spec not yet written).
**Revised 2026-12-20 (JS-745):** Gmail now runs through the Gmail API over the Personal Google
app, not an app password. See [§2.4](#24-why-gmail-moves-to-the-google-app).

All code citations are to the Rust app (`rust-spike/`) and the Rust modules (`modules/*/src`,
`modules/*/host`) at `main` = `dc80ed878`. Citations added on 2026-12-20 are at `9b60a8ef4`.

## 1. Goal

- Moss can do everything in Gmail and Google Calendar from chat.
- Mail: check, search, read, draft, reply, send, forward, archive, label, mark read, delete.
- Calendar: read, create, move, cancel, respond to invites, find free time.
- Every action asks the person first by default.
- Each person can switch asking off per action in settings. The choice is theirs alone.
- Moss never sends as the person without that approval, unless they switched it off.

## 2. What exists today

### 2.1 Connections

| Connection                                     | Gives                                                   | Today                                                                                                                                                          | F162 role                               |
| ---------------------------------------------- | ------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| Personal Google app (Path B, JS-729)           | Gmail API and Calendar API, `gmail.modify` + `calendar` | Merged. Provider id `google` (`modules/connectors/host/src/google.rs:21`), scopes at `:27-31`                                                                  | **The Gmail and Calendar connection**   |
| Gmail app password (Path A)                    | IMAP read, IDLE push, SMTP send                         | Live. Preset `imap-gmail` (`modules/connectors/src/imap.rs:9`). While active, Connect Google asks for Calendar only (`host/src/google.rs:295-300`, `:488-492`) | Dropped from onboarding (§2.4, Q8)      |
| Generic IMAP (Yahoo, Proton, iCloud, Fastmail) | IMAP read, SMTP send                                    | Live, presets beside `imap-gmail` (`modules/connectors/src/imap.rs:8-14`)                                                                                      | Kept. Today's reply and draft only (§8) |

Calendar has no password route. Google CalDAV refuses Basic auth (F144 §1). Every calendar write
in this design needs the Google app.

### 2.2 Action survey

Exists: a chat tool does it for a Gmail account today. Partial: a tool exists but misses
the path or the case. Missing: no tool.

| Action                  | Status  | Tool today                                              | What is missing                                                                                               | Path for F162                                                                |
| ----------------------- | ------- | ------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| Check new mail          | Partial | `email.listVisibleMessages`                             | Live read is Google-only (`modules/connectors/src/live_tools.rs:1`); the IMAP copy is the fallback            | Gmail API. JS-727 keeps the fallback for generic IMAP                        |
| Search mail             | Partial | `gmail.searchLive`                                      | Google API only; fails on a revoked Google sign-in                                                            | Gmail API `messages.list`. JS-727 handles revoked and scope-limited accounts |
| Read one message        | Partial | `gmail.getLiveMessage`                                  | Google API only                                                                                               | Gmail API `messages.get`                                                     |
| Draft a reply           | Exists  | `email.draftReply`                                      | Runs without asking (risk `write`, `chat_tools.rs:26`)                                                        | Gmail API `drafts.create` (`modules/connectors/host/src/write.rs:196-216`)   |
| Reply                   | Exists  | `email.sendReply`                                       | Reply to sender only                                                                                          | Gmail API `messages.send` with the thread id (`write.rs:196-216`)            |
| Reply all               | Missing |                                                         | Cc of the original                                                                                            | Gmail API `messages.send`                                                    |
| Draft a new email       | Missing |                                                         |                                                                                                               | Gmail API `drafts.create`                                                    |
| Send a new email        | Missing |                                                         |                                                                                                               | Gmail API `messages.send`                                                    |
| Forward                 | Missing |                                                         | Original text and attachments                                                                                 | Gmail API `messages.send`, original read with `messages.get` `format=raw`    |
| Archive                 | Missing |                                                         |                                                                                                               | Gmail API `messages.modify`, remove the `INBOX` label                        |
| Label or move           | Missing |                                                         |                                                                                                               | Gmail API `messages.modify`, add a label id from `labels.list`               |
| Mark read or unread     | Missing |                                                         |                                                                                                               | Gmail API `messages.modify`, remove or add the `UNREAD` label                |
| Delete                  | Missing |                                                         |                                                                                                               | Gmail API `messages.trash`                                                   |
| Read events             | Exists  | `calendar.listVisibleEvents`, `calendar.listLiveEvents` |                                                                                                               | Calendar API                                                                 |
| Find free time          | Partial | Used inside `calendar.createEvent` only                 | No chat tool                                                                                                  | Calendar `freeBusy` (`write.rs:53`)                                          |
| Create an event         | Partial | `calendar.createEvent`                                  | Focus block in the first free slot only. No exact time choice beyond `start`, no place, notes or guests       | Calendar API `events.insert`                                                 |
| Change or move an event | Partial | `calendar.rescheduleEvent`                              | Refuses events with guests (`modules/connectors/src/calendar_writes.rs:618`); no title, place or notes change | Calendar API `events.patch` with `sendUpdates`                               |
| Cancel an event         | Partial | `calendar.deleteEvent`                                  | Deletes events with guests without telling them (no guard, no `sendUpdates`, `calendar_writes.rs:510-566`)    | Calendar API `events.delete` with `sendUpdates`                              |
| Respond to an invite    | Missing |                                                         |                                                                                                               | Calendar API `events.patch` on the person's own attendee entry               |

Gmail actions use the Gmail API over the Personal Google app. One connection then covers mail and
calendar. Today's reply and draft over IMAP and SMTP (`write.rs:375`) stay for generic IMAP
accounts, because `email_writes.rs:75-79` picks the path by account type.

### 2.3 How chat asks today

| Piece                      | Today                                                                                                                                      | Cite                                                                  |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------- |
| Risk per tool              | `read`, `write`, `outbound`, `destructive`, declared in the module manifest                                                                | `rust-spike/agents/src/approvals.rs:12`                               |
| Reads                      | Run at once                                                                                                                                | `rust-spike/module-host/src/chat_tools.rs:24`                         |
| Writes                     | Run at once unless the per-tool policy says ask                                                                                            | `chat_tools.rs:26`                                                    |
| Per-tool policy            | A per-account, per-module map of tool to "ask", stored by the host. Only tests ever write it                                               | `rust-spike/module-host/src/chat_services.rs:10`, `services.rs:306`   |
| Destructive and outbound   | Always ask. YOLO cannot run them                                                                                                           | `approvals.rs:97`, `approvals.rs:132`                                 |
| Exact-text approval        | `approvalVersion` tools run only with the version the person saw. `email.sendReply` uses it                                                | `chat_services.rs:18`, `modules/connectors/src/email_writes.rs:252`   |
| Outside content            | Reading mail marks the chat as holding outside content. With YOLO off, every non-read action then asks                                     | `approvals.rs:176`, `rust-spike/shell/app/src/runner_data.rs:971-978` |
| YOLO                       | Per person, allowed by an admin. Writes run; deleting and sending still ask                                                                | `approvals.rs:156`, `rust-spike/shell/ui/src/you_assistant.rs:304`    |
| The card                   | Title, target, label and value rows, optional content preview, Approve and Reject. Red Approve when dangerous. A batch card for many items | `rust-spike/shell/ui/src/chat_cards.rs:73`                            |
| Card values                | Built by the module from saved data. The model supplies ids and the body only                                                              | `modules/connectors/src/email_writes.rs:1`                            |
| Route calls from chat      | Moss can call module routes as app actions. Write routes run without a card when the chat holds no outside content                         | `rust-spike/shell/app/src/app_actions.rs:166`                         |
| Settings Moss cannot touch | Routes marked `blocked` with `self_authority`                                                                                              | `modules/connectors/moss.module.json:197`                             |

Three gaps matter here.

- "Ask" is not the default. A new write tool runs at once.
- Deleting and sending can never run without asking, so "send without asking" cannot exist yet.
- Moss can change its own draft rule today. Email's `PUT /draft-policy` is a chat `write` route
  (`modules/email/moss.module.json:161`), so Moss can turn on "draft without asking" itself.

### 2.4 Why Gmail moves to the Google app

Ben's ruling, 2026-12-20.

- The 7-day token expiry applies only to Google apps in **Testing**.
- A Google app can be published to **Production without verification**. It stays "unverified".
- An unverified app shows Google's warning screen and is capped at 100 new users. The cap covers
  sensitive and restricted scopes, so Gmail, Calendar and Drive all work.
- Each person makes their own Google app with one user, so the cap never matters.
- A demo video and security assessment apply only when submitting for verification. Moss users
  never submit.
- Tokens minted while the app was in Testing still lapse. The person signs in again once after
  publishing.

So the Google app no longer costs a weekly sign-in, and one connection gives the full Gmail API
and Calendar. The Gmail app password stops being offered (Q8). This supersedes the "Path A by
default" recommendation in `2026-12-17-gmail-connect-and-push-options.md` §7.

JS-729 built the connect flow: Client ID and secret, the loopback sign-in, refresh, and sealed
tokens. Its walkthrough text (`modules/connectors/src/google.rs:8-14`) points at Google's
Personal app page, which is not the same Google setting as publishing an External app to
Production. JS-740 owns the Google-side setup steps and the guided screens. F162 reuses the
connection only and depends on whichever setup JS-740 ships granting `gmail.modify` and
`calendar`.

## 3. Approval model

### 3.1 The rule

- Every mail and calendar action that changes something has one **Ask first** switch.
- The switch is on by default, for every person, including new accounts.
- The switch belongs to the person. An admin cannot see or change it.
- Moss can read the switches but cannot change them. The routes that change them are blocked from
  chat with `self_authority`.
- Reads (check, search, read, find free time, read events) never ask (Q1).

### 3.2 Decision order for a switched action

The host decides, top to bottom. The first row that matches wins.

| #   | Condition                                                                                        | Result                            |
| --- | ------------------------------------------------------------------------------------------------ | --------------------------------- |
| 1   | The account has no working connection for the action                                             | Refuse with a plain reason        |
| 2   | The switch is on (the default)                                                                   | Card, even under YOLO (Q3)        |
| 3   | The switch is off, the action sends to an address Moss chose, and the chat holds outside content | Card (Q2)                         |
| 4   | The switch is off                                                                                | Runs; a done line appears in chat |

Row 1 is checked inside the module's own prepare and run steps, before any card or send, as it
is today. Rows 2-4 are the shell's.

A working connection for a new Gmail action (§5) is an active `google` account whose grant has
email on (`modules/connectors/host/src/google.rs:602-610`). A Gmail app password does not count,
and the refusal points to Connect Google. Today's reply and draft keep working on any active
IMAP account, including a stored Gmail app password until Google takes over mail (Q8).

"An address Moss chose" means a recipient that the original message or event did not fix.

| Action                              | Recipients fixed by the original? |
| ----------------------------------- | --------------------------------- |
| Reply, reply all                    | Yes. Read from the saved message  |
| Respond to an invite                | Yes. The organiser                |
| Move or cancel an event with guests | Yes. The saved guest list         |
| Send a new email, forward           | No                                |
| Create an event with guests         | No                                |

Row 3 is the guard against a message that tells Moss to forward the inbox somewhere.

### 3.3 What the host changes

- A manifest field `approvalSwitch` on a tool marks it as switched. It names the switch's key and
  its settings label. Tools that share a key share one switch, so "Send a reply" covers reply and
  reply all, and "Save a draft" covers both kinds of draft.
- The shell makes the decision, because only it knows whether the chat holds outside content. The
  module host still refuses a send or delete without a card unless the shell says the switch is
  off, and it checks the switch again itself.
- For a switched tool the host ignores YOLO and the outside-content mark, and uses the table above.
- A switched tool may be `destructive` or `outbound` and still run when its switch is off. This is
  the one narrow lift of today's floor. It applies only to tools that declare `approvalSwitch`.
- An exact-text tool with its switch off runs with a version the host mints from the same prepare
  step that builds the card. The model never supplies the version.
- Every switched action, asked or not, leaves a row in the existing owner-only action log
  (`app.moss_action_audit_log`, read at `rust-spike/shell/app/src/chat_diagnostics.rs:378`): tool,
  module, time, how it was approved (`auto` when the switch was off, else `confirmed` or
  `rejected`) and the outcome. The row holds no message text.

### 3.4 What the person sees before approving

Every value comes from saved data or the exact text Moss will send. None is a model summary.

| Action               | Card title            | Rows                                                                            | Approve button |
| -------------------- | --------------------- | ------------------------------------------------------------------------------- | -------------- |
| Save a draft         | Save this draft?      | To, Cc, Subject, Message (full)                                                 | Normal         |
| Reply / reply all    | Send this reply?      | To, Cc, Subject, Reply (full)                                                   | Normal         |
| New email            | Send this email?      | To, Cc, Subject, Message (full)                                                 | Normal         |
| Forward              | Forward this email?   | To, Your note (full), Forwarding (sender, date, subject), Attachments (names)   | Normal         |
| Archive              | Archive this email?   | From, Subject, Date. Batch card for several                                     | Normal         |
| Label or move        | Label this email?     | From, Subject, Label                                                            | Normal         |
| Mark read or unread  | Mark as read?         | From, Subject                                                                   | Normal         |
| Delete               | Move to Trash?        | From, Subject, Date. Batch card for several                                     | Red            |
| Add an event         | Add this event?       | Title, When (the person's timezone), Where, Notes, Guests (each gets an invite) | Normal         |
| Change an event      | Change this event?    | Event, Before, After, Guests told                                               | Normal         |
| Cancel an event      | Cancel this event?    | Event, When, Guests told                                                        | Red            |
| Respond to an invite | Reply to this invite? | Event, When, Organiser, Your answer                                             | Normal         |

- The send cards show the whole message text. Nothing is cut.
- When the switch is off, the action shows in chat as today's "Done" receipt
  (`rust-spike/shell/ui/src/chat_cards.rs:342`). It renders from the `changed` rows the tool
  returns (`rust-spike/shell/app/src/chat_completed.rs:5`), never from model text.
- The cards reuse today's card component. Two small host changes make it match this table. The
  card takes the module's title (today it always says "Action request",
  `rust-spike/module-host/src/chat_tools.rs:98`), and only `destructive` actions get the red
  button (today `outbound` does too, `:102`). See mockup page 04.

### 3.5 Where the ask shows

- Always in chat. Ben's ruling is that Moss talks only through chat.
- A proactive message (new mail, F141) that proposes an action carries the card in the same chat
  message.
- A phone notification announces the chat message, never the card itself.

## 4. Settings screens

Module settings open only from the module's header cog. Mockups are in
[`gmail-calendar-ask-first-mockup/`](gmail-calendar-ask-first-mockup/index.html).

| Screen            | Section      | Switches                                                                                                   |
| ----------------- | ------------ | ---------------------------------------------------------------------------------------------------------- |
| Email settings    | Ask me first | Save a draft, Send a reply, Send a new email, Forward, Archive, Label or move, Mark read or unread, Delete |
| Calendar settings | Ask me first | Add an event, Change an event, Cancel an event, Reply to an invite                                         |

- On means Moss asks first. Every switch starts on.
- Email's "Let your assistant draft email replies without asking" switch is folded into "Save a
  draft" and removed. A stored "trusted_auto" draft tier becomes that switch off.
- Built from `jds-switch`, the existing settings section, and a hairline rule. No new primitives.
- Empty: no mail connection shows the switches anyway. They are saved choices, not live state.
- Loading: switches disabled until the saved choices load.
- Broken: the save error shows under the section, and the switch returns to its saved state.
- Phone: one column, the same switches, 44px rows.

### 4.1 Who owns the switches

A module settings page can call only its own module's routes (`rust-spike/module-ui/web/host-bridge.mjs:82`).
So each module manages the switches for the tools it declares.

| Option                                                                       | For                                                                                                                    | Against                                                                 |
| ---------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| **A. Email owns mail actions, Calendar owns calendar actions** (recommended) | Matches Calendar today, whose tools call Connectors' public API (`calendar_writes.rs:2`). Switches sit where Ben looks | Moves `email.draftReply` and `email.sendReply` from Connectors to Email |
| B. Tools stay in Connectors; mail switches on the Connections screen         | No move                                                                                                                | Mail switches on an accounts page, calendar switches elsewhere          |
| C. One host-owned "Ask me first" page beside YOLO under You, Assistant       | One place; future modules get it free                                                                                  | Breaks the module-settings-via-cog rule the brief names                 |

Option C is the strongest alternative. It suits approval as assistant behaviour, and it would make
the switches one list. It loses on Ben's rule and on where he will look for "send without asking".
The plan builds A. Q4 lets Ben pick C before Part 3 starts.

## 5. Mail over the Gmail API

| Action        | Gmail API call                                                            |
| ------------- | ------------------------------------------------------------------------- |
| Archive       | `messages.modify` (or `batchModify`), remove `INBOX`                      |
| Label or move | `messages.modify`, add the label id found by name in `labels.list`        |
| New label     | `labels.create`, only after the card names it                             |
| Mark read     | `messages.modify`, remove `UNREAD`. Mark unread adds it back              |
| Delete        | `messages.trash`, one call per message                                    |
| Draft         | `drafts.create`                                                           |
| Send, reply   | `messages.send`, with the thread id, `In-Reply-To` and `References`       |
| Forward       | `messages.get` with `format=raw`, attached as `message/rfc822`, then send |

- Every call above accepts `gmail.modify`, the scope the Google app already asks for (Gmail API
  reference, checked 2026-12-20).
- Delete never calls `messages.delete` or `batchDelete`. Both erase for good and need the full
  `https://mail.google.com/` scope, which Moss does not ask for. Gmail empties Trash after 30 days.
- Labels are found by id. A label name is matched in `labels.list`, never guessed.
- Moss appends no Sent copy on this path. The IMAP append (`write.rs:431`) runs for generic IMAP
  only.

## 6. Calendar over the Calendar API

- Every write reads the saved event first and refuses events on calendars the person cannot edit.
- Changes to an event with guests set `sendUpdates=all`, so Google emails the guests. The card
  names them.
- Respond to an invite changes only the person's own attendee entry.
- Find free time reads `freeBusy` for the person's own calendars only.
- The connection comes from JS-729, published to Production as §2.4 describes. F162 needs only
  one active Google account with the `calendar` scope, the same check `calendar_writes.rs` makes
  today.

## 7. Safety rules

- The model supplies message ids, event ids, a body, recipients for new mail, and times. Subject,
  thread and reply recipients come from saved data.
- A send never goes out unless the card was approved at that exact version, or the switch was off
  and row 3 did not apply.
- Switch routes are blocked from chat. `PUT /draft-policy` becomes blocked too.
- Every new route is classed for chat. A send or delete route is `destructive` or `blocked`, never
  `write`, so app actions cannot step around the tools.
- Mail text stays in the card and the host call. It never enters job payloads or logs.
- Each of these gets a test that fails with the guard removed (plan, per part).

## 8. Not in scope

- Attachments on new mail. Forward carries the original's attachments only.
- Calendar automation that runs outside chat. Calendar's scheduled time blocks keep their own
  saved permission on the Calendar settings page (Q5).
- Outlook mail and calendar writes.
- Gmail filters, signatures, vacation replies.
- Mail actions on generic IMAP accounts (Yahoo, Proton, iCloud, Fastmail). They keep today's reply
  and draft over IMAP and SMTP, with an ask-first switch. The new tools refuse them with a plain
  reason.
- Google Drive. The same Google app can grant it later.
- The Google-side setup steps and screens. JS-740 owns them.
- How new Gmail arrives. F141 owns it (see §10).

## 9. Open questions for Ben

Building starts on each recommended answer.

1. **Should reading mail and calendar ask first too?** Recommended: no. Reads never ask and get no
   switch. Asking before every check would make chat unusable. A switch for reads is a default
   flip in the manifest if Ben wants it.
2. **When "Ask first" is off for sending, should Moss still ask when the recipient came from inside
   an email?** Recommended: yes, for new mail, forwards and new-event guests only. Replies, invite
   answers and changes to existing events never ask once switched off, because the original fixes
   who receives them. The alternative is "off means off, always", which lets a planted email make
   Moss forward mail out.
3. **Should YOLO override the mail and calendar switches?** Recommended: no. The switches are the
   finer, newer choice. YOLO keeps working for every other module.
4. **Where do the switches live?** Recommended: Email settings for mail, Calendar settings for
   calendar (Option A in §4.1). The alternative is one page under You, Assistant beside YOLO.
5. **Do the switches also govern Calendar's scheduled time blocks?** Recommended: no. Those keep
   their own existing "Auto" choice on the same page; the switches cover what Moss does from chat.
6. **May Moss create a Gmail label that does not exist yet?** Recommended: yes, and the card says
   "New label".
7. **Delete: Trash or gone for good?** Recommended: Trash only. Moss never empties Trash.
8. **What happens to an existing Gmail app-password connection?** Recommended: it keeps syncing
   mail until the person connects Google with Gmail. Then the Google account takes over mail,
   the app-password account stops syncing (only once Google has granted Gmail access), and Connections offers Delete on it (JS-727). Mail
   actions need the Google account either way. The alternatives are to keep both syncing, which
   shows every message twice, or to stop the app password at once, which leaves a person
   without mail until they set up Google.

## 10. Not settled

- Whether the Google app published to Production (unverified) keeps its refresh token past 7
  days. Google documents it (§2.4), but nobody has seen it live. Ben's own publish settles it.
- Whether the Google-side setup JS-740 ships grants `gmail.modify` without trouble. The
  unverified-app warning screen is expected.
- Whether Gmail files an API-sent message in Sent. Google's reference does not say. The
  stand-in cannot prove it; the first live send on a spare account settles it.
- How fast new Gmail arrives without the app password. IMAP IDLE goes with it. The Gmail API
  history poll (15 minutes today, 2 minutes planned by F141) is the fallback. IDLE over OAuth
  needs the wider `https://mail.google.com/` scope. Owner: F141.
- The stand-in proves Moss sends the right Gmail API calls. It cannot prove Gmail's own
  handling of labels or Trash.
- Whether mail the Gmail app password already stored shows twice once Google syncs the same
  messages. P2b checks. If it does, the old copies are
  hidden, deleted or left alone; that choice is open.
