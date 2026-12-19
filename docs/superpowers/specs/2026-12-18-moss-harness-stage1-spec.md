# Moss harness stage 1: see and remember

- Status: **Draft for Ben's approval.** Nothing here is built. Ben answered all four questions on
  2026-12-18; section 9 records his answers.
- Task: JS-722 (F154). No GitHub task issue yet; the coordinator opens one or confirms the herdr task
  key stands in for it (plan-build gate 0).
- Date: 2026-12-18
- Builds on: `2026-12-18-moss-as-agent-harness-design.md` (the design note), section 6, stage 1, and its
  approved mockups in `2026-12-18-moss-as-agent-harness-design/`.
- Plan: `docs/superpowers/plans/2026-12-18-moss-harness-stage1-plan.md`
- Scope: Rust Moss (`rust-spike/`), one new bridge program, the chat and memory SQL packages

## Ask

Stage 1 lets Moss see the person's herdr spaces, coordinators and tasks in the chat drawer, and keep
every agent chat as a Moss conversation. Herdr still runs every agent. Nothing in stage 1 can change
anything in herdr.

After stage 1 the person can:

- open the drawer and see Moss, its side chats, then one coordinator per space with its tasks
  underneath, each with the same status the herdr task panel shows;
- open any coordinator or task chat and read it, old chats included;
- ask main Moss about anything said in an agent chat ("what did the Rust coordinator decide about the
  database?");
- see the same on the phone, where the drawer fills the screen.

Rulings that bind this spec (Ben, 2026-12-18):

| Topic     | Ruling                                                                                                                     |
| --------- | -------------------------------------------------------------------------------------------------------------------------- |
| Direction | Moss replaces herdr. One engine: the forked harness, from stage 4. Stage 1 only reads herdr through a bridge.              |
| Drawer    | Moss main chat, side chats, then one coordinator per space with its tasks; Expand opens task chats and the board           |
| Layout    | Docked on desktop, full screen on phone                                                                                    |
| Dots      | Steady. Yellow working, red needs you, green ready (Merging is green with a label), grey waiting. Colours are theme tokens |
| Tags      | A level tag shows only when access is limited                                                                              |
| Spaces    | A space is a folder, usually on the server, possibly on another machine                                                    |
| Facts     | A space's facts stay in that space until its sharing switch is on; main Moss sees every space                              |
| Memory    | Moss keeps agent chats and history and uses them, for example to update notes                                              |
| Repo      | App map stays truthful; no new required settings-file value; the repo is public                                            |
| Linking   | Start alone links herdr, one click. Safeguards may add no steps (question 3)                                               |
| Old chats | No guessing from folders. Coordinators write an export file; Moss imports it, notes optional (question 4)                  |
| Learning  | Learning facts from agent chats is a switch per space, off until switched on (question 1)                                  |
| Commands  | The four stand-in commands are built in stage 3, not stage 1 (question 2)                                                  |

Every security statement carries a mark, as in the design note: **read in code**, **stated**,
**searched, not found**, **assumed**, or **proposed**.

## 1. What stage 1 builds

| Part          | What it is                                                                                                                                                 |
| ------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Link contract | Generation 1 of the versioned link between Moss and a harness. Read-only methods only.                                                                     |
| Bridge        | `moss-bridge`, a small Rust program running as the person's own account beside herdr. It serves the link and is the only part that reads herdr's files.    |
| Storage       | Agent conversations as Moss chat threads on their own surface, plus small owner-only side tables for spaces, log segments and turn sources                 |
| Linking       | One Start press binds the bridge to the Moss account that pressed it                                                                                       |
| Live follow   | New agent turns land in Moss within seconds                                                                                                                |
| Import        | Old agent chats herdr recorded, plus each coordinator's export file (its chats and, optionally, its notes), read once through the live-follow path          |
| Drawer        | The conversation list and read-only agent chats from mockups 01 and 02                                                                                     |
| Agents pages  | The Agents sidebar item: Spaces list, a space page with its read-only task board, and Move from herdr (mockups 06, 07, 13), all cut to what stage 1 can do |
| Memory        | Agent turns become searchable; main Moss gets one owner-scoped tool to search them; the daily notes gain one section per space                             |
| Dot colours   | Four theme tokens and an Appearance setting to change them                                                                                                 |

Not in stage 1:

- Sending, reacting, answering asks, accepting, starting or holding tasks (stage 2).
- Approved devices and the Talk level (stage 2).
- Moving tasks, artifacts, spaces or secrets into Moss; switching on stand-in commands (stage 3).
- Live terminals, the Drive level, Moss's own harness (stage 4).
- Other people (stage 5). The schema is per-person from the start, but only one person can link in
  stage 1 (section 6.3).
- Creating spaces or linking machines from Moss.
- Opening an artifact inside Moss. Stage 1 lists them only.

## 2. The link contract, generation 1

- **Transport.** JSON-RPC 2.0, one message per line, over a Unix socket the bridge owns. Same shape as
  herdr core's own socket (read in code: `hc schema` describes "JSON-RPC 2.0, one message per line on
  the hc socket … Protocol generation 1. Errors carry a stable `data.kind`").
- **Schema.** An OpenRPC document committed in the repo, with a `generation` number. Moss calls `hello`
  first and refuses a different generation with a clear state on the Move from herdr page.
- **Read-only by construction.** Generation 1 has no method that changes anything in herdr. A test
  reads the schema and fails if any method name falls outside the read-only list (proposed).
- **Methods.**

| Method               | Returns                                                                                                             |
| -------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `hello`              | generation, bridge id, link state (unlinked or linked), the bound Moss account id, herdr reachable or not           |
| `link.claim`         | binds an unlinked bridge to the calling Moss account id; `wrong_owner` if it is bound to another (section 6.3)      |
| `spaces.list`        | each space: stable id, name, where (this server or a machine label), coordinator conversation id and state          |
| `tasks.list`         | each open task: ref, title, space id, status, needs kind, aside, status line, progress; done tasks only when asked  |
| `conversations.list` | each coordinator and task conversation: id, kind, space, task ref, agent program, readable or not, its log segments |
| `turns.read`         | turns of one log segment after a byte offset, at most N, each with its offset, origin, text and cleaned step labels |
| `artifacts.list`     | each artifact: id, title, task ref, space, version, date                                                            |
| `exports.list`       | each coordinator export file found (3.6): space, coordinator, written date, counts, or why it was refused           |
| `notes.read`         | one note from an export file, by export and note id, cleaned like a turn                                            |
| `events.subscribe`   | change notices (spaces, tasks, conversation grew, herdr up or down) and a `gap` notice after a lost stretch         |

- **Errors.** Stable kinds: `generation`, `not_linked`, `wrong_owner`, `herdr_down`, `not_found`,
  `unreadable`, `too_large`.
- **Owner check.** Every call after `hello` names the Moss account id. The bridge refuses any id but
  the one it is bound to (`wrong_owner`). Section 7 says what this does and does not protect.

## 3. The bridge

### 3.1 Where its facts come from

| Fact                      | Source                                                                                                                                    | Why this source                                                                                                                                                                                   |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Tasks and their status    | `herdr-task list --json --all`                                                                                                            | It already returns the shown status, the needs kind, the aside and the reason, worked out fresh by herdr's own rules. Stage 1 copies none of those rules, so it cannot drift from the task panel. |
| Coordinators              | `herdr-task assistants --json`                                                                                                            | Lists each space's coordinator with its terminal address, space and machine                                                                                                                       |
| Spaces                    | The coordinator list plus the task stores' space field; herdr's shared spaces document if needed                                          | Part 1 confirms which source is complete (plan, open question O1)                                                                                                                                 |
| Live terminal state       | herdr core over its socket: `terminal.list` and `events.subscribe`                                                                        | Events replace polling (herdr core sends a fresh snapshot after a gap)                                                                                                                            |
| Which logs make up a chat | Each task's recorded agents (session id and log path), every new session the bridge sees a live agent open, and the sessions a coordinator export file names (3.6). Never a folder scan | herdr overwrites a task agent's session link when the agent clears its context, so one chat is many logs (read in code: the task tool's session refresh). Ben ruled out guessing from folders |
| Chat turns                | The agent program's own session log                                                                                                       | No other record exists before stage 4                                                                                                                                                             |
| Artifacts                 | herdr's per-folder artifact registry                                                                                                      | Read only for the list                                                                                                                                                                            |

The bridge refreshes the task list when herdr core reports a change, at most once every two seconds
and at least once a minute. One run of the task list takes about two seconds on the server today, so
the bridge never runs it per request.

### 3.2 Reading chat logs

- The bridge ports herdr's log reading to Rust for **Claude Code and Codex**, the two programs that ran
  most tasks. Moss needs a Rust reader again in stage 4, where the harness reads logs for programs
  without hooks (design note 2.6), so this work is not thrown away.
- A turn's identity is its log segment and its byte offset in that log. herdr's own reader keys records
  the same way (read in code: herdr's chat log reader returns an offset per record). Re-reading a log
  never makes a second copy of a turn.
- Other programs (Antigravity, OpenCode and anything newer) get a conversation row marked unreadable.
  Their chat shows one state line instead of messages.
- Step labels pass through the same cleaning as Moss chat steps before they leave the bridge.

### 3.3 Origin marks

- Stage 1 reads logs, not hooks, so it cannot know for certain who sent a message. It reads herdr's
  plain-text markers (`<hc from=…>` lines, news lines, the person's notes) to label senders.
- Those markers are text that an email or web page could copy (design note 2.6). So every stage 1
  agent chat carries the **Unmarked senders** chip from mockup 02 (unmarked variant), and its labels are
  shown as a guide only.
- Fact extraction never treats a marker as proof that the person said something (section 5.4).

### 3.4 Spaces on another machine

The bridge lists remote spaces and their tasks, because the task stores live on this server. It does
not read remote chat logs in stage 1. A remote space's chats show as not readable yet, with the
machine's name. Reading them through herdr core's remote file reads is a stage 2 candidate.

### 3.5 Running it

- One bridge per person. It runs on the machine that runs the Moss server, as the same account as the
  server in stage 1; stage 4 moves the server to its own account (design note 2.2).
- The Moss server starts the bridge as a child process when the person presses Start, and again on
  every server start once a link exists. It restarts the bridge if it exits, the way the server already
  supervises mail-watch tasks (read in code: the server's module manager keeps a mail idle manager).
  So Start needs no command, no install step and no settings-file value.
- It writes nothing into herdr's files. Its own state (its id, its owner binding) lives in its own
  folder.

### 3.6 The coordinator export file

herdr does not record which older sessions in a space folder were the coordinator's. Ben ruled that
Moss must not guess. Each current coordinator writes one export file instead, once, before import.
The Moss coordinator asks them to; it is an operations step, not a build part.

- **Where.** `.moss/coordinator-export.jsonl` inside the space's folder. One file per space. The
  bridge looks only there.
- **Shape.** JSON Lines, UTF-8, one record per line, at most 16 MiB. Line 1 is the header.
- **Records.**

| `type`    | Fields                                                                                                                           | Rules                                                                                     |
| --------- | -------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| `header`  | `format` = `"moss-coordinator-export"`, `version` = 1, `space` (herdr's space name), `coordinator` (its name), `written_at`      | First line only. Another `format` or `version` refuses the whole file                     |
| `session` | `program` (`"claude"` or `"codex"`, other names allowed), `session_id`, `started_at`, optional `title`, optional `task` (a ref) | Sessions of this coordinator only. With `task`, the session joins that task's chat        |
| `note`    | `id` (stable within the file), `title`, `written_at`, `body` (Markdown, at most 256 KiB), optional `task`                        | Decisions, handoffs, state notes the coordinator wants kept. Imported only if ticked      |

- **The bridge never takes a path from the file.** It finds each session's log by its id in that
  program's own log store, the same lookup herdr's tools use. A session it cannot find, or whose
  working folder is outside the space folder, is counted as skipped with its reason.
- Unknown record types are skipped and counted. A repeated id keeps its first record. Times are RFC
  3339.
- Notes pass through the same secret masking and redaction as turns (section 7).
- A space with no file imports only what herdr recorded. The import card says so per space.
- The file is the coordinator's own work. Moss shows its counts and never edits it.

## 4. Storage

- **Agent chats are Moss chat threads** on a new surface, `agent`, beside Moss chat in the same store
  (design note section 4). The existing chat code reads only the drawer surface, so Moss chat and its
  main-chat rules cannot pick up an agent thread by accident (read in code: chat-store filters every
  thread query on `surface = 'drawer'`).
- **Side tables**, owner-only:
  - agent links (one bridge per person, its generation, last seen);
  - agent spaces (herdr's space id, name, where, the two memory switches from 5.4);
  - agent conversations (thread, space, coordinator or task, task ref, program, readable);
  - log segments (one per agent log, with how far Moss has read);
  - turn sources (segment and byte offset to the stored message, unique, so live follow and import share
    one idempotent write).
- **Messages** use the existing chat message table. The sender goes in the message's origin record,
  shaped like Moss's module-notice origin (read in code: chat-store writes `origin` with a version and a
  kind). Kinds: person, coordinator, agent, moss, schedule, unmarked.
- **Spaces, tasks and artifacts are not copied into Moss.** They stay herdr's records until stage 3.
  Moss stores a space only to group its conversations and keep its switches. Task rows in the drawer
  come live from the bridge. When the bridge is down, the drawer still lists spaces and coordinators
  from storage and says herdr is not reachable.
- **Secret cleaning before storage.** Every turn and imported note passes Moss's secret redaction
  before it is written, in addition to the bridge's own masking (section 7).
- **Imported notes are note files.** When the person ticks Import notes, each export note becomes one
  Markdown file in the person's notes folder under `Agents/<space>/`, written through the vault's
  access-checked context like every other note (read in code: the vault crate's `VaultContext`). A
  file that already exists is left alone, so a re-import never overwrites a note the person edited. An
  import-runs record keeps which note ids were written.

## 5. Memory

### 5.1 Search

Agent turns are embedded with the same on-device model as chat, as their own source kind, so a main
chat's automatic recall never fills up with coding chatter (read in code: today's recall searches only
the chat source kind).

### 5.2 Recall

Main Moss gets one owner-scoped tool, "search agent chats", which takes a question and an optional
space. It answers with short quotes and links to the conversation. Main Moss sees every space (Ben's
ruling). No other model job is added.

### 5.3 Notes

- The daily chat archive leaves agent threads out of its existing sections. Today it would include
  them, because it filters only private chats and meeting chats (read in code).
- It gains one section per space: the tasks that moved that day, each with its key, title, status and
  the agent's ready summary. The section is built from records, not by a model.

### 5.4 Facts

- Each space has two switches: **Learn facts from this space** and **Share this space's facts**. Both
  start off. Main Moss sees a space's facts either way; other spaces see them only when sharing is on.
- Ben ruled learning is a switch per space, off until switched on (question 1).
- A fact learned from an agent chat records its space, so the sharing rule needs no backfill when
  spaces start reading facts in stage 3 or 4.

## 6. Screens

All screens come from the approved mockups, cut to what stage 1 can do. Every action that would change
herdr is absent, not disabled.

### 6.1 The drawer (mockup 01, list and expanded; phone variants)

- Order: Moss main chat, side chats, then each space with its coordinator row and task rows.
- Task rows: key, title, a steady status dot, the status word and the status line. Done tasks drop off.
  No Accept button in stage 1; the green dot and the word Ready carry it.
- A space with no running coordinator shows its tasks under the space name. herdr already turns the
  coordinator's asides into Needs you there, and the drawer shows whatever status herdr reports.
- Expand shows each task's chat and a link to the space's task board.
- Herdr not reachable: the spaces and coordinators stay; the task rows give way to one line saying so.
- Not linked: one row under Moss that opens Move from herdr.

### 6.2 Agent chat (mockup 02, look-only and unmarked variants)

- A bar under the drawer header: the agent program, the **Look only** tag and the **Unmarked senders**
  chip.
- **Look only shows on every agent chat in stage 1.** Access is limited (nobody can talk back yet), so
  the "tag only when limited" ruling applies. Stage 2 drops it on approved devices.
- No composer, no ask cards, no Open terminal. A needs-you ask shows as the task's red dot and its
  reason line.
- Messages from agents, schedules and Moss sit on the left with a sender line; the person's sit on the
  right.
- An unreadable conversation shows one line naming the program.

### 6.3 Move from herdr (mockup 13, start and import)

- Stage 1's card only. Later stages' cards show as plain text.
- Start alone links, as the approved mockup shows (Ben's ruling, question 3). Pressing it starts the
  bridge (3.5) and binds it to the account that pressed it.
- Safeguards that add no step:
  - Only a Moss admin sees the card and Start (read in code: the server's admin check,
    `app.current_actor_is_admin()`). Other accounts see Agents without it.
  - The first Start wins. The bridge refuses every other account (`wrong_owner`), and nothing in Moss
    can rebind it. Unlinking is a bridge command on the server, kept for recovery only.
  - The card, the Agents page and the bridge's status command all show which account it is linked to.
  - Moss posts one chat message to the linked account saying herdr is now linked to it, rendered from
    the link record.
- Then the card shows what it found (spaces, tasks, artifacts, chats, and per space whether a
  coordinator export file was found and how many chats and notes it lists), an **Import notes** tick
  box (on), and Start import, then progress per kind with Pause, as mockup 13 shows.

### 6.4 Agents pages (mockups 06 and 07)

- A new **Agents** sidebar item opens the spaces list: name, where, coordinator state, open tasks, and
  the facts switches. No New space, no Link a machine.
- A space page: Tasks tab with the read-only board (columns by status, no Answer, Accept or Proof
  buttons), Chats tab, Artifacts tab (a list only). No Schedules tab and no New task.

### 6.5 Dot colours (Appearance)

- Four tokens: working, needs you, ready, waiting. Each theme sets them; ready defaults to a brighter,
  readable green.
- Appearance gains a Task colours row with four colour choices and a reset. Stored with the person's
  other appearance settings; no settings file.

## 7. Security

| Rule                    | How stage 1 keeps it                                                                                                                                                                                                                                             | Mark                             |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------- |
| Private by default      | New tables owner-only under row-level security for every statement; agent threads are never shareable                                                                                                                                                            | Proposed                         |
| No admin bypass         | No admin route reads another person's agent rows or calls another person's bridge                                                                                                                                                                                | Proposed                         |
| Who may link            | Only a Moss admin sees Start, and the first Start binds the bridge for good. A non-admin cannot link. Another admin who presses Start first would get the agent chats; Ben accepted this to keep linking one click, and the linked account shows on every linking surface. | Proposed; admin check read in code |
| Owner check on the link | The bridge refuses calls naming any other Moss account                                                                                                                                                                                                           | Proposed                         |
| Server compromise       | **Not protected in stage 1.** The server and the bridge run as the same account, so a compromised server can read the bridge's files and the herdr files directly. The owner check stops other Moss users, not the server. Stage 4 fixes this (design note 2.2). | Stated                           |
| Read-only               | Generation 1 has no write method; a schema test enforces it                                                                                                                                                                                                      | Proposed                         |
| Secrets in chat text    | The bridge replaces any exact copy of a value in herdr's secret vault with a mask before a turn leaves it; the values never leave the bridge. Moss's secret redaction then runs before storage.                                                                  | Proposed; redaction read in code |
| Secrets in job payloads | Jobs carry ids only                                                                                                                                                                                                                                              | Proposed; pattern read in code   |
| Export files            | The bridge reads only the fixed file name in a known space folder, takes no path from it, and checks each session's working folder against the space folder                                                                                                        | Proposed                         |
| Task briefs             | A task's brief is private content: stored owner-only, never in a job payload or log line                                                                                                                                                                         | Proposed                         |
| Forged senders          | Labels are shown as a guide only; fact extraction ignores them                                                                                                                                                                                                   | Proposed                         |
| Logs                    | The server log keeps fixed sentences only for link and import events                                                                                                                                                                                             | Proposed; pattern read in code   |

The vault masking catches exact copies only. An encoded or split copy gets through to Moss's redaction,
which catches known secret shapes and not arbitrary values.

## 8. Determinism boundary

- Every status, dot, count, progress figure and "not reachable" line renders from bridge data or
  stored rows. No model output reaches them.
- Nothing is injected into Moss's main chat. The bridge never writes into Moss chat threads.
- Models get exactly two jobs, both existing: answering through the new "search agent chats" tool, and
  fact extraction where a space allows it. The tool's description stays under 150 words.

## 9. Ben's answers (2026-12-18)

The task agent sent four questions through the coordinator. Ben answered all four.

1. **Learn facts from agent chats?** Yes, a switch per space, off until switched on (section 5.4).
2. **When to build the four stand-in commands?** In stage 3, when Moss owns the records they talk to.
   Stage 1 builds none of them; the design note's "built in stage 1, switched off" is superseded.
3. **How to link herdr?** Start alone, one click. Safeguards may add no steps (section 6.3). The
   recommended code-and-command pairing was declined.
4. **Which old chats come in?** No guessing from folders. Each current coordinator writes an export
   file that Moss imports (section 3.6), with an option to import its notes (sections 4 and 6.3).

## Assumed, not proven

- herdr's task list output stays stable enough to be a contract for stages 1 to 3. It belongs to the
  herdr service layer, not to Moss.
- The Claude Code and Codex log formats on the server today can be read faithfully by a Rust port.
- herdr core's change events are enough to know when a chat has grown, without polling logs.
- The bridge's socket is reachable from the job worker. The worker runs inside the server process and
  takes its services as arguments (read in code), so this holds while server and bridge share an
  account; it is not tested.
- Reading the herdr secret vault inside the bridge, to mask values, adds no new exposure, because the
  bridge runs as the vault's owner.

## Not in scope

- Anything that sends to, starts, stops or changes an agent or a task.
- Changing herdr, Shepherdr or any running server.
- Building the forked harness.
