# Moss harness stage 1: a new front end for herdr

- Status: **Draft for Ben's approval.** Nothing here is built. Ben answered the four planning questions
  on 2026-12-18 (section 10) and set the framing in section 1.
- Task: JS-722 (F154). No GitHub task issue yet; the coordinator opens one or confirms the herdr task
  key stands in for it (plan-build gate 0).
- Date: 2026-12-18
- Builds on: `2026-12-18-moss-as-agent-harness-design.md` (the design note), section 6, and its approved
  mockups in `2026-12-18-moss-as-agent-harness-design/`. Where this spec and the design note's stage
  list differ, this spec wins for stage 1.
- Plan: `docs/superpowers/plans/2026-12-18-moss-harness-stage1-plan.md`
- Scope: Rust Moss (`rust-spike/`), the chat and memory SQL packages

## Ask

Stage 1 makes Moss a new front end for herdr core. Moss connects to herdr the way herdr's own window
and phone app do, so it can do what they do: show spaces, coordinators and tasks, chat with
coordinators, and accept tasks. Herdr core stays the backend. Moss also keeps every agent chat as
its own memory.

After stage 1 the person can:

- open the drawer and see Moss, its side chats, then one coordinator per space with its tasks
  underneath, each with the status herdr's task panel shows;
- open any coordinator or task chat and read it;
- write to a coordinator and accept a ready task, from an approved device;
- ask main Moss about anything said in an agent chat;
- do the same on the phone, where the drawer fills the screen.

## 1. Framing (Ben, 2026-12-18)

- Moss is a front end; herdr core is the backend until Moss's fork of it exists.
- Moss uses the interface herdr's own window and phone app use. No new bridge program, no reading
  herdr's files.
- Moss keeps one clean backend seam. When the fork exists, Moss moves onto it behind the same seam
  (lift and shift) and nothing above the seam changes.
- Moss copies no record herdr already serves. The only copy is chat history, which Moss needs for
  memory.

Rulings that also bind this spec (Ben, 2026-12-18):

| Topic     | Ruling                                                                                                                     |
| --------- | -------------------------------------------------------------------------------------------------------------------------- |
| Direction | Moss replaces herdr. One engine: the forked core, later. Stage 1 runs on herdr core.                                       |
| Drawer    | Moss main chat, side chats, then one coordinator per space with its tasks; Expand opens task chats and the board           |
| Layout    | Docked on desktop, full screen on phone                                                                                    |
| Dots      | Steady. Yellow working, red needs you, green ready (Merging is green with a label), grey waiting. Colours are theme tokens |
| Orders    | Only from approved devices. A new device needs a fresh sign-in plus confirmation                                           |
| Tags      | A level tag shows only when access is limited                                                                              |
| Spaces    | A space is a folder                                                                                                        |
| Facts     | A space's facts stay in that space until its sharing switch is on; main Moss sees every space                              |
| Memory    | Moss keeps agent chats and uses them, for example to update notes                                                          |
| Repo      | App map stays truthful; no new required settings-file value; the repo is public                                            |

Every security statement carries a mark, as in the design note: **read in code**, **stated**,
**searched, not found**, **assumed**, or **proposed**.

## 2. What stage 1 builds

| Part             | What it is                                                                                                                       |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| Backend seam     | One Rust trait in Moss that every agent feature calls. Stage 1 has one implementation, for herdr's service.                      |
| herdr adapter    | Talks to herdr's local service: its overview, its live socket, its chat feed and its actions                                     |
| Linking          | One Start press connects herdr to the Moss account that pressed it                                                               |
| Chat keeping     | Every agent chat message Moss sees is stored once as a Moss chat message, for memory                                             |
| History import   | Chats herdr still serves, plus each coordinator's export file for older chats and notes                                          |
| Drawer and chats | The conversation list and agent chats from mockups 01 and 02, with a composer on coordinator chats                               |
| Agents pages     | Spaces list, a space page with its task board and Accept, and Move from herdr (mockups 06, 07, 13), cut to what stage 1 can do   |
| Approved devices | The browser that pressed Start is approved; another browser or phone reads until approved from an approved one                   |
| Memory           | Agent turns become searchable; one "search agent chats" tool; the daily notes gain a section per space; a facts switch per space |
| Dot colours      | Four theme tokens and an Appearance setting to change them                                                                       |

Not in stage 1:

- Starting, holding, moving or editing tasks; answering question cards; artifacts beyond a list;
  terminals; autopilot; voice. The seam leaves room for them; the screens do not show them.
- Moving tasks, artifacts, spaces or secrets into Moss (stage 3).
- The four stand-in commands (stage 3, section 10).
- Moss's own backend (the fork).
- Other people (stage 5). Only one Moss account can link in stage 1.

## 3. The backend seam

- **One trait, `AgentBackend`,** in a new crate. Everything above it (routes, jobs, screens, memory)
  sees only the trait's own types, never herdr's shapes. Stage 1's implementation is `HerdrService`.
  The fork later adds a second implementation and Moss switches to it.
- **Operations.** Overview (spaces, machines, tasks, needs), watch chats, read a chat, send to a
  chat, accept a task, health, and change notices. Each takes the Moss account id and refuses any
  account but the linked one.
- **Types.** Space (id, name, machine, coordinator chat, folder on this machine, whether the
  coordinator runs), Machine, Task (ref, title, space, status, status line, progress, needs, times,
  ready summary when the backend has one), Artifact (id, title, space, time, author), Chat (key, agent
  program, messages), Message (stable id, sender, text, time), Health. Status uses herdr's eight shown
  statuses; Moss never works a status out itself.
- **Paths.** The adapter turns herdr's home-relative folder into an absolute one for spaces on this
  machine. Nothing above the seam sees herdr's path form.
- **Seam test.** A contract test suite runs against a fake backend and against `HerdrService` on
  recorded herdr replies. The fork's implementation must pass the same suite.

## 4. The herdr adapter

### 4.1 What it connects to

herdr's window and phone app both read herdr through herdr's always-on service. The window and the
command line reach it on this machine; the phone reaches it over the tailnet. Moss uses the
on-this-machine way in.

| Need                | herdr's interface                                                                                                                        | Mark         |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------ |
| Where and who       | The service listens on 127.0.0.1 only. A local client sends the bearer token from herdr's token file and no browser origin               | Read in code |
| Overview            | The live socket sends one snapshot of spaces, machines, tasks, artifacts and needs, and a new one on every change                        | Read in code |
| Chats               | The client sends the chat keys it has open (at most 40); the service sends each chat whole on every change                               | Read in code |
| Chat keys           | A coordinator chat is keyed by its space, a task chat by its ref; the service maps keys to agents itself, so a client cannot name a file | Read in code |
| Write to a chat     | The action "send", sent as the person                                                                                                    | Read in code |
| Accept              | The action "accept" (herdr's own accept, optional comment)                                                                               | Read in code |
| Health and identity | The service's health and "me" reads                                                                                                      | Read in code |

- The adapter holds one live socket for the whole server, not one per page. It keeps the latest
  snapshot in memory and tells Moss's pages through Moss's own routes.
- Moss reads the token file by its path when it connects, keeps it in memory only, and never logs,
  stores or shows it.
- When the service is down, Moss shows herdr as not reachable and retries with backoff.

### 4.2 Interface stability

- herdr's service shapes belong to herdr's web app, not to a published contract. The adapter pins the
  service version it was built against (from the service's hello) and shows a clear state on a
  different major version.
- The recorded replies in the seam test come from the real service and are refreshed by a script.

## 5. Chat keeping and history

### 5.1 What Moss stores

- **Agent chats are Moss chat threads** on a new surface, `agent`, in the same store as Moss chat
  (design note section 4). The chat code reads only the drawer surface today, so Moss chat cannot
  pick up an agent thread by accident (read in code: chat-store filters thread queries on
  `surface = 'drawer'`).
- **One side table maps a chat key to its thread**, and one maps a herdr message id to the stored
  message, unique per thread. Every write is idempotent, so live keeping and import share one path.
- **A message is stored when it stops changing**: when the chat stops working, or a newer message
  follows it. Its sender goes in the message's origin record (read in code: chat-store writes an
  origin with a version and a kind).
- **Nothing else is stored.** Spaces, tasks, statuses and artifacts come live from the backend.
  Moss stores a space id only to group threads and hold the space's learn-facts switch.
- **Secrets.** Every message passes Moss's secret redaction before it is written (read in code: the
  safety crate's redaction).

### 5.2 Which chats Moss keeps

- Every chat Moss opens for a page, and, in the background, every coordinator chat and every task
  chat whose task is not done. The background set rotates within the service's 40-key limit.
- herdr keeps a chat feed only for what it still tracks: a running agent, or a finished task's last
  log. Anything older is not reachable through the service.

### 5.3 History import

- **Through the service.** On link, Moss walks every space and task herdr lists, opens each chat key
  and keeps what comes back. herdr lists done tasks for seven days (read in code), so older ones come
  only through the export file.
- **Coordinator export file** (Ben's ruling, section 10). Each current coordinator writes one file
  with its older chats and, if it wants, its notes. Moss imports it once. The Moss coordinator asks
  the coordinators to write it; that is an operations step, not a build part.
- **No guessing from folders.** Moss never scans a folder for logs.

### 5.4 The coordinator export file

- **Where.** `.moss/coordinator-export.jsonl` in the space's folder. One per space.
- **Read how.** The importer reads it once, as the server's own account, on this machine (stage 1's
  server runs as the same account as herdr). A space on another machine shows "export not readable
  from here".
- **Shape.** JSON Lines, UTF-8, at most 16 MiB. Line 1 is the header.

| `type`   | Fields                                                                                                         | Rules                                                                                 |
| -------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| `header` | `format` = `"moss-coordinator-export"`, `version` = 1, `space` (herdr's space id), `coordinator`, `written_at` | First line only. Another format, version or space refuses the whole file              |
| `chat`   | `id` (stable within the file), `title`, `started_at`, optional `task` (a ref)                                  | One older coordinator session. With `task`, its turns join that task's thread instead |
| `turn`   | `chat` (a chat id above), `id` (stable within the chat), `at`, `who` (`"you"` or `"agent"`), `text`            | The coordinator writes the turns itself, for example with herdr's own chat reader     |
| `note`   | `id`, `title`, `written_at`, `body` (Markdown, at most 256 KiB), optional `task`                               | Decisions, handoffs, state notes. Imported only when Import notes is ticked           |

- The file never carries a path, and the importer opens nothing it names.
- Every `id` and the space name match `^[A-Za-z0-9_-]{1,80}$`; a record that does not is skipped and
  counted. At most 100,000 lines; a turn's text, like a note's body, at most 256 KiB.
- A note's file is `Agents/<space name>/<note id>.md`, built only from those checked values. The writer
  refuses any path whose parent is not exactly that folder.
- Unknown types are skipped and counted. A repeated id keeps its first record. Times are RFC 3339.
- Turns and notes pass the same redaction as live messages. Turns get the **Unmarked senders** chip,
  because a file's `who` is the coordinator's word, not a herdr record.
- Imported notes become Markdown files in the person's notes folder under `Agents/<space>/`, written
  through the vault's access-checked context (read in code: the vault crate's `VaultContext`). An
  existing file is left alone, so a re-import never overwrites the person's edits.
- A space with no file imports only what the service serves. The import card says so per space.

## 6. Memory

### 6.1 Search

Agent messages are embedded with the same on-device model as chat, as their own source kind, one
chunk per message, so a main chat's automatic recall never fills up with coding chatter (read in
code: today's recall searches only the chat source kind; chat embedding keeps one chunk per thread,
which agent chats must not copy).

### 6.2 Recall

Main Moss gets one owner-scoped tool, "search agent chats", which takes a question and an optional
space. It answers with short quotes and links to the conversation. Main Moss sees every space.

### 6.3 Notes

- The daily chat archive leaves agent threads out of its existing sections. Today it would include
  them, because it filters only private chats and meeting chats (read in code).
- It gains one section per space: the tasks that moved that day, with key, title, status and the
  agent's ready summary, built from the backend's overview, not by a model.

### 6.4 Facts

- Each space has one switch, **Learn facts from this space**, off until switched on (Ben's ruling,
  section 10).
- Stage 1 has no sharing switch (coordinator, 2026-12-18). In stage 1 only main Moss reads facts, and
  main Moss may see every space (Ben's ruling), so nothing leaks. A search of the Rust server and
  `packages/memory/sql` found no other reader: only fact extraction and the account export read stored
  facts, and chat recall reads a different table (searched, not found).
- Every fact learned from an agent chat is stored tagged with its space from stage 1 on, so the sharing
  switch and its filter can arrive with the first reader scoped to one space, with no backfill.
- A fact from an agent chat records its space and is always marked inferred, never volunteered,
  whatever the sender label says. Sender labels in an agent chat are a guide only.

## 7. Screens

All screens come from the approved mockups, cut to what stage 1 can do. An action stage 1 cannot do
is absent, not disabled.

### 7.1 The drawer (mockup 01, list and expanded; phone variants)

- Order: Moss main chat, side chats, then each space with its coordinator row and task rows.
- Task rows: key, title, a steady status dot, the status word and the status line. Done tasks drop
  off. A ready task shows Accept on an approved device.
- Expand shows each task's chat and a link to the space's task board.
- herdr not reachable: spaces stay from storage; task rows give way to one line saying so.
- Not linked: one row under Moss that opens Move from herdr (admins only, 7.3).

### 7.2 Agent chat (mockup 02)

- A bar under the header: the agent program and, where it applies, the **Look only** tag and the
  **Unmarked senders** chip.
- Coordinator chats on an approved device get the composer. Task chats are read-only in stage 1 and
  carry **Look only**, as does every agent chat on a device that is not approved.
- Sending goes to herdr as the person's message, word for word.
- The messages come from the backend while the chat is open, and from storage when herdr is down.

### 7.3 Move from herdr (mockup 13, start and import)

- Start alone links, one click (Ben's ruling, section 10).
- Safeguards that add no step:
  - Only a Moss admin sees the card and Start (read in code: the server's admin check,
    `app.current_actor_is_admin()`).
  - The first Start wins. Moss refuses a second account, and nothing in Moss can relink it. Unlinking
    is a server command, kept for recovery.
  - The card and the Agents page always show which account herdr is linked to.
  - Moss posts one chat message to the linked account saying herdr is now linked to it, rendered from
    the link record.
- Then the card shows what it found (spaces, tasks, chats, and per space whether an export file was
  found with its counts), an **Import notes** tick box (on), and Start import, then progress per kind
  with Pause.

### 7.4 Agents pages (mockups 06 and 07)

- An **Agents** sidebar item opens the spaces list: name, folder, whether the coordinator runs, open
  tasks, and the learn-facts switch.
- A space page: Tasks tab with the board (columns by status; Accept on ready tasks on an approved
  device), Chats tab, Artifacts tab (a list only).

### 7.5 Dot colours (Appearance)

- Four tokens: working, needs you, ready, waiting. Each theme sets them; ready defaults to a brighter,
  readable green.
- Working is yellow; Needs you red; Ready and Merging green; To do, Queued and On hold grey (design
  note, mockup rulings).
- Appearance gains a Task colours row with four colour choices and a reset, stored with the person's
  other appearance settings.

### 7.6 Approved devices (mockup 05, cut to list, approve and remove)

Moss has no device check for an ordinary sign-in today (read in code: only the Mac and phone helper
apps carry a device). Stage 1 adds the smallest one that meets the ruling. Ben's answer is pending;
this is the recommended option.

- Each browser that signs in gets a device cookie and a pending device row. Only the cookie's hash is
  stored, behind the auth boundary.
- The browser that pressed Start is the first approved device.
- A new device is approved from an approved one, in a Devices list in Settings, within 15 minutes of
  the new device's sign-in. That is the fresh sign-in plus confirmation the ruling asks for.
- Email confirmation waits. Moss sends mail only through a person's own mail connector, which may not be
  set up (read in code: SMTP code lives in the mail connector and test stand-ins).
- A client that signs in with a bearer token stays look-only, unless plan O3 finds the phone or desktop
  app is one.
- Approving posts one chat message to the owner. Remove takes effect on the device's next order.
- A server command approves a device, for recovery.
- Only send and Accept check the device. Reading needs only a sign-in to the linked account.

## 8. Security

| Rule                    | How stage 1 keeps it                                                                                                                                                            | Mark                               |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| Private by default      | New tables owner-only under row-level security; agent threads can never be shared                                                                                               | Proposed                           |
| No admin bypass         | Admin status only shows Start. No route reads another account's agent rows                                                                                                      | Proposed                           |
| Who may link            | Only an admin sees Start; the first press binds herdr for good. Another admin who pressed first would get the agent chats; Ben accepted this to keep linking one click          | Proposed; admin check read in code |
| Orders                  | Send and Accept are refused unless the request comes from an approved device (7.6). No device check exists for browser sign-ins today                                           | Proposed; gap read in code         |
| Device cookie           | A bearer value. Someone who copies a browser's session and device cookies is that device until it is removed. Device keys come with the design note's Drive level               | Stated                             |
| herdr's token           | Read from its file at connect time, held in memory, never logged, stored, shown or sent to a page                                                                               | Proposed                           |
| Server compromise       | **Not protected in stage 1.** Moss's server runs as the account that owns herdr, so a compromised server can read herdr's token and files. Stage 4 fixes this (design note 2.2) | Stated                             |
| Secrets in chat text    | Moss's redaction runs before storage. It catches known secret shapes, not arbitrary values                                                                                      | Redaction read in code             |
| Secrets in job payloads | Jobs carry ids only                                                                                                                                                             | Proposed; pattern read in code     |
| Export file             | Fixed name in a known space folder; carries no paths; ids checked against a fixed pattern; note files stay in their space's notes folder                                        | Proposed                           |
| Forged senders          | Labels are a guide only; facts from agent chats are always inferred                                                                                                             | Proposed                           |
| Logs                    | The server log keeps fixed sentences only for link, send, accept and import events                                                                                              | Proposed; pattern read in code     |

## 9. Determinism boundary

- Every status, dot, count, progress figure and "not reachable" line renders from the backend's data
  or stored rows. No model output reaches them.
- What the person writes to a coordinator goes to herdr word for word. No model sits in between.
- Nothing is injected into Moss's main chat except the one link message, which renders from the link
  record.
- Models get exactly two jobs, both existing: answering through the new tool, and fact extraction
  where a space allows it. The tool's description stays under 150 words.

## 10. Ben's answers (2026-12-18)

1. **Learn facts from agent chats?** Yes, a switch per space, off until switched on.
2. **When to build the four stand-in commands?** Stage 3, when Moss owns the records they talk to.
   The design note's "built in stage 1, switched off" is superseded.
3. **How to link herdr?** Start alone, one click. Safeguards may add no steps. The recommended
   code-and-command pairing was declined.
4. **Which old chats come in?** No guessing from folders. Each current coordinator writes an export
   file that Moss imports, with an option to import its notes.

5. **Approved devices in stage 1?** Asked 2026-12-18 after review; pending. Section 7.6 follows the
   recommended option.

## Assumed, not proven

- herdr's service keeps its local way in and its socket shapes stable enough for stage 1. They belong
  to herdr's web app.
- A herdr message id is stable across reads of the same chat. The plan's first part tests it.
- The service's 40-chat limit per connection is enough to keep every open chat in the background
  with rotation.

## Not in scope

- Changing herdr or its service.
- Building the forked core.
