# Moss as the agent harness

- Status: **Draft for Ben's approval as the direction. Not an approved spec.** Nothing here is
  built.
- Task: JS-719 (F151)
- Date: 2026-12-18
- Builds on: `2026-12-18-moss-chat-on-herdr-core-design.md` (F150). Ben's rulings on F150 overturn
  its recommendations on the engine, reach, where sessions run and memory. This note replaces it
  as the proposal; F150 stays as the study of what herdr offers.
- Scope: Rust Moss (`rust-spike/`), herdr core, the herdr service layer, the phone app

## Ask

Moss replaces herdr as Ben's agent harness, because Moss already has the front end, the
connections and the modules. Ben's rulings of 2026-12-18:

| Topic    | Ruling                                                                                             |
| -------- | -------------------------------------------------------------------------------------------------- |
| Goal     | Fork herdr into Moss as far as the licences allow, or build Moss's own harness modelled on it      |
| Engine   | Each person chooses whether Moss's own runner or the herdr-style harness runs their assistant      |
| Reach    | Moss can do everything inside the person's spaces, live terminals included                         |
| Sessions | Every person's sessions run on the server, always on, kept apart without losing tools or schedules |
| Link     | A versioned interface between Moss and the harness, never file scraping                            |
| Phone    | Speech to text and spoken replies run on the phone, so the app partly works without the server     |
| Memory   | Moss keeps agent chats and history and uses them for search, recall and notes                      |

Every security statement carries a mark:

- **read in code**: the code, schema or licence file that defines it was read on 2026-12-18;
- **stated**: a README, spec or comment says so, but the code that acts on it was not followed;
- **searched, not found**: a search of the Rust tree found nothing that does it;
- **assumed**: likely, not checked.

The "Assumed, not proven" list at the end collects the last kind.

## 1. Licences

### 1.1 Each part

| Part                                                                                                             | Language           | Licence                                 | Evidence                                                                                                                                                                    |
| ---------------------------------------------------------------------------------------------------------------- | ------------------ | --------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **herdr core** (the `hc` engine: terminals, files, documents, events, machines)                                  | Rust               | Apache-2.0                              | `LICENSE` in `github.com/herdrdev/herdr-core` (stock text, no named holder, no `NOTICE` file); root `Cargo.toml` says `license = "Apache-2.0"`; `hc schema` says Apache-2.0 |
| **herdr TUI** (the older `herdr` terminal workspace program)                                                     | Rust               | Apache-2.0                              | `LICENSE` in `github.com/herdrdev/herdr` (stock text, no `NOTICE` file)                                                                                                     |
| **Herdr app** (the desktop window)                                                                               | Rust (GPUI)        | Apache-2.0                              | `LICENSE` in `github.com/herdrdev/herdr-app` and in the installed app's folder; a large `THIRD-PARTY-NOTICES` file, no `NOTICE` file                                        |
| **Service layer** (Shepherdr: the always-on service, web app, voice service, window mods)                        | TypeScript, Python | MIT                                     | `LICENSE` and `NOTICE` at the root of the Shepherdr repository and of Ben's fork                                                                                            |
| **The task, artifact and secret commands** (`herdr-task`, `herdr-artifact`, `herdr-secret`)                      | Python             | MIT, as part of Shepherdr               | They live in the fork's `mods/tasks/bin`, `mods/artifacts/bin` and `bin`                                                                                                    |
| Four Shepherdr mods first copied from the Herdr app (`task-files`, `task-changes`, `machine-add-chat`, `toasts`) | TypeScript         | Apache-2.0, kept by the fork's `NOTICE` | Fork `NOTICE` and `LICENSE-herdr`. A web read of the upstream `NOTICE` named only the last two, so the fork's list may be newer.                                            |
| Icons the mods ship                                                                                              | SVG                | Lucide (ISC) and others                 | Fork `NOTICE`; the app's icon licence files                                                                                                                                 |
| Moss itself                                                                                                      | Rust, TypeScript   | MIT                                     | Repo `LICENSE`                                                                                                                                                              |
| Fluid Speech models (phone speech, section 5)                                                                    | ONNX models        | CC BY 4.0                               | Model cards, per the 2026-12-18 ring speech test                                                                                                                            |

The herdr, Shepherdr and Moss rows are read in code (licence files and schema). The Fluid Speech row
is stated, from the ring speech test, not the model cards. This is a reading of licence text, not
legal advice.

### 1.2 What Moss may do with each

Every part is permissive, so Moss may fork, copy and change any of it. The duties differ.

| Licence    | Moss may                                 | Moss must                                                                                                                                                                                   | Moss may not                                                                           |
| ---------- | ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| Apache-2.0 | Fork, copy, change, ship inside MIT Moss | Ship the licence text; mark every changed file as changed; keep existing copyright and attribution notices; carry the bundled third-party notices (`hc --licenses`, the app's notices file) | Relabel those files as MIT; use the Herdr name or logo for Moss (Apache-2.0 section 6) |
| MIT        | Fork, copy, change, translate, ship      | Keep the copyright line and permission text with any substantial copy or translation                                                                                                        | Nothing further                                                                        |
| CC BY 4.0  | Ship the models in the phone app         | Credit "Fluid Speech by FluidVoice" in the app's credits                                                                                                                                    | Imply FluidVoice endorses Moss                                                         |

Apache-2.0 also grants a patent licence that ends for anyone who sues over the work. That matters
only if Moss ever sues a herdr contributor.

### 1.3 What Moss should fork, copy or only learn from

| Part          | Recommendation                                                                                              | Why                                                                                                                                                                                                                                                                       |
| ------------- | ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| herdr core    | **Fork** into the Rust tree as the harness runtime, keeping Apache-2.0 on its files                         | Same language as Moss. It already does the hard parts: terminals that outlive clients, screen and history reads, events after a gap, remote machines. Its crates are not published, so a fork means vendoring the source (`publish = false`, stated by its `Cargo.toml`). |
| Service layer | **Copy the logic, rewrite in Rust**: chat views, asks, tasks, autopilot, spaces, artifacts, secrets-by-name | TypeScript and Python do not fit the Rust server. MIT lets Moss translate it; translated files carry the MIT notice.                                                                                                                                                      |
| The commands  | **Keep their names and arguments** as thin Moss clients (section 6)                                         | Agents' briefs and Ben's rules call them by name                                                                                                                                                                                                                          |
| Herdr app     | **Learn only**                                                                                              | Moss has its own screens (Leptos, the design system). Its layouts and card designs are worth studying.                                                                                                                                                                    |
| herdr TUI     | **Learn only**                                                                                              | The current setup no longer runs on it                                                                                                                                                                                                                                    |

## 2. Architecture

### 2.1 Where the harness lives

```text
phone app, desktop app, browser
        |
        | HTTPS
        v
Moss server (Moss's own account)
  screens, sign-in, Postgres, job queue, modules, key store
        |
        | harness link (versioned, one per person)
        v
moss-harness for person A (person A's own account)
  assistant (Moss runner or terminal engine)
  space coordinators and task agents
  live terminals

moss-harness for person B (person B's own account)
  ...
```

- **Moss server** stays as today: screens, sign-in, Postgres, the job queue, modules, the key
  store. It gains a harness link client and the new screens.
- **moss-harness** is a new Rust program built from forked herdr core. One runs per person, as
  that person's own server account, always on. It holds every agent process and terminal for
  that person, and survives Moss server restarts the way herdr core survives a closed window.
- **The connecting app** is unchanged in kind. Screens still come from the server (server and app
  split spec, section 8, stated). The live terminal is a new screen component.
- **Another computer** (Ben's laptop) can run its own harness, linked over the harness's
  machine methods as herdr core does today. Later stage; not needed to replace herdr on the
  server.

### 2.2 How a person's sessions are kept apart

Each option is tested against the hardest rule: live terminals, scheduled tasks and server tools
must all keep working.

| Option                                                           | Live terminals                                                                                                                                                                                                   | Scheduled tasks | Server tools              | Boundary                                                                                                                                   |
| ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- | ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| **A. A server account per person** (recommended)                 | Work. Each harness opens terminals as its own account.                                                                                                                                                           | Work (2.4)      | Work (2.3)                | The kernel. Strong against other people; root still sees all (3.6).                                                                        |
| B. Today's file confinement, all people in Moss's account        | **Fail.** The confinement keeps agents away from the terminal devices, because opening them reaches every terminal of that account (read in code, `agents/src/confine.rs`). It covers files only, not processes. | Work            | Work                      | Files only. Another person's processes stay visible and signalable.                                                                        |
| C. A namespace sandbox per person in Moss's account (bubblewrap) | Would work with a private terminal device per sandbox. Unproven.                                                                                                                                                 | Work            | Work, with network shared | Namespaces. This server restricts unprivileged namespaces (read: the AppArmor setting is on), so it needs a root-installed profile anyway. |

Option A wins because B fails the terminal rule and C needs root setup anyway while giving a
weaker boundary than A.

How option A gets its accounts:

- Moss runs as the ordinary account that installed it. Its Linux package already ships a
  root-owned helper that the setup screen calls through polkit, today for firewall and instance
  records (stated, `shell/linux-packages/README.md`). Creating accounts is not in it (searched, not
  found).
- The proposal adds one narrow job to that helper: create, start, stop and remove a harness
  account named `moss-h-<id>`, with no login password, a private home, and membership only in
  groups the admin grants (2.3). It refuses any other name. The machine's administrator approves
  it through polkit once per person.
- Ben's own account is the exception. His harness runs as his existing account, so his tools,
  sign-ins and files stay exactly where they are.
- **The Moss server gets its own service account** on a server that runs harnesses. Today it runs
  as the account that installed it, which on Ben's server is his own. A server process in Ben's
  account could open his harness socket and edit its device list directly, so the device check in
  3.2 would protect nothing for him. Moving the server to its own account is part of stage 4.
- The harness inside each account still confines each agent with today's file rules where it
  helps (one space's agent kept out of another space's secrets). That is a convenience, not the
  boundary between people.

Other systems:

- **macOS** has the same model (a hidden account per person, created with admin approval).
  Assumed; not designed in detail.
- **Windows** has no confinement today; every agent runs as the installing person (read in code,
  `confine.rs`). A shared Windows server is out of scope for this proposal. A single-person
  Windows install runs one harness as that person.

### 2.3 Shared server tools stay reachable

Server tools reach agents in three ways, and separate accounts break none of them.

| Kind                                      | Example                                          | How it works under option A                                                                                                                                                                                                                                              |
| ----------------------------------------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Moss modules and connections              | Home Assistant, calendar, mail                   | Unchanged. The agent calls Moss's tool gateway; the server runs the call as the signed-in person (stated, `agents/README.md`).                                                                                                                                           |
| Network services the agent calls directly | Sonarr and Radarr web APIs, a local model server | The network is shared across accounts, so the address still answers. The key is a **server tool secret** the admin registers once and grants to named people. The harness hands it to that person's agent by name (the `herdr-secret` pattern), never on a command line. |
| Local devices, folders and sockets        | Media folders, the GPU, the container engine     | The admin grants a group per resource. The **container engine socket gives root on the machine**, so it is granted only to the machine's owner, and the grant screen says so.                                                                                            |

Server tool secrets live in Moss's key store, sealed like provider keys. A person without the grant
never receives the value.

### 2.4 Scheduled tasks

- Moss's job queue is the only scheduler. It already runs cron schedules with leases, retries
  and idempotency (stated, `platform/README.md`). No per-account crontab.
- A scheduled agent run is a new job kind, `harness.scheduled-run`. Its payload carries the owner
  id and the schedule id only (read in code: existing chat jobs carry ids only,
  `host-jobs/src/chat_background_jobs.rs`).
- The prompt, the space and the engine live in an owner-only schedule row under row-level
  security. The job reads the row as its owner, then asks that person's harness to start the run.
- Autopilot's heartbeat (herdr's coordinator check-ins) becomes one such schedule per space.
- If the harness is down, the job retries and then posts a message in the person's chat, as the
  scheduled-read watchdog already does (stated, `host-jobs/src/scheduled_read.rs`).

### 2.5 Two engines per person

Each person picks the engine for their **assistant** in AI settings. Space coordinators and task
agents always run as terminal agents, as in herdr today.

| Engine                    | How the agent runs                                                                                                                                                                        | What Moss sees                                                                    | Gaps                                                                              |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| **Moss runner** (default) | Today's runner moves into the harness and keeps the structured channels: Claude Code stream mode, OpenCode over the Agent Client Protocol, Codex app-server (read in code, `agents/src/`) | Every tool ask with exact inputs, live steps, token counts, cleaned streamed text | No live terminal for the assistant                                                |
| **Terminal**              | The agent runs in a harness terminal, like a herdr agent                                                                                                                                  | Turns and asks from the agent's hooks (2.6); a live terminal on request           | Exact-input approvals only where the agent program offers a hook; no token counts |

One agent process cannot be both. Switching engine ends the current conversation and starts a new
one; the chat record carries on.

### 2.6 The link: versioned, no file scraping

- **Protocol.** JSON-RPC 2.0 over the harness's private socket, published as an OpenRPC schema,
  with a generation number and stable error kinds, exactly as herdr core does (read in code,
  `hc schema`). Moss checks the generation at connect and refuses a mismatch with a clear screen.
- **Methods** extend herdr core's set: terminals, files, documents and events stay; the harness
  adds chat turns, asks and answers, tasks, artifacts, secrets-by-name and schedules.
- **Who may call it.** The socket is owned by the person's account. Moss's account reaches it
  through a group shared with only that harness. Each call carries a short-lived grant that the
  server mints per request for one person and one level (3.2). Drive-level grants also carry the
  device signature from 3.2, which the harness checks itself.
- **Turns without scraping.** Herdr today reads chat history from the agent program's own log file
  and takes approvals through request and answer files (F150, 1.3). Inside the harness:
  - Moss runner: turns come from the structured channel. No files.
  - Terminal engine, Claude Code: the harness installs hooks that hand each prompt, tool ask and
    reply to the harness over its socket, with exact inputs. Stated by Claude Code's hook
    documentation; not tried with the harness.
  - Terminal engine, other agent programs: where no hook exists, the harness reads the program's
    log itself. This is a **known weak spot**. It stays inside the harness behind the versioned
    link, with a test per supported program version, so Moss itself never reads a file.
- **Marking the person's words.** Herdr marks the person's reactions and notes with plain text
  lines that an email or web page could copy (F150, 4.5). The harness instead records each
  message's origin (person, Moss, another agent, a schedule) in the turn it sends to Moss, and
  hands it to the agent through the hook or channel, not as typed text. Outside content can no
  longer pass as the person. For terminal agents without hooks the old risk remains, and the screen
  labels those conversations.

## 3. Security for full reach

### 3.1 The real risk

Live terminals are not the only remote shell. A coding agent with shell tools, in auto mode, will
run whatever a message asks. So a stolen Moss session that can **send to such an agent** is already
a remote shell. The guards below cover sending as well as terminals.

### 3.2 Three levels of access

| Level     | What it allows                                                                            | What it needs                                                                                                                                        |
| --------- | ----------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Look**  | Read chats, lists, tasks, artifacts                                                       | Signed in                                                                                                                                            |
| **Talk**  | Send to agents, react, answer asks, accept tasks, start scheduled runs                    | Signed in **on an approved device**                                                                                                                  |
| **Drive** | Live terminal (type, attach), run a program, write a file, change a space's approval mode | Approved device **and** a fresh sign-in in the last 15 minutes, signed by that device's key or passkey; unlocks for 30 minutes idle, 4 hours at most |

- **Approved devices.** The first device is approved at account setup. A new browser or phone
  stays at Look until it signs in again and is then confirmed from the owner's email or an
  already-approved device (Ben, 2026-12-18). Ring pairing already requires a signed-in browser
  session to approve an Android or recording pairing code (read in code,
  `shell/app/src/companion.rs`, `safety-core/src/auth.rs`). The harness enrols only keys an
  enrolled device signed (below), so how an email-confirmed device reaches Drive is left to the
  stage 5 spec.
- **Drive is checked twice.** The server checks the session; the harness checks a signature from
  the device's own key. The phone and desktop apps keep that key in the operating system's key
  store. A browser uses a passkey. So a stolen cookie alone cannot open a terminal. Proposed;
  nothing like it exists today (searched, not found).
- **The harness keeps its own device list.** The first device is enrolled into the harness on the
  machine itself, when the harness account is created (2.2). After that, the harness accepts a new
  device key only when an already-enrolled device has signed it. The Moss server passes these
  approvals along but cannot add a device. So a compromised Moss server cannot open a terminal on its own, provided the server and the
  harness run as different accounts (2.2). A person whose first device is
  not at the server enrols it by comparing a short key code with the admin who creates their
  harness account; the stage 5 spec settles the exact steps.
- **What a compromised server can still do.** It can still send messages at the Talk level, and an
  agent in auto mode will act on them (3.1). The device check protects terminals, not chat. Question
  1 in section 8 decides how far to extend it.
- **Fresh sign-in.** Web Moss has no step-up sign-in today (searched, not found). The desktop app
  has an operating-system re-authorisation for the recovery sheet (read in code,
  `keystore/src/reauth.rs`), a precedent for the desktop half.
- **Alerts.** A Drive unlock or a newly approved device posts a chat message to the owner, which
  the phone announces (following the "Moss talks only through chat" ruling).

### 3.3 Owner only, no admin bypass

- A person's harness, sessions, terminals and chats belong to that person. The link grant names
  one owner; the harness refuses any other.
- An admin can turn the feature on, grant server tools (2.3), approve the account helper and
  remove a person. An admin cannot read, talk to or drive anyone else's sessions through Moss. No
  admin route exists to mint a grant for another person.
- Chat records sit on owner-only rows under row-level security, like Moss chat today (read in
  code, `chat-store/src/lib.rs`).

### 3.4 Audit trail

- Every Talk and Drive action writes a line to the owner's activity log: what, which session,
  which device, when. Never message text, keystrokes or terminal output.
- The admin's server log keeps fixed sentences only, so stored details never reach the page as
  free text (read in code: today's server log does this, `shell/app/src/activity_settings.rs`).

### 3.5 Secrets

| Where a secret could leak | Guard                                                                                                                                                                                                                     | Mark                                                              |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| Command lines             | Never. Herdr core's terminal record repeats the command line (read in code, schema). Secrets go in the launch environment, as the runner does today (read in code, `agents/src/credential.rs`).                           | Read in code, then proposed                                       |
| Live terminal output      | A program can print a secret. The harness replaces every secret value it injected with a mask before bytes leave it. This catches exact copies only; an encoded or split copy gets through.                               | Proposed; partial by design                                       |
| Chat steps and text       | Pass through Moss's secret cleaner before the browser or storage sees them. Step labels are cleaned today (`shell/app/src/chat_steps.rs`); streamed text is cleaned per the comments; cleaning before storage is proposed | Read in code (labels); stated (streamed text); proposed (storage) |
| Logs and job payloads     | Payloads carry ids only (2.4). Logs carry fixed sentences (3.4).                                                                                                                                                          | Read in code (existing jobs)                                      |
| Prompts                   | Secrets are used by name. An agent asks for a secret by name and gets it in its process, never in its context.                                                                                                            | Stated (herdr-secret's design)                                    |
| Phone cache               | No secret or terminal content is cached on the phone (5.2).                                                                                                                                                               | Proposed                                                          |

"Secrets never reach the front end" cannot be absolute for a live terminal, because the person can
type a command that prints one. The masking keeps accidents out; the Drive level limits who can
type.

### 3.6 What the server's owner can see

Root on the server machine can read every account's files, including another person's chats and
secrets in their harness home. Moss cannot prevent that and does not claim to. A person who needs
protection from the server's owner should run their harness on their own computer (2.1).

## 4. Chats and memory

- **Every agent chat becomes a Moss conversation**: the assistant, each space coordinator, each task
  agent. Each has a kind and a space, on owner-only rows, beside Moss chat in the same store.
- **What is stored**: structured turns from the link (the person's message, the agent's reply, step
  labels, asks and answers, origin marks). **Not** terminal scrollback. A turn passes the secret
  cleaner before it is written.
- **Search**: the same text and meaning search Moss chat has, using the on-device embedding model
  in the server (stated, `on-device/`).
- **Recall**: the Moss assistant can search the owner's agent chats with an owner-scoped tool, so
  "what did the Rust coordinator decide about the database?" works.
- **Notes**: the daily chat archive writes each day into the linked notes folder (stated,
  `host-jobs/src/archive_job.rs`). It gains one section per space. Fact extraction already turns a
  saved turn into memory (stated, `host-jobs/src/extract_facts.rs`); it runs on agent turns too, with
  a per-space switch, because coding chatter makes poor personal facts.
- **Export and delete** include agent chats.
- **Old chats**: a one-time import at migration (stage 1) reads the person's existing agent session
  logs as that person and writes turns through the same cleaner. It runs once. The stage 1 to 3 bridge (section 6) and the no-hook fallback (2.6) are the
  other places that read files, and neither is in Moss itself.

## 5. Phone

### 5.1 Speech on the phone

- **Speech to text**: Fluid Speech Mini in the phone app. On the ring test it matched Fluid Pro's
  accuracy and gave the same text on CPU as on GPU (stated, 2026-12-18 ring speech test). Its speed
  on a phone is untested, so the first build step is a phone speed test.
- **Spoken replies**: an on-phone voice. The phone's built-in voice is the fallback; a small
  on-device voice model is chosen after the speed test. Not yet chosen.
- **Ring clips** are transcribed on the phone, not sent to the server as audio.
- **Server fallback**: Fluid Speech Pro on the server for the browser and desktop app, and for a
  phone too slow for Mini.
- The app credits "Fluid Speech by FluidVoice" (1.2).

This needs a native layer in the phone app. The approved Android plan opens the Moss site inside
the app (stated, F150 section 2); speech and the offline cache sit beside that view.

### 5.2 What works offline

| Works offline                                   | Needs the server                                      |
| ----------------------------------------------- | ----------------------------------------------------- |
| Dictate a message (speech to text on the phone) | Running any agent or module                           |
| Queue messages to the assistant or an agent     | Answering asks (they expire after 10 minutes, stated) |
| Read recent conversations from a cache          | Search beyond the cache, recall                       |
| Hear cached replies read aloud                  | Talk and Drive levels of anything                     |
| Record and transcribe a voice note              | Live terminals (never cached, never offline)          |

- The cache holds only the owner's recent conversations, encrypted with the phone's key store.
  Signing out wipes it.
- This **amends** the server and app split spec, section 10, which says "There is no offline mode
  and no writes are queued". The amendment covers the phone only.

### 5.3 Sync when back online

- Each queued message carries an id made on the phone, so a resend never posts twice.
- Messages send in order when the connection returns.
- **Stale commands are held, not sent.** A queued message older than 30 minutes, or one aimed at an
  agent that has since finished or moved on, waits for the person to send or drop it. A command
  dictated an hour ago must not run unseen.
- Queued sends still need the Talk level when they arrive, so an unapproved phone cannot queue its
  way in.

## 6. Migration

Each stage is useful alone. herdr core keeps running until stage 4 and the herdr window until
stage 5. Ben can stop at any stage.

In stages 1 to 3 the link is served by a **bridge**: a small Moss program running as Ben's account
beside herdr core. It speaks the versioned link to Moss and talks to herdr core and herdr's stores
behind it. It is the only part that reads herdr's files, and it goes away in stage 4.

| Stage                               | What changes                                                                                                                                                                                                                                                                                                                                                                                         | Useful because                                                |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| **1. See and remember**             | The bridge runs beside Ben's herdr core as his account. Moss lists his spaces, tasks and artifacts and shows each chat. Old chats are imported (section 4). **Name-compatible stand-ins** for `hc send`, `herdr-task`, `herdr-artifact` and `herdr-secret` are ready but not yet switched on.                                                                                                        | Search and recall across all agent chats; spaces on the phone |
| **2. Talk back**                    | Send, react, answer asks, accept tasks, open artifacts from Moss and the phone. Approved devices and the Talk level go live.                                                                                                                                                                                                                                                                         | Run the fleet from Moss and the phone                         |
| **3. Moss owns the records**        | Tasks, artifacts, spaces and secrets move into Moss. The stand-ins switch on: the same commands, same arguments, now talking to Moss. Agent briefs and Ben's global rules need no edit.                                                                                                                                                                                                              | One record; Moss search over tasks and artifacts              |
| **4. Moss's own harness and Drive** | moss-harness (forked herdr core) replaces herdr core and the bridge for Ben. The Moss server moves to its own service account first. Ben's devices are enrolled into it. Live terminals go live in Moss and the phone behind the Drive level. Scheduled runs and autopilot move to Moss's job queue. The harness keeps herdr core's protocol, so the herdr window can still attach until it retires. | Everything the herdr window does, from Moss                   |
| **5. Other people**                 | Other people get their own harness accounts. The herdr window retires when Ben says so.                                                                                                                                                                                                                                                                                                              | Moss replaces herdr; other people can use it                  |

Nothing is lost at any step:

- **Spaces** are folders and worktrees. They stay where they are; Moss records point to them.
- **Tasks** import from herdr's per-space task stores with their ids, so task keys like JS-719 keep
  working.
- **Artifacts** import with their recipes and pictures; their old links redirect.
- **Secrets** move by name into Moss's key store, never shown on the way.
- **hc chat**: messages between agents become turns in the receiving conversation with an "agent"
  origin. The `hc send` stand-in keeps the same address form.
- **Reversal**: until stage 4, switching the stand-ins off returns Ben to herdr as it was. After
  stage 4, herdr core can be started again on the same folders.

## 7. Screens that need mockups

Ben approves these before any build starts.

1. **Conversation list**: the assistant, spaces, coordinators and task agents, with level and engine
   shown.
2. **Agent chat in the drawer**: a coordinator or task chat, with origin marks, asks and the "open
   terminal" action.
3. **Live terminal**: desktop and phone, with the Drive lock state and time left.
4. **Drive unlock**: fresh sign-in and the device key or passkey step.
5. **Devices**: approve a new device, list and remove devices.
6. **Spaces**: list, create, link a folder or machine.
7. **Tasks and artifacts**: the task board and an artifact view inside Moss.
8. **Assistant engine** setting in AI settings.
9. **Server tools** (admin): register a tool secret or group, grant it to people, with the root
   warning for the container engine.
10. **Harness accounts** (admin): add a person's harness, the polkit step, its status.
11. **Activity log** entries for Talk and Drive actions.
12. **Phone**: offline banner, queued messages, the stale-message hold, voice on and off.
13. **Migration**: import from herdr, progress, the switch-over for the stand-ins.

### Mockups

Static mockups of all 13 screens, made-up data, built on the shipped shell CSS:
[2026-12-18-moss-as-agent-harness-design/index.html](2026-12-18-moss-as-agent-harness-design/index.html).
The index lists what the mockups decided and what stays open for Ben.

- Screens use "agent account" for a harness account; it is the plainer word for people.
- Spaces, agent tasks, artifacts, the terminal and migration live under a new **Agents** sidebar
  item.
- Server tools is a new admin settings page; agent accounts are a section of People.
- The phone screens follow Material 3 in Moss colours.

Ben's review of the mockups (2026-12-18) set the conversation list:

- Moss keeps one long-running main chat; side chats cover single topics.
- Below Moss, the list shows one coordinator per space. Ben talks to coordinators, not task agents.
- Under each coordinator, its tasks show read-only at a glance, as the herdr task panel shows them
  (key, title, state, status line).
- Expanding a space reaches each task agent's chat and the task board. Task agent chats are not
  top-level rows.
- Task rows show the statuses the task panel shows today, with steady dots. Nothing pulses.
  - Working is yellow.
  - Needs you is red. It is answered through the coordinator, not from the task row.
  - Ready is green. Accept happens there and stays the person's decision.
  - Merging is green with a Merging label.
  - To do, Queued and On hold are plain grey.
  - Done tasks drop off the list.
- An agent that goes idle or stops, or a merge that fails, keeps the task yellow and goes to the
  coordinator. None of these turn a task red.
- The drawer stays docked on desktop. On the phone, opening it fills the screen.
- Status dot colours are theme tokens (working, needs you, ready, waiting). Theme settings let each
  person change them. Ready defaults to a brighter, readable green.

Ben's answers to the mockups' open questions (2026-12-18):

- A new space keeps its facts to itself until its sharing switch is on. Main Moss sees every space,
  as chief of staff.
- Devices move under You, and each person sees their own. An admin also sees everyone's.
- A new device needs a fresh sign-in, then a confirmation from email or an already-approved device.

## 8. Questions for Ben

Each has options; the recommendation is first.

1. **Who may tell an auto-mode agent what to do?** Section 3.1 explains why sending to such an
   agent is as strong as a terminal.
   - (a) Sending needs an approved device (Talk level); a new device reads only until approved.
     **Recommended.** One approval per device, then no extra prompts.
   - (b) Sending to an agent in auto mode needs the Drive level too. Safest, but you would re-sign
     in every few hours to talk to your fleet.
   - (c) Any signed-in session may send. Simplest; a stolen session runs anything.
2. **How are people kept apart on the server?**
   - (a) A server account per person, created through the Moss helper with the machine admin's
     approval. **Recommended.** Strongest boundary that keeps terminals working.
   - (b) A namespace sandbox per person inside Moss's own account. Less setup per person, but still
     needs a root-installed profile on this server and is unproven.
3. **How far should Moss fork herdr?**
   - (a) Fork herdr core into the Rust tree as the harness; rewrite the service layer in Rust;
     keep the window as reference only. **Recommended.**
   - (b) Run herdr core unchanged as a separate program and build only the service layer in Moss.
     Less code to own, but Moss cannot add origin marks or the harness-side device check to the runtime.
4. **Should fact extraction run on agent chats?**
   - (a) Yes, with a per-space switch, off by default for coding spaces. **Recommended.**
   - (b) Yes, everywhere.
   - (c) No; agent chats are searchable and recallable but never become facts.

## 9. Next step

No build starts from this note. Once Ben approves the direction and answers section 8, the next
steps are mockups of section 7, a spec for stage 1, and a phone speed test for Fluid Speech Mini.

## Assumed, not proven

- herdr core's crates can be vendored and built inside the Rust tree without large changes.
- Claude Code's hooks can carry every prompt, ask and reply to the harness with exact inputs.
- Separate server accounts keep live terminals, scheduled runs and server tools working with the
  harness as designed (no proof run yet).
- macOS can host hidden per-person harness accounts with admin approval.
- Fluid Speech Mini runs fast enough on a phone.
- Masking injected secret values in terminal output catches exact copies without breaking terminal
  programs.
- Importing herdr's task, artifact and secret stores keeps every id and link.
- The harness can check a browser passkey itself, without trusting the Moss server.
- The Moss server can move to its own service account without breaking modules, sign-ins or
  backups.
- A forked harness can keep herdr core's protocol, so the herdr window still attaches to it.

## Not in scope

- Building anything, or changing herdr, Moss or any running server.
- A shared Windows server.
- Moving the ring server's meetings, notes and recordings into Moss (separate work).
- Publishing the harness for anyone but Moss.
