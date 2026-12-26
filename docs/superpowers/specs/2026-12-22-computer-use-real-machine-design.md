# Moss Computer Use on the Real Machine — Design Spec

- **Task:** JS-767. Design only.
- **Date:** 2026-12-22
- **Status:** Ben answered every question on 2026-12-22 (§10). No phase is built.
- **Ruling behind it:** Ben, 2026-12-22. "Moss should have an option for computer use." Asked which kind, Ben chose the real machine.
- **Builds on:** `2026-12-22-any-agent-support-design.md` (called the any-agent spec here). Its sandbox stays the default and this spec changes nothing in it.
- **Not this:** `2026-10-23-moss-computer-persistent-desktop.md` designs a separate desktop for Moss. Ben did not choose it.
- **Mockups:** `2026-12-22-computer-use-real-machine-mockups/`

How claims are marked: **read** in the code, **ran** here, **docs**, or **proposed**. An unmarked design statement is proposed.

## 1. Goal

A person turns on computer use in a chat. Moss can then work on the real computer the way that person could.

| Question                | Answer                                                                                                                                    |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| What does it cover?     | Files, commands, seeing the screen, and using the mouse and keyboard                                                                      |
| Which machine?          | The computer that runs Moss first. The person's own computer, through the Moss app, in the last phase                                     |
| Is it on?               | Off by default at three steps: the server, the person, the chat. A person's own computer has its own switch instead of the first two (§7) |
| Who turns it on?        | The server owner allows it and picks people. Each of those people then turns it on for a chat                                             |
| What does it expose?    | Everything the operating-system user running Moss can reach, including other accounts (§5)                                                |
| What asks?              | Commands, deletes and screen control ask. Looking doesn't (§6)                                                                            |
| What about the sandbox? | It stays as it is around every agent, in every chat (§3)                                                                                  |

Out of scope: the separate desktop, scheduled or background use, and more than one server at a time.

## 2. What is true today

### 2.1 In the code

| Fact                                                                                                                     | Where (**read**)                                                 |
| ------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------- |
| On Linux each account's agent runs in a file sandbox. macOS and Windows have none                                        | `agents/src/confine.rs:97-119`                                   |
| The sandbox is fixed when the agent starts, and an account has one agent process                                         | `agents/src/runner.rs:433`                                       |
| Moss's own tools go through a gateway that decides each call, whatever the agent does                                    | `agents/src/gateway.rs`, `agents/src/approvals.rs`               |
| Tool results are text. Only the attachment reader can return a picture                                                   | `agents/src/gateway_content.rs:1`                                |
| An approval card cuts each field at 500 characters                                                                       | `shell/app/src/chat_approvals.rs:15`, `:697`                     |
| "Approve for the rest of this reply" never covers a chat that has read outside content                                   | `shell/app/src/chat_approvals.rs:117`, `:156`                    |
| The server runs as the person who installed it, as a user service                                                        | `shell/launcher/src/service.rs:117`                              |
| The recovery key is a file only that user can read, and it opens Moss's stored secrets with no password                  | `keystore/src/store.rs:3`, `:296`                                |
| Auto-approve already has a server switch, a list of allowed people and a personal switch. Chat cannot reach their routes | `shell/app/src/yolo_routes.rs`, `route_catalog_shell.rs:149-153` |
| Nothing in Rust Moss takes pictures of a screen or moves a mouse                                                         | Searched, none found                                             |

Paths in this table start at `rust-spike/`.

### 2.2 What the sandbox blocks

**Ran** on Ubuntu, kernel 6.8, with the real `moss-confine`, made-up files and a throwaway virtual screen. The same program ran inside and outside the sandbox.

| Target                                                              | Inside the sandbox | Outside |
| ------------------------------------------------------------------- | ------------------ | ------- |
| Another account's sign-in file                                      | Refused            | Reached |
| A recovery key file and a database password file (owner-only)       | Refused            | Reached |
| Another program's settings, read from its process                   | Refused            | Reached |
| Screen picture and mouse, on a screen that needs its sign-in cookie | Refused            | Reached |
| Screen picture and mouse, on a screen that lets in the same user    | **Reached**        | Reached |

- The last row is the usual case on Debian and Ubuntu X11 desktops. Their `x11-common` package lets in every program of the signed-in user when `xhost` is installed (**read**, `/etc/X11/Xsession.d/35x11-common_xhost-local`).
- So on such a server an agent can already see and control the screen today, with no switch. Closing local sockets in phase 1 of the any-agent spec is what should end that.
- Wayland, macOS and Windows were not tested.

## 3. How it works

The agent stays in its sandbox. Moss gains a set of computer tools and runs them itself.

1. The agent calls a computer tool, the same way it calls the calendar.
2. The gateway checks the switches for that computer. For the one running Moss these are the server, the person and the chat (§4). For a person's own computer they are the switch in its app and the chat (§7). It checks on every call, because hiding the tool from the list is not enough.
3. The gateway applies the ask rules in §6.
4. A small Moss helper program, outside the sandbox, does the step and returns the result.

| Tool            | Does                                                                                                                    | Kind                          |
| --------------- | ----------------------------------------------------------------------------------------------------------------------- | ----------------------------- |
| Look            | Takes a picture of the screen                                                                                           | Read                          |
| Read file, list | Reads a file or lists a folder                                                                                          | Read                          |
| Change file     | Creates a file, edits part of one while keeping at least half of its text, or moves one to a free name                  | Change                        |
| Delete file     | Deletes, empties or replaces a file, makes an edit that keeps less than half of its text, or moves another file onto it | Delete                        |
| Run command     | Runs one command and returns its output                                                                                 | Unknown. It could do anything |
| Click and type  | Moves the mouse, clicks, scrolls, types, presses keys                                                                   | Unknown. It could do anything |

**Why not lift the sandbox for that chat?** An account has one agent process, and its sandbox is fixed at start. Lifting it would open every chat of that account. Moss would also lose sight of each step, because an agent can act without asking.

### 3.1 The helper

- **It listens on nothing.** The server starts it and talks to it over a private pipe. An agent in the sandbox could otherwise call it and skip every approval.
- One helper runs per chat, as the same operating-system user as Moss.
- On Linux it runs in its own service-manager group. Stopping the group also stopped a program that had detached itself, and stopping only the process group did not (**ran**). macOS and Windows need their own way, which phase 3 finds and tests.
- The server stops leftover groups when it starts and when it shuts down.

### 3.2 Finding the screen

- The Moss service has no screen settings of its own. On the Ubuntu X11 machine tested, the user's service manager holds the names of the screen and its cookie file (**ran**, names only). The helper reads them there.
- The helper refuses when nobody is signed in to a desktop or the screen is locked.
- A server with no desktop offers files and commands only. Settings says so.
- One chat controls the screen at a time. A second one is told that it is in use.

### 3.3 Agents that can't read pictures

Screen use needs an agent that passes a tool's picture to its model. No agent has been tested for this. The first test in the any-agent spec gains a step that shows a picture with a word in it. An agent that fails keeps files and commands, and the chat says that it can't see the screen.

### 3.4 Fit with the any-agent spec

| Rule there                                              | Here                                                                                                                                                                               |
| ------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Local sockets are closed for every agent (§4.6)         | Unchanged, also in a chat with computer use on. Computer use ships only after that phase passes. On a Linux server that can't close them, "off" is not a wall and Settings says so |
| Deletes and sends ask, with a switch for each (§4.7)    | Same switches                                                                                                                                                                      |
| Commands ask, and so does an action Moss can't identify | Same. Commands and screen control always ask, whatever the switches say                                                                                                            |
| macOS and Windows have no sandbox                       | "Off" there means Moss offers no computer tools. It is not a wall around the agent, and Settings says so                                                                           |

## 4. The switch

| Step      | Who               | Where                       | Default | Lasts                                                                     |
| --------- | ----------------- | --------------------------- | ------- | ------------------------------------------------------------------------- |
| 1. Server | The server owner  | Settings, This server       | Off     | Until turned off                                                          |
| 2. People | The server owner  | Same page, one row a person | Off     | Until removed. The owner starts off too                                   |
| 3. Chat   | An allowed person | The chat's message box      | Off     | Until turned off, 30 minutes without a computer step, or a server restart |

- Steps 1 and 2 cover the computer running Moss. A person's own computer has its own switch instead (§7).
- The server owner is the account that set Moss up. Other administrators can't turn it on, because it reaches the owner's own files.
- An allowed person gets all of it. Splitting files from the screen would protect nothing, because a command can take a picture too.
- Turning on step 1, or allowing a person, shows a warning that must be confirmed.
- Turning a step off stops running work at once.
- Computer use never runs in a scheduled job, a proactive check or a meeting summary.
- Moss's app tools can't change steps 1 to 3. They join the routes that chat can't reach. §5.3 gives the limit of that.
- Every account sees on its Assistant page that computer use is on and who may use it. Each time a person is allowed, Moss also posts one chat message to every account that names them. Allowed people stay on the list while step 1 is off, and the page still shows them with Remove. People can be allowed only while step 1 is on, so nobody else is shown. Turning step 1 back on gives them access again, so its warning names them and the same message goes out. With nobody on the list it exposes nothing yet and sends nothing.

**Stop** is in the chat, on every device. It cancels the step, stops the helper's group and turns step 3 off. It does not undo anything (§5.4). A step that was running may already have happened, and the chat says so.

## 5. What turning it on exposes

### 5.1 On the computer running Moss

An allowed person's chat can reach whatever the operating-system user running Moss can reach. **Moss puts no wall inside that.**

| Exposed                                                                             | Why                                     |
| ----------------------------------------------------------------------------------- | --------------------------------------- |
| Every account's files, chats, notes and agent sign-ins on this server               | One operating-system user owns them all |
| Moss's recovery key, database passwords and sign-in secret                          | Files that user can read                |
| Every secret Moss stores sealed, such as mail and calendar connections              | The recovery key opens them             |
| The owner's own files, browser sign-ins, password store and open windows            | Same user, same desktop                 |
| The whole machine, if that user can use `sudo` without a password or can use Docker | Both give full control                  |
| Other computers that user can sign in to                                            | Their keys are files too                |

- Allowing a member is close to giving that member the owner's login. The warning says this in plain words.
- The database's per-account rules don't apply to someone holding its administrator password.

### 5.2 To the model's maker

- Pictures, file contents and command output go to whichever model the chat uses. A cloud model means that they leave the computer.
- Moss can't remove a password from a picture. Its cleaning of saved replies works by the shape of a secret, and only on text (**read**, `shell/app/src/chat_steps.rs:449-489`).
- Moss saves the list of steps in the chat and does not save pictures. The live view and the picture on a click card are held in memory and dropped when the card is answered or the view closes. The agent's own program may keep them in its account folder, which backups copy. Phase 2 checks this for each agent.

### 5.3 The approvals themselves

The ask rules decide each tool call. They are not a wall around the computer.

- **With auto-approve on, a file change runs with no question.** A changed startup file, service or sign-in file can run a command later, with no command card. Text the agent read can lead it there. §6 asks for the well-known places of this kind, and that list can't be complete.

- An approved command can read the database password and change any setting, including the switches.
- A click can press "Approve" on a Moss card that is open on the same screen.
- A page or file the agent reads can try to talk it into either one.

Moss does not claim to prevent these. The card for a command shows all of it (§6), so the person can judge it.

### 5.4 After it is off

These stay: changed files, sent messages, scheduled jobs, new services, and programs started through the service manager. Stop does not find them.

### 5.5 Rules in `CLAUDE.md` that need an exception

Ben approved these three exceptions on 2026-12-22. They are added by the phase that ships the feature, once its checks pass.

| Rule                                  | Conflict                                             | Exception                                                                                                                                                                                                                                               |
| ------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| No admin private-data bypass          | An allowed person can read other accounts' data      | "Computer use, when the server owner has turned it on, reaches whatever the operating-system user running Moss can reach, including other accounts' data. It is off by default."                                                                        |
| Secrets never escape                  | A picture, file or command output can hold a secret  | "Computer use results may contain secrets. They go to the chat's model and the person's screen. Text that a reply, step or card quotes is saved and exported with the chat. Moss keeps pictures and raw results out of logs, job payloads and exports." |
| Vault files go through `VaultContext` | The helper reads, changes and deletes files directly | "The computer use helper may read, change and delete any file, vault files included, without `VaultContext`."                                                                                                                                           |

## 6. What asks

| Step                                                                                    | Auto-approve off                      | Auto-approve on                           |
| --------------------------------------------------------------------------------------- | ------------------------------------- | ----------------------------------------- |
| Look at the screen, read a file, list a folder                                          | Runs                                  | Runs                                      |
| Read Moss's own data, or a well-known place for keys                                    | Asks                                  | Asks                                      |
| Change a file                                                                           | Asks                                  | Runs                                      |
| Change, replace or delete Moss's own data, or a well-known startup, service or key file | Asks                                  | Asks                                      |
| Delete, empty or replace any other file                                                 | Asks                                  | Asks, unless "Ask before deleting" is off |
| Run a command                                                                           | Asks every time                       | Asks every time                           |
| Click and type                                                                          | Asks once per reply, or for each step | Same                                      |

- **Commands.** Moss can't tell whether a command deletes or sends, so it is an action Moss can't identify. The card shows the full command and scrolls.
- **Card text.** Today's cards cut a field at 500 characters, hide long words such as many paths, and join lines into one (**read**, `chat_approvals.rs:695`, `agents/src/redact.rs:4-40`). Command, path and file-content fields skip all three. A command over 20,000 characters is refused, because nobody can judge it. Longer file content shows its first 20,000 characters, says how much is left out and opens in full. Control characters and characters that change text direction are shown as visible codes, so a command can't look different from what runs. The card's text is saved with the chat as shown, without the part of a long file that was left out. A password typed in a command is saved too. The card's picture is not (§5.2).
- **Click and type.** The first step in a reply shows the picture, marks the target and offers "Approve for this reply" and "Approve this step". A person would otherwise answer dozens of cards for one form.
- "Approve for this reply" is a new kind of permission. It covers clicks and typing only, ends with the reply, and holds even though the chat has read outside content. Today's version never does (§2.1).
- The card says "Moss can't tell when a click deletes or sends." After "Approve for this reply", a later click in that reply can delete or send with no question. "Ask before deleting" and "Ask before sending" don't see inside a click.
- **Well-known places.** Their two rows win over every other row and over both ask switches. Phase 1 ships this list and tests each entry. The check uses the real path after following links, on the same open file that is then read or changed, and on both ends of a move.

| Kind                 | At least                                                                                                    |
| -------------------- | ----------------------------------------------------------------------------------------------------------- |
| Startup and services | Shell startup files, desktop autostart, the user's service files, scheduled jobs, Git settings and hooks    |
| Keys                 | SSH and GPG folders, password stores, browser profiles, cloud and code-host sign-ins, agent sign-in folders |
| Moss's own           | Its data folder, settings, recovery key, database and program files                                         |

- The list is a prompt and can't be complete. A command can read or change the same file, and several small edits can empty one, so it is not a wall.
- Everything the tools return marks the chat as holding outside content. The app needs a new source name for it.
- Cards last 10 minutes, as today, and can be answered from the phone.

## 7. The person's own computer

This is the safer answer for members of a shared server, because it reaches their own things.

- The Moss app runs the same helper on that computer. It asks the server for steps over its own outgoing connection and listens on nothing.
- It is turned on **on that computer**, in the app, and never from the server or from chat. That switch replaces steps 1 and 2 of §4, so any member can use their own computer. Step 3 still applies.
- When a person has more than one computer to use, turning on step 3 asks "Which computer?". The chat keeps that choice until step 3 is turned off.
- While on, that computer shows a notice with Stop.
- §6 applies, and cards are answered in Moss as usual. The app trusts the server's answer. It adds no protection against whoever controls the server.
- The app refuses every step while its own switch is off.
- **Exposure:** everything that person's user can reach on that computer. The server sends the steps, so whoever controls the server can send steps too. The app says so before it is turned on.
- The server owner can't see or turn on another person's computer from Settings.

Phones are not covered. Their systems don't let one app control others in this way.

### 7.1 Per operating system

| System         | Needs                                                                             | State                                                  |
| -------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------ |
| Linux, X11     | The screen's name and cookie file                                                 | Picture and mouse worked on a virtual screen (**ran**) |
| Linux, Wayland | A yes at the computer, through the desktop's own prompt                           | Not tested                                             |
| macOS          | Screen Recording and Accessibility, both granted by hand in System Settings       | Not tested                                             |
| Windows        | Nothing for ordinary windows. Windows run as administrator refuse outside control | Not tested                                             |

## 8. Phases

Each phase needs its mockups approved first. Each one updates the app map (`app-map-rust-server.ts`, `-ai.ts`, `-agents.ts`, `-settings.ts`, `-chat.ts`, and `-notifications.ts` in phase 1), the release note and the live proof on its pull request.

| Phase                            | Contents                                                                          | Verification                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| -------------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **1. Files and commands**, Linux | Three-step switch, helper, file and command tools, cards, notice, Stop            | On a live dev server a person turns it on, reads a file, changes one, deletes one and runs a command, from a desktop and a phone. Each file and command row of §6 that asks is seen asking, and seen running with its check removed. Each row that runs is seen running. With auto-approve on, emptying, replacing and moving onto a file each ask. A two-line command with a long path shows in full, on two lines. A call from a chat with computer use off is refused, also when the agent names the tool directly. A sandboxed agent can't reach the helper. A detached program ends on Stop. A second account gets the message when a person is allowed, and again when the server switch goes back on with that person still allowed. An edit that keeps less than half of a file asks. Every entry in the well-known places list asks, also through a link, as either end of a move, and when it is replaced or deleted with "Ask before deleting" off. A command with hidden direction characters shows them. Chat's app tools can't change a switch |
| **2. Screen**, Linux             | Look, click and type, "Approve for this reply", live view, picture test per agent | The §2.2 screen rows are rerun with sockets closed, and the last one is now refused. The click and type row of §6 is seen asking, and the permission ends with the reply. Claude, Codex and OpenCode each read a word from a real picture. A form is filled in on a real X11 desktop and on Wayland. After a click card with a picture is approved, a search of the saved chat, logs, database, job payloads and exports finds no picture. What each agent keeps on disk is written down                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| **3. macOS and Windows servers** | Permissions, screens for a missing permission, the "off is not a wall" text       | Phase 1 and 2 checks on each system. Stop is tested with a detached program                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| **4. Your own computer**         | Helper in the Moss app, turning on, on-screen notice, Stop                        | A member who isn't allowed on the server uses their own computer. The server can't turn it on. With the app's switch off, a step sent by the server is refused. Stop, on that computer and in the chat, ends a detached program on each system                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |

Stop points:

- **Before phase 1:** if local sockets can't be closed on any supported Linux, stop and ask Ben, because the switch would then mean little. If only some servers can't, ship with the warning on those.
- **Phase 2:** the helper can't find the desktop, or an agent can't pass a picture to its model. Ship files and commands and say which part is missing.
- **Phase 4:** the server and app split isn't ready.

When each person gets their own operating-system account on the server (`2026-12-18-moss-as-agent-harness-design.md`), the helper runs in that account. §5.1 then shrinks to that person's own files, and the text in §5 is checked and rewritten.

## 9. Not proven

- No agent used a computer tool. None exists yet.
- The screen test used a virtual screen. No real desktop was touched.
- Closing local sockets has not been tried, so "off keeps the agent away from the screen" is not true yet on every Linux desktop.
- Whether any agent passes a tool's picture to its model.
- What each agent keeps of the pictures it is given.
- Detecting a locked screen, and finding the desktop on anything but one Ubuntu X11 machine.
- Stopping detached programs on macOS and Windows.
- Wayland, macOS and Windows.
- Running the helper in the Moss app.

## 10. Ben's answers

Ben answered on 2026-12-22 and took the recommended choice each time.

| #   | Question                                                                                             | Answer                                                           |
| --- | ---------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| 1   | Does computer use include the screen, mouse and keyboard, or only files and commands?                | It includes them, after files and commands (§8)                  |
| 2   | Which computer comes first?                                                                          | The one running Moss. Each person's own computer comes last (§8) |
| 3   | May the server owner allow other people on the server's computer?                                    | Yes, one person at a time, with the warning (§4)                 |
| 4   | How often do clicks and typing ask? Later clicks in the same reply could delete or send unasked      | Once per reply (§6)                                              |
| 5   | Do commands always ask, even with auto-approve on and both ask switches off?                         | Yes (§6)                                                         |
| 6   | Are the three exceptions in §5.5 approved as worded?                                                 | Yes, all three                                                   |
| 7   | With auto-approve on, do file changes run without asking? One could set up a command that runs later | Yes, except known startup, service and key files, which ask (§6) |

## 11. Screens

Drafts are in the mockups folder, and `index.html` there lists them. Each page works at desktop and phone width. The new "Computer use" page sits under This server in Settings.

| #   | Screen                                                                       | Phase | Draft file                                                                 |
| --- | ---------------------------------------------------------------------------- | ----- | -------------------------------------------------------------------------- |
| 1   | Server switch: off, off with people still listed, on with people             | 1     | `01-server--off.html`, `01-server--off-people.html`, `01-server--on.html`  |
| 2   | Server with no desktop, and one that can't close sockets                     | 1     | `01-server--no-screen.html`, `01-server--no-wall.html`                     |
| 3   | Turn-on warning, the same with people already allowed, and allowing a member | 1     | `02-turn-on.html`, `02-turn-on--again.html`, `02-allow-person.html`        |
| 4   | Assistant page: allowed person, everyone else                                | 1     | `03-assistant--allowed.html`, `03-assistant--member.html`                  |
| 5   | Message to everyone when a person is allowed                                 | 1     | `03-notice.html`                                                           |
| 6   | Chat: off and on                                                             | 1     | `04-chat--off.html`, `04-chat--on.html`                                    |
| 7   | Cards: command, file change, delete, reading keys                            | 1     | `05-command.html`, `05-change-file.html`, `05-delete.html`, `05-keys.html` |
| 8   | Card: click and type                                                         | 2     | `06-click.html`                                                            |
| 9   | Moss at work, with the live view                                             | 2     | `07-working.html`                                                          |
| 10  | Stopped part way                                                             | 1     | `08-stopped.html`                                                          |
| 11  | Can’t use the screen: in use, locked, model can’t see pictures               | 2     | `09-busy.html`, `09-locked.html`, `09-no-pictures.html`                    |
| 12  | Mac server: off, permission missing                                          | 3     | `01-server--mac.html`, `01-server--permission.html`                        |
| 13  | Choose which computer                                                        | 4     | `10-choose-computer.html`                                                  |
| 14  | Moss app: turning it on, and the notice while in use                         | 4     | `11-own-computer.html`, `11-own-computer--in-use.html`                     |

- Shipped parts are used throughout: the settings rows, switch, dialog, chat drawer, approval card and steps.
- New parts are the strip above the message box, the "Computer use: off" button beside the model name, the screen picture and live view, the warning block, the computer picker, and the notice on the computer in use. A build adds them to `@moss/ui`.
