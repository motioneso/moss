# Moss Works With Any LLM You Have — Design Spec

- **Status:** Ben answered every open question on 2026-12-22 (§9). The screens are still drafts. Design only. No product code, migrations or shipped screens.
- **Task:** JS-761
- **Date:** 2026-12-22
- **Repo:** `~/Jarv1s`, code read at `710264a98`
- **Mockups:** `docs/superpowers/specs/2026-12-22-any-agent-support-mockups/` (drafts, not approved)
- **Aligns with:** `2026-12-21-moss-model-router-design.md` (the router spec), `2026-11-06-rust-port-plan.md` (§3.5, decision 7.5), `2026-09-06-acp-client-design.md` (§9)

Claims are marked **read** (read in our code), **ran** (observed on a Linux machine for this spec), **docs** (protocol documentation or registry file, fetched 2026-12-22), **proposed**, or **not proven**.

## 1. Goal

Ben, 2026-12-22: "I want Moss to support any LLM a user could have. Whatever lets us do that (not a service like openrouter, I mean the CLI tool) needs to be done."

| A person has                                        | Moss supports it through                        |
| --------------------------------------------------- | ----------------------------------------------- |
| An agent in the public ACP registry (46 entries)    | Install from the registry, sign in, chat        |
| An agent that speaks ACP and is not in the registry | Their own launch command                        |
| An API key for a model with no agent                | OpenCode as the agent, pointed at that provider |
| A model running on their own computer or network    | OpenCode as the agent, pointed at that address  |

- Moss adds no routing service. Some agents use their maker's own service, and that is the person's choice.
- **Warn, never refuse.** A missing checksum, an untested agent or an unknown host gets a one-line warning and a way to continue. The one exception is a published checksum that does not match, which stops the install (ruling 5).
- The existing hard blocks stay. They are other accounts' files, Moss's own secrets and sign-in folders.

ACP is the Agent Client Protocol. The agent runs as a local program and exchanges JSON messages over its standard input and output.

## 2. What the code does today

### 2.1 Checked claims

| Claim                                           | Result                                                                                                                                 |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| A generic ACP client exists                     | True, but only OpenCode uses it (`agents/src/session.rs:19`)                                                                           |
| Agent kinds are fixed                           | True. `AgentKind` has Claude, Codex, OpenCode (`agents/src/driver.rs:15`)                                                              |
| Any ACP agent starts through it                 | False. The start word is always `acp` (`agents/src/acp.rs:28`). 20 of 46 registry agents use exactly that word                         |
| Moss reads the sign-in methods an agent offers  | False. The `initialize` answer is dropped, and Moss does not say it supports terminal sign-in (`acp.rs:34-37`)                         |
| The install list is fixed                       | True. Claude and Codex only (`shell/app/src/agent_catalog.rs:51`, `:68`). OpenCode installs on a separate path                         |
| Only administrators install and sign in         | True (`shell/app/src/agent_signin.rs:194-228`)                                                                                         |
| Sign-in links are limited to known vendor hosts | True (`agent_catalog.rs:14-20`)                                                                                                        |
| The sandbox limits network access               | False. It limits files only (`agents/src/confine.rs:134`). An agent inside it reached the internet and another local program (**ran**) |
| The relay works for any agent                   | False. It knows Claude's and OpenCode's request shapes only (`shell/app/src/runner_relay.rs:267-269`)                                  |

All `agents/` and `shell/` paths in this spec sit under `rust-spike/`.

### 2.2 Other limits a new agent hits

| Limit                                                                                                                       | Where                                                                            |
| --------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| A tool with an unknown name, or no name, is denied and nobody is asked                                                      | `agents/src/policy.rs:112-128`                                                   |
| The protocol's official tool `name` field is not read                                                                       | `agents/src/acp.rs:247`                                                          |
| The sandbox opens only the program's own folder, so npm-style agents cannot load their packages                             | `agents/src/confine.rs:56`, `runner.rs:399-402`                                  |
| The installer refuses web redirects, unpacks one file from a `.tar.gz`, and does not run on macOS                           | `agent_catalog.rs:116`, `:236`, `:260`                                           |
| All agents of one account share one sign-in home                                                                            | `shell/app/src/runner_config.rs:209`                                             |
| Links that an agent tries to open in a browser are swallowed (`BROWSER=true`)                                               | `agent_signin.rs:363`                                                            |
| Exact-value scrubbing knows three token names and Codex's file. Any other token is hidden only when its shape is recognised | `agents/src/transport.rs:104`, `shell/app/src/chat_steps.rs:468`                 |
| Only administrators can write provider and model rows, and rows an active administrator owns are visible to every member    | `packages/ai/sql/0091_chat_model_override.sql:34-99`                             |
| The database refuses an agent name on any provider kind except `anthropic`, `openai-compatible`, `google`                   | `packages/ai/sql/0246_ai_provider_acp_agent_id.sql:26-40`                        |
| Plain `http` model addresses work only on the same computer                                                                 | `module-host/src/ai.rs:245`                                                      |
| Agent names are fixed in code                                                                                               | `runner_config.rs:27-34`, `:64`, `agent_signin.rs:149`, `ai_settings.rs:351-373` |

## 3. Evidence

### 3.1 Sign-in methods reported by installed agents (ran)

Each agent ran offline, with an empty home and no access to real sign-ins. No sign-in was started. A test script sent the same opening messages Moss sends. "Moss today" sends today's abilities. "Proposed" also says that Moss supports terminal sign-in, form prompts and link prompts, so a difference can come from any of the three.

| Agent (version)         | Moss today                                                 | Proposed                                           | Opening a chat with no sign-in                             |
| ----------------------- | ---------------------------------------------------------- | -------------------------------------------------- | ---------------------------------------------------------- |
| Claude adapter (0.75.1) | none                                                       | `claude-ai-login`, `console-login` (both terminal) | Opens, so an open session does not prove sign-in           |
| Codex adapter (1.10.0)  | `api-key`, `chat-gpt`                                      | adds `chat-gpt-device-code`                        | "Authentication required" (-32000)                         |
| OpenCode (2.2.6)        | `opencode-login`                                           | same, now marked terminal, arguments `--login`     | Opens on OpenCode's own hosted model `opencode/big-pickle` |
| goose (1.45.0)          | `goose-provider`                                           | same, with the text "Run `goose configure`"        | Internal error (-32603) naming a missing setting           |
| Muse (1.5.1)            | `muse-login`                                               | same, a device code shown in the browser           | "log in to Muse" (-32000)                                  |
| Gemini CLI (0.49.0)     | `oauth-personal`, `gemini-api-key`, `vertex-ai`, `gateway` | same                                               | -32000                                                     |
| Antigravity             | no answer                                                  | no answer                                          | Crashed at start on this machine (system group lookup)     |
| OpenClaw (2026.3.2)     | no answer                                                  | no answer                                          | Exited, because it needs its own background service        |

### 3.2 Moss's real client (ran)

| Agent    | Result                                                                        |
| -------- | ----------------------------------------------------------------------------- |
| goose    | Reached the chat step with no code change, then reported the missing provider |
| Muse     | Reached the chat step with no code change, then asked for sign-in             |
| Gemini   | Failed to start, because Moss sent `acp` and Gemini needs `--acp`             |
| OpenCode | No result within 45 seconds with no network. Inconclusive                     |

### 3.3 The real sandbox (ran, fake values)

| Check                                                   | Inside the sandbox | Without it |
| ------------------------------------------------------- | ------------------ | ---------- |
| Read own sign-in file                                   | Allowed            | Allowed    |
| Read another account's sign-in file                     | Refused            | Allowed    |
| Read another process's environment                      | Refused            | Allowed    |
| Connect to a socket in another account's folder         | **Allowed**        | Not run    |
| Ask the logged-in user's service manager for its status | **Allowed**        | Not run    |
| Reach the internet and a program on the same computer   | **Allowed**        | Not run    |
| Start an npm-style agent, program folder only           | Failed             | Not run    |
| Start an npm-style agent, whole package tree readable   | Worked             | Not run    |

- The sandbox does not cover local sockets. Desktop keyrings, the service manager and Docker are reached through local sockets.
- A program that can direct the service manager can start work outside the sandbox. Only a read-only status question was tried. This gap exists today for Claude, Codex and OpenCode (`confine.rs:98` already reports it).

### 3.4 The registry (docs)

- 46 agents. 22 are single downloads, 19 need Node, 2 need uv (a Python runner), 3 offer both a download and Node.
- Of the 25 with downloads, 18 publish every checksum, 5 publish none (`cortex-code`, `corust-agent`, `cursor`, `devin`, `junie`) and 2 publish some (`stakpak`, `vtcode`).
- Start arguments vary. 20 use `acp`, 9 use `--acp`, 9 use none, and the rest use their own.
- 18 are proprietary and 10 have no source link.
- The registry repository took 73 commits from 15 to 22 December (GitHub commit list, `agentclientprotocol/registry`).
- Every listed agent must offer agent-run or terminal sign-in.

Six of the 46 answered in our runs, and Antigravity crashed at start. OpenClaw is not in the registry. The design covers the others because they follow the same protocol, and each one stays marked "Not tested" until it is run.

## 4. Design

Everything in this section is **proposed** unless marked otherwise.

### 4.1 Agents as data

- Add one `Acp` agent kind. It carries an agent id and a launch record. Claude and Codex keep their native drivers. OpenCode becomes the first `Acp` agent.
- **Launch record:** program, arguments, environment, readable folders, version, source (registry, own command, built in), checksum state.
- Start arguments come from the registry entry. No agent-specific code is needed to start a new one.
- Two tables in the AI package, in new migrations:

| Table            | Holds                                                                                                                                                                 | Row rules                                  |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| `ai_agents`      | Installed agents and own commands, names of secret settings but never their values                                                                                    | Active accounts read, administrators write |
| `ai_agent_users` | One person's state for one agent, chosen model, last test result and what they agreed to. Their Claude sign-in token and own secret settings, sealed with AES-256-GCM | Owner only                                 |

- **Personal sign-ins live in `ai_agent_users`.** Members cannot write provider rows, and an administrator's rows are offered to everyone. A provider row would therefore block members and could offer one person's sign-in to another.

| Who signs in to what                                     | Where it is saved      | Offered to others |
| -------------------------------------------------------- | ---------------------- | ----------------- |
| A member, any agent including Claude, Codex, OpenCode    | `ai_agent_users`       | No                |
| An administrator, any agent except Claude and Codex      | `ai_agent_users`       | No                |
| An administrator, Claude or Codex                        | Provider row, as today | Yes, as today     |
| An API key or a model address, added by an administrator | Provider row, as today | Yes, as today     |

- For Claude, the row holds the sign-in token, sealed as provider rows are today. For the others, the sign-in is the agent's own file (§4.4).
- The chat choice (`runner_config.rs:83`) and the credential step (`runner_credential.rs:12`) read both sources. The administrator check at `agent_signin.rs:843` stays for provider rows only.
- Moss picks the model in this order, and saving a pick checks the same order:
  1. **A model or provider an administrator locked for this account.** It wins over everything else (ruling 3), as today (`ai_settings.rs:435-436`). The person can still sign in to their own agent, but chat uses the locked model and the AI agents page says so.
  2. **The model the person picked.** An administrator's own saved default counts here and is not a lock. The server's personal-choice switch (`ai_settings.rs:438`) covers shared models only, as does each model's own setting. With the switch off, a person can still pick any model on their own sign-in.
  3. **The person's own sign-ins.**
  4. **Shared provider rows**, with the server's default first.
- **An administrator's own default gets its own setting.** Today it is saved in `ai.admin_pinned_model_id` (`ai_settings.rs:404-405`), the same setting a lock uses, so the two look alike.
  - Phase 2 saves it as `ai.own_default_model_id`. `ai.admin_pinned_model_id` and `ai.admin_pinned_provider_id` then mean a lock and nothing else.
  - **Chat reads** the locks first, then the person's pick, then their own default. Picking a model on their own sign-in saves a pick and leaves the default alone. Saving a default clears the pick, and clears both locks on that administrator's own account, as `choose_default` does today.
  - **Summaries and other background work** ignore a pick on an agent sign-in, because they call a model directly. They follow the own default exactly as they follow the shared setting today, including when that model lacks an ability.
  - The own default works with the personal-choice switch off, as today. If that administrator becomes a member, it counts as an ordinary pick and the switch applies to it.
  - **Old values move once.** The first time an administrator uses Moss after the update, their `ai.admin_pinned_model_id` moves to the new setting, under their own access. The move also clears any older pick, so their chat does not change. If they become a member before that first use, the old value stays a lock, as it would today.
  - A bulk migration would have to switch off the row rules on `app.preferences`, which belongs to another module. This design does not do that.
  - An administrator's model value that another administrator set in the TypeScript app moves too. It never bound them in Rust Moss, because they could replace it themselves. A provider lock on their account stays a lock until they save a default.
  - Values on members' accounts stay locks. Rust Moss has no control that locks another person's model, so these come only from the TypeScript app (`packages/ai/src/admin-ai-pin-routes.ts:49`).
  - **Code that changes:** `ai_settings.rs:115` and `:404`, `runner_config.rs:100`, `module_ai.rs:144-160`, and the router library. There, `Configuration` gains an own default beside `pinned_model`, `resolve()` (`routing/src/lib.rs:268`) reads it after the locks, and `user_override()` (`:389`) still refuses a pick when a lock is set. Its two other checks, the personal-choice switch (`:390`) and each model's own setting (`:397`), stay for shared models and are skipped for a person's own sign-in.
- **Once the router's space and task pins exist, they sit between steps 1 and 2.** An administrator's lock on an account stays ahead of them, so a person cannot pass a lock by pinning a model to a space. This changes the router spec's order (line 155, see §6). The router's server-wide administrator pin keeps its place in that order. Privacy limits apply to every step, and a locked model that breaks one is refused, not replaced.
- `ai_agent_users` joins the scripts that seal secrets again after a key change (`scripts/rewrap-secrets.ts:169`, `scripts/rewrap-ai-keyring-stores.ts:107`). Without that, its tokens could not be opened once the old key is dropped. Its owners also join the list of people the first script visits (`:90-100`). Otherwise a member with no other sealed data would be skipped. Account exports leave out its sealed columns.
- Moss reads and keeps the `initialize` answer. It holds sign-in methods, abilities and version.
- Moss always sets the model the person picked. When none is picked, the person picks before the first chat, so an agent never falls through to its maker's default unseen.
- Some agents report no model list, or fail before they reach one, as goose did. Moss then shows "Uses the agent's own setting" in place of the picker, and the person sets the model in the sign-in window.
- OpenCode keeps today's relay after it moves to the `Acp` kind. No other `Acp` agent uses the relay.

### 4.2 Sign-in from any device

The agent runs on the Moss server. The person may be on a phone. An agent that waits for a browser on its own computer never hears back.

Moss tells agents it supports terminal sign-in and link prompts. It then offers the methods the agent reports, in this order:

| Way                 | Used when                                       | On a phone                                                           |
| ------------------- | ----------------------------------------------- | -------------------------------------------------------------------- |
| 1. Code             | The agent offers a device code                  | Open the link, type the code, done                                   |
| 2. Link             | The agent gives a link that finishes on the web | Open the link, approve, paste a code if asked                        |
| 3. Link and address | The link returns to `localhost` on the server   | Approve, copy the address of the page that fails, paste it into Moss |
| 4. Sign-in window   | Everything else                                 | A small terminal with an on-screen key row                           |

- **The sign-in window is the one that covers every agent, so it is built first.** goose only offers the text "Run `goose configure`", and no form can cover that.
- The window runs the agent's own program inside that account's sandbox. Moss fills the arguments from the sign-in method. The person can edit the arguments, and the program is fixed.
- The protocol forbids sending `authenticate` for terminal methods. Moss runs the program, waits for exit code 0, then reconnects.
- An agent-supplied environment change to `PATH`, `LD_*`, `NODE_OPTIONS`, proxy or certificate settings is shown and needs a yes.
- Links come from the protocol's link prompt, or from a small helper that replaces `BROWSER=true` and hands the link to Moss.
- Moss shows the full host name of every sign-in link. An unknown host gets a warning and still opens. The fixed host list remains for Claude and Codex.
- **Pasted address rules.** Moss accepts it only while that sign-in is open. The host must be `localhost` or `127.0.0.1`. The port and path must match the return address in the link the agent gave. Moss makes one GET to it and follows no redirect.
- Sign-in output and pasted addresses can contain tokens. They stay in memory, go only to the person signing in, and are never logged, stored or sent to a model.
- **Signed in** means one real message got an answer. An open session is not proof (§3.1).
- **Change from today:** every active account can sign in to an installed agent for itself. Today only administrators can (ruling 3).

### 4.3 Install and trust

- An administrator adds an agent for the whole server.
- Moss ships a copy of the registry and refreshes it when "Add agent" opens. The request carries nothing about the person or server.
- The installed version is pinned. A newer version shows an Update button. Nothing updates by itself (ruling 9).
- Names and descriptions show as plain text. Registry icons are not loaded, and rows use a letter mark.

| Download               | Behaviour                                                                                                                         |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| Checksum published     | Must match. A mismatch stops the install, with no way to continue, because the file is not the one the maker published            |
| No checksum            | Warn "The maker doesn't publish a checksum", continue on yes, record the hash of what arrived                                     |
| Same version, new hash | Warn that the file changed since the last install                                                                                 |
| npm or Python package  | Install the exact version. The package tools check each file against their own index. Moss keeps the resolved list for reinstalls |

- Package installs can run code. They run in a sandbox that can write only the new version's folder and can read no account folder.
- Moss follows redirects over https only and shows the final host. It unpacks `.tar.gz`, `.tar.bz2`, `.zip` and bare programs. It refuses entries that would land outside the target folder.
- Programs install to `runner/programs/<agent>/<version>/`. Agents can read that whole folder and cannot write it on Linux.
- A checksum proves the file is the one listed. It does not prove the program is safe.

### 4.4 Sign-in files

- New agents keep files in `runner/accounts/<account>/agents/<agent>/home/`, mode 0700. One agent cannot disturb another agent's settings.
- Sign-ins that exist today keep their current folder, so nobody signs in again. That folder also receives the shared Codex copy. A member's own new sign-in goes in the per-agent folder, so a shared copy cannot replace it.

What is true, and how far:

| Statement                                                                                           | Basis                                                                                                                                                                                   |
| --------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Another account's agent is refused when it reads these files directly, on Linux with the sandbox on | **ran** (§3.3)                                                                                                                                                                          |
| Another account's agent has no way at all to reach them                                             | **No, not today.** Local sockets are open, and a program started through the service manager would run outside the sandbox (§3.3). Phase 1 is meant to close this, and its test decides |
| The direct read is refused on macOS and Windows too                                                 | **No.** There is no sandbox there (**read**, `confine.rs`)                                                                                                                              |
| Moss encrypts these files on disk                                                                   | **No.** The vendor's program writes them in its own format                                                                                                                              |
| Backups contain them                                                                                | Yes. The backup copies the runner folder (**read**, `backup/src/lib.rs:31-54`, `shell/launcher/src/service.rs:479`)                                                                     |
| Backups are encrypted                                                                               | Yes, AES-256-GCM. The data key is sealed by the instance master key (**read**, `backup/src/archive.rs:5-10`, `:65-75`)                                                                  |
| Removing an account removes them                                                                    | **No.** Account removal is not built in Rust Moss (**read**, `safety-core/src/admin.rs:422`)                                                                                            |
| The agent can read its own sign-in, and so can any shell command it runs                            | Yes, by design of these tools                                                                                                                                                           |
| A person's sign-in stays inside its folder                                                          | **Not proven.** An agent may use the operating system's keyring, which belongs to the server's user and not to one account                                                              |

- **Ruling 1 makes these files a written exception to a hard rule.** `CLAUDE.md` says AI secrets are AES-256-GCM at rest, and `agent_catalog.rs:2` keeps unsupported agents unavailable for this reason. Codex already works this way. The agent has to read the plain file while it runs, so sealing it would help only against someone who copies the disk while Moss is off.
- **The exception starts only when phase 1's tests pass.** Until then the rule stands and no new agent can be signed in to. The pull request that closes phase 1 carries the passing tests, adds this text under "Secrets never escape" in `CLAUDE.md`, and updates the comment at `agent_catalog.rs:2`:

  > Exception (Ben, 2026-12-22): in Rust Moss, a sign-in file that an agent's own program writes may stay in its maker's format, without extra encryption, inside that account's own folder (`runner/accounts/<account>/`). This includes the Codex sign-in file while a sign-in is in progress (`codex-login/`) and the copies Moss makes of it so an administrator's Codex sign-in can be shared (`shared-codex/`, and the copy in each member's own account folder). Every other AI key and token that Rust Moss stores stays AES-256-GCM, and so do its backups.

- The text covers Rust Moss only. The TypeScript app already keeps its Claude token and shared Codex sign-in unencrypted in its sign-in folder (`packages/cli-runner/src/provider-token-store.ts:35-46`, `codex-shared-login.ts:58-60`), and `scripts/backup-full.sh:108` does not encrypt its archive. This design does not change that.
- On a server too old to close the local socket gap, Moss warns and carries on (§4.6). On macOS and Windows the exception comes with ruling 2's warning.
- Generic agents' error output is not logged. Its last lines show only to the person running the agent.
- Sign out asks the agent to log out when it can, then deletes that agent's home. Older backups still hold the files, so the sign-in row on the agent's page says that signing out does not end the session with the maker.
- Removing an agent does this for every account, after a warning.

**Tokens in replies.** An agent, or a command it runs, can print its own token. The token would then reach the screen, the saved chat and later prompts.

Moss has two protections today:

- **By shape, for every agent.** Live and saved replies are cleaned of private keys and recognisable tokens, after the pieces are joined (**read**, `chat_steps.rs:468`, `:615`, `runner_data.rs:1358`). A token with an unknown shape passes.
- **By exact value, for a few.** Moss removes three named settings and the values in Codex's file from each message (**read**, `transport.rs:98-140`). It works on one message at a time, so a token split across two pieces passes.

**Proposed for every agent:**

- Moss collects exact values from two places. One is each person's secret settings. The other is the agent's sign-in files, using only fields with credential names such as `token`, `secret`, `key` and `password`. Values stay in memory and are collected again when a file changes.
- Moss removes them from the joined reply, tool text, tool arguments shown on screen, and error text. Session ids, permission options and file paths sent back to the agent are left alone, because changing them breaks the agent.
- The live view holds back an ending that matches the start of a known value until the next piece arrives. Otherwise half a token would show for a moment.
- File tools that ask are refused inside the agent's home, as today (`policy.rs:205`).

**Still exposed:** a token that a command encodes, one in a field Moss does not recognise, one kept in a keyring or a database file, and one the agent sends out over the network itself. The removal lowers the risk and does not end it.

**Backups.** `runner/programs` and `runner/runtimes` are left out of backups from phase 3, because they can be downloaded again. After a restore, Moss downloads each program again at its pinned version. If the maker has removed that version, the agent shows as not installed.

### 4.5 Node and uv

- 19 agents need Node and 2 need uv.
- Moss downloads one pinned copy of each into `runner/runtimes/`, only when someone installs an agent that needs it (ruling 8). Checksums ship with Moss. Decision 7.5 covered Node, and ruling 8 adds uv.
- They run outside the Moss process. Moss itself never needs them.
- An agent that needs a different Node version shows that in its test result.

### 4.6 Sandbox and network

| Topic          | Default                                                                                                                              |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| Internet       | Open for every agent, as today. A new agent needs no host list                                                                       |
| Home network   | Open, as today. The install screen says the agent can use the network                                                                |
| Local sockets  | Closed in phase 1. The agent sees only Moss's own tool socket. This also protects today's three agents                               |
| Known hosts    | Only the sign-in link list and the relay assume them. The link list becomes a warning. Only OpenCode and shared Claude use the relay |
| macOS, Windows | No sandbox. Installs are allowed, and every install shows a warning (ruling 2)                                                       |

- **Method: a system call filter.** After the file rules, the launcher stops the agent from creating any local socket. This covers sockets with and without a file path. The supported kernel cannot do this with file rules, and Ubuntu 24.04 refuses the unprivileged private file view.
- Connected pairs that lead nowhere else still work, so a program can talk to its own child. An agent's tool that opens its own local socket (some build tools do) now fails.
- The filter also refuses `io_uring`, which can open sockets without the filtered calls, and ends a program that makes 32-bit calls. No open socket passes from Moss to the agent beyond standard input, output and error.
- **Moss's tool channel** therefore runs over loopback TCP. Any local program can reach the port, so the server answers only the session's random password, read from a file only that account can open. Moss never puts the password in command arguments, logs or prompts. The agent can read it. It opens only that session's own tools, and Moss removes a whole copy from what the agent prints. It does not catch one that is split, re-encoded or sent back through a tool call.
- **macOS and Windows warning:** "Moss can't keep one person's agent away from another person's sign-in on this computer."
- A server that cannot filter system calls, or whose chat runner has no launcher, still runs agents, and Settings warns that one person's agent may be able to reach another person's sign-in.

### 4.7 Tools and permission for an untested agent

- Every ACP agent must accept a tool server started as a local program (**docs**). Moss's tools therefore reach any agent the same way they reach OpenCode today.
- Moss's own tools stay safe with any agent, because Moss's tool gateway decides each call. It does not rely on the agent to ask.
- For the agent's own tools, Moss reads the official `name` field and then the older places.

| Agent's own request      | Today            | Proposed                                                                               |
| ------------------------ | ---------------- | -------------------------------------------------------------------------------------- |
| Known tool               | Policy table     | Same for Claude, Codex and OpenCode                                                    |
| Any tool of a new agent  | OpenCode's table | **Ask**, except Moss's own tools. OpenCode's name table never applies to another agent |
| Unknown or missing name  | Denied, silent   | **Ask**, showing title, type, files and command                                        |
| Touches a blocked folder | Denied           | Same                                                                                   |
| Runs a command           | Ask              | Same                                                                                   |

- A permission request is a courtesy in the protocol. An agent can act without asking. The sandbox is the real limit, and the install screen says "This agent may act without asking".
- Today any tool whose name starts with `moss_` is allowed (`policy.rs:119`). For new agents, only the exact names Moss handed over count as Moss tools. Any other `moss_` name asks.
- **First test.** After sign-in Moss starts the agent, sends one message and has it call Moss's clock tool. The agent is then marked "Works", "Chat only" or "Not working", with version and date. No result blocks use. The mark returns to "Not tested" after an update.

**Deletes and sends ask by default (ruling 10).** This holds for the whole app, with auto-approve on, and in any other no-ask mode.

| Case                                             | Today                                                                                                                                                                                                                                                                                                                             | Phase 1                                                                     |
| ------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| Moss's own delete or send, auto-approve on       | Asks (**read**, `approvals.rs:168`, `:180`)                                                                                                                                                                                                                                                                                       | Same                                                                        |
| A send by an outside tool with no approval group | The rule would run it with no question under auto-approve (**read**, `approvals.rs:171-173`). No outside tool reaches Rust Moss's chat yet, so nobody can hit this today. The same goes for a send whose approval group allows automatic running (`:175`), and, with auto-approve off, a send already sorted as safe (`:135-140`) | **Asks**                                                                    |
| A delete that an agent reports for its own tool  | Follows the policy table. The report's type is not read                                                                                                                                                                                                                                                                           | **Asks**, for every agent, also inside its work folder                      |
| An action with its own "Ask me first" switch     | The switch decides                                                                                                                                                                                                                                                                                                                | Same. That switch is the person's own setting, and it asks until turned off |
| An action Moss cannot identify                   | Asks                                                                                                                                                                                                                                                                                                                              | Same, whatever the settings say                                             |

- **Each person can turn it off** with two switches in You / Assistant, under Approvals: "Ask before deleting" and "Ask before sending". Both start on, and a missing or unreadable value counts as on. They show for everyone, including people who may not use auto-approve.
- With a switch off, that kind of action is treated like any other change. It runs under auto-approve, and otherwise follows the rules for changes, including the one for chats that hold outside content.
- Today's code marks deletes and sends "always ask" in these places (`app_actions.rs:143-190`, `shell/attachments/src/lib.rs:411-418`). Those marks must follow the switches. A mark set for any other reason keeps asking, and so does the fallback for an action Moss cannot identify (`app_actions.rs:74-85`).
- The risk class alone also asks, at `approvals.rs:132`, `:142`, `:168` and `:179`. The rule there reads the matching switch first.
- **Module deletes and sends need a change in the module host too.** It requires a card for each one (`module-host/src/chat_tools.rs:27`) and refuses to run without it (`:352`). Only a tool with its own switch can skip the card today (`:363`). Phase 1 adds the same path for the two new switches. The host reads the person's switch itself before it runs, so the shell cannot skip the question by mistake. The chat rule that keeps the card under auto-approve (`shell/app/src/chat_tools.rs:179`, `:189`, `chat_provenance.rs:333-350`) follows the switch as well.
- Tools that pin an exact version of the text (`notes.delete`, `memory.forget`, `sports.removeSource`) keep that check. With the switch off, the host pins the version it finds at the start of the call, as it does for tools with their own switch.
- Chat cannot change either switch. They join the settings Moss may read and never write (`route_catalog.rs:310-317`).
- The auto-approve dialog says "Deleting and sending outside still ask" (`you_assistant.rs:304`). It says so only for the switches that are on.
- A connected tool's own "send without asking" choice works like an "Ask me first" switch that is off, once Rust Moss offers those tools in chat.
- If an agent offers a mode that skips asking, Moss does not select it.
- **Limit:** Moss sees a delete by an agent's own tool only when the agent reports it. Commands always ask, so a delete typed as a command is covered when the agent asks. A delete hidden inside a file edit is not.

### 4.8 API keys and local models

| Source                                              | Chat                                                                         | State                                                                |
| --------------------------------------------------- | ---------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| OpenAI-style address with a key                     | OpenCode, through the generic provider package                               | Works today (**read**, `credential.rs:34`)                           |
| Ollama, LM Studio, llama.cpp, vLLM on this computer | Same, using their OpenAI-style `/v1` address                                 | Address allowed today. Ollama rows are not offered for chat          |
| The same on another home computer                   | Same                                                                         | Refused today over `http`. Allowed with a warning (ruling 6)         |
| Anthropic or Google key                             | OpenCode with that maker's package                                           | Proposed. Package names are present in OpenCode 2.2.6, not exercised |
| Azure, Bedrock, Vertex                              | OpenCode or the agent's own sign-in window                                   | Proposed, not exercised                                              |
| A key for an agent that supports custom providers   | The agent's `providers` command. Claude and Codex adapters both advertise it | Later option                                                         |

- Keys stay in Moss's sealed store. The agent process receives its own key in its environment, and Moss scrubs that exact value from its output.
- Background jobs keep calling these addresses directly, without an agent.
- **Home-network warning:** "This address isn't encrypted. Others on your network could read your chats."
- Any `http` address is allowed with a warning (ruling 6). A public one says: "This address isn't encrypted. Others on the internet could read your chats."

### 4.9 Your own command

- An administrator adds a name, program, arguments, settings (environment values) and extra readable folders. Members cannot add one, because the program runs on the shared server.
- **Secret settings belong to each person.** The administrator gives only the name. Each person enters their own value when they switch the agent on, and it is sealed in `ai_agent_users`. A shared value would be readable by every member, because the program runs as their agent.
- **The program's folder, its package folder and the extra folders may not be, contain or sit inside Moss's data or key folders.** The sandbox opens the program's own folder by itself (`confine.rs:56`), so a program placed straight in the home folder would otherwise open Moss's keys, which sit under it by default (`keystore/src/store.rs:5`).
- Moss adds three folders itself, and the rule does not apply to them. They are the account's own home and work folders, `runner/runtimes/`, and `runner/programs/<agent>/<version>/` for agents Moss installed.
- Moss resolves links before it checks, at save and again at start. This is a hard block, because it would open other accounts' files.
- The program runs with a member's account data when that member uses it. An administrator could use this to see private data, which breaks the "no admin private-data bypass" rule.
- **Therefore each person switches on an own-command agent for themselves** (ruling 4), on a screen that shows the program, arguments, setting names, values that are not secret, the program's folder and the extra folders. It also says that the program can read this computer's system folders, which the sandbox always opens (`confine.rs:33`). Changing any of them switches it off for everyone until they agree again. Moss compares all of them at every start.
- Settings that change how programs load (`PATH`, `LD_*`, `NODE_OPTIONS`, proxy, certificates) carry a warning on both screens.
- Registry installs come from the maker and need no such step. An administrator who controls the server computer can always replace files on it. This rule covers what Moss's screens allow.

### 4.10 Sharing with other accounts

- An installed agent is available to every active account. Each person signs in with their own subscription.
- An OpenAI-style entry can be shared through the relay, as today. The member never receives the key.
- The relay refuses every other key type for OpenCode today. It accepts only `/v1/chat/completions` on an `openai-compatible` entry (**read**, `runner_relay.rs:264-270`, `:301-305`). Phase 5 adds the Anthropic and Google paths and the `ollama` kind together with those entries.
- Moss does not share a new agent's subscription, because sharing would hand over the owner's sign-in files. Codex keeps its existing exception.
- A sign-in saved in `ai_agent_users` never appears as a choice for another person, because the table is owner only. An administrator's Claude and Codex sign-ins are the exception and stay shared as today. Claude goes through the relay, and Codex is a copied login (`runner_credential.rs:32-52`).

### 4.11 Privacy class

- Every agent sign-in and every own command counts as **Cloud** for the router. What the agent says about itself does not change that.
- Only an address on the Moss computer that the relay verifies can count as local. That means OpenCode through the relay, as the router spec requires (line 62).
- **A model on the home network is Cloud until someone switches it on (ruling 7).** Router phase 3 adds an "Allow my home network" switch beside each privacy limit, off by default. Until that switch is built, these models are always Cloud.
  - With the switch on, that limit also lets home-network models through. When several limits apply, each one must let the model through.
  - Both the relay and the direct calls that background jobs make check on every call that the address resolves to a private network address, and connect to the address they checked. If the check fails, the call is refused.
  - A "this computer only" limit with the switch off still means this computer only.

## 5. Phases

Mockups for a phase's screens are approved before that phase starts. Each phase updates `app-map-rust-ai.ts`, `app-map-rust-agents.ts` and the release note. Phase 1 also updates `app-map-rust-settings.ts`, which says only some people see Approvals, and the approval text in `app-map-rust-chat.ts`.

| Phase                         | Contents                                                                                                                                                                                            | Verification                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **1. Safe generic launch**    | `Acp` kind, launch record, tables, per-agent homes, whole-folder reads, closed local sockets, unknown tools ask, deletes and sends ask with two switches to turn that off, `initialize` answer kept | goose, Muse, OpenCode and Gemini all reach the chat step through the real client. The §3.3 table is rerun with a check for sockets that have no file path, and each new refusal is also seen failing with the protection off. Claude, Codex and OpenCode chats still work without a new sign-in. With auto-approve on, a delete in Moss's own app, two module deletes (`tasks.deleteList` and the version-checked `notes.delete`), a send by a test outside tool (with no approval group, and with one that allows automatic running) and a delete reported by an agent each ask, and each is also seen running with its check removed. A send already sorted as safe asks with auto-approve off. With the matching switch off, each one runs. The other switch has no effect on it. Chat is refused when it tries to change a switch. The `CLAUDE.md` exception is added only after all of this passes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| **2. Sign-in window**         | Terminal sign-in, first test, member sign-in, sign out, tokens removed from output                                                                                                                  | A new account that is not an administrator signs in to goose and OpenCode from a phone, in the sign-in window, on a live dev server, sends a message and uses the clock tool. goose is placed on that server by hand, because installs arrive in phase 3. The member also signs in to Claude and Codex, their own sign-in is used ahead of the administrator's shared one, and a later shared Codex copy does not replace it. A member with a locked model still gets that model after signing in to their own agent. With the personal-choice switch off, a member can pick a model on their own sign-in and cannot pick a shared one. An administrator whose default was saved before the update signs in to goose, sees no lock, picks a goose model and gets it, while summaries stay on the saved default. That default still works with the switch off, and does not lock them after they become a member. After a key change, the sealed Claude token of a member with no other sealed data still opens. An administrator's goose sign-in is not offered to the member, and none of the member's are offered to the administrator. A planted fake token with no recognisable shape, printed in two pieces, is missing from the live view between the pieces, the reply and the saved chat, and shows up when the removal is switched off. A normal chat with tool calls comes through unchanged. A search of logs, database, job payloads and exports finds no planted token. The raw backup file does not show it, and the opened backup holds it only under that account's agent folder |
| **3. Registry installs**      | Registry browser, checksums, archive types, Node and uv, update, remove                                                                                                                             | Install one agent of each type from a clean server. A file that does not match its published checksum is refused, with no way to continue. An agent with no checksum warns and installs after a yes. An archive with an outside path is refused. A script in a package cannot read an account folder. A restored backup downloads its agents again                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| **4. Easier phone sign-in**   | Codes, links, pasted address                                                                                                                                                                        | Muse by code and one `localhost` agent by pasted address, both from a phone. Wrong host, port, path and a second use are refused                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| **5. Own command, any model** | Own commands with personal consent, Anthropic and Google keys, Ollama for chat, home-network addresses, relay support for the new key types                                                         | One hand-written ACP program, one Anthropic key and one Ollama on a second computer each hold a chat with a tool call. A second account uses the shared Anthropic key without receiving it. A changed command, setting or folder does not run for a member until they agree. A folder inside Moss's data, a link to one, and a program sitting in the home folder are each refused                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| **6. macOS and Windows**      | Installs on both, keyring behaviour, sandbox options                                                                                                                                                | Two accounts sign in to the same agent on each system. The test records whether they see each other's sign-in. Every install shows the ruling 2 warning                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |

Stop points:

- **Phase 1:** if local sockets cannot be closed on supported Linux, stop and ask Ben before adding untested agents.
- **Phase 4:** pasted addresses have never been tried. Test one real agent first. If it fails, drop that way in and keep the sign-in window.
- **Phase 6:** if two accounts share a keyring sign-in, warn on multi-person servers.

After phase 3, run every registry agent through start and `initialize` in an empty sandbox. That result fills the "Tested" marks.

## 6. Changes to the model router spec

These parts of `2026-12-21-moss-model-router-design.md` name fixed agent kinds. The router should take an agent id and read facts from the launch record.

| Place                                      | Fixed today                                                        | Change                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------------------------ | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §3 privacy rule (line 62)                  | `claude-acp`, `codex-acp`, `antigravity-acp` are Cloud             | Every agent route is Cloud, except OpenCode through the relay to an address Moss verifies. A home-network address counts as Cloud under any limit whose "Allow my home network" switch is off                                                                                                                                                                             |
| §3 and §4.2 privacy filter (lines 60, 148) | Any Cloud route is removed from a tighter limit                    | One exception: a home-network route passes a limit whose switch is on                                                                                                                                                                                                                                                                                                     |
| §3 address check (lines 61, 191)           | A local route must be on the same computer                         | Same for local routes. A home-network route must resolve to a private network address, checked before each connection, in the relay and in direct calls                                                                                                                                                                                                                   |
| §4 `PaymentRoute` (line 114), phase 0      | A route is a row in `ai_provider_configs`                          | A route id carries a source, either a provider row or the person's own `ai_agent_users` row                                                                                                                                                                                                                                                                               |
| §3 route telemetry (lines 75-78), phase 0  | Read access follows the provider row                               | For an `ai_agent_users` route, only the owner can read allowance and spend rows, and administrators cannot. Writes follow the router's own rules                                                                                                                                                                                                                          |
| §4 eligibility (line 118)                  | Subscription types listed by vendor                                | Any agent sign-in is eligible for chat and spawned agents. Background use needs a direct call                                                                                                                                                                                                                                                                             |
| §4.2 pin order (line 155), phase 1         | A personal pick needs `override_enabled` and `allow_user_override` | Both apply to shared provider rows only. A pick on the person's own `ai_agent_users` row needs neither, and nor does an administrator's own default. An administrator's lock on an account moves to the front, ahead of space and task pins, which stay ahead of the person's pick. The server-wide administrator pin keeps its place. Privacy limits apply to every pick |
| §4.4 effort (line 198)                     | Claude, Codex and OpenCode flags                                   | ACP agents use the effort option they report. None reported means none sent                                                                                                                                                                                                                                                                                               |
| §4.4 `SpawnRoutingPlan` (line 201)         | `agent_kind`                                                       | `agent_id`                                                                                                                                                                                                                                                                                                                                                                |
| Phase 1 (line 236)                         | Test uses `codex-acp`                                              | Add one agent Moss has no code for                                                                                                                                                                                                                                                                                                                                        |
| Phase 2a (line 237)                        | Drivers and relay for three kinds                                  | Build after phase 1 of this spec, on the `Acp` kind                                                                                                                                                                                                                                                                                                                       |
| Phase 2b                                   | Uses `SpawnRoutingPlan`                                            | Same field change                                                                                                                                                                                                                                                                                                                                                         |
| Question 3 (lines 253-255)                 | Fix for `codex-acp` and `antigravity-acp`                          | Same fix for any agent sign-in                                                                                                                                                                                                                                                                                                                                            |

- **Router phase 0 names no agent, but its tables should allow both sources from the start.** For an `ai_agent_users` route, the privacy class, eligibility, limits and model id are columns on that row. The privacy class is always Cloud. The model id is plain text and does not need an `ai_configured_models` row.
- If router phase 0 lands without the second source, phase 2 of this spec adds it in a new migration.
- Router phase 3 draws and builds the "Allow my home network" switch with its privacy controls.
- Router phase 3 needs route cards for agents that report no allowance, shown as "Limit not reported".
- The fixed list in `runner_config.rs:27-34` and its test at `:366` go away in phase 1.

## 7. Screens that need mockups

Drafts are in the mockups folder. Each uses shipped design-system parts. The rulings added the locked view of screen 2, the Mac view of screen 7, and screen 14.

| #   | Screen                                | Phase | Draft file                                               |
| --- | ------------------------------------- | ----- | -------------------------------------------------------- |
| 1   | AI agents in Settings (administrator) | 1     | `01-agents.html`                                         |
| 2   | AI agents in Settings (member)        | 2     | `02-agents-member.html`, `02-agents-member--locked.html` |
| 3   | Sign-in window                        | 2     | `03-sign-in-window.html`                                 |
| 4   | First test result                     | 2     | `04-first-test.html`                                     |
| 5   | Permission card for an unknown tool   | 1     | `05-permission.html`                                     |
| 6   | Add agent                             | 3     | `06-add-agent.html`                                      |
| 7   | Install, no checksum, and on a Mac    | 3     | `07-install.html`, `07-install--mac.html` (phase 6)      |
| 8   | Agent details, update, remove         | 3     | `08-agent-details.html`                                  |
| 9   | Choose how to sign in                 | 4     | `09-sign-in-choice.html`                                 |
| 10  | Sign in with a code                   | 4     | `10-sign-in-code.html`                                   |
| 11  | Paste the address back                | 4     | `11-sign-in-address.html`                                |
| 12  | Your own command, and its consent     | 5     | `12-own-command.html`                                    |
| 13  | Add a model by key or address         | 5     | `13-add-model.html`                                      |
| 14  | Ask before deleting and sending       | 1     | `14-approvals.html`                                      |

## 8. Not proven

- No agent was signed in, and no real chat was held with any new agent.
- 39 of the 46 registry agents were not run, and one (Antigravity) crashed at start.
- Removing a new agent's exact tokens from its output has not been built or tried. Today's cleaning by shape was read in the code and not tested here.
- Antigravity's sign-in methods are unknown.
- Pasting an address back has not been tried with any agent.
- Anthropic, Google, Azure, Bedrock and Vertex models through OpenCode have not been tried.
- Closing local sockets on Linux has been tried only on Ubuntu 24.04, x86-64.
- Keyring use by any agent, on any system, has not been checked.
- Nothing was run on macOS or Windows.
- Which agents report a delete as a delete has not been checked.

## 9. Rulings

Ben, 2026-12-22. No question is open.

| #   | Ruling                                                                                                                                                                                                                                                             | Where      |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------- |
| 1   | An agent may keep its sign-in file the way its maker writes it, without extra encryption. This is a written exception to the rule, and it starts only when phase 1's tests pass. It also covers the Codex sign-in copies Moss makes for sharing, as worded in §4.4 | §4.4       |
| 2   | Agents can be installed on Mac and Windows, with a warning that nothing walls one person's agent off from another's                                                                                                                                                | §4.6       |
| 3   | Everyone can sign in to an agent. Administrators still choose which agents are installed. A model an administrator locked for someone still wins. The server's personal-choice switch covers shared models only                                                    | §4.1, §4.2 |
| 4   | Each person switches on an administrator's own command for themselves                                                                                                                                                                                              | §4.9       |
| 5   | No published checksum gets a warning and needs a yes. A checksum that does not match is refused                                                                                                                                                                    | §4.3       |
| 6   | Moss can connect to a model over an unencrypted address, with a warning                                                                                                                                                                                            | §4.8       |
| 7   | Models on the home network are a choice the person switches on. They count as cloud until then                                                                                                                                                                     | §4.11      |
| 8   | Moss downloads uv only when it is needed                                                                                                                                                                                                                           | §4.5       |
| 9   | Agent updates always wait for a tap                                                                                                                                                                                                                                | §4.3       |
| 10  | Deletes and sends ask by default, even with auto-approve (YOLO) or a never-ask mode on. People can turn that off in settings                                                                                                                                       | §4.7       |
