# Reusable Test Sign-ins for Coding Agents — Design Note

- **Task:** JS-809
- **Date:** 2026-12-29
- **Status:** Proposed. Nothing here is built, and no real sign-in was used to write it.
- **Related:** `2026-12-22-any-agent-support-design.md` (the "agent spec"), JS-768, JS-770, JS-802

Each claim says how it was checked: **ran** (on the test machine, fake values only), **read** (code, scripts or task notes) or **docs** (the maker's own pages, read 2026-12-29).

## 1. Recommendation

**Keep sign-ins that never change in `herdr-secret`, and keep sign-ins that renew themselves in one test-only folder that is never copied.** Ben does one thing now. Ben runs `claude setup-token` in a private terminal, approves it in the browser, and pastes the one-year token into a masked box named `MOSS_TEST_CLAUDE_TOKEN`. The OpenCode Go key is already in the vault. From then on, each test starts a throwaway Moss, and a small setup script puts the token into it by name. The script seals the token the way Moss does, the test runs on the cheapest model, and the throwaway is deleted. Ben is asked again only when a token expires or is revoked. Agents that renew their own sign-in (Antigravity, and Muse until shown otherwise) wait until the sign-in window is built. Each then gets one test folder that Ben signs in to once. Dashlane is not used.

The setup script does not exist yet. Until it does, each new throwaway Moss needs one sign-in from Ben (section 5).

## 2. The three options

|                     | `herdr-secret`                 | Test-only sign-in folder                                  | Dashlane CLI                                                                         |
| ------------------- | ------------------------------ | --------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| **Good for**        | Keys and long-lived tokens     | Sign-ins that renew themselves                            | Passwords people type                                                                |
| **On this machine** | Installed and in use (**ran**) | Pattern in use for one older test copy of Moss (**read**) | Installed. Signed out when started with an empty home (**ran**)                      |
| **Ben's setup**     | One paste per secret           | One browser sign-in per agent                             | Register a device with a second factor, then store its key somewhere safe (**docs**) |
| **Runs unattended** | Yes                            | Yes, one test at a time                                   | Yes, once the device key is set (**docs**)                                           |
| **Renewal**         | Not needed until expiry        | The agent renews the file in place                        | Cannot follow a file that keeps changing                                             |
| **If it leaks**     | One token                      | One agent's sign-in                                       | The device key opens the whole vault (**docs**)                                      |
| **Verdict**         | **Use now**                    | **Use later, for renewing agents only**                   | **Do not use**                                                                       |

Dashlane adds a second vault whose own key would still have to live in `herdr-secret`. Its maker recommends a separate Dashlane account for unattended devices (**docs**).

## 3. Why a fresh copy per test is not safe for every agent

Some agents swap their renewal token each time they renew. If a copy renews, the original stops working.

- JS-768 already met this. The machine's own Codex sign-in was dead because its renewal token had been used (**read**, task notes).
- OpenAI's guide allows one machine or one queue of jobs per copy, and says to keep the renewed file. It prefers API keys for automation, and rules this method out for public repositories (**docs**). Such a file must never reach this repository or its CI.

The Claude token has no renewal step. It is one fixed value that lasts a year, so many tests can use it at once (**docs**).

| Agent               | Test sign-in                                       | Kept in                        | Ben's part                             |
| ------------------- | -------------------------------------------------- | ------------------------------ | -------------------------------------- |
| Claude              | One-year `setup-token`                             | `herdr-secret`                 | One approval and one paste a year      |
| OpenCode            | OpenCode Go key                                    | `herdr-secret` (already there) | None                                   |
| goose               | The same OpenCode Go key                           | `herdr-secret`                 | None. Not tried yet                    |
| Antigravity (`agy`) | Google sign-in, ideally a test-only Google account | Test folder                    | One sign-in, later                     |
| Muse                | Meta sign-in by code                               | Test folder                    | One sign-in, later                     |
| Gemini CLI          | None. Personal sign-in has closed (JS-802)         | —                              | None. `agy` covers Gemini models       |
| Codex               | None available. Use the stand-in from JS-768       | —                              | None. Report live chat as "not proven" |

Codex, Gemini CLI, `agy` and Muse also accept API keys (**docs**, **ran** for the option in `--help`). Ben's standing rule is that model tests use subscriptions, not API keys, so this design does not use them.

## 4. How it works

### 4.1 Fixed tokens

1. The test starts a throwaway Moss as today. The secret is not given to that command, because its log file is written directly and `herdr-secret` cannot hide anything in it.
2. A separate command runs the setup script through `herdr-secret run`. The token reaches the script as an environment setting, never as an argument.
3. The script seals the token with the throwaway's own key and adds the same provider row that a real sign-in saves (**read**, `agent_signin.rs:829`). It prints only "ready" or "failed".
4. The test picks the cheapest model Moss finds and sends one real message. Only an answer proves the sign-in.
5. The throwaway, its database and its folders are deleted.

The script is needed because Moss accepts only a one-time code for Claude, not a finished token (**read**, `agent_signin.rs:496`). It lives with the test tools and is not part of the product. It must refuse any database that is not a throwaway. It skips the sign-in screen, so a change to that screen still needs Ben once.

For OpenCode, the test posts the key to Moss's normal "add provider" address, `POST /api/ai/providers`. OpenCode Go also wants a session header that Moss does not send, so JS-768's small relay stays in place for now (**read**).

### 4.2 Renewing sign-ins

- Each agent gets one folder outside every repository, readable only by its owner. Ben signs in there once. It never starts as a copy of a real home.
- A test takes a lock, **moves** the folder into the throwaway Moss, and moves it back at the end. Only one live copy ever exists. After a crash, the next test must recover the folder before it starts.
- The test cannot reach the desktop's password store. `agy` on Linux looks there first (**docs**), so an empty home alone could still pick up Ben's real sign-in. goose also needs `GOOSE_DISABLE_KEYRING` set (**docs**).

### 4.3 When a sign-in stops working

The test stops, reports "sign-in expired" and does not retry. The agent runs `herdr-secret ask MOSS_TEST_CLAUDE_TOKEN --force`, and Ben pastes a new token.

## 5. Checklist

### JS-768 (close local sockets)

Only the live chat proof is left. It needs Claude and OpenCode, and OpenCode is already proven.

- [ ] **Ben:** lift the hold. A sign-in does not do that.
- [ ] **Ben:** approve using the Claude plan for these tests (section 7).
- [ ] **Agent:** run `herdr-secret ask MOSS_TEST_CLAUDE_TOKEN --why "Claude sign-in for Moss tests"`, then end the turn.
- [ ] **Ben:** in a private terminal, not an agent chat, run the command below. Approve it, paste the token into the masked box, choose the Moss space, and close the terminal.

  ```bash
  claude setup-token
  ```

- [ ] **Agent:** write the setup script from 4.1 in the task's scratch harness and check it with a fake token first.
- [ ] **Agent:** chat with the old sandbox, switch to the new one, restart the runner, and chat again with no new sign-in.
- [ ] **Agent:** report Codex live chat as "not proven" and include the stand-in result.
- [ ] **Agent:** delete the throwaway and search its logs, database and proof files for the token without printing it.

**If the script is not ready:** start the throwaway and use Moss's own sign-in screen. Ben opens the link and pastes the one-time code into a masked box. JS-768 has already prepared this. It works for that one throwaway only.

### JS-770 (run any agent safely)

- [ ] JS-768 is merged, because JS-770 comes after it.
- [ ] Claude and OpenCode reuse the two secrets above to show that existing chats still work. Ben does nothing new.
- [ ] goose, Muse, OpenCode and Gemini only have to **reach the chat step** (agent spec, section 5). They need no sign-in for that.
- [ ] Do not sign in to any new agent yet. The agent spec allows it only after all phase 1 checks pass (section 4.4).
- [ ] Codex live chat stays "not proven" unless a test sign-in becomes available.

### Follow-up tasks

1. Move the setup script from JS-768's scratch folder into the shared test tools, with a test that it refuses a real database.
2. Build the test folder, lock and recovery for `agy` and Muse, with the agent spec's phase 2.

## 6. Safety limits

- **The vault is not encrypted.** It is a plain file that only its owner can read (**ran**, **read**). It keeps values out of chats and logs. It does not stop a hostile program running as the same user.
- **Hiding works on whole values only.** A single token was hidden when printed. A token taken from inside a stored sign-in file was printed in full (**ran**). For that reason, sign-in files do not go in the vault.
- **Hiding covers only what the command prints.** It does not cover files, screenshots, databases or a second program's log.
- **The agent being tested can read its own token.** Moss removes the exact Claude token from the agent's output (**read**, `transport.rs:98`), but an encoded copy would pass. Tests use made-up data and trusted prompts.
- **Reviewers cannot use the vault** (**read**).

Maker rules that shape this design (**docs**):

| Maker     | Rule                                                                                                                                                          | Effect                                                                                |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| Anthropic | `setup-token` is offered for scripts and CI. Plan limits assume ordinary individual use. Developers may not collect or pass on other people's Claude sign-ins | Run the unmodified `claude`, on Ben's own plan, for Ben's own tests. Keep tests short |
| Google    | `agy` may run inside another app. Taking its token out, or sharing one sign-in between people, is not allowed (JS-802)                                        | Run `agy` itself, and never read or share its token                                   |
| OpenAI    | One copy per machine or queue, and not for public repositories                                                                                                | If Codex returns, treat it as a renewing sign-in                                      |

How Moss itself stores Claude sign-ins on other people's servers is a separate question. This note does not settle it.

## 7. Decisions for Ben

1. **Use the Claude plan for these tests?** Recommended: yes, with this separate token and the cheapest model. An earlier yes covered one pull request only. The alternative is a second paid account, which protects the main plan's allowance but costs more.
2. **Use a test-only Google account for `agy`, later?** Recommended: yes. Antigravity has a free plan with a weekly limit (**docs**), and this keeps the real account and its allowance out of tests. Nothing waits on this today.

## 8. Not proven

- No live sign-in or model answer was tried with this design.
- The setup script is not written. Its steps come from reading the code.
- Whether the Claude token can be revoked without affecting other Claude sign-ins.
- Whether Muse and `agy` swap their renewal token, and whether `agy` works from a file when the password store is closed.
- Whether goose works with the OpenCode Go key.
- Whether the free Antigravity plan allows enough use for tests.

## 9. Sources

- Local: `herdr-secret` (help text and source), `dcli --help` and `dcli status`, JS-768 task notes and harness, `rust-spike/shell/app/src/{agent_signin,ai_settings,runner_credential}.rs`, `rust-spike/agents/src/{credential,transport}.rs`, `scripts/run-gate.sh`
- [Claude Code authentication](https://code.claude.com/docs/en/authentication) and [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance)
- [Codex account sign-in in CI](https://learn.chatgpt.com/docs/auth/ci-cd-auth)
- [Antigravity sign-in](https://antigravity.google/docs/cli/authentication) and [plans](https://antigravity.google/docs/plans)
- [goose settings](https://goose-docs.ai/docs/guides/environment-variables)
- [OpenCode Go](https://opencode.ai/docs/go)
- [Dashlane CLI devices](https://cli.dashlane.com/personal/devices)
