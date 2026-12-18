# Moss chat on herdr core

- Status: **Superseded as a proposal by `2026-12-18-moss-as-agent-harness-design.md` (F151).**
  Ben's answers to section 6 overturned its recommendations. Kept as the study of what herdr
  offers.
- Task: JS-718 (F150)
- Date: 2026-12-18
- Scope: Rust Moss (`rust-spike/`), herdr core and the herdr service layer above it, the phone app

## Ask

Ben's idea is that Moss chat runs on herdr core, the harness that already runs his coding agents in
terminals. Moss chat becomes the same kind of chat, shows his other herdr spaces too, and so becomes a
new front end for his agents. Every person on a shared Moss server gets their own herdr session, with
privacy designed properly. The phone app (today a separate ring app with its own server) moves onto
Moss chat, and sending photos to Moss builds on this.

This note studies what herdr offers, how Moss chat works now, three ways to join them, privacy for
several people, and the phone. It ends with questions for Ben.

The note recommends a softer first step than the idea as stated. Moss keeps its own chat engine for
the Moss assistant, and Ben's herdr spaces appear beside it in the same chat list (option 1). Running
the Moss assistant itself inside herdr core is option 2. That would become the better choice once
herdr can pass an agent's tool asks to Moss with their exact inputs, so Moss's approval rules still
hold.

Every security statement is marked **read in code** (the code or the published schema that defines
it was read on 2026-12-18), **stated in comments** (the source's own comments say so, but the code
that acts on it was not followed) or **assumed** (likely, not checked). The "Assumed, not proven"
list at the end collects the last kind.

## 1. What herdr offers a front end

### 1.1 Two layers

Herdr is two layers, and they differ in how much a front end can rely on them.

| Layer             | What it is                                                                                                                                                     | Contract                                                                                                                                      |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| **herdr core**    | The terminal runtime (`hc`). Runs programs and agents in terminals that outlive any window.                                                                    | Published. JSON-RPC 2.0 over a local socket, full schema from `hc schema` (OpenRPC), "protocol generation 1", stable error kinds. Apache-2.0. |
| **service layer** | The herdr window's shared scripts, the always-on background service that also serves the web app, and the command-line tools for tasks, artifacts and secrets. | None. No published schema. Data lives in files under the person's home folder. Changes with every release of the fork.                        |

The older `herdr` program (a terminal workspace manager with named sessions) came first. The
current setup runs everything through herdr core, and the window is only one client of it.

### 1.2 herdr core: the stable part

Read in code (`hc schema`, version 0.1.23):

| Area      | Methods                                                                                                                            | Use for a front end                                         |
| --------- | ---------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| Terminals | run, list, get, read (screen plus history), attach (raw stream), send, keys, wait, interrupt, kill, label, keep                    | Start an agent, send it a message, read its screen, stop it |
| Files     | put (a file beside a terminal, such as a pasted picture), file read, write and edit                                                | Hand a photo to an agent; read an agent's session log       |
| Commands  | machine exec (run one program, get its output)                                                                                     | Call the task and artifact tools                            |
| Documents | doc get and set (versioned JSON, at most 1 MiB)                                                                                    | Small shared state, such as a list of spaces                |
| Events    | events subscribe (terminal created, finished, status, turn, title, labels, doc changes; a heartbeat; a fresh snapshot after a gap) | Live updates without polling                                |
| Machines  | add, list, connect, rename, remove (other machines over ssh)                                                                       | Reach agents on another computer                            |

Facts that shape the design:

- **Access is by operating-system account.** The socket sits in the person's private runtime folder
  (owner-only permissions). The schema has no sign-in method. Whoever can open the socket can run any
  program and read or write any file as that account. Read in code.
- **Named sessions.** The socket is named `default`, and the schema lets a client pick "the hc
  session" on a machine. So one account can hold more than one named core. Read in code (schema);
  not tried here.
- **A terminal's record repeats its command line** (the Terminal record has an `argv` field). It
  also tracks the first message sent to the agent, and the schema says the core keeps a first message
  that was not sent. A secret must never go in either. Read in code (schema) for the command line;
  stated in comments for the kept first message. The record does not list
  the environment, but any program running as the same account can read another's environment.
  Assumed (standard Linux behaviour).
- **Platforms.** The schema describes Windows behaviour (its shell, its logout) and a Homebrew
  install, so herdr core targets Linux, macOS and Windows. Read in code (schema). Only the Linux
  build was seen running.

### 1.3 The service layer: where chat actually lives

Chat, reactions, spaces, tasks, artifacts, push, voice and sign-in all live in the service layer,
not in herdr core. Sign-in and reactions are read in code; the rest is stated in the service's
comments and the shared scripts:

| Feature            | How it works today                                                                                                                                                                                                                                                                                           |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Chat history       | Read from the agent program's own session log on disk. Only Claude Code and Codex logs are understood.                                                                                                                                                                                                       |
| Sending a message  | Pasted into the agent's terminal and Enter pressed, after any draft the person is typing.                                                                                                                                                                                                                    |
| Reactions          | A plain text line, `<hc from="person" reaction="…" to="…"/>`, pasted into the terminal like a message.                                                                                                                                                                                                       |
| Asks and approvals | Claude Code's permission hook writes a request file; the window or web card writes an answer file; the first answer wins. Claude only.                                                                                                                                                                       |
| Spaces             | A folder on a machine with its own coordinator agent. Kept by the window, or in the service's own shared document when there is no window.                                                                                                                                                                   |
| Tasks              | The task tool (`herdr-task`), one store file per space. Each task runs as an ordinary agent in its own git worktree.                                                                                                                                                                                         |
| Artifacts          | The artifact tool (`herdr-artifact`), a registry folder per account. Recipe artifacts draw on the web and in the window.                                                                                                                                                                                     |
| Secrets            | The secret tool (`herdr-secret`): used by name, a masked card to ask for one, an owner-only vault file.                                                                                                                                                                                                      |
| Files and photos   | The web app uploads up to 25 MB into a folder the service owns, then the path goes into the message. Another machine's agent gets a copy via herdr core.                                                                                                                                                     |
| Phone surface      | The service serves a web app with push alerts (Web Push), a voice call, dictation and a browser relay.                                                                                                                                                                                                       |
| Sign-in            | Three ways in. On the machine, a token file in the owner's home. From the private network, the network's login header must be the machine owner's. From the home network, a second plain-http listener with **no sign-in**: anyone on the same home subnet gets in. That listener is on unless switched off. |

Other front ends already exist. A small connector lets the Claude app list Ben's agents, send to
them and read recent output, with its own sign-in. That shows the shape of an outside client.

### 1.4 What this means

herdr core is a good, stable base for running agents. Everything a chat screen needs sits one layer
up, has no contract, and knows only one person: the owner, or anyone on the owner's home network.
Any plan has to say which layer Moss leans on.

## 2. How Moss chat works today

The 2026-12-16 spec (`2026-12-16-moss-chat-like-claude-code-design.md`, section 1) describes one turn
end to end. The parts that matter here:

- **Structured agent driving.** The chat runner keeps one agent process per account. It drives
  Claude Code through its stream mode, OpenCode through the Agent Client Protocol, and Codex through
  its app-server protocol. Every permission ask arrives as a structured request with the real tool name and
  inputs. Read in code (`agents/src/claude.rs`, `agents/src/acp.rs`, `agents/src/codex.rs`).
- **Approvals tied to exact inputs.** The server matches each approval to the person, turn, module,
  tool and exact inputs. Raw parameters never reach the browser. Cards expire after 10 minutes.
  Stated in comments (`shell/app/src/chat_approvals.rs`, `agents/README.md`).
- **Tools.** Each turn offers the installed modules' tools and a few built-ins through a Moss tool
  gateway with a fresh lease. Module calls run on the server as the signed-in person.
- **Provider-agnostic AI.** Each account uses its own agent sign-in or configured model; the runner
  never hardcodes one.
- **Confinement.** On Linux, Landlock keeps one account's agent inside its own folders. It covers
  files only, not the process list or session bus. macOS and Windows have none yet. Read in code
  (`agents/src/confine.rs`).
- **Chat record in Postgres.** Conversations, messages, replay, summaries, memory recall, the daily
  archive and export all sit on owner-only rows under row-level security. Read in code
  (`chat-store/src/lib.rs`, `shell/app/src/chat_saved.rs`).
- **Attachments.** Uploads go into the owner's vault and are read through an owner-scoped tool.
  Read in code (`shell/attachments/src/lib.rs`).
- **Secrets.** The server sends the agent's credential to the runner over a private socket (stated
  in comments). The runner hands it to the agent in its launch environment, not its command line.
  Read in code (`agents/src/credential.rs`). Step labels and streamed text pass through a secret
  cleaner before the browser sees them. Read in code for step labels (`shell/app/src/chat_steps.rs`);
  stated in comments for streamed text.
- **Phone today.** The approved Android plan (2026-10-25) opens the Moss site inside the app. Moss
  already has ring pairing routes. The ring app (Aside) still talks to its own separate server,
  which runs one long-lived Claude Code per person. Read in code (`shell/app/src/companion.rs`, the
  ring app's README).

### 2.1 The main mismatch

Moss and herdr run the same agent programs in two different ways:

- Moss talks to an agent **as a program with a structured channel**. It sees every tool ask with its
  real inputs and answers it.
- Herdr runs an agent **as a program in a terminal**. It pastes text in and reads the agent's own log
  file back. Approvals come only through Claude Code's hook.

Moss's approval rules, its outside-content rule and its secret cleaning all depend on the structured
channel. A terminal-driven agent loses most of them unless herdr gains a structured path.

## 3. Ways to put Moss chat on herdr

### 3.1 Ranked options

| Rank | Option                                                                                                                  | Effort      | Keeps Moss's rules for Moss chat                     |
| ---- | ----------------------------------------------------------------------------------------------------------------------- | ----------- | ---------------------------------------------------- |
| 1    | **Moss is a herdr client.** Moss chat keeps its own engine; herdr spaces appear beside it through a published herdr API | Medium–high | All                                                  |
| 2    | **Moss's assistant runs inside each person's herdr core**                                                               | High        | Some, only after herdr gains a structured ask path   |
| 3    | **herdr core embedded in the Moss server**                                                                              | Very high   | Same as option 2, plus a fork of the runtime to keep |

### 3.2 Option 1: Moss is a herdr client (recommended)

What changes:

- The service layer gains a **published, versioned front-end API** (chat pages, send, react, answer
  asks, tasks, artifacts, events), written down the way herdr core's schema is. Ben owns the fork,
  so this is in his hands. The API also gains sign-in for a client that is not the machine owner.
- Moss adds **one place that lists the person's conversations**: the Moss assistant first, then each
  herdr space's coordinator and task agents. Picking a herdr space opens its chat in the same drawer
  look, through that API.
- Each person **links their own herdr** to Moss. The link holds an address and a connection
  credential, sealed like provider secrets.

What Moss keeps:

- The Moss assistant is unchanged: approvals, module tools, provider-agnostic AI, the Postgres
  record, recall, archive and export.
- Herdr spaces follow herdr's own rules, and the screen labels them as herdr conversations.

Risks:

- The herdr API does not exist yet. Until it does, Moss would read terminals and log files through
  herdr core directly. That copies the service layer's logic into Rust and breaks when it changes.
- Two kinds of conversation in one list can confuse people about which rules apply. Labels and
  mockups must settle that.
- Linking Ben's own herdr gives Moss a route to an account that runs unconfined agents (see 4.3).

### 3.3 Option 2: Moss's assistant runs inside each person's herdr core

What changes:

- The chat runner stops starting agents itself. It asks the person's herdr core to start their
  Moss assistant as a herdr agent, so it shows up in the window, on the phone and in Moss alike.
- One herdr core per Moss person, made and owned by Moss (see 4.2 for where it lives).
- The chat record either moves to the agent's log file or is written twice (log and Postgres).

What Moss keeps:

- Module tools, if the agent loads Moss's tool gateway as before.
- Approvals for module tools, because those still pass through the server.
- Approvals for the agent's own tools (shell, file writes) only for Claude, through herdr's hook,
  and without Moss's exact-input matching, unless herdr gains a structured ask path.
- OpenCode and API-key chat have no terminal log herdr understands, so they would need new readers.

Risks:

- The agent can no longer use the structured stream mode, because herdr drives a terminal. Moss
  loses live steps, token counts and secret cleaning of streamed text unless herdr provides them.
- Replay, summaries, recall and export are built on Postgres rows. Moving the record to log files
  rebuilds all of them.
- Confinement moves from around the agent to around a whole herdr core, and today's Landlock rules
  cannot keep several people's cores apart (see 4.2).

### 3.4 Option 3: herdr core embedded in the Moss server

What changes:

- herdr core becomes a library inside the Moss server instead of its own program.

Why it ranks last:

- herdr core is shipped as a program with a socket API. A library form means keeping a fork of the
  runtime.
- The chat, tasks and artifacts layer is TypeScript and would still be missing.
- It brings every risk of option 2 and adds platform work on Windows and macOS.

### 3.5 Recommendation

Build option 1 in stages, each useful alone:

1. **Owner's spaces in Moss, read-only.** Ben links his herdr; Moss lists his spaces and shows each
   chat. Proves the link, the privacy story and the look.
2. **Talk back.** Send, react, answer asks, accept tasks, open artifacts, from Moss and the phone.
3. **Published herdr front-end API.** Moss moves off direct terminal and file reads.
4. **Other people.** Each links their own herdr, on their own computer or a separate server
   account.

Revisit option 2 only when herdr has a structured ask path that matches Moss's approval rules.

## 4. Several people, and privacy

### 4.1 Rules that hold

- Private by default: one person's herdr is never shown to another unless they share it.
- No admin bypass: a Moss admin can configure the feature but cannot read anyone's herdr chats,
  files or secrets through Moss.
- Secrets never reach the browser, logs, job payloads or prompts.

### 4.2 Where each person's herdr lives

The strength of the boundary depends on where the agents run.

| Where                                          | Who enforces the boundary    | Strength                                                                                      |
| ---------------------------------------------- | ---------------------------- | --------------------------------------------------------------------------------------------- |
| The person's own computer, linked to Moss      | Separate machines            | Strongest. The Moss server's owner cannot see in.                                             |
| A separate OS account per person on the server | The kernel                   | Strong against other people. The server's owner, with root access, can still read everything. |
| Several cores inside Moss's own account        | A sandbox per core, untested | Unknown until proven. Today's Landlock rules cannot do it.                                    |

Moss's current Landlock rules cannot keep several herdr cores apart under one OS account. The runner
keeps confined agents away from the terminal devices, because opening them reaches every terminal of
that account. A herdr core must open new terminals, so these rules would have to allow exactly that.
Read in code (`agents/src/confine.rs`). A sandbox that gives each core its own private terminal
devices, such as bubblewrap (which Claude Code's sandbox already uses for the ring agent's shell
commands), might work. Nobody
has tried it with herdr core.

Creating an OS account per person normally needs an administrator of the machine. Moss runs as an
ordinary account, so it cannot do that by itself. Assumed.

The recommendation is the person's own computer by default, and a separate server account when they
have none. The screen tells each person plainly which one they have.

### 4.3 What the server owner and the admin can see

- **Moss admin role.** Can turn the feature on or off, see that a person has a link, and remove a
  link. Cannot open a link, read its chats, or use its credential. Enforced by Moss's row-level
  rules on the link records.
- **The person who owns the server machine.** Can read any file on that machine, including another
  person's herdr logs, if their herdr runs there. Moss cannot prevent that, and the note does not
  claim it does. The only protection is running your herdr on your own computer.
- **Ben's own spaces.** His herdr runs as his own account, unconfined. A link from Moss is a route
  to full control of that account, so a stolen Moss session would be a remote shell. Proposed
  limits:
  - owner-only and opt-in, with a fresh sign-in to create the link;
  - Moss may read, send, react, answer asks and handle tasks and artifacts; it never calls herdr
    core's run-any-program or write-any-file methods;
  - every send from Moss is recorded in the person's own activity log;
  - the link signs in; it never uses the herdr web app's home-network listener, which has no
    sign-in.
- **The home-network listener.** Today anyone on the same home network can open the herdr web app
  with no sign-in (see 1.3). On a Moss server shared by a household, that lets one person open
  another's herdr. Anyone whose herdr is linked to a shared Moss should switch that listener off.

### 4.4 Chats, files and secrets

- **Chats.** Herdr chats stay in the agents' own logs and are read live. Moss does not copy them
  into Postgres, so Moss search, memory and export do not include them (question 6).
- **Files and photos.** A photo for a herdr agent goes from Moss straight to herdr core's
  file-beside-the-terminal method. Moss keeps it only in the sender's own vault, if at all.
- **Secrets.** Herdr's secret vault stays on the herdr side. When an agent asks for a secret, the
  masked card in Moss posts straight to herdr and Moss never stores or logs the value. Nothing
  secret goes on a command line (see 1.2).
- **Logs and alerts.** Moss server logs record which link and which action, never message text.
  Push alerts carry a title only.

### 4.5 Forged messages

Herdr marks the person's reactions and notes with plain text lines in the terminal. An email, web
page or file the agent reads can contain the same line, and the agent cannot tell the difference.
Moss's outside-content rule depends on knowing what came from the person. Option 1 must either
accept herdr's rule for herdr conversations or get herdr to mark person input in a way outside text
cannot copy. This note flags the risk and does not solve it.

## 5. Phone

Today the ring app pairs with its own server by a one-time code and a device token. It sends ring
voice clips for speech-to-text, gets streamed replies, and can speak replies back. Read in code
(ring app README and server routes). The approved Android plan opens the Moss site inside the app.
The brief already settles that the phone app moves onto Moss chat. The proposal below says how.

- **One pairing.** The phone pairs with Moss through Moss's existing ring and device pairing, not a
  second server.
- **Same chat.** The phone shows the same list as the Moss drawer: the Moss assistant and the
  person's linked herdr spaces.
- **Photos and links.** A photo goes into the person's Moss attachments, then either to the Moss
  assistant through its owner-scoped attachment tool, or on to a herdr agent through herdr core's
  file method with the path in the message. A link is plain text.
- **Voice in.** A ring clip or phone recording is turned into text on the server, then sent as a
  normal chat message.
- **Voice out.** A reply can be spoken on request, through the same speech step the ring server uses
  today, moved into Moss.
- **Alerts.** Moss's own push announces the chat message, following the ruling that Moss talks only
  through chat.
- The ring server's own Claude agent retires once Moss chat covers what it does. Its meetings,
  phone notes and recordings move to Moss modules; that is separate work.

## 6. Questions for Ben

Each has options; the recommendation is first.

1. **Which engine runs the Moss assistant?**
   - (a) Moss's own runner stays; herdr spaces show beside it in the same chat list. Keeps every
     Moss rule. **Recommended.**
   - (b) The Moss assistant moves into each person's herdr core now. One harness everywhere, but
     Moss loses exact-input approvals and secret cleaning until herdr gains a structured ask path.
2. **Where does another person's herdr run?**
   - (a) On their own computer, linked to Moss; a separate server account if they have none.
     Strongest privacy. **Recommended.**
   - (b) Always a separate account on the shared server. Easier for the person, but each account
     likely needs someone with administrator rights to create it (assumed), and the server's owner
     can read it.
   - (c) Inside Moss's own account on the server, each core in its own sandbox. Easiest setup, and
     closest to the 2026-12-15 ruling that easy setup beats extra security, provided row-level
     security, private by default and secret handling still hold. So it needs a proof first that
     the sandbox really keeps cores apart.
3. **How much can Moss do in Ben's own spaces?**
   - (a) Read, send, react, answer asks, tasks and artifacts. No run-any-program or write-any-file.
     **Recommended.**
   - (b) Everything the herdr window can, including live terminals. Most useful; a stolen Moss
     session becomes a remote shell.
4. **What does Moss talk to?**
   - (a) A published, versioned front-end API added to the herdr service in the fork. **Recommended.**
   - (b) herdr core directly, with Moss reading logs and terminals itself. Faster to start; breaks
     when the service layer changes.
5. **Where does the phone's speech step live?** The phone app moving onto Moss chat is settled.
   - (a) Speech-to-text and spoken replies move into the Moss server, and the ring server retires
     once Moss matches it. **Recommended.**
   - (b) The ring server stays as a voice front end that forwards text to Moss.
6. **Herdr chats in Moss's memory.**
   - (a) Read live only; not in Moss search, memory or export. **Recommended.** Keeps one record.
   - (b) Copied into Moss, owner-only, so Moss can search and recall them.

## 7. Next step

No build starts from this note. Once Ben answers, the chosen option gets a real spec, mockups of
every new screen (the conversation list, a herdr chat in the drawer, the link setup, the phone
list), and a task.

## Assumed, not proven

- Named herdr core sessions work as the schema describes (not tried here).
- herdr core behaves on macOS and Windows as the schema describes (only Linux seen running).
- Any program running as the same OS account can read an agent's environment.
- A sandbox such as bubblewrap can keep several herdr cores apart under one OS account.
- Moss cannot create OS accounts by itself.
- The service layer's sign-in can be extended to a second, non-owner client without weakening it.
- The phone's speech step can move from the ring server into Moss.

## Not in scope

- Building anything, or changing herdr, Moss or any running server.
- Moving the ring server's meetings, notes and recordings into Moss.
- A herdr release process or a public herdr API for anyone but Moss.
