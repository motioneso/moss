# Gmail and Calendar full control: build plan (F162)

**Spec:** [`2026-12-19-gmail-calendar-full-control-design.md`](../specs/2026-12-19-gmail-calendar-full-control-design.md)
**Status:** Draft. Parts start on the spec's recommended answers (spec §9) unless Ben rules otherwise.
**Depends on:** JS-729 (F161, the Personal Google app connection, merged), JS-740 (the Google-side
setup that publishes each person's app to Production, unverified). JS-727 (connection Delete and
the live mail fallback for generic IMAP) runs beside it.
**Revised 2026-12-20 (JS-745):** Gmail mail actions and compose run on the Gmail API over the
Google app, not IMAP and SMTP (spec §2.4). P1a and P1b are unchanged. P2g (Gmail
stand-in routes) and P2b (Gmail connects through the Google app) are new, and P4, P5 and P7 are
redrawn. Citations added on 2026-12-20 are at `9b60a8ef4`.

This plan carries decisions: files, signatures, manifest JSON, test cases and commands. Function
bodies are written against the compiler.

## 1. Seams check

Every capability the parts assume, with where it lives today.

| #   | Capability                                                                         | Evidence                                                                                                                                                                                                | Used by    |
| --- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| 1   | Tool manifest struct rejects unknown keys                                          | `rust-spike/module-host/src/manifest.rs:219-231` (`deny_unknown_fields`)                                                                                                                                | P1a, P1b   |
| 2   | Chat card rule per tool (`Run`, `RunUnlessPolicy`, `Card`)                         | `rust-spike/module-host/src/chat_tools.rs:14-31`                                                                                                                                                        | P1a, P1b   |
| 3   | Per-person tool policy store, true means ask                                       | `rust-spike/module-host/src/chat_services.rs:10-17`, file per person via `services.rs:165-200`                                                                                                          | P1a, P1b   |
| 4   | Policy writer exists, no production caller                                         | `rust-spike/module-host/src/services.rs:306`                                                                                                                                                            | P1a, P1b   |
| 5   | Approval grant, 300 s, version pinned for exact-text tools                         | `rust-spike/module-host/src/chat_services.rs:18-70`                                                                                                                                                     | P1a, P1b   |
| 6   | Same-module tool run asks for non-read tools; the cross-module `api` port does not | `rust-spike/module-host/src/services.rs:377-413`, `:415-451`                                                                                                                                            | P1b, P3    |
| 7   | Shell family facts hardcode the default tier                                       | `rust-spike/shell/app/src/chat_tools.rs:145-150`                                                                                                                                                        | P1a, P1b   |
| 8   | Routing: Destructive always confirms; Outbound never auto-runs                     | `rust-spike/agents/src/approvals.rs:97`, `:132`, `:156`                                                                                                                                                 | P1a, P1b   |
| 9   | Outside-content mark turns writes into cards                                       | `rust-spike/agents/src/approvals.rs:176`, marked at `shell/app/src/runner_data.rs:971-978`, routed at `shell/app/src/chat_provenance.rs:334-345`                                                        | P1a, P1b   |
| 10  | Shell can serve a route inside a module's namespace                                | `rust-spike/shell/app/src/heartbeat_routes.rs:29`                                                                                                                                                       | P1a, P1b   |
| 11  | Shell route catalog marks routes blocked from chat                                 | `rust-spike/shell/app/src/route_catalog_shell.rs:98`, `:150-151`                                                                                                                                        | P1a, P1b   |
| 12  | Module UI may call only `/api/m/<its id>`                                          | `rust-spike/module-ui/web/host-bridge.mjs:82-84`                                                                                                                                                        | P1a, P3    |
| 13  | Done receipt renders from the tool's `changed` rows                                | `rust-spike/shell/app/src/chat_completed.rs:5`, `rust-spike/shell/ui/src/chat_cards.rs:342`                                                                                                             | P1b, P4-P6 |
| 14  | Card renders title, target, rows, preview, red Approve                             | `rust-spike/shell/ui/src/chat_cards.rs:73-125`                                                                                                                                                          | P1a, P1b   |
| 15  | Owner-only action log with `approval_mode` and outcome                             | `packages/ai/sql/0127_jarvis_action_audit_log.sql:8-10`, `0129_yolo_action_audit_mode.sql`, read at `rust-spike/shell/app/src/chat_diagnostics.rs:378`                                                  | P1a, P1b   |
| 16  | Email's draft tier and its chat-writable PUT                                       | `modules/email/src/settings.rs:104-119`, `modules/email/moss.module.json:161`                                                                                                                           | P1a, P3    |
| 17  | Mail send and draft dispatch, by account type                                      | `modules/connectors/src/email_writes.rs:75-79`, `:221-252`, `modules/connectors/host/src/write.rs:39-60`                                                                                                | P4, P5     |
| 18  | Gmail API send and draft, thread id kept; no Sent append on this path              | `modules/connectors/host/src/write.rs:196-216`. The IMAP path (`:375`, Sent append `:431`) stays for generic IMAP                                                                                       | P5         |
| 19  | Calendar tools reach Connectors through its public API                             | `modules/connectors/src/calendar_writes.rs:2`; move refuses guests at `:612-619`, delete does not (`:510-566`)                                                                                          | P6         |
| 20  | IMAP stand-in commands                                                             | `rust-spike/standins/src/imap.rs`. JS-731 added `MOVE`, `COPY` and special-use `LIST` (PR 4816, on hold)                                                                                                | P2         |
| 21  | Google stand-in routes                                                             | `rust-spike/standins/src/google.rs:122-136`: Gmail list, get (`format=raw` at `:569`), send (raw kept at `:715`), drafts, history. No modify, trash or labels. JS-731 added attendees and `sendUpdates` | P2g        |
| 22  | Connect Google asks for Calendar only while a Gmail app password is active         | `modules/connectors/host/src/google.rs:295-300`, `:395`, `:488-492`; mail scopes stripped at `:542-546`; email grant set false at `:604-605`                                                            | P2b        |
| 23  | The Gmail app-password preset                                                      | `modules/connectors/src/imap.rs:9`, `:49`; `modules/connectors/ui/src/model.rs:97`; `ui/src/browser.rs:138`; manifest description `moss.module.json:366`                                                | P2b        |
| 24  | Per-account grant with `email` and `calendar` flags                                | `modules/connectors/host/src/google.rs:602-610`, read by `modules/connectors/src/live_tools.rs:47-51`                                                                                                   | P2b, P4-P6 |
| 25  | Google connect walkthrough text                                                    | `modules/connectors/src/google.rs:8-14`                                                                                                                                                                 | P2b        |

### Open seams, each with an owner

| Seam                                                                                        | Owner        | Fallback                                                                           |
| ------------------------------------------------------------------------------------------- | ------------ | ---------------------------------------------------------------------------------- |
| No Rust code writes the action log in production (only a test at `chat_diagnostics.rs:793`) | P1b builder  | P1b adds the writer at the approve and auto-run points                             |
| Whether Gmail files an API-sent message in Sent (Google's reference is silent)              | P5 builder   | No append on the Gmail path; spec §10 lists it as not settled                      |
| The Google-side setup steps for Production (unverified)                                     | JS-740       | P2b links to the walkthrough Connectors has today and changes it when JS-740 lands |
| New Gmail arrival loses IMAP IDLE with the app password                                     | F141         | The Gmail history poll; spec §10                                                   |
| A manifest change can reset module queues (`manifest-hash-kills-module-queues` memory)      | Each builder | Reinstall and reconcile on the scratch instance after manifest edits               |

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

| Part | Name                                  | Needs          | Runs alongside | Main files                                                                                                                                                                                                                                                                                                         |
| ---- | ------------------------------------- | -------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| P1a  | Switch store, routes and cards        | none           | P2             | `module-host/src/{manifest,chat_tools,chat_services,services}.rs`, `shell/app/src/{route_catalog,route_catalog_shell}.rs`, new `shell/app/src/ask_first_routes.rs`, `modules/connectors/{moss.module.json,src/email_writes.rs,src/chat.rs}`, `modules/email/moss.module.json`, `modules/calendar/moss.module.json` |
| P1b  | Switched routing, receipts and log    | P1a            | P2             | `agents/src/{approvals,gateway}.rs`, `shell/app/src/{chat_tools,chat_provenance,runner_data,app_actions}.rs`, `module-host/src/{chat_tools,chat_services}.rs`, `modules/connectors/src/{lib,chat}.rs`, `modules/calendar/src/chat.rs`                                                                              |
| P2   | Stand-ins learn the new actions       | none           | P1a, P1b       | `rust-spike/standins/src/{imap,google,smtp}.rs`, `rust-spike/standins/tests/*`                                                                                                                                                                                                                                     |
| P2g  | Gmail stand-in routes                 | none           | P1a, P1b, P2   | `rust-spike/standins/src/google.rs`, `rust-spike/standins/tests/google.rs`                                                                                                                                                                                                                                         |
| P2b  | Gmail connects through the Google app | none           | P1a, P1b, P2   | `modules/connectors/host/src/{google,imap}.rs`, `modules/connectors/src/{google,imap}.rs`, `packages/connectors/sql/` (only if a migration is needed), `modules/connectors/ui/src/{model,browser,google}.rs`, `modules/connectors/moss.module.json`                                                                |
| —    | **Kill gate**                         | P1b            |                |                                                                                                                                                                                                                                                                                                                    |
| P3   | Switches on the settings screens      | P1b            | P2             | `modules/email/{moss.module.json,src,ui}`, `modules/calendar/{moss.module.json,ui}`, `modules/connectors/{moss.module.json,src/lib.rs}`                                                                                                                                                                            |
| P4   | Mail actions                          | P2g, P2b, P3   | P6             | `modules/email/src/mail_actions.rs` (new), `modules/connectors/src/mail_actions.rs` (new), `modules/connectors/host/src/write.rs`                                                                                                                                                                                  |
| P5   | Mail compose                          | P4, P2g        | P6             | `modules/email/src/compose.rs` (new), `modules/connectors/src/email_writes.rs`, `modules/connectors/host/src/write.rs`                                                                                                                                                                                             |
| P6   | Calendar actions                      | P2, P3, JS-729 | P4, P5         | `modules/calendar/src`, `modules/connectors/src/calendar_writes.rs`                                                                                                                                                                                                                                                |
| P7   | End-to-end proof and app map sweep    | P4, P5, P6     | none           | `tests/e2e/` for the browser run, manifests for the map                                                                                                                                                                                                                                                            |

P1a and P1b run one after the other in one worktree and PR if the builder's session allows.

P2b, P4, P5 and P6 all touch `modules/connectors/moss.module.json`. P4 and P5 also share
`modules/connectors/host/src/write.rs`. The later PR rebases. P6 keeps to the calendar arms of
`write.rs` (lines 53-60 today). P1a, P2b and P3 also touch the Connectors manifest. P2b edits
only the Connect Google and mail-connect descriptions, so it rebases on P1a. P2, P2g and JS-731 all
touch `rust-spike/standins/src/google.rs`. P2g owns the Gmail routes, JS-731 the Calendar ones,
and P2g rebases on JS-731.

### P1a. Switch store, routes and cards

Adds the switch to the manifest, stores each person's choices, serves the settings routes, and
makes the card show the module's own title. Nothing routes differently yet.

**Manifest field** on `Tool` (`manifest.rs:221`):

```rust
/// A per-person "ask me first" switch. Present means the tool is switched.
#[serde(default, skip_serializing_if = "Option::is_none")]
pub approval_switch: Option<ApprovalSwitch>,

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApprovalSwitch {
    /// Store and route key. Several tools may share one key, and so one switch.
    pub key: String,
    /// Settings label. Tools sharing a key must declare the same label.
    pub label: String,
    /// Recipients are always chosen by Moss (new email, forward).
    #[serde(default)]
    pub open_recipients: bool,
    /// Input field whose non-empty list makes this call open-recipient (event guests).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_recipients_field: Option<String>,
}
```

Manifest validation refuses two tools that share a `key` with different labels.

**Signatures:**

```rust
// module-host/src/chat_services.rs
pub(crate) fn ask_first(&self, module: &str, access: &AccessContext, key: &str) -> Result<bool>; // missing means true

// module-host/src/services.rs
pub struct SwitchState { pub key: String, pub label: String, pub ask: bool }
pub fn ask_first_switches(&self, access: &AccessContext, module: &str) -> Result<Vec<SwitchState>>; // one per key, manifest order
pub fn set_ask_first(&self, access: &AccessContext, module: &str, key: &str, ask: bool) -> Result<()>; // refuses keys no tool declares
```

The store is the existing per-person file (seam 3), keyed by switch key in a new `ask-first`
entry so it cannot collide with the per-tool `action-policy` entry.

**Routes**, served by the shell like heartbeat (seam 10):

| Method | Path                               | Chat class               |
| ------ | ---------------------------------- | ------------------------ |
| GET    | `/api/me/ask-first/{module}`       | read                     |
| PUT    | `/api/me/ask-first/{module}/{key}` | blocked, `SelfAuthority` |
| GET    | `/api/m/{module}/ask-first`        | read                     |
| PUT    | `/api/m/{module}/ask-first/{key}`  | blocked, `SelfAuthority` |

Body of the PUT is `{"ask": bool}`. The GET returns `[{"key", "label", "ask"}]`.

**Cards.** `normalize_card` (`module-host/src/chat_tools.rs:90-103`) today hardcodes the title
"Action request" and paints `outbound` red. Change it to:

- take the module's `title`, at most 80 characters, falling back to "Action request";
- paint red only for `destructive`.

`email.sendReply` becomes `risk: "outbound"` (today `destructive`, `modules/connectors/moss.module.json:679`).
Its prepare step (`modules/connectors/src/email_writes.rs:221-230`) moves the reply body into
`content` so the preview shows the whole text. The chat wrapper
`modules/connectors/src/chat.rs:14-17` removes `title` and `content` from that card today, so it
must stop removing both, or the card falls back to "Action request" and drops the body.
`email_writes::prepare` hardcodes the title "Send this reply?" (`email_writes.rs:225`) for both
tools, so `chat::prepare` (`chat.rs:7-12`) sets "Save this draft?" for `email.draftReply` and
keeps "Send this reply?" for `email.sendReply` (spec §3.4).

The sending-tool audit `rust-spike/module-host/tests/chat_part4d_manifests.rs:116` asserts
`destructive` for every `send*` tool. Change it to accept `outbound` for sends and keep
`destructive` for external deletes.

**Draft tier fold.** `PUT /draft-policy` (`modules/email/moss.module.json:160-165`) becomes
blocked, `self_authority`.

**Hardcoded floor.** Add the two ask-first PUTs and `PUT /api/m/email/draft-policy` to the
`SelfAuthority` floor in `rust-spike/shell/app/src/route_catalog.rs:274-366`, beside
`classifier/send-without-asking` (`:306-308`). A manifest edit then cannot reopen them.

**Switches on the existing tools:**

| Tool                       | Owner today | Key            | Label           |
| -------------------------- | ----------- | -------------- | --------------- |
| `email.draftReply`         | connectors  | `save_draft`   | Save a draft    |
| `email.sendReply`          | connectors  | `send_reply`   | Send a reply    |
| `calendar.createEvent`     | calendar    | `add_event`    | Add an event    |
| `calendar.rescheduleEvent` | calendar    | `change_event` | Change an event |
| `calendar.deleteEvent`     | calendar    | `cancel_event` | Cancel an event |

**Tests** (each fails with its guard removed):

| Test                                                                     | Fails when                                 |
| ------------------------------------------------------------------------ | ------------------------------------------ |
| A key with no saved choice reads as ask                                  | missing reads as "run"                     |
| Two tools sharing a key flip together                                    | the store is keyed by tool                 |
| A manifest with one key and two labels is refused                        | the label check is missing                 |
| `set_ask_first` on an undeclared key errors                              | any key can be switched off                |
| Person A's choice does not change person B's                             | the store is not per person                |
| `PUT /api/me/ask-first/...` from chat is refused                         | the `/api/me` catalog entry is not blocked |
| `PUT /api/m/email/ask-first/...` from chat is refused                    | the `/api/m` catalog entry is not blocked  |
| `PUT /draft-policy` from chat is refused                                 | the reclass is missing                     |
| A card shows the module's title; an `outbound` card's Approve is not red | `normalize_card` is unchanged              |
| The `email.sendReply` chat card carries its title and the reply body     | `connectors/src/chat.rs` still strips them |
| The `email.draftReply` card says "Save this draft?"                      | the shared prepare step's title leaks      |

**Verify:**

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path rust-spike/module-host/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path rust-spike/shell/Cargo.toml -p moss-server > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
```

Expected `EXIT=0` for each. The module host, the shell and the agents are separate Cargo
workspaces; `moss-server` is the crate in `rust-spike/shell/app`.

**Live proof.** Scratch instance. `GET /api/me/ask-first/connectors` lists two switches, both on.
A PUT turns one off and a reload shows it off. Ask Moss in chat to turn it back on and see it
refuse.

### P1b. Switched routing, receipts and log

Routes switched tools by spec §3.2 in every place a chat tool call is decided.

**Files:** `agents/src/{approvals,gateway}.rs`, `shell/app/src/{chat_tools,chat_provenance,runner_data,app_actions}.rs`,
`module-host/src/{chat_tools,chat_services}.rs`, `modules/connectors/src/{lib,chat}.rs`,
`modules/calendar/src/chat.rs`.

**Callers that decide a tool call today**, all of which must use the new routing:

| Caller                     | Evidence                                              |
| -------------------------- | ----------------------------------------------------- |
| Agent gateway `call_tool`  | `rust-spike/agents/src/gateway.rs:267`                |
| Turn resolution with taint | `rust-spike/shell/app/src/chat_provenance.rs:310-345` |
| Runner dispatch            | `rust-spike/shell/app/src/runner_data.rs:936-952`     |

**Signatures:**

```rust
// agents/src/approvals.rs
pub enum SwitchedDecision { Card, Run }
pub fn route_switched(ask_first: bool, open_recipients: bool, tainted: bool) -> SwitchedDecision;

// module-host/src/chat_tools.rs
pub enum ChatApproval { Card(Option<String>), SwitchOff }
```

- `route_switched` is rows 2-4 of the spec §3.2 table and ignores YOLO. `route()` is unchanged
  for tools without `approval_switch`.
- Row 1 (no working connection) stays in the modules. Email already refuses before its card,
  because its prepare step checks the account (`modules/connectors/src/email_writes.rs:55-75`).
  Calendar refuses only after approval (`modules/connectors/src/calendar_writes.rs:35-43`), so
  P1b adds the same check to the Calendar prepare step (`modules/calendar/src/chat.rs:6`). A grep
  of `rust-spike/shell/app/src` finds no map from a tool to its connection, so the shell does
  not try.
- `ChatApproval::Card` carries `Option<String>` because tools without `approvalVersion` approve
  with no version today (`module-host/src/chat_tools.rs:287-294`).
- The switched tool's key, `open_recipients` and `open_recipients_field` travel on the tool
  definition and the resolved call (`ResolvedToolCall`, `chat_provenance.rs:334`).
- `open_recipients` for a call is true when the flag is set, or when the named input field holds a
  non-empty list.
- Taint lives in the shell, so the shell decides. Module-host stays fail-closed for
  `approval_version`, `destructive` and `outbound` tools (`chat_tools.rs:312-324`), and
  `chat_tool_rule` (`chat_tools.rs:14-31`) also returns `Card` for any tool with
  `approval_switch`. Today `calendar.createEvent`, `calendar.rescheduleEvent` and
  `email.draftReply` are plain writes that run unasked (`RunUnlessPolicy`). It runs one
  without a card only when handed `ChatApproval::SwitchOff`, and then it re-reads the switch
  itself and mints the version from the same prepare step that builds the card. The model never
  supplies the version.
- A switched tool that runs without a card emits the done receipt. Today only plain writes do
  (`runner_data.rs:992`, set built at `:1665-1669`).
- The receipt is built from the reply's `changed` rows (`shell/app/src/chat_completed.rs:5-12`).
  Today only `email.draftReply` (`modules/connectors/src/lib.rs:135-141`) and
  `calendar.createEvent` (`modules/calendar/src/chat.rs:69-82`) return them. Add `changed` rows
  to `email.sendReply`, `calendar.rescheduleEvent` and `calendar.deleteEvent`.
- Each switched run writes one row to the action log: `approval_mode` `auto` when the switch was
  off, `confirmed` or `rejected` after a card. No message text.

**Tests** (each fails with its guard removed):

| Test                                                                                                                                                                                                 | Fails when                                      |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- |
| A switched tool with the switch on gets a card under YOLO, in all three callers                                                                                                                      | one caller still uses `route()`                 |
| `calendar.createEvent` with no saved choice gets a card in chat                                                                                                                                      | `chat_tool_rule` still runs switched writes     |
| `email.sendReply` with the switch off runs without a card and shows a done receipt                                                                                                                   | the outbound floor still applies, or no receipt |
| An open-recipient tool, switch off, tainted chat, gets a card                                                                                                                                        | row 3 is missing                                |
| A fixture tool with `open_recipients_field: "guests"`, switch off, tainted chat, gets a card when `guests` is non-empty and runs when it is empty (real `calendar.createEvent` gains `guests` in P6) | `open_recipients_field` is ignored              |
| Module-host refuses `SwitchOff` when the stored switch is on                                                                                                                                         | module-host trusts the shell blindly            |
| A switch-off exact-text run ignores a version in the tool input                                                                                                                                      | the version comes from the model                |
| A tool without `approvalSwitch` routes exactly as before (today's case table)                                                                                                                        | the lift leaks to unswitched tools              |
| A switched run writes one action-log row with the right mode                                                                                                                                         | the writer is missing                           |
| `email.sendReply`, `calendar.rescheduleEvent` and `calendar.deleteEvent` replies carry `changed` rows                                                                                                | no receipt can be built for them                |
| A switched tool with no connection refuses before any card, switch on or off                                                                                                                         | Calendar prepare skips the connection check     |

**Verify:**

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path rust-spike/agents/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path rust-spike/module-host/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path rust-spike/shell/Cargo.toml -p moss-server > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/calendar/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
```

Expected `EXIT=0`.

**Live proof.** Scratch instance with the stand-ins. Turn "Send a reply" off, ask Moss to reply,
see the done receipt and one message in the stand-in SMTP record. Turn it on with YOLO on and see
a card. Read a stand-in message (outside content), turn "Add an event" off, ask for an event with
a guest, and see a card.

### Kill gate after P1b

**Owner:** the Moss coordinator, reporting to Ben.

The line stops, and the plan is redrawn, if either of these is seen on the P1b scratch run:

- Turning a switch off makes any tool without `approvalSwitch` run without a card where it carded
  before.
- A switched send runs without a card while its switch is on, under any mix of YOLO and outside
  content.

Either means the lift cannot be kept narrow in today's routing, and the narrow lift is the whole
safety case.

### P2. Stand-ins learn the new actions

The Google stand-in is the primary one. Gmail and Calendar actions are both proved against it.

| Stand-in         | Adds                                                                                                                                                                                                                                                                                                                 | State                                             |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- |
| Google, Gmail    | `POST messages/{id}/modify` and `messages/batchModify` (add and remove label ids, seen by the next list and get), `POST messages/{id}/trash` (adds `TRASH`, removes `INBOX`), `GET` and `POST labels`, the thread id recorded per send. `messages/{id}` DELETE and `batchDelete` answer 403, so a test sees any call | New, built in P2g                                 |
| Google, Calendar | Event `attendees` with `responseStatus`, the `sendUpdates` query value recorded per write, `events/{id}` PATCH of the caller's own response                                                                                                                                                                          | Built by JS-731 (PR 4816, on hold)                |
| IMAP             | `UID MOVE`, `UID COPY`, `LIST` with special-use marks (`\All`, `\Trash`, `\Sent`, `\Drafts`), `\Seen` flag changes visible to the next fetch                                                                                                                                                                         | Built by JS-731. Kept for generic IMAP and JS-727 |
| SMTP             | A record of each message's envelope recipients, for tests to read                                                                                                                                                                                                                                                    | Built by JS-731. Kept for generic IMAP            |

JS-731 lands its rows as built. The Gmail row is its own part, P2g, with its own task, because
JS-731's PR 4816 is on hold. It has no task key yet. The coordinator opens one before P4 starts. P4 and P5 need P2g; P6 needs P2.

**Tests:** one per row above in `rust-spike/standins/tests/{imap,smtp,google}.rs`. Each fails if
the command or field is dropped. P2g's Gmail row adds:

| Test                                                                | Fails when                       |
| ------------------------------------------------------------------- | -------------------------------- |
| `modify` removing `INBOX` drops the message from an `INBOX` list    | label changes are not stored     |
| `trash` puts the message under `TRASH` and it stays readable        | trash removes the message        |
| `labels.create` then `labels.list` returns the new label with an id | labels are not stored            |
| `batchModify` with three ids changes all three in one request       | the batch route is missing       |
| A permanent delete is refused and recorded                          | the stand-in silently accepts it |
| A send's recorded thread id matches the one sent                    | the thread id is dropped         |

**Verify:**

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path rust-spike/standins/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
```

Expected `EXIT=0`.

**Live proof.** Start `fake-google` (and `fake-mail` for JS-731's rows), then drive each new
route once by hand (curl for `modify`, `trash`, `labels` and an event with attendees, an IMAP
client for `UID MOVE`) and record the replies.

### P2b. Gmail connects through the Google app

Makes the Google app the Gmail connection and takes the Gmail app password out of onboarding.
Generic IMAP presets stay.

- Connect Google always asks for `SCOPES` (`gmail.modify` and `calendar`). Remove the
  calendar-only branch that fires while a Gmail app password is active (seam 22). The grant gets
  email on when Google grants a Gmail scope.
- Refuse new `imap-gmail` connects on the server, not only on the screen (seam 23). Remove it
  from `PROVIDERS` (`modules/connectors/src/imap.rs:8-14`) and from the Connect screen. Keep its
  server preset (`host/src/imap.rs:16`) and password cleanup (`src/imap.rs:49`) so stored
  accounts still sync.
- Remove `disable_google_duplicate_email_grant` (called at `host/src/imap.rs:173-176`, defined
  at `:192`). Today an `imap-gmail` connect switches the Google account's email grant off, which
  would break row 1 for every Gmail tool. Also remove its consumer loop over
  `disabledGoogleEmailIds` (`modules/connectors/src/imap.rs:84-91`) and the matching test fixture
  (`modules/connectors/src/tests/routes.rs:200`).
- Existing Gmail app-password accounts follow spec Q8. They keep syncing until Google with Gmail
  connects. Then the Google connect sets the app-password account's status to `revoked`, and only
  after Google has granted `gmail.modify`. A failed or calendar-only connect leaves it syncing. IMAP
  sync and IDLE already skip revoked accounts (`host/src/imap_sync.rs:136`, `:149`, `:175`,
  `:202`; `app.list_connected_imap_accounts()` in
  `packages/connectors/sql/0332_connector_imap_gmail.sql`, read at `host/src/imap_idle.rs:151-165`).
  JS-727's Delete then removes it. If JS-727 has not merged, P2b stops the sync and leaves Delete
  to JS-727. Mail the app password already stored may show again once Google syncs the same
  messages. The builder checks. If it does, the builder reports it and the coordinator
  chooses whether the old copies are hidden, deleted or left alone.
- The walkthrough text (seam 25) tells the person to turn on both APIs and to publish the app,
  and links to the setup JS-740 ships. Until JS-740 lands, P2b changes only the Gmail API line,
  which today says to skip it when an app password is in use.
- Moss's advice for a missing Gmail connection points to Connect Google, not the app password.

**Tests:**

| Test                                                                                       | Fails when                                            |
| ------------------------------------------------------------------------------------------ | ----------------------------------------------------- |
| With an active `imap-gmail` account, Connect Google asks for `gmail.modify` and `calendar` | the calendar-only branch is still there               |
| After that connect, the grant has email on and the app-password account no longer syncs    | both sources sync, so every message shows twice       |
| A Google connect that fails or skips Gmail leaves the app-password account syncing         | the person is left with no mail                       |
| The Connect screen lists no Gmail app-password preset and still lists Fastmail and iCloud  | the preset list is unchanged, or generic IMAP is gone |
| An existing `imap-gmail` account still loads and syncs before Google connects              | dropping the preset broke stored accounts             |
| A direct `imap-gmail` connect request is refused by the server                             | only the screen hides the preset                      |
| No connect path turns the Google email grant off                                           | the duplicate-grant switch is still wired             |

**Verify:** each must print `EXIT=0`.

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/host/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/ui/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
```

**Live proof.** Scratch instance with `fake-google` and `fake-mail`. Connect a stand-in Gmail app
password, then Connect Google. See one mail source, Calendar on, and the app-password account
offered for Delete. Screenshot the Connect screen without the Gmail preset.

### P3. Switches on the settings screens

Builds spec §4 option A. If Ben picks option C before P3 starts, this part is redrawn.

- Move `email.draftReply` and `email.sendReply` from Connectors to Email, with the `changed` rows
  P1b gave them. Email's guest calls
  Connectors' public API, as Calendar does (seam 19). Email mirrors Calendar's manifest
  (`modules/calendar/moss.module.json:29-33`, `:845-848`): `"optionalRequires": { "connectors": ">=0.5.0, <1.0.0" }`
  and an `api` capability for `connectors`. A hard `requires` would loop, because Connectors
  already requires Email (`modules/connectors/moss.module.json:309-312`).
- Saved switch choices for the two moved tools are copied once from Connectors' store to Email's.
- Email settings: new "Ask me first" section after Replies, listing the switches its manifest
  declares, in spec §4 order. At P3 that is two; P4 and P5 add the rest by declaring them.
  Remove "Let your assistant draft email replies without asking". A stored `trusted_auto` draft
  tier is migrated once to the "Save a draft" switch off.
- Calendar settings: new "Ask me first" section, listing its declared switches (three at P3).
- Both screens read and write through `/api/m/{module}/ask-first`.

**Tests:**

| Test                                                                            | Fails when                                    |
| ------------------------------------------------------------------------------- | --------------------------------------------- |
| Settings section lists every declared switch once, all on by default            | the GET falls back to "off" or lists per tool |
| Toggling a switch saves and survives reload                                     | the PUT is not wired                          |
| A failed save shows the error and the switch returns                            | the UI keeps the unsaved state                |
| A stored `trusted_auto` tier becomes "Save a draft" off, once                   | the fold is missing or runs twice             |
| `email.sendReply` still sends after the move, from the Email module             | the public API call is miswired               |
| A "Send a reply" switch turned off before the move is still off after it        | the saved choice is left behind in Connectors |
| A browser test at desktop and phone width finds the section from the header cog | the section is unreachable                    |

Run the invented-class audit from the `design-system` skill on both modules' UI folders. It must
print nothing new.

**Verify:** each must print `EXIT=0`.

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/email/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/email/ui/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/calendar/ui/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
```

**Live proof.** Scratch instance with `fake-google`. Open Email from its header cog, turn "Send a
reply" off, reload, and see it stay off. Ask Moss to reply to a stand-in Gmail message and see a
done receipt. Screenshot desktop and phone width.

### P4. Mail actions

Tools, all in Email, each with `approvalSwitch`. Each runs on the Gmail API through Connectors'
public API (spec §5). New `write.rs` arms sit beside the Gmail send and draft arms.

| Tool             | Risk        | Key (= label)       | Gmail API                                                                                                        |
| ---------------- | ----------- | ------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `email.markRead` | write       | Mark read or unread | `messages.batchModify`, remove or add `UNREAD`                                                                   |
| `email.archive`  | write       | Archive             | `messages.batchModify`, remove `INBOX`                                                                           |
| `email.label`    | write       | Label or move       | `labels.list` to find the id; `labels.create` if new, and the card says "New label"; then `messages.batchModify` |
| `email.trash`    | destructive | Delete              | `messages.trash`, one call per id                                                                                |

- Keys: `mark_read`, `archive`, `label`, `trash`.
- Each takes message ids from the visible list. Several ids give one batch card.
- Each returns `changed` rows for the done receipt.
- Row 1 (spec §3.2) is an active `google` account with the email grant on (seam 24). A generic
  IMAP account or a Gmail app password gets a plain refusal before any card, pointing to Connect
  Google.
- `gmail.getLiveMessage` already reads one message over the Gmail API. No new read tool.

**Tests:**

| Test                                                                       | Fails when                                              |
| -------------------------------------------------------------------------- | ------------------------------------------------------- |
| Delete calls `trash` and the message stays readable under `TRASH`          | delete calls `messages.delete` or `batchDelete`         |
| Archive removes `INBOX` and leaves every other label                       | archive drops other labels or trashes                   |
| Label matches the label id from `labels.list`, not the name                | the name is sent as an id                               |
| A batch of three gives one card with three rows and one `batchModify`      | the batch is split                                      |
| Label with a new name creates it only after approval and shows "New label" | the card hides the creation, or it runs before the card |
| A generic IMAP account is refused before any card with a plain reason      | the tool sends Gmail calls for a non-Google account     |
| A Google account with the email grant off is refused before any card       | the grant check is missing                              |

**Verify:** each must print `EXIT=0`.

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/email/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/host/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
```

**Live proof.** Scratch instance with `fake-google`. Ask Moss to archive one message and delete
another. See an archive card and a red Move to Trash card, approve both, and read the stand-in's
labels.

### P5. Mail compose

| Tool             | Risk     | Key          | Label            | Open recipients         |
| ---------------- | -------- | ------------ | ---------------- | ----------------------- |
| `email.sendNew`  | outbound | `send_new`   | Send a new email | true                    |
| `email.replyAll` | outbound | `send_reply` | Send a reply     | false                   |
| `email.forward`  | outbound | `forward`    | Forward          | true                    |
| `email.draftNew` | write    | `save_draft` | Save a draft     | false (nothing is sent) |

- All are exact-text tools (`approvalVersion: true`). The card shows the whole text.
- All send through the Gmail API path at `write.rs:196-216` (`messages.send`, `drafts.create`).
  Replies keep the thread id and set `In-Reply-To` and `References`.
- Reply all reads To and Cc from the saved message, minus the person's own address. The address
  comes from the Google account (`users/me/profile`).
- Forward reads the original with `messages.get` `format=raw` and attaches it as
  `message/rfc822`.
- No Sent append on this path. Record in the rulings ledger whether the stand-in run and Google's
  documentation settle the Sent copy. Today the documentation is silent.
- Row 1 as in P4 for the four new tools. They refuse generic IMAP and Gmail app-password
  accounts.
- `email.sendReply` and `email.draftReply` keep their IMAP and SMTP path for any active IMAP
  account (`email_writes.rs:75-79`), including a stored Gmail app password until Google takes
  over mail (spec Q8). Their row 1 is unchanged.

**Tests:**

| Test                                                                                       | Fails when                                |
| ------------------------------------------------------------------------------------------ | ----------------------------------------- |
| Forward with the switch off, in a chat holding outside content, still cards                | row 3 is missing for compose tools        |
| The sent text equals the card text byte for byte                                           | the model can change text after approval  |
| Reply all never includes the person's own address                                          | the self filter is missing                |
| The To and Cc headers in the stand-in's recorded raw message equal the card's, with no Bcc | Bcc or extra recipients slip in           |
| A reply carries the original's thread id at the stand-in                                   | the thread id is dropped                  |
| Forward's raw message holds the original as `message/rfc822`                               | the original is pasted as text or dropped |
| A generic IMAP account is refused by the new tools before any card                         | they fall through to SMTP                 |

**Verify:** each must print `EXIT=0`.

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/email/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/host/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
```

**Live proof.** Scratch instance with `fake-google`. Read a stand-in message, then ask Moss to
forward it. See a card even with "Forward" off, approve it, and match the stand-in's recorded raw
message to the card.

### P6. Calendar actions

| Tool                       | Risk        | Label              | Open recipients                   |
| -------------------------- | ----------- | ------------------ | --------------------------------- |
| `calendar.createEvent`     | write       | Add an event       | `open_recipients_field: "guests"` |
| `calendar.rescheduleEvent` | write       | Change an event    | false                             |
| `calendar.deleteEvent`     | destructive | Cancel an event    | false                             |
| `calendar.respondInvite`   | write       | Reply to an invite | false                             |
| `calendar.findFreeTime`    | read        | none               | none                              |

- `createEvent` takes title, start, end, where, notes and guests. Today's focus-block behaviour
  stays as the default when only a length is given.
- Lift the guest refusal (`calendar_writes.rs:612-619`) for switched tools only. Writes with guests
  send `sendUpdates=all`.
- Cancel sends `sendUpdates=all` when the event has guests. Today delete has no guest guard and
  sends no updates (`calendar_writes.rs:510-566`).
- `respondInvite` uses key `reply_invite`.
- Calendar's scheduled time blocks are not governed by these switches (spec Q5).

**Tests:**

| Test                                                           | Fails when                              |
| -------------------------------------------------------------- | --------------------------------------- |
| An event with guests records `sendUpdates=all` at the stand-in | guests are not told                     |
| Cancel with guests shows a red card listing who is told        | danger or rows are missing              |
| Respond to an invite changes only the person's own response    | the whole attendee list is rewritten    |
| A scheduled time-block write ignores the switches              | switches leak into briefings automation |

**Verify:** each must print `EXIT=0`.

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/calendar/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/src/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path modules/connectors/host/Cargo.toml > "$LOG" 2>&1; echo "EXIT=$?"
```

**Live proof.** Scratch instance with `fake-google`. Ask Moss to add an event with a guest, move it, then cancel
it. See three cards, the last one red, and read `sendUpdates=all` in the stand-in's record.

### P7. End-to-end proof and app map sweep

- One browser test on a scratch instance with `fake-google`. It switches "Send a reply" off and
  "Delete" on, then asks Moss in chat to reply to one Gmail message and delete another. It expects
  a done receipt for the reply and a red card for the delete, then approves the card.
- The same run opens Connect and finds no Gmail app-password preset, with generic IMAP still
  offered.
- Run the app map sweep and fix any gap in the same PR:

```bash
flock "$MOSS_BUILD_LOCK" cargo test -j 8 --manifest-path rust-spike/module-host/Cargo.toml --test boundaries > "$LOG" 2>&1; echo "EXIT=$?"
```

Expected `EXIT=0`. It checks manifest map fields (`rust-spike/module-host/tests/boundaries.rs:356`).

- Then compare every tool, setting and feature in section 5 with the three manifests by hand.

## 5. App map

Each part updates the map in its own PR. A stale entry is a blocker.

| Part | Manifest change                                                                                                                                                                                                                                                                                                                                |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P1a  | Connectors and Calendar `tools` gain `approvalSwitch`. Email `routes`: `/draft-policy` PUT becomes blocked                                                                                                                                                                                                                                     |
| P3   | Email `settings` description names "Ask me first"; Calendar's too. Email `features` gains `email.ask-first` with errors `ask-first-save-failed`. Email gains `optionalRequires` connectors and an `api` capability. Tools move from Connectors to Email                                                                                        |
| P2b  | Connectors `settings` description (`moss.module.json:366`) drops the app-password preset and the calendar-only rule, and says Connect Google gives Gmail and Calendar. Its remediation for missing mail points to Connect Google. Check the core Connections entry (`packages/shared/src/app-map-core.ts:441`); it names no Gmail preset today |
| P4   | Email `tools` and `features` (`email.mail-actions`) with errors `mail-label-missing`, `mail-connection-missing` and a remediation pointing to Connect Google                                                                                                                                                                                   |
| P5   | Email `tools` and `features` (`email.compose`) with error `mail-send-failed`                                                                                                                                                                                                                                                                   |
| P6   | Calendar `tools` and `features` (`calendar.event-actions`) with error `calendar-guest-update-failed`                                                                                                                                                                                                                                           |

## 6. Rulings ledger

Facts found while writing the spec and plan. Keep it when parts change.

| Fact                                                                                                                                                                                                                                                         | Evidence                                                                                      |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------- |
| "Ask" is not the default for write tools today. They run unless a policy says ask                                                                                                                                                                            | `module-host/src/chat_tools.rs:26`                                                            |
| Destructive and outbound tools can never run without a card today                                                                                                                                                                                            | `agents/src/approvals.rs:97`, `:132`                                                          |
| A write route Moss calls as an app action runs without a card in an untainted chat                                                                                                                                                                           | `shell/app/src/app_actions.rs:166-175`                                                        |
| Moss can change Email's draft tier from chat today                                                                                                                                                                                                           | `modules/email/moss.module.json:161`                                                          |
| Module settings can reach only their own module's routes                                                                                                                                                                                                     | `module-ui/web/host-bridge.mjs:82-84`                                                         |
| The per-person policy writer has no production caller                                                                                                                                                                                                        | `module-host/src/services.rs:306`                                                             |
| The tool manifest rejects unknown keys, so `approvalSwitch` needs the struct change first                                                                                                                                                                    | `module-host/src/manifest.rs:219-231`                                                         |
| The action log exists with owner-only access but has no Rust production writer                                                                                                                                                                               | `shell/app/src/chat_diagnostics.rs:378`, `:793`                                               |
| The IMAP stand-in has no `MOVE` or `COPY`; the Google stand-in has no attendees                                                                                                                                                                              | `rust-spike/standins/src/{imap,google}.rs`                                                    |
| Gmail treats `\Deleted` plus expunge as archive, so delete must move to Trash                                                                                                                                                                                | Gmail IMAP behaviour, not verified live                                                       |
| Email cannot hard-require Connectors, because Connectors already requires Email                                                                                                                                                                              | `modules/connectors/moss.module.json:309-312`, `rust-spike/module-host/src/bundle.rs:299-318` |
| Cards always say "Action request" and paint `outbound` red today                                                                                                                                                                                             | `module-host/src/chat_tools.rs:90-103`                                                        |
| `email.sendReply` is declared `destructive`, not `outbound`                                                                                                                                                                                                  | `modules/connectors/moss.module.json:679`                                                     |
| Deleting an event has no guest guard; only moving one refuses guests                                                                                                                                                                                         | `modules/connectors/src/calendar_writes.rs:510-566`, `:612-619`                               |
| A cross-module `api` call runs with no approval check, so approval must sit on the chat tool                                                                                                                                                                 | `module-host/src/services.rs:415-451`                                                         |
| Done receipts appear only for plain writes today                                                                                                                                                                                                             | `shell/app/src/runner_data.rs:992`, `:1665-1669`                                              |
| Round 1 review (Gemini 4 Neon): 4 blockers, 4 majors, 3 minors, all accepted and fixed                                                                                                                                                                       | this PR                                                                                       |
| The Connectors chat wrapper strips `title` and `content` from the reply card                                                                                                                                                                                 | `modules/connectors/src/chat.rs:14-17`                                                        |
| Tools without `approvalVersion` approve with no version                                                                                                                                                                                                      | `module-host/src/chat_tools.rs:287-294`                                                       |
| Only `email.draftReply` and `calendar.createEvent` return `changed` rows today                                                                                                                                                                               | `modules/connectors/src/lib.rs:135-141`, `modules/calendar/src/chat.rs:69-82`                 |
| The shell has no seam mapping a tool to its connection, so "no connection" stays in the module                                                                                                                                                               | grep of `rust-spike/shell/app/src`                                                            |
| There is no root `Cargo.toml`; the module host, agents and shell are separate workspaces                                                                                                                                                                     | `rust-spike/{module-host,agents}/Cargo.toml` (`[workspace]`), `rust-spike/shell/Cargo.toml`   |
| Calendar's prepare step does not check the connection; only the run step does                                                                                                                                                                                | `modules/calendar/src/chat.rs:6-25`, `modules/connectors/src/calendar_writes.rs:35-43`        |
| `calendar.createEvent`, `calendar.rescheduleEvent` and `email.draftReply` are plain writes that run unasked                                                                                                                                                  | `module-host/src/chat_tools.rs:24-27`                                                         |
| Round 2 review (Gemini 4 Neon): 0 blockers, 5 majors, 3 minors, all accepted and fixed                                                                                                                                                                       | this PR                                                                                       |
| Round 2 fixes were checked by the advisor, not by a third review round; the reviewer's single-workspace path was wrong and corrected                                                                                                                         | this PR                                                                                       |
| Round 3 review (Gemini 4 Neon) on 2092353 and b43144a: 0 blockers, 1 major, 3 minors, all accepted and fixed                                                                                                                                                 | this PR                                                                                       |
| `email_writes::prepare` titles both reply tools "Send this reply?"                                                                                                                                                                                           | `modules/connectors/src/email_writes.rs:225`                                                  |
| The sending-tool audit requires `destructive` for every send                                                                                                                                                                                                 | `rust-spike/module-host/tests/chat_part4d_manifests.rs:116`                                   |
| Ben's ruling 2026-12-20: a Google app published to Production (unverified) has no 7-day token expiry and needs no verification, so Gmail runs on the Gmail API                                                                                               | spec §2.4                                                                                     |
| Every Gmail call P4 and P5 make accepts `gmail.modify`; `messages.delete` and `batchDelete` need `https://mail.google.com/`                                                                                                                                  | Gmail API reference, checked 2026-12-20                                                       |
| Google's Gmail reference does not say whether an API-sent message is filed in Sent                                                                                                                                                                           | `users.messages.send` reference and sending guide, checked 2026-12-20                         |
| Connect Google asks for Calendar only while a Gmail app password is active                                                                                                                                                                                   | `modules/connectors/host/src/google.rs:295-300`, `:488-492`                                   |
| The Google stand-in has Gmail send, drafts, list, get and history, but no modify, trash or labels                                                                                                                                                            | `rust-spike/standins/src/google.rs:122-136`                                                   |
| JS-729's walkthrough points at Google's Personal app page, not at publishing to Production                                                                                                                                                                   | `modules/connectors/src/google.rs:9`                                                          |
| P5 sends new mail, replies all and forwards via Gmail `messages.send` with no Sent append; neither the stand-in run nor Google's Gmail reference settles whether Gmail files API-sent mail in Sent (remains open for the first live send on a spare account) | `modules/connectors/src/email_writes.rs`, `modules/connectors/host/src/write.rs`              |
