# Daily work in Moss with the Herdr window closed (Stage 2A-1)

- **Status:** Draft. Ben approved starting the build on 2026-12-22. Accepting JS-764 accepts this spec.
- **Task:** JS-764
- **Date:** 2026-12-22
- **Repo:** `~/Jarv1s`, read at `a9501fc4a`
- **Implements:** Phase B1 of `docs/superpowers/plans/2026-12-21-moss-daily-work-cutover-plan.md` (§3.1, Gate B1)
- **Builds on:** `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design.md`,
  `docs/superpowers/specs/2026-12-18-moss-harness-stage1-spec.md`

| Mark                    | Meaning                                                                              |
| ----------------------- | ------------------------------------------------------------------------------------ |
| **read in code**        | Read in `~/Jarv1s` on 2026-12-22                                                     |
| **stated**              | Read in the external `shepherdr-fork` service, 3.1.2. Not run with the window closed |
| **searched, not found** | Absent from `rust-spike/` on 2026-12-22                                              |
| **assumed**             | Expected and unproven                                                                |
| **proposed**            | New work in this spec                                                                |

Everything under §4 to §7 is **proposed** unless marked otherwise.

---

## 1. Goal and scope

Ben runs a normal day from Moss while the Herdr desktop window stays closed. Herdr's core and its
local service keep running underneath.

| In scope                                                               | Out of scope                                                       |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------ |
| Step B0, the headless probe                                            | Deleting a task or an artifact (Phase B2)                          |
| New task, send back, comment, hold, reorder, edit, stop, resume, close | Approved devices and the Look only level (Phase B2)                |
| Live updates in under 2 seconds                                        | Main Moss dispatching to agents by itself (Phase C)                |
| Artifact and proof viewer                                              | Suggested tasks (JS-743, built early in Phase A)                   |
| Answering an agent's question or permission request                    | Schedules tab, terminals, tabs, forks, creating or removing spaces |

## 2. Rulings applied (Ben, 2026-12-22)

| Ruling                                                                                                                                                    | Effect here                                                                                                                   |
| --------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Open question O1, as recommended: any signed-in session of the linked account may approve an agent's permission request in B1, and B2 follows right after | Phase 5 ships **Approve**                                                                                                     |
| Start building                                                                                                                                            | Phase 0 can start once this spec is accepted                                                                                  |
| Deletes and sends ask by default, also under YOLO or "never ask on this service again". Users can turn that asking off in settings                        | B1 ships no delete and no tool that sends outside Moss, so it adds no such card. The rule binds Phase C and custom connectors |
| A trusted coordinator passing on a planted instruction with no card is an accepted risk                                                                   | Nothing to build. The risk begins in Phase C                                                                                  |
| Suggested tasks and one voice are built early                                                                                                             | JS-743 lands before or beside this work. Its **Add** button moves to `task_add` in Phase 3                                    |

A message to a coordinator counts as coordination and not as a send (cutover plan §9). This spec
applies the same reading to comments and answers to Ben's own agents (**proposed**).

## 3. What exists today

| Piece         | Today                                                                                                            | Gap                                                                                                                                                     |
| ------------- | ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Backend seam  | `SEAM_VERSION = 1` with 7 methods, in `rust-spike/agent-backend/src/lib.rs` (**read in code**)                   | No task changes, stop, answers, or artifact reads                                                                                                       |
| Action client | `rust-spike/agent-backend/src/herdr/actions.rs` posts to `/api/action` with no timeout (**read in code**)        | A lost reply and a failed connection both read as `Down`. A `{ok:false}` reply with no `error` text reads as success. The whole reply is held in memory |
| Change feed   | A broadcast channel of 256 inside the server (**read in code**)                                                  | No event stream route to the browser (**searched, not found**). The drawer polls                                                                        |
| Artifacts     | The overview lists id, title, space, time, author (**read in code**)                                             | No version and no machine, and both are needed to open one (**stated**)                                                                                 |
| Agents pages  | Space page with Tasks, Chats, and Artifacts tabs, Accept on Ready tasks (**read in code**)                       | No other task controls and no artifact page                                                                                                             |
| Access        | `require_linked_owner` refuses other accounts, in `rust-spike/shell/app/src/agents_routes.rs` (**read in code**) | Any signed-in session of the linked account can write until Phase B2                                                                                    |

### 3.1 Service actions B1 uses

All rows are **stated** until Step B0 proves them. All but **Pending requests** and **Open an
artifact** go to `POST /api/action`.

| Moss control         | Service call                                        | Detail that shapes the build                                                                                                |
| -------------------- | --------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| New task             | `task-add`                                          | Adds a To do task and starts no agent. Title up to 300 characters, brief up to 4,000                                        |
| Read a task          | `task-show`                                         | Returns the brief, state, hold, and notes                                                                                   |
| Send back            | `task-reject`                                       | Ready tasks only. The coordinator gets up to 4,000 characters                                                               |
| Comment              | `task-comment`                                      | Ready tasks only, and fails when no coordinator is running. The coordinator gets up to 4,000 characters                     |
| Edit                 | `task-edit`                                         | Replaces the brief, up to 4,000 characters                                                                                  |
| Note                 | `task-note`                                         | Any task. Cut at 1,000 characters with no warning, and line breaks are lost                                                 |
| Hold, release        | `task-hold`                                         | `on: false` releases                                                                                                        |
| Reorder              | `task-move`                                         | To do tasks only                                                                                                            |
| Close, resume        | `close`, `task-resume`                              | Take a chat key, not a task key. `<task id>/worker` works for a task with no agent. `close` can fail inside a success reply |
| Proof                | `evidence`                                          | Read only                                                                                                                   |
| Message              | `send`                                              | Starts a coordinator that isn't running. Waits in the service's memory while the agent is asking                            |
| Stop                 | `stop`                                              | Interrupts the agent. Reports failure as `ok:false` with no reason                                                          |
| Answer               | `answer`                                            | Permission cards offer allow or deny. This route has no "always allow"                                                      |
| Pending requests     | `needs` in the service's snapshot                   | The Rust snapshot reader ignores this list today (**read in code**, `rust-spike/agent-backend/src/herdr/snapshot.rs`)       |
| Autopilot            | `mode`                                              | Refuses a space on another machine                                                                                          |
| Reply to an artifact | `artifact-say`                                      | Goes to the agent that keeps the artifact                                                                                   |
| Open an artifact     | `GET /api/artifacts/{id}/recipe` and `/file/{path}` | A plain read, not an action. Needs the version (`v` in the snapshot), and the `machine` when it is remote                   |

**Permission requests need a watched chat (stated).** An agent's permission request becomes a card
only while its chat is being shown, by the window or by a connected client such as Moss. Otherwise the
request waits at the agent's terminal, and Moss can't answer it. This covers Claude agents only. Moss
watches at most 40 chats, and rotates through them when there are more (**read in code**,
`rust-spike/agent-backend/src/herdr/mod.rs`). An agent's own questions become cards either way.

The copy of a comment or send-back text kept on the task is also cut at 1,000 characters, label
included (**stated**).

A permission or plan card also closes for good when its chat goes unwatched for about 15 seconds. The
request then stays at the terminal (**stated**).

The service also reaches the window for tab actions, forks, and changes to window-made spaces. B1
calls none of them.

---

## 4. Step B0: the headless probe

B0 is Phase 0. It runs alone and decides what the later phases may include.

### 4.1 Command

```bash
cargo run --manifest-path rust-spike/agent-backend/Cargo.toml --bin moss-herdr-probe -- \
  headless --space <scratch-space-id> --accept-task <ref> --reject-task <ref> --resume-task <ref> \
  --artifact <scratch-artifact-id> --linked-windows-closed --json > headless.json 2> headless.log; echo "EXIT=$?"
```

| Exit | Meaning                                                                                     |
| ---- | ------------------------------------------------------------------------------------------- |
| `0`  | The window was closed throughout and every case passed, apart from cases Ben dropped (§4.6) |
| `1`  | At least one case failed                                                                    |
| `2`  | The probe refused to run: window open, bad scope, or service not doing its jobs             |

`headless` is a new subcommand in `rust-spike/agent-backend/src/bin/moss-herdr-probe.rs`.

### 4.2 Preconditions the probe checks

- **Scope:** `--space` is required. The probe refuses any task, chat, or artifact outside that space.
- **Window closed:** The probe runs `herdr-app status` on the service's machine before the first case
  and after the last. It never closes the window itself. That this command fails when the window is
  closed is **assumed**, so the builder proves it with the window open and then closed.
- **Linked machines:** That command sees one machine only. The operator closes the window on every
  linked machine and passes `--linked-windows-closed`. The report records it as the operator's word.
  The probe refuses to run without the flag when the service has a linked machine.
- **Service doing the work:** `GET /api/health` must report `jobs: true` (**stated**). Otherwise the
  window would be the one starting queued tasks.
- **Setup by the operator:** a scratch space, two finished scratch tasks, a third finished one whose
  agent has ended, one published scratch artifact with an image, and a low-cost model for the scratch coordinator.

### 4.3 Cases

Each case reads the result back through a second call. The service's own "ok" never counts as proof.

| Case                        | Steps                                                                              | Read back                                            |
| --------------------------- | ---------------------------------------------------------------------------------- | ---------------------------------------------------- |
| New task                    | `task-add`                                                                         | `task-show` returns the title and brief              |
| Edit, note                  | Each once on the new task                                                          | `task-show` shows each text                          |
| Hold and release            | `task-hold` on, then off                                                           | `task-show` hold flag changes twice                  |
| Reorder                     | Add a second task, `task-move` it to first                                         | Order in the space's task list                       |
| Start a stopped coordinator | `send` while the scratch coordinator is not running                                | Coordinator is live and the message is in its chat   |
| A task starts and works     | Ask the coordinator to start the new task                                          | Task reaches Working                                 |
| Held message                | `send` with `hold` while the agent works                                           | Message appears after the turn ends                  |
| Stop                        | `stop` while the agent works                                                       | Agent is no longer working                           |
| Answer a question           | Ask the coordinator to ask a two-choice question, then `answer`                    | Question clears and the chat shows the choice        |
| Answer a permission request | Watch the chat for 15 seconds, trigger a harmless permission request, then deny it | The command did not run                              |
| Comment                     | `task-comment` on the second finished task, coordinator running                    | `task-show` shows the text, task still Ready         |
| Accept                      | Existing `accept` probe call on the first finished task                            | Task leaves Ready and reads Done or Merging          |
| Send back                   | `task-reject` with text on the second finished task                                | Task leaves Ready and `task-show` shows the text     |
| Resume                      | `task-resume` on the third finished task. Resume refuses while an agent still runs | Its agent is live                                    |
| Proof, artifact, image      | `evidence`, recipe read, image read, `artifact-say`                                | Valid recipe, image bytes, reply in the agent's chat |
| Autopilot                   | `mode` on, then back to its first value                                            | Space's autopilot value changes twice                |
| Close                       | `close` on the two tasks the probe added                                           | Both read Done                                       |

### 4.4 Report

One JSON object holds the service version, the window check at start and end, and one row per case:
`{case, action, passed, evidence, error, ms}`. It holds no message text, token, or folder path.

### 4.5 Negative controls

| Control                                             | Expected                                                    |
| --------------------------------------------------- | ----------------------------------------------------------- |
| Run with the Herdr window open                      | Exit `2`, no case runs                                      |
| Name a task from another space                      | Exit `2`, nothing changes in that task                      |
| Fake service replies `{ok:false}` with no `error`   | The case fails. Observed passing with the check removed     |
| Fake service says ok but the read back is unchanged | The case fails. Observed passing with the read back removed |

### 4.6 Kill gate

- Before a failure counts, the builder rules out a setup cause, such as an unwatched chat.
- The coordinator reports the result to Ben. Ben decides whether the line continues.
- An action that fails is removed from B1 and moves to Phase E. Its control is not built.
- Once Ben drops a case, the builder adds it to a fixed list in the probe. The probe then skips it and
  the report names it as dropped. The three cases below can never be on that list.
- **The line stops** if starting a stopped coordinator, answering, or opening a proof fails. A day
  with the window closed is not possible without those three.

---

## 5. Contracts

### 5.1 Backend seam, version 2

Every version 1 method and contract test stays as it is.

| Method              | Signature (owner argument omitted)                                                        |
| ------------------- | ----------------------------------------------------------------------------------------- |
| `task_show`         | `(task: &str) -> Result<TaskDetail, BackendError>`                                        |
| `task_add`          | `(space: &SpaceId, new: NewTask) -> Result<String, BackendError>`                         |
| `task_mutate`       | `(task: &str, change: TaskChange) -> Result<(), BackendError>`                            |
| `task_evidence`     | `(task: &str) -> Result<TaskEvidence, BackendError>`                                      |
| `stop`              | `(chat: &ChatKey) -> Result<(), BackendError>`                                            |
| `send_with_options` | `(chat: &ChatKey, text: &str, options: SendOptions) -> Result<SendOutcome, BackendError>` |
| `asks`              | `() -> Result<Vec<Ask>, BackendError>`                                                    |
| `answer_ask`        | `(ask: &str, answer: AskAnswer) -> Result<(), BackendError>`                              |
| `set_autopilot`     | `(space: &SpaceId, on: bool) -> Result<(), BackendError>`                                 |
| `artifact_get`      | `(id: &str, version: u32) -> Result<Recipe, BackendError>`                                |
| `artifact_file`     | `(id: &str, version: u32, name: &str) -> Result<ArtifactFile, BackendError>`              |
| `artifact_reply`    | `(id: &str, version: u32, text: &str, block: Option<&str>) -> Result<(), BackendError>`   |

- `TaskChange` is `Hold`, `Release`, `Move(Position)`, `Comment(String)`, `Note(String)`,
  `SendBack(String)`, `Edit(String)`, `Resume`, or `Close`. It has no `Delete`.
- `SendOutcome` is `Sent` or `Waiting`. A waiting message is lost if the service restarts.
- `Artifact` gains `version` and `machine`. `Space` gains `autopilot` and the coordinator's `status`,
  which the snapshot already carries as `mode` and `status` (**stated**).
- `BackendError` gains `Uncertain`. It means the request left Moss and no reply came back.
- Every service call gets a timeout. A failure before the request is written is `Down`. A failure
  after it is `Uncertain`.
- A reply holding `ok:false` is `Refused`, with a plain reason when the service gives none.
- Today's send and accept routes answer `Uncertain` with `504` and "No reply from Herdr. Check before
  you try again."
- Moss never repeats a write after `Uncertain`. The screen says the result is unknown and refreshes.

| Type             | Shape                                                                                                           |
| ---------------- | --------------------------------------------------------------------------------------------------------------- |
| `NewTask`        | `title: String`, `brief: String`                                                                                |
| `SendOptions`    | `hold: bool`, wait for the current turn to end                                                                  |
| `Ask`            | `id`, `chat: ChatKey`, `task: Option<String>`, `at`, `kind: AskKind`, `text`, `questions`, `cut`, `window_only` |
| `AskKind`        | `Permission`, `Question`, `Plan`, or `Secret`                                                                   |
| `AskQuestion`    | `text`, `choices`, `notes`, `many: bool`                                                                        |
| `AskAnswer`      | `Allow`, `Deny`, `ApprovePlan`, `KeepPlanning(String)`, or `Answers(Vec<QuestionAnswer>)` with one per question |
| `QuestionAnswer` | `Picked(Vec<usize>)` as positions in the offered choices, or `Typed(String)`                                    |
| `TaskDetail`     | `task: Task`, `brief`, `held: bool`, `notes: Vec<TaskNote>` with time, author, and text                         |
| `TaskEvidence`   | `summary`, `details`, `proof: Option<String>` as an artifact id                                                 |
| `Position`       | `First`, `Last`, or `Place(u32)` counted from 1                                                                 |
| `Recipe`         | Typed blocks from §5.4                                                                                          |
| `ArtifactFile`   | Checked image type and a byte stream                                                                            |

The service labels permission cards and questions alike. A question carries `other: true` and a
permission card doesn't, so the adapter sets `AskKind` from that (**stated**). An unclear one is a
`Permission`.

The adapter maps answers to the service's `answer` fields (**stated**):

| Answer                      | Fields sent                                                           |
| --------------------------- | --------------------------------------------------------------------- |
| `Allow`, `ApprovePlan`      | `choice: 0`. The service refuses it when the request was cut short    |
| `Deny`                      | `choice: 1`                                                           |
| `KeepPlanning(text)`        | `choice: 1` and `note`                                                |
| `Answers` with one question | `choices` for `Picked`, `other` for `Typed`                           |
| `Answers` with several      | `answers`, one text each. `Picked` positions become the choice labels |

The service reads `choice: 1` on a one-question card as the second option (**stated**). The adapter
therefore refuses an answer whose type doesn't fit the request's `AskKind`, before anything is sent.
The service approves whatever choice sits first, so the adapter also refuses `Allow`, `Deny`, and
`ApprovePlan` when the offered choices are not in the expected order.

The service's evidence reply also holds folder paths and agent command lines (**stated**). The seam
drops them. The proof's version comes from the overview's artifact list.

The optional routing plan for `task_add` waits for Phase D.

### 5.2 Routes

New handlers live in new sibling files, because `agents_routes.rs` is already 1,512 lines.

| Route                                                      | Phase | Catalog entry               |
| ---------------------------------------------------------- | ----- | --------------------------- |
| `GET /api/agents/events`                                   | 2     | blocked, internal transport |
| `GET /api/agents/tasks/{task_ref}`                         | 3     | read, outside content       |
| `POST /api/agents/spaces/{id}/tasks`                       | 3     | blocked, self authority     |
| `POST /api/agents/tasks/{task_ref}/send-back`              | 3     | blocked, self authority     |
| `GET /api/agents/tasks/{task_ref}/evidence`                | 4     | read, outside content       |
| `GET /api/agents/artifacts/{id}/versions/{v}`              | 4     | read, outside content       |
| `GET /api/agents/artifacts/{id}/versions/{v}/files/{name}` | 4     | blocked, internal transport |
| `POST /api/agents/artifacts/{id}/versions/{v}/reply`       | 4     | blocked, self authority     |
| `GET /api/agents/asks`                                     | 5     | read, outside content       |
| `POST /api/agents/asks/{id}/answer`                        | 5     | blocked, self authority     |
| `POST /api/agents/chats/{key}/stop`                        | 6     | blocked, self authority     |
| `POST /api/agents/tasks/{task_ref}/change`                 | 6     | blocked, self authority     |
| `PUT /api/agents/spaces/{id}/autopilot`                    | 6     | blocked, self authority     |

- Each phase registers its routes in `rust-spike/shell/app/src/shell_routes.rs` and
  `rust-spike/shell/app/src/route_catalog_shell.rs`.
- Every route calls `require_linked_owner`.
- Every write route checks its target against the live overview before it calls the backend.
- "Blocked, self authority" keeps Main Moss from calling a route through `app.callAction`. That is
  how Accept is held today (**read in code**, `rust-spike/shell/app/src/route_catalog_shell.rs`).
- Accept stays a person's click.

### 5.3 Live updates

- `GET /api/agents/events` is a server-sent event stream with `Cache-Control: no-store`.
- Frames are `overview`, `chat {key, working, text?}`, `asks`, and `health`. A comment goes out every
  20 seconds to keep the connection open.
- `text` carries the unfinished reply of a chat the browser has open. It passes through
  `safety_core::redact::redact_text` first. That filter matches known patterns, so it reduces leaks
  and does not rule them out.
- Unfinished text is never stored. Postgres keeps settled messages only.
- The stream reads the shared change feed. It never calls `watch()`, because that call replaces the
  server's background watch list (**read in code**).
- When the feed reports missed changes, the stream sends one full refresh.
- When the browser loses the stream, it reconnects, refreshes, and polls until the stream is back.
- When the service is down, the screen shows stored messages and a plain "Herdr isn't reachable" line.
- Each frame and each 20-second comment re-checks the session. A signed-out session's stream closes.

### 5.4 Artifact viewer

- Moss draws recipe version 1 from typed data with `@moss/ui` parts. No recipe text reaches the page
  as HTML.
- Block types: heading, text, list, table, chart, stats, image, pair, code, callout, columns, tabs,
  details, divider, choice, form, button.
- An unknown block shows a plain "Can't show this part" line. The rest of the page still draws.
- Links open only for `http` and `https`.
- Pictures come through Moss's own route. It accepts one file name with no path separator, checks
  the bytes, and serves PNG, JPEG, GIF, and WebP. It refuses SVG.
- Pictures stream through with no size limit. This needs a new streaming read, because today's client
  holds the whole reply in memory.
- An older artifact with no recipe shows "Open this one in the Herdr window."
- Choice, form, and button blocks send one reply to the agent that keeps the artifact. They never
  run anything in Moss.

### 5.5 Answering an agent

- The approved mockups answer a request in the coordinator's chat. **Answer** on a Needs you card
  opens that chat at the request. Drawer task rows stay read only.
- The card shows who asks, the command or question, the space, and the choices the service offered.
  The service sends no folder.
- A card with several questions takes an answer for each before it can be sent.
- A plan card offers **Approve** and **Keep planning**, which needs a note. Plan approval follows the O1 ruling (§2).
- Moss watches the chats of waiting and working agents first, so their requests become cards. A chat
  with an open card is never rotated out. When more than 40 are working, some requests stay at the
  terminal.
- A Moss restart or lost connection longer than about 15 seconds closes open permission and plan
  cards. Those requests stay at the terminal.
- An agent that waits with no card shows "Waiting in its terminal. Answer it in the Herdr window."
- Moss sends only a choice that was offered. It refuses any other number and any "always allow".
- Secret requests are not shown as answerable. The card says to use the Herdr window.
- An agent program's own start screen never reaches the pending list, so Moss shows no card for it
  (**stated**).
- The service marks a request it cut short only with a sentence in the request's text (**stated**). It
  refuses **Approve** on that request, and the card then says to use the Herdr window. **Reject** works.
- The service shortens a long search pattern or web search in a request's title without marking it
  cut, so Moss can approve one it did not show whole (**read in code**).
- A file edit card does not say whether the edit replaces every match (**read in code**).
- Answer buttons turn off for 0.7 seconds after the chat or its cards change, when a card gains or
  loses a line, and when the window comes back. A click already on its way then cannot answer a card that just moved under the pointer.
- **Approve** and **Send answer** stay off until the request's opening lines have been on screen, in a
  visible window that has focus, after the chat has held still. Lines covered by the Conversations
  list or anything else drawn over the chat do not count. While the window is in use and a
  card's start is off screen, the card says to scroll up and read it. **Reject** and **Keep planning**
  do not wait for this.
- The first request shows from its first line, and so does a later one that arrives while the reader
  is at the end. A card that moves up into an answered card's place is brought back to its first line
  if that line is above the view. While a card is showing, the chat follows new messages only for a
  reader who is already at the end.
- The service cuts a note or typed answer at 4,000 characters with no warning (**stated**). Moss
  refuses a longer one and keeps the text in the box.
- A request already answered elsewhere disappears, and a late click gets a plain "Already answered."

### 5.6 What the screen says

Every confirmation, status, and error comes from the backend's record. No model writes any of it, and
B1 adds no model prompt.

---

## 6. Screens

| Screen                 | Approved mockup                                                                                     | State                                                  |
| ---------------------- | --------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| Task board             | `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design/07-tasks--board.html`               | Approved                                               |
| Artifact and proof     | `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design/07-tasks--artifact.html`            | Approved                                               |
| Request in the chat    | `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design/02-agent-chat--coordinator.html`    | Approved                                               |
| Phone, offline         | `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design/12-phone--offline.html`             | Approved                                               |
| **Mockup addition M1** | New task form, send-back box, task detail                                                           | **Needs Ben before Phase 3**                           |
| **Mockup addition M2** | Hold, reorder, edit, comment, stop, resume, close, autopilot switch                                 | **Needs Ben before Phase 6**                           |
| **Mockup addition M3** | Live unfinished text, "result unknown", "Herdr isn't reachable" on desktop, artifact with no recipe | **Needs Ben before the screen part of Phases 2 and 4** |

- The Schedules tab in the board mockup stays hidden in B1.
- Status dots stay steady and use the four existing theme tokens.
- New task says the task waits in To do. **Ask to start** sends the coordinator one fixed sentence,
  because the service has no start action (**stated**).

---

## 7. Build phases

Each phase is one builder, one pull request, and one live proof.

| Phase | Builds                                   | Needs        | Can run beside |
| ----- | ---------------------------------------- | ------------ | -------------- |
| 0     | Headless probe (Step B0)                 | This spec    | JS-743         |
| 1     | Backend seam version 2                   | Phase 0 gate | M1, M2, M3     |
| 2     | Live updates                             | 1, M3        | 3, 4           |
| 3     | New task, send back, task detail         | 1, M1        | 2              |
| 4     | Artifact and proof viewer                | 1, 3, M3     | 2              |
| 5     | Answer a request                         | 2, 3, 4      | None           |
| 6     | Remaining task controls, stop, autopilot | 5, M2        | None           |
| 7     | Gate B1 run                              | 2 to 6       | None           |

Phases 2, 3, 4, and 6 each update `packages/shared/src/app-map-rust-agents.ts` in the same pull
request. So does Phase 5. Phases 0 and 1 change no product screen, so they need no app map change.

### Phase 0: headless probe

- **Files:** `rust-spike/agent-backend/src/bin/moss-herdr-probe.rs`, plus a sibling module for the cases.
- **Tests:** the four controls in §4.5.
- **Live proof:** the §4.1 command against the scratch space, exit `0`, report attached.

### Phase 1: backend seam version 2

- **Files:** `rust-spike/agent-backend/src/lib.rs`, `fake.rs`, `contract.rs`, `herdr/actions.rs`,
  `herdr/mod.rs`, `herdr/snapshot.rs` (pending requests, artifact `v` and `machine`, space `mode`
  and `status`), `bin/moss-herdr-probe.rs`, and `rust-spike/shell/app/src/agents_chat_routes.rs`,
  whose send and accept replies are the only matches outside this crate that list every
  error, so they must handle `Uncertain` before the server compiles.
- **Test files that build a `Space` and need the new fields:** `rust-spike/agent-backend/tests/contract_fake.rs`,
  the test modules in `agents_routes.rs` and `agents_chat_routes.rs` in `rust-spike/shell/app/src/`, and
  `agents.rs` and `agents_memory.rs` in `rust-spike/host-jobs/tests/`.
- **Extra check:** this command compiles the background-job tests without a database. It expects `EXIT=0`.

  ```bash
  cargo test --manifest-path rust-spike/host-jobs/Cargo.toml --no-run > hostjobs.log 2>&1; echo "EXIT=$?"
  ```

- **Tests:** version 1 contract tests pass with no change except the new `Space` fields. The version 2 contract suite passes on the fake
  and on the Herdr adapter with recorded replies.
- **Controls:** a reply cut off after the request gives `Uncertain` and one request on the wire. An
  `ok:false` reply with no `error` text gives `Refused`. An answer that was not offered never
  reaches the service. `Deny` sent to a question is refused. Each is observed failing with its check removed.
- **Live proof:** the Phase 0 probe re-run with every case going through the new methods, exit `0`.

### Phase 2: live updates

- **Files:** a new events module beside `rust-spike/shell/app/src/agents_routes.rs`, and `agents_drawer.rs`
  and `agent_chat.rs` in `rust-spike/shell/ui/src/`.
- **Controls:** another account gets `403`. A planted fake key in unfinished text arrives masked, and
  arrives whole with the redaction removed. No unfinished text is in Postgres. A burst of 1,000
  changes ends with the same screen as a fresh load. An idle stream closes within 20 seconds of
  sign-out, and stays open with the re-check removed.
- **Live proof:** on a dev instance, a scratch agent's reply appears in the open chat within 2 seconds
  of the service reporting it. Restarting the scratch server's stream recovers without a page reload.

### Phase 3: new task, send back, task detail

- **Files:** a new task-actions route module in `rust-spike/shell/app/src/`.
  `rust-spike/shell/ui/src/agents_pages.rs` split into sibling files.
- **Also:** once JS-743 has shipped, its **Add** button calls `task_add` instead of messaging the coordinator.
- **Controls:** another account gets `403`. A task key from outside the live overview is refused.
  `app.callAction` cannot reach either write. Each is observed failing with its guard removed.
- **Live proof:** create a task in the scratch space and see it in `herdr-task list`. Send a finished
  one back with a comment and see that comment in its notes.

### Phase 4: artifact and proof viewer

- **Files:** a new artifact and evidence route module in `rust-spike/shell/app/src/`, and a new viewer
  module in `rust-spike/shell/ui/src/`. The **Proof** button goes on the board card that Phase 3 split out.
- **Controls:** a recipe holding script tags draws them as plain text. A `javascript:` link does not
  open. An SVG renamed to `.png` is refused. A file name holding `../` is refused. Each is observed
  failing with its guard removed.
- **Live proof:** open a real scratch proof with pictures from the board's **Proof** button, reply to
  it, and click **Accept** beside it.

### Phase 5: answer a request

- **Files:** a new asks route module in `rust-spike/shell/app/src/`, the watch order in its
  `agents_backend.rs`, and `agent_chat.rs` and the board card in `rust-spike/shell/ui/src/`.
- **Controls:** an unoffered choice, a missing answer, an answer over 4,000 characters, a secret
  request, and a second answer are each refused. A chat with an open card stays watched through a rotation. Another account gets `403`.
  `app.callAction` cannot answer. Each is observed failing with its guard removed.
- **Live proof:** a scratch agent asks to run a harmless command. **Reject** in Moss stops it. A second
  request with **Approve** runs it. With 41 working
  chats on the fake backend, waiting and working chats are watched before idle ones.

### Phase 6: remaining controls

- **Files:** the Phase 3 modules and `agent_chat.rs`.
- **Controls:** reorder is refused for a task that is not To do. Autopilot is refused for a space on
  another machine, with a plain reason. A note over 1,000 characters is refused,
  not cut. Comment and send back are offered on Ready tasks only. No route in B1 can delete.
- **Live proof:** each control once on scratch tasks, read back with `herdr-task show`.

### Phase 7: Gate B1

With the Herdr window closed for the whole run, on a dev instance:

1. The Phase 0 probe exits `0` on the current service version.
2. In the real Moss screens, on desktop and phone, a person creates a task, messages the coordinator,
   watches the reply arrive live, answers a request, opens the proof with pictures, and clicks Accept.
3. The window check still reports closed at the end.
4. The local gate and the app map test pass.

Ben then uses Moss for one working day with the window closed. He decides whether the cutover holds.

### Checks for every phase

Run from the repo root. Each expects `EXIT=0`.

```bash
cargo test --manifest-path rust-spike/agent-backend/Cargo.toml > backend.log 2>&1; echo "EXIT=$?"
cargo test --manifest-path rust-spike/shell/Cargo.toml > shell.log 2>&1; echo "EXIT=$?"
pnpm exec vitest run tests/unit/app-map-integrity.test.ts > appmap.log 2>&1; echo "EXIT=$?"
pnpm check:design-tokens > tokens.log 2>&1; echo "EXIT=$?"
pnpm check:ui-classes > classes.log 2>&1; echo "EXIT=$?"
```

The full gate runs through the `verify-gate` skill. Live proofs use a dev instance and a scratch
space, never the production port and never a real space. B1 needs no database change.

---

## 8. Risks and honest limits

| Risk                                                                                        | Position                                                                                                           |
| ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| B1 adds writes while any signed-in session of the linked account can still use them         | Known and unchanged until Phase B2. B2 should follow B1 directly. Delete waits for it                              |
| With the window closed, a permission request in an unwatched chat can't be answered in Moss | Phase 5 watches waiting and working agents first. Past 40, or after a restart, the card points to the Herdr window |
| A stolen session could approve an agent's permission request                                | Follows from any signed-in session being able to write. Accepted by the O1 ruling (§2), with B2 right after.       |
| A compromised Moss server can read Herdr's token and act as Ben                             | Unchanged until Phase E separates the accounts                                                                     |
| Artifact and chat text may hold planted instructions                                        | The new read routes are declared as outside content (§5.2). A person still sees the text as written                |
| Redaction misses a secret in live text                                                      | Accepted limit. The filter only knows patterns, and only the linked account sees the text                          |
| The service's action list changes in an update                                              | The probe re-runs on each service version before Gate B1 counts                                                    |
| Agents' own deletes and sends inside Herdr follow each agent's own permission mode          | Not covered here. Still open in the cutover plan (§9)                                                              |

## 9. Open questions

| #   | Question                                                                   | Recommendation                       | Blocks            |
| --- | -------------------------------------------------------------------------- | ------------------------------------ | ----------------- |
| O2  | Are the three mockup additions (§6) right?                                 | Draw them together and show Ben once | Phases 2, 3, 4, 6 |
| O3  | Which scratch space, scratch tasks, and low-cost model does the probe use? | Coordinator names them               | Phase 0           |

## 10. Not proven

- No action has been run with the Herdr window closed. Phase 0 exists to find out.
- The window check in §4.2 is unproven until Phase 0.
- The 2-second target and the burst behaviour are unmeasured until Phase 2.
