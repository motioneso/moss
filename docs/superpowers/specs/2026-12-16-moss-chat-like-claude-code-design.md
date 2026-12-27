# Moss chat should feel like talking to Claude Code

- Status: Approved by Ben 2026-12-16; screens need agreed mockups before UI build
- Task: JS-679 (F111)
- Date: 2026-12-16
- Scope: Rust Moss (`rust-spike/`)

## Ask

Ben, 2026-12-15: "The very first task we need to add after we get LLM subs working is that Moss
should essentially be like talking to you." "You" is his Claude Code coordinator session. Claude
chat now runs on his live Rust Moss server through his own Claude sign-in (JS-676).

Standing rulings this builds on:

- Moss can do anything the app can. It reads its own code and acts through its own API, not a
  hand-written tool per feature (2026-10-05).
- Moss knows its whole app, not only what the app map declares (2026-10-04).
- YOLO and the risk levels decide what asks first. Destructive actions and outside sends always ask.
- Instructions that come from outside the chat (mail, web pages, notes, files) need approval before
  they change anything (2026-10-05).
- Easy setup beats extra security, but RLS, private by default and secret handling still hold
  (2026-12-15).

The Node app already shipped the core of this as "Moss acts through its own app" (issue 3065, spec
`2026-10-05-moss-acts-through-app-design.md`). Rust Moss has not ported it.

## 1. How chat works today in Rust Moss

### 1.1 One turn, end to end

1. The drawer posts the message. `POST /api/chat/messages` returns 202 and the turn runs in the
   background. A second message while one runs gets 409 (`agents/README.md`).
2. The server opens one runner socket per turn and sends a `chat` op: the account, the text, the
   offered tool list, a turn id and the fresh-conversation flag (`shell/app/src/runner_data.rs:258-293`).
   The text is the person's message with framing tags defused, plus a replay block on a fresh agent
   session and an attachment list when files are attached (`shell/app/src/runner_start.rs:91-122`,
   `shell/app/src/runner_start.rs:202-206`).
3. The runner keeps one agent process per account (`agents/src/runner.rs`, "One agent per account,
   ever"). For Claude it runs `claude -p` in stream-json mode with `--permission-prompt-tool stdio`,
   `--permission-mode default`, `--setting-sources ""` and Moss's tools as one MCP server under
   `--strict-mcp-config` (`agents/src/claude.rs:26-66`).
4. The agent runs as the account's own sign-in. `HOME` is the account's sign-in folder, the working
   folder is an empty per-account `work` folder, and `PATH` is fixed to
   `/usr/local/bin:/usr/bin:/bin` (`agents/src/runner.rs:356-428`).
5. Module and app tool calls go back over the socket; the current-time tool runs in the runner
   itself. The server picks the module from the turn's offered
   list and runs it as the signed-in account (`shell/app/src/runner_data.rs:339-380`,
   `agents/README.md`).
6. The turn ends with a `done` event. The server saves the reply (`shell/app/src/runner_data.rs:576`)
   and an activity record listing the tools used (`shell/app/src/runner_data.rs:503-547`).

Limits: a turn stops after 15 minutes, or after 5 minutes idle with no open approval
(`shell/app/src/runner_data.rs:26-31`). The Claude driver also gives up after 3 quiet minutes
inside one turn (`agents/src/claude.rs:15`).

### 1.2 Tools Moss offers

Built by `shell/app/src/chat_tools.rs:64-126` for each turn:

| Tool                          | Source                                                    |
| ----------------------------- | --------------------------------------------------------- |
| current time                  | `agents/src/builtins.rs`                                  |
| mute a check-in topic         | `shell/app/src/chat_mute.rs`                              |
| read an attached file         | `shell/attachments/src/lib.rs:382-391`                    |
| each installed module's tools | module manifests, via `module-host/src/chat_tools.rs:165` |

- The bundled manifests under `modules/` declare about 176 tools. Finance (57), Meals (31) and
  Tasks (23) hold most of them. Backtrack, Email, Meetings and People declare none. What one server offers
  depends on which modules it has installed.
- Nothing is offered for the shell's own screens: settings, AI setup, module install, backups,
  users, diagnostics.

The agent also has its own built-in tools, because the launch does not switch them off. The runner's
policy decides each one (`agents/src/policy.rs:1-14`, `agents/src/runner.rs:646-680`):

| Agent tool family                           | Decision                                                                  |
| ------------------------------------------- | ------------------------------------------------------------------------- |
| file read, search                           | allowed inside the work folder (secret-shaped names ask), asks outside it |
| web search, web fetch                       | allowed for public addresses, asks for private ones                       |
| file write, edit                            | allowed inside the work folder (secret-shaped names ask), asks outside it |
| shell                                       | always asks                                                               |
| subagents, skills, scheduling               | refused                                                                   |
| agent home, `/proc`, `/sys`, `/dev`, `/run` | refused                                                                   |

On Linux with `confine_bin` set, Landlock limits the agent's file access to system folders, its
program, its sign-in folder and its own work, agent-home and run folders (`agents/src/confine.rs`,
`agents/src/runner.rs:394-416`). It covers files only; the session bus and process list are not
confined (`agents/src/confine.rs:98`). An account set to sign in from the person's own home is not
a boundary at all (`agents/src/bin/moss-runner.rs:285-290`). macOS and Windows have no confinement
yet; Ben accepted that risk for phase 1 (2026-12-09).

The work folder starts empty, so nothing points the agent at Moss source or notes. A read outside
the work folder asks the person rather than being refused (`agents/src/policy.rs:275-286`). The
kernel refuses it only where Landlock is active and the target lies outside the allowed folders.

### 1.3 Context the agent gets

- No standing instructions. Nothing tells the agent it is Moss, who the person is, what the app
  holds or how to answer. `agents/src/claude.rs:37-38` says "the chat persona comes from Moss", but
  no code sends one. The text carries only the message, the replay block and attachments.
- On a fresh agent session, the server hands back the saved chat: a memory block, then the rolling
  summary, then the turns after it (`shell/app/src/chat_replay.rs`, `shell/app/src/chat_saved.rs:637-680`).
- The memory block appears only when recall is switched on. It lists saved facts and past chat
  passages found by searching the fixed words "past conversations", not the person's question
  (`shell/app/src/chat_saved.rs:346-385`). It is capped at about 1,500 tokens.
- A session is retired after about 64,000 tokens once a summary fits, or when the person switches
  conversation (`shell/app/src/runner_data.rs:76-87`, `shell/app/src/runner_start.rs:92-120`).

### 1.4 Approvals

- Module tools (`module-host/src/chat_tools.rs:19-31`):
  - read tools run;
  - plain write tools run and show a completed-change receipt, unless the person chose to approve
    that tool;
  - destructive and outbound tools, and tools that pin an approval version, show a card.
- The server matches the approval to the person, turn, module, tool and exact
  inputs before it runs (`agents/README.md`, `shell/app/src/chat_approvals.rs`).
- Agent asks (shell, writes outside the work folder) become permission cards. They expire after
  10 minutes and are voided when the turn ends.
- Attachments in the conversation force a card on every write tool
  (`shell/app/src/runner_data.rs:280-287`).
- YOLO and outside-content marks are not wired. The runner passes `plain_facts()`, "a runner with
  no YOLO switch, outside-content taint or marks yet" (`agents/src/runner.rs:680-684`,
  `agents/src/bin/moss-runner.rs:282`).
- The Rust approval rules already exist for when they are wired. With YOLO on, a conversation that
  read unmarked outside content still asks (`agents/src/approvals.rs:167-174`). That contradicts
  Ben's 2026-10-11 ruling that YOLO beats the outside-content mark (issue 3417). Wiring YOLO must
  follow the ruling.

### 1.5 What the person sees

- The drawer polls the thread every 1.5 seconds. The thread carries messages, a running flag,
  open approvals and completed writes (`shell/contract/src/lib.rs:136-147`).
- The runner sends streamed text and tool start and finish events, but the server drops them
  (`shell/app/src/runner_data.rs:338-415` matches only tool calls, approvals, done and error). So
  mid-turn the person sees a waiting indicator and nothing else, then the whole answer.

## 2. The gap

What Ben does with Claude Code every day, and what Moss chat does with the same request today.

| Ben asks                                                                                   | Claude Code                                                  | Moss chat today                                                                                   |
| ------------------------------------------------------------------------------------------ | ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| "Switch me to the dark theme."                                                             | Finds the setting and changes it.                            | No tool reaches settings, so it explains where the button is.                                     |
| "Why didn't my calendar sync last night?"                                                  | Reads the logs and the code, then says why.                  | Cannot see job history, logs or its own code. It guesses.                                         |
| "How does the briefing pick its stories?"                                                  | Opens the source and explains it.                            | No source to read. It answers from general knowledge.                                             |
| "Install Weather and set it to my town."                                                   | Does both, step by step.                                     | Module install is not offered in chat.                                                            |
| "Go through my overdue tasks, move the stale ones to next week, then tell me what's left." | Works through the list, shows each step, reports at the end. | Can do it if Tasks is installed, but shows nothing until done and stops at 15 minutes.            |
| "What did we decide about the holiday budget last week?"                                   | Searches its notes and past sessions.                        | Recalls only at a fresh session, with a fixed search that ignores the question.                   |
| "Find a good recipe for this and add it to my meals."                                      | Searches the web, then acts.                                 | Web search works. Adding works if Meals is installed. Mostly fine.                                |
| "Remember I'm vegetarian."                                                                 | Writes it down, and uses it next time.                       | Saves it without asking if Memory is installed, but a later chat sees it only at a fresh session. |
| Any answer                                                                                 | Short, plain, leads with the result.                         | Whatever the model writes. Nothing tells it how Moss should sound.                                |

The pattern:

- **Act instead of describe.** Moss only acts where a module wrote a tool. The rest of the app is
  out of reach.
- **Look things up.** Moss cannot read its own code, logs or job history, and it cannot open the
  notes folder directly.
- **Carry a job through.** One turn, 15 minutes, no visible steps, no way to leave it running and
  come back.
- **Report plainly.** Moss has no instructions about who it is or how to talk.
- **Remember.** Saving works. Recall happens once per agent session, and its search ignores what
  was asked.

## 3. Options for closing it

### 3.1 Ranked options

| Rank | Option                                                                                                       | What it gives                                               | Cost                                               | Verdict                                                           |
| ---- | ------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------- | -------------------------------------------------- | ----------------------------------------------------------------- |
| 1    | Port "Moss acts through its own app" to Rust: find an action, read the source, call the action as the person | Reach to every screen and setting, with no tool per feature | Medium: a route list, one call tool, a source pack | Recommended core                                                  |
| 2    | Give Moss standing instructions: who it is, who it is talking to, what is installed, how to answer           | Sounds like Moss, reports plainly, knows the app exists     | Small                                              | Recommended, first                                                |
| 3    | Show the work live: streamed text and a step list in the drawer                                              | Ben sees it working, like Claude Code                       | Small to medium                                    | Recommended                                                       |
| 4    | Long jobs that keep running after the drawer closes, with a progress card and a stop button                  | Multi-step jobs carry through                               | Medium                                             | Recommended, second wave                                          |
| 5    | Recall memory on every turn using the question                                                               | Remembers across chats                                      | Small to medium                                    | Recommended, with a question for Ben                              |
| 6    | Read-only diagnostics: job history, recent errors, connection health, as the person                          | Answers "why did X break"                                   | Medium; overlaps "Moss runs itself" piece 1        | Recommended, after 1                                              |
| 7    | Copy the notes folder into the agent's folders                                                               | Notes look-up through file tools                            | Small                                              | Rejected: bypasses the vault rule. Use a notes tool on the server |
| 8    | A general shell on the server                                                                                | Anything                                                    | Small to build, large risk                         | Not recommended; question for Ben                                 |
| 9    | One tool per feature                                                                                         | Narrow reach                                                | Large and never done                               | Rejected by Ben, 2026-10-05                                       |

### 3.2 Tools and access (options 1, 6, 7, 8)

**Its own API.** Port the three pieces from the Node design:

- Find an action: search a list of the app's routes by plain words. The list is built at startup
  from the shell routes and module manifests. Startup fails if a route has no risk class.
- Read the source: read files from a source pack shipped with the running version, read-only,
  public code only, a few hundred lines per call.
- Call an action: call one route as the signed-in person through the server's own front door,
  with a single-use pass that expires in seconds.

Why this keeps the rules intact:

- The call runs as the person through the same front door as a click, so RLS and private by
  default apply the same way.
- Admin routes stay admin-only. An admin's Moss gains configuration power only, never another
  person's private data.
- These are server tools offered to every agent, so Codex and OpenCode get them too. Nothing
  depends on Claude's built-in tools.
- The pass must be created and used on the server only, never placed in the prompt or a tool
  result. A test must show it failing with that protection removed.
- Routes that return secrets must be on the always-blocked list. Every result must pass the secret
  cleaner. Today it runs on approval cards, module tool results and agent error reports; the new
  call tool has to run it too.

**Its own source.** Installed Moss has no source today. Two ways to ship it are in question 4.

**The notes folder.** A server-side notes tool reads through the vault layer as the person. The
folder is never added to the agent's file access. Note text counts as outside content.

**The web.** Keep the agent's own web search and fetch as they are. Mark a conversation that read a
web page. With YOLO off, writes then ask first. With YOLO on they run, per Ben's 2026-10-11 ruling.
Destructive actions and outside sends still ask.

**Shell.** None by default. "Moss runs itself" lists "no free-form command access to the host" as
a non-goal. See question 1.

### 3.3 Long jobs and progress (options 3, 4)

Wave one, inside today's turn:

- Forward the runner's streamed text and tool events to the drawer instead of dropping them.
- Name each step in plain words from the tool's own description: "Reading your tasks",
  "Moved 4 tasks".
- Keep the waiting indicator only until the first step arrives.

Wave two, a background job:

- A turn that runs past a few minutes becomes a job. The drawer shows a job card with its steps and
  a stop button.
- The job keeps running when the drawer closes. A notification says when it finishes or needs an
  approval.
- No hard time cap. Moss warns about long or costly jobs instead (ruling "no caps that block
  features"). The person can stop it.
- The job queue carries only ids: account, conversation, turn. Never the prompt, tool output,
  private content or secrets.
- One running job per account at first. A new message while one runs asks whether to queue it or
  steer the running job (see the mid-turn steering spec, 2026-10-29).

### 3.4 Approvals and permissions

Keep everything that exists, and wire what is missing:

- Route classes decide. Reads run. Writes run, except that with YOLO off they ask once the
  conversation read outside content. Destructive actions and outside sends always ask, YOLO
  included.
- Wire YOLO and the outside-content mark into Rust. Today's runner passes neither. The Rust
  approval rules also make marked writes ask under YOLO; align them with Ben's 2026-10-11 ruling.
- Mark the conversation when outside content enters: web pages, notes, mail, attachments,
  connected services, recalled memory.
- Approval cards stay as they are. A call-action card shows the action in plain words and the exact
  change.
- Secrets must never reach the prompt. The call tool must strip sign-in headers, keep blocked routes
  blocked and clean every result. Each of these needs a test seen failing without it.

### 3.5 Instructions and memory (options 2, 5)

Standing instructions, sent at the start of each agent session through the server, so every agent
kind gets them:

- You are Moss, this person's assistant. Their name and the date.
- What is installed, and that you can find and call any action through your own API.
- Act when asked to act. Read the source when unsure how something works.
- Answer short and plain. Lead with the result. Say what you changed.

Memory:

- Recall on every turn, searching with the person's question, inside the existing budget. See
  question 2.
- Saving already runs without a card unless the person chose to approve it. Keep that, and tell
  Moss in its instructions to save what the person asks it to remember.

### 3.6 Recommendation

Build in this order:

1. Standing instructions (option 2) and live steps in the drawer (option 3, wave one).
2. Act through its own app, with the source pack (option 1), plus YOLO and the outside-content
   mark.
3. Per-turn memory recall (option 5).
4. Background jobs (option 4, wave two) and read-only diagnostics (option 6).

Each step is useful alone. Step 1 changes how Moss sounds and feels within days. Step 2 closes most
of the gap.

## 4. Questions for Ben

Ben answered all five questions with the recommended choice on 2026-12-16.

1. **Shell on the server.** — **Decision (2026-12-16): (a) None.**
   - (a) None. Moss uses its own API, source and diagnostics only. Recommended, matches "Moss runs
     itself". **(Chosen)**
   - (b) Allowed inside Moss's own work folder, asking every time. On macOS and Windows nothing
     holds it to that folder yet, so it could reach other accounts' files.
   - A shell for admins across the whole server is not offered. It would let an admin's Moss read
     other people's private data, which the project rules forbid.
2. **When Moss looks in its memory.** — **Decision (2026-12-16): (a) On every message.**
   - (a) On every message, searching with what you asked. Recommended, closest to Claude Code. Costs
     a little time and model use per message. **(Chosen)**
   - (b) Only when a chat starts, as today.
3. **Long jobs.** — **Decision (2026-12-16): (a) No time limit, with stop button and warning.**
   - (a) No time limit, a stop button and a warning on long or costly jobs. Recommended, matches
     "no caps that block features". **(Chosen)**
   - (b) Keep a limit but raise it to an hour.
4. **Where Moss's source comes from.** — **Decision (2026-12-16): (a) Shipped inside the app.**
   - (a) Shipped inside the app as a read-only pack for that exact version. Recommended, works
     offline, always matches. **(Chosen)**
   - (b) Fetched from the public repository at the running version. Smaller download, needs the
     internet.
5. **Which agents get this first.** — **Decision (2026-12-16): (a) All agent kinds together.**
   - (a) All agent kinds together, because the new pieces are server tools. Recommended. **(Chosen)**
   - (b) Claude first, the others later.

## 5. Screens

What changes in the chat drawer:

- **Live steps.** Under the person's message, a short list of what Moss is doing, each line in
  plain words, ticking as it finishes. The text streams in below.
- **Job card.** For a long job: title, current step, steps done, a stop button. It stays in the
  conversation and updates when the drawer is reopened.
- **Action card.** The existing approval card, with the action named in plain words and the exact
  change shown.
- **Remembered note.** When Moss saves a memory, the existing completed-change receipt says what it
  saved, in plain words, with undo.
- **Report.** The final reply leads with what changed and links to the screens it touched.
- **No new screens outside chat.** Settings gain one switch only if Ben picks an option that needs
  it.

Any new chat ability or setting updates the app map in the same pull request.

Mockups of each piece, desktop and phone, must be agreed with Ben before any build. Use the design
system skill and the existing chat drawer as the base.

Draft mockups, for Ben to agree: [mockups/moss-chat-like-claude-code/](mockups/moss-chat-like-claude-code/README.md).

## Not in scope

- Building anything. This is a draft for discussion.
- Confinement on macOS and Windows (parked, 2026-12-09).
- Moss changing its own code ("Moss runs itself" piece 4).
