# Gmail and Calendar full control: build plan (F162)

**Spec:** [`2026-12-19-gmail-calendar-full-control-design.md`](../specs/2026-12-19-gmail-calendar-full-control-design.md)
**Status:** Draft. Parts start on the spec's recommended answers (spec §9) unless Ben rules otherwise.
**Depends on:** JS-727 (live mail check, search and read over IMAP), F161 (Calendar over a
Personal-mode Google app).

This plan carries decisions: files, signatures, manifest JSON, test cases and commands. Function
bodies are written against the compiler.

## 1. Seams check

Every capability the parts assume, with where it lives today.

| #   | Capability                                                     | Evidence                                                                                                        | Used by   |
| --- | -------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | --------- |
| 1   | Tool manifest struct rejects unknown keys                      | `rust-spike/module-host/src/manifest.rs:219-231` (`deny_unknown_fields`)                                        | P1        |
| 2   | Chat card rule per tool (`Run`, `RunUnlessPolicy`, `Card`)     | `rust-spike/module-host/src/chat_tools.rs:14-31`                                                                | P1        |
| 3   | Per-person tool policy store, true means ask                   | `rust-spike/module-host/src/chat_services.rs:10-17`, file per person via `services.rs:165-200`                  | P1        |
| 4   | Policy writer exists, no production caller                     | `rust-spike/module-host/src/services.rs:306`                                                                    | P1        |
| 5   | Approval grant, 300 s, version pinned for exact-text tools     | `rust-spike/module-host/src/chat_services.rs:18-70`                                                             | P1        |
| 6   | Cross-module tool run requires approval for non-read tools     | `rust-spike/module-host/src/services.rs:391-404`                                                                | P1, P3    |
| 7   | Shell family facts hardcode the default tier                   | `rust-spike/shell/app/src/chat_tools.rs:145-150`                                                                | P1        |
| 8   | Routing: Destructive always confirms; Outbound never auto-runs | `rust-spike/agents/src/approvals.rs:97`, `:132`, `:156`                                                         | P1        |
| 9   | Outside-content mark turns writes into cards                   | `rust-spike/agents/src/approvals.rs:176`, `rust-spike/shell/app/src/runner_data.rs:1094`                        | P1        |
| 10  | Shell can serve a route inside a module's namespace            | `rust-spike/shell/app/src/heartbeat_routes.rs:29`                                                               | P1        |
| 11  | Shell route catalog marks routes blocked from chat             | `rust-spike/shell/app/src/route_catalog_shell.rs:98`, `:150-151`                                                | P1        |
| 12  | Module UI may call only `/api/m/<its id>`                      | `rust-spike/module-ui/web/host-bridge.mjs:82-84`                                                                | P1, P3    |
| 13  | Done receipt renders from the tool's `changed` rows            | `rust-spike/shell/app/src/chat_completed.rs:5`, `rust-spike/shell/ui/src/chat_cards.rs:342`                     | P1, P4-P6 |
| 14  | Card renders title, target, rows, preview, red Approve         | `rust-spike/shell/ui/src/chat_cards.rs:73-125`                                                                  | P1        |
| 15  | Owner-only action log with `approval_mode` and outcome         | `packages/ai/sql/0206_outbound_action_risk.sql:5-6`, read at `rust-spike/shell/app/src/chat_diagnostics.rs:378` | P1        |
| 16  | Email's draft tier and its chat-writable PUT                   | `modules/email/src/settings.rs:104-119`, `modules/email/moss.module.json:161`                                   | P1, P3    |
| 17  | Mail send and draft dispatch                                   | `modules/connectors/src/email_writes.rs:221-252`, `modules/connectors/host/src/write.rs:39-60`                  | P4, P5    |
| 18  | SMTP send then Sent append                                     | `modules/connectors/host/src/write.rs:398`, `:431`, `:447`                                                      | P5        |
| 19  | Calendar tools reach Connectors through its public API         | `modules/connectors/src/calendar_writes.rs:2`, guests refused at `:612-619`                                     | P6        |
| 20  | IMAP stand-in commands                                         | `rust-spike/standins/src/imap.rs` (no `MOVE`, `COPY`, special-use)                                              | P2        |
| 21  | Google stand-in routes                                         | `rust-spike/standins/src/google.rs` (no attendees, no `sendUpdates`)                                            | P2        |

### Open seams, each with an owner

| Seam                                                                                        | Owner        | Fallback                                                             |
| ------------------------------------------------------------------------------------------- | ------------ | -------------------------------------------------------------------- |
| No Rust code writes the action log in production (only a test at `chat_diagnostics.rs:793`) | P1 builder   | P1 adds the writer at the approve and auto-run points                |
| Whether Gmail SMTP files its own Sent copy                                                  | P5 builder   | Keep the append; spec §10 lists it as not settled                    |
| SMTP with an app password is undocumented (F144 Not settled 4)                              | P5 builder   | Proof runs on the stand-in only; real Gmail stays unproven           |
| A manifest change can reset module queues (`manifest-hash-kills-module-queues` memory)      | Each builder | Reinstall and reconcile on the scratch instance after manifest edits |

## 2. Determinism boundary

- Cards, done receipts and settings acknowledgements render from records. None comes from model
  text.
- A card's rows come from the prepare step's saved data. A done receipt comes from the tool's
  `changed` rows (seam 13).
- A module never adds turns to the host chat.
- The model has two jobs. It picks the tool and its inputs, and it writes the message text that
  the card shows in full.
- No guidance text grows. Tool descriptions stay under 60 words each.

## 3. Builder rules

- Every cargo command runs under the shared build lock named in the builder brief, with at most 8 jobs:

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 <args> > "$LOG" 2>&1; echo "EXIT=$?"
```

- Use a per-task `CARGO_TARGET_DIR` on the work drive, the shared `RUSTUP_HOME`,
  and `~/.cargo/bin` on `PATH`.
- Never pipe a check. Write to a log and read the exit code.
- Anything touching a database goes through the `verify-gate` skill.
- Main has 11 known formatting warnings and 2 known email-connector integration failures. Do not
  chase them.
- Every new test must be seen failing with its guard removed. Record the failing run in the PR.
- Live proof runs on a scratch instance with the stand-ins (`rust-spike/standins/src/bin/fake-mail.rs`,
  `fake-google.rs`). Never the shared dev database, prod, or a real mailbox.

## 4. Parts

| Part | Name                               | Needs              | Runs alongside | Main files                                                                                                                                                                                             |
| ---- | ---------------------------------- | ------------------ | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| P1   | Ask-first core                     | none               | P2             | `module-host/src/{manifest,chat_tools,chat_services,services}.rs`, `agents/src/approvals.rs`, `shell/app/src/{chat_tools,app_actions,route_catalog_shell}.rs`, new `shell/app/src/ask_first_routes.rs` |
| P2   | Stand-ins learn the new actions    | none               | P1             | `rust-spike/standins/src/{imap,google,smtp}.rs`, `rust-spike/standins/tests/*`                                                                                                                         |
| —    | **Kill gate**                      | P1                 |                |                                                                                                                                                                                                        |
| P3   | Switches on the settings screens   | P1                 | P2             | `modules/email/{moss.module.json,src,ui}`, `modules/calendar/{moss.module.json,ui}`, `modules/connectors/moss.module.json`                                                                             |
| P4   | Mail actions                       | P1, P2, P3, JS-727 | P6             | `modules/email/src/mail_actions.rs` (new), `modules/connectors/src/mail_actions.rs` (new), `modules/connectors/host/src/write.rs`                                                                      |
| P5   | Mail compose                       | P4                 | P6             | `modules/email/src/compose.rs` (new), `modules/connectors/src/email_writes.rs`, `modules/connectors/host/src/write.rs`                                                                                 |
| P6   | Calendar actions                   | P1, P2, P3, F161   | P4, P5         | `modules/calendar/src`, `modules/connectors/src/calendar_writes.rs`                                                                                                                                    |
| P7   | End-to-end proof and app map sweep | P4, P5, P6         | none           | `tests/` for the browser run, manifests for the map                                                                                                                                                    |

P4, P5 and P6 all touch `modules/connectors/moss.module.json`. P4 and P5 also share
`modules/connectors/host/src/write.rs`. The later PR rebases. P6 keeps to the calendar arms of
`write.rs` (lines 53-60 today).

### P1. Ask-first core

Makes "ask" the default for switched tools, lets a person turn a switch off, and honours that
switch over YOLO and the outside-content mark (spec §3.2).

**Manifest field** on `Tool` (`manifest.rs:221`):

```rust
/// Settings label for a per-person "ask me first" switch. Present means the tool is switched.
#[serde(default, skip_serializing_if = "Option::is_none")]
pub approval_switch: Option<ApprovalSwitch>,

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApprovalSwitch {
    pub label: String,
    /// Recipients are chosen by Moss, not fixed by the original message or event.
    #[serde(default)]
    pub open_recipients: bool,
}
```

**Signatures:**

```rust
// module-host/src/chat_services.rs
pub(crate) fn ask_first(&self, module: &str, access: &AccessContext, tool: &str) -> Result<bool>; // missing means true
pub(crate) fn mint_switch_off_version(&self, module: &str, access: &AccessContext, tool: &str, params: &Value) -> Result<Option<String>>;

// module-host/src/services.rs
pub fn ask_first_switches(&self, access: &AccessContext, module: &str) -> Result<Vec<SwitchState>>;
pub fn set_ask_first(&self, access: &AccessContext, module: &str, tool: &str, ask: bool) -> Result<()>; // refuses tools without approval_switch

// agents/src/approvals.rs
pub enum SwitchedDecision { Refuse(String), Card, Run }
pub fn route_switched(ask_first: bool, open_recipients: bool, tainted: bool, connected: bool) -> SwitchedDecision;
```

`route_switched` is the spec §3.2 table and ignores YOLO. `route()` is unchanged for tools without
`approval_switch`.

**Routes**, served by the shell like heartbeat (seam 10):

| Method | Path                                | Chat class               |
| ------ | ----------------------------------- | ------------------------ |
| GET    | `/api/me/ask-first/{module}`        | read                     |
| PUT    | `/api/me/ask-first/{module}/{tool}` | blocked, `SelfAuthority` |
| GET    | `/api/m/{module}/ask-first`         | read                     |
| PUT    | `/api/m/{module}/ask-first/{tool}`  | blocked, `SelfAuthority` |

Body of the PUT is `{"ask": bool}`. Response of the GET is
`[{"tool": "...", "label": "...", "ask": true}]`, in manifest order.

**Draft tier fold.** `PUT /draft-policy` (`modules/email/moss.module.json:161`) becomes blocked,
`self_authority`. P3 removes the switch that uses it.

**Switches on the existing tools**, to prove the core before any new action:

| Tool                       | Owner today | Label           | Open recipients |
| -------------------------- | ----------- | --------------- | --------------- |
| `email.draftReply`         | connectors  | Save a draft    | false           |
| `email.sendReply`          | connectors  | Send a reply    | false           |
| `calendar.createEvent`     | calendar    | Add an event    | false           |
| `calendar.rescheduleEvent` | calendar    | Change an event | false           |
| `calendar.deleteEvent`     | calendar    | Cancel an event | false           |

**Action log.** Each switched run writes one row: `approval_mode` `auto` when the switch was off,
`confirmed` or `rejected` after a card. No message text.

**Tests** (each fails with its guard removed):

| Test                                                                                                 | Fails when                                            |
| ---------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| A switched tool with no saved choice gets a card                                                     | the default reads missing as "run"                    |
| A switched tool with the switch on gets a card under YOLO                                            | YOLO is checked before the switch                     |
| `email.sendReply` with the switch off runs without a card and returns a done receipt                 | the destructive floor still applies to switched tools |
| An open-recipient tool, switch off, tainted chat, gets a card                                        | row 3 of the table is missing                         |
| A tool without `approvalSwitch` routes exactly as before (table of today's cases)                    | the lift leaks to unswitched tools                    |
| Switch-off run of an exact-text tool uses a host-minted version; a model-supplied version is ignored | the version comes from tool input                     |
| `PUT /api/m/email/ask-first/...` from chat is refused                                                | the catalog entry is not blocked                      |
| `PUT /draft-policy` from chat is refused                                                             | the reclass is missing                                |
| Person A's switch does not change person B's routing                                                 | the store is not per person                           |
| `set_ask_first` on a tool without `approvalSwitch` errors                                            | any tool can be switched off                          |
| A switched run writes one action-log row with the right mode                                         | the writer is missing                                 |

**Verify:**

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 -p moss-agents -p moss-module-host -p moss-server > "$LOG" 2>&1; echo "EXIT=$?"
```

Expected `EXIT=0`. `moss-server` is the crate in `rust-spike/shell/app`.

**Live proof.** Scratch instance with the stand-ins. Switch "Send a reply" off through
`/api/me/ask-first/connectors/email.sendReply`, ask Moss to reply, see the done receipt, and see
the stand-in SMTP log hold one message. Switch it on and see a card.

### Kill gate after P1

**Owner:** the Moss coordinator, reporting to Ben.

The line stops, and the plan is redrawn, if either of these is seen on the P1 scratch run:

- Turning a switch off makes any tool without `approvalSwitch` run without a card where it carded
  before.
- A switched send runs without a card while its switch is on, under any mix of YOLO and outside
  content.

Either means the lift cannot be kept narrow in today's routing, and the narrow lift is the whole
safety case.

### P2. Stand-ins learn the new actions

| Stand-in | Adds                                                                                                                                         |
| -------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| IMAP     | `UID MOVE`, `UID COPY`, `LIST` with special-use marks (`\All`, `\Trash`, `\Sent`, `\Drafts`), `\Seen` flag changes visible to the next fetch |
| SMTP     | A record of each message's envelope recipients, for tests to read                                                                            |
| Google   | Event `attendees` with `responseStatus`, the `sendUpdates` query value recorded per write, `events/{id}` PATCH of the caller's own response  |

**Tests:** one per row above in `rust-spike/standins/tests/{imap,smtp,google}.rs`. Each fails if
the command or field is dropped.

**Verify:**

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path rust-spike/standins/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
```

Expected `EXIT=0`.

### P3. Switches on the settings screens

Builds spec §4 option A. If Ben picks option C before P3 starts, this part is redrawn.

- Move `email.draftReply` and `email.sendReply` from Connectors to Email. Email's guest calls
  Connectors' public API, as Calendar does (seam 19). Email gains `requires: ["connectors"]`.
- Saved switch choices for the two moved tools are copied once from Connectors' store to Email's.
- Email settings: new "Ask me first" section after Replies, eight switches in spec §4 order.
  Remove "Let your assistant draft email replies without asking". A stored `trusted_auto` draft
  tier is migrated once to the "Save a draft" switch off.
- Calendar settings: new "Ask me first" section, four switches.
- Switches before their tools exist show and save. A tool added later reads the saved choice.
- Both screens read and write through `/api/m/{module}/ask-first`.

**Tests:**

| Test                                                                            | Fails when                                    |
| ------------------------------------------------------------------------------- | --------------------------------------------- |
| Settings section lists every switched tool in the module, all on by default     | the GET falls back to "off"                   |
| Toggling a switch saves and survives reload                                     | the PUT is not wired                          |
| A failed save shows the error and the switch returns                            | the UI keeps the unsaved state                |
| A stored `trusted_auto` tier becomes "Save a draft" off, once                   | the fold is missing or runs twice             |
| `email.sendReply` still sends after the move, from the Email module             | the public API call is miswired               |
| A "Send a reply" switch turned off before the move is still off after it        | the saved choice is left behind in Connectors |
| A browser test at desktop and phone width finds the section from the header cog | the section is unreachable                    |

Run the invented-class audit from the `design-system` skill on both modules' UI folders. It must
print nothing new.

### P4. Mail actions

Tools, all in Email, each with `approvalSwitch`:

| Tool             | Risk        | Label               | IMAP                                                                           |
| ---------------- | ----------- | ------------------- | ------------------------------------------------------------------------------ |
| `email.markRead` | write       | Mark read or unread | `UID STORE +FLAGS (\Seen)` or `-FLAGS`                                         |
| `email.archive`  | write       | Archive             | `UID MOVE` to the `\All` folder                                                |
| `email.label`    | write       | Label or move       | `UID COPY` to the label folder; `CREATE` if new, and the card says "New label" |
| `email.trash`    | destructive | Delete              | `UID MOVE` to the `\Trash` folder                                              |

- Each takes message ids from the visible list. Several ids give one batch card.
- Each returns `changed` rows for the done receipt.
- If JS-727 did not ship read-one over IMAP, add `email.readMessage` (read) here.

**Tests:**

| Test                                                                | Fails when                          |
| ------------------------------------------------------------------- | ----------------------------------- |
| Delete moves to `\Trash` and the message stays readable there       | delete uses `\Deleted` plus expunge |
| Archive leaves the message in `\All` and not in Inbox               | archive copies instead of moves     |
| Folder names come from special-use marks, with a non-English server | English names are hardcoded         |
| A batch of three gives one card with three rows                     | the batch is split                  |
| Label with a new name creates the folder and shows "New label"      | the card hides the creation         |

### P5. Mail compose

| Tool             | Risk     | Label            | Open recipients |
| ---------------- | -------- | ---------------- | --------------- |
| `email.sendNew`  | outbound | Send a new email | true            |
| `email.replyAll` | outbound | Send a reply     | false           |
| `email.forward`  | outbound | Forward          | true            |
| `email.draftNew` | write    | Save a draft     | true            |

- All are exact-text tools (`approvalVersion: true`). The card shows the whole text.
- Reply all reads To and Cc from the saved message, minus the person's own address.
- Forward attaches the original as `message/rfc822`.
- Check whether the stand-in and the documented Gmail behaviour make the Sent append
  (`write.rs:431`) a duplicate. Record the finding in the rulings ledger.

**Tests:**

| Test                                                                        | Fails when                               |
| --------------------------------------------------------------------------- | ---------------------------------------- |
| Forward with the switch off, in a chat holding outside content, still cards | row 3 is missing for compose tools       |
| The sent text equals the card text byte for byte                            | the model can change text after approval |
| Reply all never includes the person's own address                           | the self filter is missing               |
| SMTP envelope recipients equal the card's To and Cc                         | Bcc or extra recipients slip in          |

### P6. Calendar actions

| Tool                       | Risk        | Label              | Open recipients            |
| -------------------------- | ----------- | ------------------ | -------------------------- |
| `calendar.createEvent`     | write       | Add an event       | true when guests are given |
| `calendar.rescheduleEvent` | write       | Change an event    | false                      |
| `calendar.deleteEvent`     | destructive | Cancel an event    | false                      |
| `calendar.respondInvite`   | write       | Reply to an invite | false                      |
| `calendar.findFreeTime`    | read        | none               | none                       |

- `createEvent` takes title, start, end, where, notes and guests. Today's focus-block behaviour
  stays as the default when only a length is given.
- Lift the guest refusal (`calendar_writes.rs:612-619`) for switched tools only. Writes with guests
  send `sendUpdates=all`.
- `open_recipients` for `createEvent` is computed per call, so the manifest flag is the upper bound
  and the host checks the input for guests.
- Calendar's scheduled time blocks are not governed by these switches (spec Q5).

**Tests:**

| Test                                                           | Fails when                              |
| -------------------------------------------------------------- | --------------------------------------- |
| An event with guests records `sendUpdates=all` at the stand-in | guests are not told                     |
| Cancel with guests shows a red card listing who is told        | danger or rows are missing              |
| Respond to an invite changes only the person's own response    | the whole attendee list is rewritten    |
| A scheduled time-block write ignores the switches              | switches leak into briefings automation |

### P7. End-to-end proof and app map sweep

- One browser test on a scratch instance with both stand-ins. It switches "Send a reply" off and
  "Delete" on, then asks Moss in chat to reply to one message and delete another. It expects a
  done receipt for the reply and a red card for the delete, then approves the card.
- Run the sweep below and fix any gap in the same PR.

## 5. App map

Each part updates the map in its own PR. A stale entry is a blocker.

| Part | Manifest change                                                                                                                                                                                                         |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P1   | Connectors and Calendar `tools` gain `approvalSwitch`. Email `routes`: `/draft-policy` PUT becomes blocked                                                                                                              |
| P3   | Email `settings` description names "Ask me first"; Calendar's too. Email `features` gains `email.ask-first` with errors `ask-first-save-failed`. Email `requires` gains connectors. Tools move from Connectors to Email |
| P4   | Email `tools` and `features` (`email.mail-actions`) with errors `mail-folder-missing`, `mail-connection-missing` and a remediation pointing to Connections                                                              |
| P5   | Email `tools` and `features` (`email.compose`) with error `mail-send-failed`                                                                                                                                            |
| P6   | Calendar `tools` and `features` (`calendar.event-actions`) with error `calendar-guest-update-failed`                                                                                                                    |

## 6. Rulings ledger

Facts found while writing the spec and plan. Keep it when parts change.

| Fact                                                                                      | Evidence                                        |
| ----------------------------------------------------------------------------------------- | ----------------------------------------------- |
| "Ask" is not the default for write tools today. They run unless a policy says ask         | `module-host/src/chat_tools.rs:26`              |
| Destructive and outbound tools can never run without a card today                         | `agents/src/approvals.rs:97`, `:132`            |
| A write route Moss calls as an app action runs without a card in an untainted chat        | `shell/app/src/app_actions.rs:166-175`          |
| Moss can change Email's draft tier from chat today                                        | `modules/email/moss.module.json:161`            |
| Module settings can reach only their own module's routes                                  | `module-ui/web/host-bridge.mjs:82-84`           |
| The per-person policy writer has no production caller                                     | `module-host/src/services.rs:306`               |
| The tool manifest rejects unknown keys, so `approvalSwitch` needs the struct change first | `module-host/src/manifest.rs:219-231`           |
| The action log exists with owner-only access but has no Rust production writer            | `shell/app/src/chat_diagnostics.rs:378`, `:793` |
| The IMAP stand-in has no `MOVE` or `COPY`; the Google stand-in has no attendees           | `rust-spike/standins/src/{imap,google}.rs`      |
| Gmail treats `\Deleted` plus expunge as archive, so delete must move to Trash             | Gmail IMAP behaviour, not verified live         |
