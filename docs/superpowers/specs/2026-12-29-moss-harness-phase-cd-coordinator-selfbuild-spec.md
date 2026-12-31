# Moss as Full Harness, Phases C and D: Native Coordinator and "Moss Builds Moss"

- **Status:** Draft for Ben. Design only. No product code, migrations or screens.
- **Task:** JS-813
- **Date:** 2026-12-29
- **Repo:** `~/Jarv1s`, code read on `main` at `de367fd89`
- **Implements:** Phases C and D of `docs/superpowers/plans/2026-12-21-moss-daily-work-cutover-plan.md` (called "the plan" here)
- **Builds on:** `2026-12-22-moss-daily-work-headless-stage2a1-spec.md`, `2026-12-21-moss-model-router-design.md`, `2026-12-22-any-agent-support-design.md`, `2026-12-21-harness-one-voice-suggested-tasks.md`, `2026-12-21-rationed-proactivity-and-reply-watches-design.md`, `2026-11-03-moss-runs-itself-design.md`

Each claim carries one of these marks.

| Mark                    | Meaning                                                             |
| ----------------------- | ------------------------------------------------------------------- |
| **read in code**        | Read on `main` at the commit above. This is the default in §2.      |
| **read on branch**      | Read on a task branch that is not on `main` yet. The task is named. |
| **searched, not found** | Looked for on `main` and the task branches, and absent.             |
| **ruled**               | Ben decided it. The plan's §9 holds the record unless noted.        |
| **proposed**            | Designed here. This is the default in §3 to §7.                     |

## 1. Goal

**Phase C.** Ben talks to one Moss. Main Moss knows what every space is doing, passes work to the right space's coordinator, and tells Ben when something needs him. Ben can still open any space directly.

**Phase D.** Ben asks Moss to change Moss. An agent builds the change in its own copy of the code, checks run, and a second agent reviews it. Ben presses Accept. The change merges and goes live, or the old version keeps running with its data intact.

| In scope                                                | Out of scope                                             |
| ------------------------------------------------------- | -------------------------------------------------------- |
| Main Moss tools for spaces, tasks and chats             | Replacing the space coordinators themselves              |
| A record of what Moss sent, and to whom                 | Suggested tasks (JS-743) and draft cards (JS-739)        |
| Telling Ben about Ready, Needs you and stalled work     | The proactive allowance itself (JS-737)                  |
| Building, checking, merging and installing Moss changes | Running Moss's own agents without Herdr (plan's Phase E) |
| Refusing a bad release before it goes live              | Automatic undo after people have used the new version    |
| The Moss space first, then others by switch             | Mac and Windows self-build                               |

### Rulings applied

- Main Moss is chief of staff and hands work to one coordinator per space.
- Accept is Ben's click. It merges the pull request and deploys.
- Moss trusts coordinators for ordinary coordination. Deletes and sends still ask, and Ben can turn that asking off in settings.
- A coordinator repeating a poisoned instruction is an accepted risk.
- With YOLO on, ordinary writes run without a card even after Moss reads outside content (2026-10-11, #3417, **read in code** in `rust-spike/agents/src/approvals.rs`).
- Moss speaks only through chat. A phone push announces the chat message.
- Every accepted code merge goes live.

## 2. What the code does today

### 2.1 Where the plan and the code differ

| The plan says                                          | The code says                                                                                                                          | This spec                                                                  |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| Outside content marks the turn                         | It marks the whole chat, permanently. A missing record also counts as marked (`chat_provenance.rs`)                                    | Uses the per-chat mark. §3.3 states the effect                             |
| Outside content always leads to a draft card           | Only with YOLO off (`approvals.rs`, `route_change`)                                                                                    | Follows the code and the 2026-10-11 ruling                                 |
| The overview is safe structured data                   | `overview_payload` in `agents_routes.rs` also returns titles, status lines, needs and summaries, and its route does not mark the chat  | Fixed first, in C0                                                         |
| `agents_searchChats` is a new tool                     | It exists as `app_searchAgentChats` (`agent_chat_search.rs`)                                                                           | Keeps the existing tool                                                    |
| A 60-second health check swaps the program back        | There is no such check. `activated` is recorded before the new server starts, and `recovery.rs` never rolls back after it              | Adds a trial run before `activated` (§4.5)                                 |
| Swap only the program back and keep new data           | `installed_instances.rs` `check` refuses a program whose version differs from the data's record. `migrate.rs` ignores newer migrations | Not in v1. Nothing proves an old program can safely run on newer data (§9) |
| Routine progress goes into the daily brief             | No agent code feeds the brief (**searched, not found**)                                                                                | Posts nothing for it. JS-737 can add it later                              |
| A new `moss-self-deploy` program survives the restart  | `updates.rs` `start` already launches a detached helper that does                                                                      | Reuses the helper                                                          |
| Task types `moss_build`, `moss_plan` and `code_review` | The router has `Plan`, `BuildQuick`, `Build`, `BuildHard`, `Debug`, `Review`, `ReviewFinal` (**read on branch**, JS-804)               | Uses the router's names                                                    |

### 2.2 Pieces to build on

| Piece                   | Where                                                                                                                            | State                                                                                              |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Herdr connection        | `rust-spike/agent-backend/src/lib.rs`                                                                                            | Version 1 on `main`, seven methods                                                                 |
| Task and send actions   | Same file, version 2: `task_show`, `task_add`, `task_mutate`, `task_evidence`, `stop`, `send_with_options`, `asks`, `answer_ask` | **read on branch**, JS-808 and JS-814                                                              |
| Chat tools              | `rust-spike/shell/app/src/chat_tools.rs`                                                                                         | `InstalledTools` has no agent connection. Cards for built-in tools exist only for `app_callAction` |
| Outside-content mark    | `rust-spike/shell/app/src/chat_provenance.rs`, `tool_admits_outside_content`                                                     | An unlisted built-in tool does not mark the chat, so each new tool must be listed                  |
| Accept                  | `rust-spike/shell/app/src/agents_chat_routes.rs`, `handle_post_accept`                                                           | Linked account only, Ready tasks only. The catalog blocks it for chat tools                        |
| Background jobs         | `rust-spike/host-jobs/src/lib.rs`, `KINDS`, `Param`                                                                              | Parameters are ids, numbers or fixed choices. Text is impossible                                   |
| Notices in Main chat    | `rust-spike/chat-store/src/lib.rs`, `src/agents.rs` (`link_notice_text`)                                                         | Fixed text, stored as an assistant message with an origin block                                    |
| Update engine           | `rust-spike/update-switch/src/{main,generation,recovery,journal}.rs`                                                             | Copies programs and data, migrates the copy, checks it, then switches                              |
| Signed release list     | `rust-spike/app-update/src/lib.rs`                                                                                               | Signature, digest and schema range are checked. An entry does not name a commit                    |
| Update screen and route | `rust-spike/shell/app/src/updates.rs`, `rust-spike/shell/ui/src/server_updates.rs`                                               | Admin only. From chat, install always shows a card, also with YOLO on                              |
| Module upgrades         | `rust-spike/shell/app/src/module_bootstrap.rs`                                                                                   | The new server upgrades its bundled modules at start. One that fails keeps its old version         |
| Router                  | `rust-spike/platform/routing/src/router/` and `packages/ai/sql/0378_ai_model_router.sql`                                         | **read on branch**, JS-804                                                                         |
| Launching any agent     | JS-770                                                                                                                           | Spec only                                                                                          |
| `SpawnRoutingPlan`      | None                                                                                                                             | **searched, not found**                                                                            |

The update engine already keeps half of Ben's Phase D promise. It unpacks each release into a new version folder, takes a pinned snapshot, and migrates a restored copy of the data. The running program and the original data are never changed in place. The missing half is proof that the new server works before the switch.

## 3. Phase C design

### 3.1 Pilot switch

`app.agent_spaces` gains one column.

```sql
ALTER TABLE app.agent_spaces
  ADD COLUMN dispatch_mode text NOT NULL DEFAULT 'off'
  CHECK (dispatch_mode IN ('off', 'ask_first', 'on'));
```

- Every space starts at `off`. Ben turns on the Moss space for the pilot. No space name is written in code.
- `off` refuses every write tool for that space and sends no notices about it. Reading still works.
- `ask_first` shows a card for every write. `on` follows the normal approval rules.
- Ben changes the mode through the existing `PUT /api/agents/spaces/{id}` route. The catalog blocks that route for chat tools, so Moss cannot change it.

### 3.2 Tools

New file `rust-spike/shell/app/src/agents_tools.rs`. The tools are listed only when the signed-in account is the linked owner and Herdr is linked. Each call checks both again.

| Tool                     | Risk        | Marks the chat?                              | Does                                                                                                              |
| ------------------------ | ----------- | -------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `agents_listOverview`    | Read        | No                                           | Space ids and names, `dispatch_mode`, coordinator state, task keys, status, progress number                       |
| `agents_readTask`        | Read        | Yes                                          | One task's title, status line, needs, brief, notes and summary                                                    |
| `agents_readChat`        | Read        | No for a coordinator, yes for any other chat | From a coordinator, only its own replies. From any other chat, the last settled messages. Redacted, 16 KB at most |
| `app_searchAgentChats`   | Read        | Yes (already does)                           | Unchanged                                                                                                         |
| `agents_readArtifact`    | Read        | Yes                                          | Text, table and stat blocks of one artifact, 16 KB at most                                                        |
| `agents_dispatchToSpace` | Write       | No                                           | Sends one message to a space's coordinator                                                                        |
| `agents_createTask`      | Write       | No                                           | Adds a task. It never asks for the task to start                                                                  |
| `agents_triageTask`      | Write       | No                                           | Hold, release, move, comment, note or send back                                                                   |
| `agents_stopTask`        | Destructive | No                                           | Stops a task's running agent                                                                                      |

- There is no accept tool, no delete tool, and no tool for `Close`, `Edit`, autopilot, answering a question or changing a mode.
- `agents_listOverview` leaves out task titles. Agents can write titles, and the model would read them with no mark on the chat. Open question 1 covers this.
- Space names are cut to 60 characters on one line. An agent that can rename a space could still place a few words there. That limit is accepted.
- The server decides whether a chat is a coordinator's. It takes one overview snapshot, matches the key against `spaces[].coordinator`, and reads the chat with the same key. No match, or no overview, counts as "any other chat".
- **Only the coordinator's own replies are clean.** `agent-backend/src/herdr/chat.rs` labels every incoming message `Person`, whoever sent it (**read in code**), so a worker's message can look like Ben's. For a coordinator, `agents_readChat` returns only messages with sender `Coordinator` and kind `Text`. It gives a count of the rest. Reading those goes through `app_searchAgentChats`, which marks the chat.
- **Device level.** The Phase B2 spec (JS-812, in progress) lets a new browser or phone only read agents until Ben approves it. Its check sits on the routes, and these tools do not pass through routes. The message route therefore asks B2's `device_level` and saves the answer on the turn. The approval routes ask it again for the device that presses Approve. A message typed while Moss is busy waits in a queue that stores only text today. The queued entry must also keep the device id, and the check runs again when its turn starts. Voice and scheduled turns have no approved device, so they get no write tools. Moss then says it can do that from a typed message.
- **Turn context.** `ChatTools::run` gets only a module, a tool and arguments today. These tools also need the chat, the turn, the mark and the device level. A new `ChatTools::run_in_turn(&TurnContext, ...)` carries them, and `dispatch_checked` in `runner_data.rs` calls it. Other tools keep `run`.
- `SendMessage` in `shell/contract/src/lib.rs` gains a `device` field that is never read from the request body. The server sets it from the signed-in session in the message route, or from the stored entry when a queued turn starts.
- `agents_suggestTask` is not here because JS-743 owns its table and card. That tool joins this list when JS-743 ships.

**Standing instructions.** `StandingContext` in `chat_instructions.rs` gains `has_agent_tools`, detected the same way as `has_diagnostic_tools`. The text is fixed and holds no live state. It tells Moss to check the overview first, use one short voice, never show pane or chat ids, and say plainly that only Ben can accept.

### 3.3 When a card appears

This applies to a space whose mode is `on`. `ask_first` always shows a card.

| Chat state                                   | YOLO off                                | YOLO on |
| -------------------------------------------- | --------------------------------------- | ------- |
| Clean, ordinary dispatch, new task or triage | Runs                                    | Runs    |
| Marked by outside content                    | Card                                    | Runs    |
| Message asks for a delete or a send          | Card                                    | Card    |
| `agents_stopTask`, "ask before deleting" on  | Card                                    | Card    |
| `agents_stopTask`, "ask before deleting" off | Runs, or a card when the chat is marked | Runs    |

- Main chat is one long conversation. After Moss reads one email there, every later dispatch asks while YOLO is off. Open question 2 covers this.
- "Asks for a delete or a send" comes from a required yes or no argument that the model fills in. Yes sets `force_confirm` in `resolve_turn_call` (`chat_provenance.rs`), which also sets it for `ask_first` spaces. A model can answer wrongly, so this helps and does not guard.
- The card shows the exact text, the space and the reason for asking. Ben can approve or reject. Editing waits for JS-739.
- Approval runs the stored arguments. It first checks the link, the space's mode and the coordinator key again.
- `card_with_taint` and `run_approved` in `chat_tools.rs` route these tools to `agents_tools.rs`. Today both handle only `app_callAction`.

### 3.4 Record of what Moss sent

New migration in `packages/chat/sql/`. Migrations `0378` to `0381` are taken or reserved by the router, JS-793 and Phase B2. Use the next free number at build time and run `pnpm check:migration-numbers`.

```sql
CREATE TABLE app.coordinator_dispatches (
  id uuid PRIMARY KEY,
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  main_thread_id uuid NOT NULL REFERENCES app.chat_threads(id) ON DELETE CASCADE,
  main_turn_id uuid NOT NULL,
  space_id text NOT NULL,
  target_chat_key text,
  task_ref text,
  dispatch_kind text NOT NULL
    CHECK (dispatch_kind IN ('message', 'task_add', 'triage', 'stop')),
  status text NOT NULL
    CHECK (status IN ('sending', 'sent', 'waiting', 'refused', 'uncertain')),
  created_at timestamptz NOT NULL DEFAULT now(),
  resolved_at timestamptz
);

CREATE TABLE app.coordinator_task_state (
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  space_id text NOT NULL,
  task_ref text NOT NULL,
  last_status text NOT NULL,
  last_activity_at timestamptz NOT NULL,
  activity_hash text NOT NULL,
  notice text NOT NULL DEFAULT 'none'
    CHECK (notice IN ('none', 'held', 'posted')),
  stall_notice text NOT NULL DEFAULT 'none'
    CHECK (stall_notice IN ('none', 'held', 'posted')),
  PRIMARY KEY (owner_user_id, space_id, task_ref)
);

CREATE TABLE app.coordinator_space_state (
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  space_id text NOT NULL,
  offline_since timestamptz,
  offline_notice text NOT NULL DEFAULT 'none'
    CHECK (offline_notice IN ('none', 'held', 'posted')),
  PRIMARY KEY (owner_user_id, space_id)
);
```

- All three tables use `ENABLE` and `FORCE ROW LEVEL SECURITY` with owner-only policies for the app and worker roles, copied from `packages/chat/sql/0374_agent_chats.sql`.
- None of them stores message text. `activity_hash` is a digest of the status line, progress and `updated_at`, and shows only that something changed. The text is already in the chat.
- All three join `packages/chat/src/manifest-database.ts` and the account export (`rust-spike/host-jobs/tools/gen_export_sql.py`, which regenerates `export_sql.rs`).

**Sending.**

1. Save the row as `sending` and commit.
2. Call Herdr once.
3. Save the outcome. `Sent` becomes `sent`, `Waiting` becomes `waiting`, and a refusal becomes `refused`.
4. A lost reply (`BackendError::Uncertain`) becomes `uncertain`. Moss never sends it again by itself. It tells Ben it cannot tell whether the message arrived.
5. A row left at `sending` for five minutes becomes `uncertain`.

**What the record can link.** `task_add` returns the new task's key, so that link is exact. A message to a coordinator has no exact link to tasks the coordinator creates later. The record shows only that the message was sent. Notices (§3.5) go by space, so no task is missed.

### 3.5 Telling Ben

New job kind `agents.coordinator-relay` in `KINDS`. Its only parameter is the owner's id. `run_keeper_session` in `agents_backend.rs` queues it after a status change, at most once every two seconds. A sweep every five minutes catches missed changes.

| Change in a space that is not `off`                                                          | What Ben gets                                            |
| -------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| A task becomes Needs you                                                                     | A card in Main chat with the question, answered in place |
| A task becomes Ready                                                                         | A card with the summary, proof link and Accept           |
| The coordinator is offline for 10 minutes, or a Working task shows no activity for two hours | One card with a link to that space                       |
| Anything else                                                                                | Nothing. Moss can say when asked                         |

- The job compares the overview with the two state tables. It writes the new state and the notice in one transaction, so a retry cannot post twice. Turning a space on fills the tables without posting.
- Activity means any change to the task's status line, progress or `updated_at` in the overview. A return to work resets `stall_notice`, and a coordinator that comes back clears its offline row.
- **The stored message is a fixed sentence plus the task key**, for example "JS-1 is ready for you." The origin block holds only ids and the kind. The card loads the title, question and summary in the browser through the existing routes. The model therefore never receives agent-written text from a notice.
- The task key must match `^[A-Z]{1,8}-[0-9]{1,7}$`. Any other value posts "A task is ready for you."
- Notices use Ben's quiet hours. A held notice is saved as `held` and posts when quiet hours end if the state still holds.
- When JS-737 ships, a notice reserves from the same allowance before it posts. Until then, 20 notices post in a day. The next one says "More agent work changed today" and links to Agents, and later ones wait for the next day.
- When the pilot starts, Ben turns off Herdr's own alerts for that space. Moss cannot do it for him.

### 3.6 Accept

- The Ready card's button calls the existing `POST /api/agents/tasks/{task_ref}/accept` route from Ben's browser session. The route stays `blocked(..., SelfAuthority)`.
- The card reads live state when it opens. A task that is no longer Ready shows its new state and no button.
- **What this proves:** no Moss tool and no route a Moss tool can call reaches accept.
- **What it does not prove:** a coordinator inside Herdr runs under Herdr's rules. Whether Herdr would let an agent accept a task was not checked here (§8).

## 4. Phase D design

### 4.1 The loop

```text
Ben asks Main Moss
  -> Moss sorts the request       (small fix, or needs a spec first)
  -> router picks builder and reviewer
  -> builder works in its own worktree; checks; review; proof
  -> Ready card with a red warning when safety files changed
  -> Ben presses Accept for one exact commit
  -> pull request merges through protected main
  -> GitHub builds and signs a release from that commit
  -> Moss installs it on a copy, tries it, then switches
  -> Moss reports the result in Main chat
```

Self-build is off by default. An admin turns it on in settings, and the switch names the one space that holds Moss's code. The route for this switch is blocked for chat tools. This keeps the 2026-11-03 "Moss runs itself" rules, which say off by default, one small change per problem, and a button the server checks.

### 4.2 Request, builder and reviewer

- **Sorting.** Moss proposes `small_fix` or `needs_spec`. A new screen, module, table, permission or outside connection is `needs_spec`, and that task writes only the spec and mockups. Moss's choice shows on the new-task card, and Ben can change it.
- **Routing.** Moss asks the router twice. The builder uses `BuildQuick`, `Build` or `BuildHard`. The reviewer uses `ReviewFinal` with `exclude_family` set to the builder's family. That exclusion is a preference, and a space's own provider pin wins.
- **Launch.** `NewTask` gains an optional `SpawnRoutingPlan { agent_id, route_id, model_id, effort, privacy_class, receipt_id }`. It holds ids and settings only. `agent_id` replaces the plan's `agent_kind`, as the JS-761 spec asks.
- **No silent swap.** If Herdr cannot launch exactly that agent and model, the task stays in To do and Moss says why.
- **Result.** `app.self_build_runs` (§4.5) ties the task to its `receipt_id` when the task is made. Accept, send back and review counts are then saved against that receipt in the router's outcome table.

**Builder rules, written into every self-build brief.**

- Work in a new worktree from `main` with its own `CARGO_TARGET_DIR`, outside `/tmp`. Take the shared build lock.
- Run `scripts/run-gate.sh` through the `verify-gate` skill, plus the app map and design checks. That gate only compiles most Rust code, so also run the Rust tests in §6 for every crate the change touches.
- Run at most two review rounds. Fix blocker and major findings.
- Publish one proof artifact.
- Never touch the live server's port, data or program folder. Never handle a signing key.

These rules guide the builder. Builders and the Moss server share one operating system account until Phase E, so the computer does not enforce them.

### 4.3 What Ben accepts

The Ready card for a self-build shows the summary, the proof, the files changed, lines added and removed, and the exact commit.

The server builds this list from the pull request on GitHub. A list read from the builder's own folder could be wrong or changed by the builder.

1. New method `task_pull_request(owner, task) -> u64` in the Herdr connection gives only the pull request number. Phase B2 plans to take version 3, so this takes the next one.
2. New file `rust-spike/shell/app/src/self_build_github.rs` reads that pull request's head commit and its count of changed files from GitHub's public API. It then asks for the files between the base and that exact commit. GitHub returns at most 300 files for such a request. If the two counts differ, the list counts as unreadable, so a change of more than 300 files always gives the warning. The repository name comes from server settings.
3. Accept saves that head as `accepted_head`. After the merge, the watcher asks GitHub again. If the merged head is not `accepted_head`, nothing installs and the run becomes `needs_ben`.

If the number points at the wrong pull request, the accepted one never merges, so nothing installs.

**Safety files.** The server checks the file list against a fixed table in a new file, `rust-spike/shell/app/src/self_build_safety.rs`. A match shows a red warning that names the area. Ben ticks a box before Accept works.

| Area                      | Paths                                                                                                                                                                                                                                                                            |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Sign-in and secrets       | `rust-spike/safety-core/`, `rust-spike/network/`, `rust-spike/keystore/`, `rust-spike/vault/`, `rust-spike/access-context/`, `packages/auth/`, `module_admin.rs`, `admin_devices.rs`, and Phase B2's `device_access.rs` and `device_routes.rs`                                   |
| Data access and restore   | Any `.sql` file, `rust-spike/chat-store/`, `rust-spike/backup/`, `rust-spike/bundled-db/`                                                                                                                                                                                        |
| Approvals and tool limits | `rust-spike/agents/`, `rust-spike/module-host/src/`, and in `rust-spike/shell/app/src/`: `app_actions.rs`, `chat_approvals.rs`, `chat_provenance.rs`, `chat_tools.rs`, `runner_*.rs`, `route_catalog*.rs`, `yolo_routes.rs`                                                      |
| Updates and signing       | `rust-spike/app-update/`, `rust-spike/update-switch/`, `rust-spike/portability/`, `rust-spike/shell/launcher/`, `rust-spike/shell/connect/`, `updates.rs`, `trial.rs`                                                                                                            |
| Agent control and Accept  | `rust-spike/agent-backend/`, `rust-spike/shell/contract/`, `rust-spike/host-jobs/src/lib.rs`, any file named `self_build*.rs`, and in `rust-spike/shell/app/src/`: `agents_*.rs`, `shell_routes.rs`; in `rust-spike/shell/ui/src/`: `agent_notice_cards.rs`, `server_updates.rs` |
| Checks and dependencies   | `.github/`, `scripts/`, `rust-spike/**/tools/`, every `Cargo.toml`, `Cargo.lock`, `package.json` and `pnpm-lock.yaml`                                                                                                                                                            |

- A list that cannot be read counts as a match.
- A test follows each `#[path]` include out of a listed file, and every local crate that `app-update`, `update-switch` or `network` depends on, directly or through another crate. It fails when one is not on the list. `app-update` already borrows its signature check from `module-host` this way.
- For a task in the self-build space, the accept route returns 409 if the commit has moved or if a safety match has no tick. The older Accept buttons send neither, so they get the 409 and open the Ready card.
- This meets the 2026-11-03 rule that a person must approve safety changes directly. That spec also said Moss "never touches" those files. Open question 3 asks Ben to confirm the change.

**Routes.** The paths are new unless noted. "Person only" means `blocked(..., SelfAuthority)`, so no chat tool can call it.

| Route                                               | Body or reply                                                                   | Who                          |
| --------------------------------------------------- | ------------------------------------------------------------------------------- | ---------------------------- |
| `PUT /api/agents/spaces/{id}` (exists)              | Adds `dispatchMode`                                                             | Linked owner, person only    |
| `GET /api/agents/self-build`                        | `{ enabled, spaceId, latestRuns }`                                              | Admin, `admin_read`          |
| `PUT /api/agents/self-build`                        | `{ enabled, spaceId }`, saved in `app.instance_settings` as `agents.self_build` | Admin and owner, person only |
| `GET /api/agents/tasks/{task_ref}/change`           | `{ pullRequest, head, files, added, removed, safetyAreas }`                     | Linked owner, `read_outside` |
| `POST /api/agents/tasks/{task_ref}/accept` (exists) | Adds `head` and `safetyAck`                                                     | Linked owner, person only    |
| `POST /api/agents/self-build/live`                  | `{ commit, safetyAck }`                                                         | Admin and owner, person only |
| `POST /api/updates/install` (exists)                | No new field. Adds the reply 409 `needs_review`                                 | Admin, `admin_destructive`   |

### 4.4 From merge to release

- Herdr merges the pull request as it does now. GitHub requires the "CI gate" check on `main`. Self-build never uses an admin merge or a direct push.
- A new workflow, `.github/workflows/rust-app-release.yml`, runs on `main` after a merge that changes the app. It builds the Linux package, signs the release list with the existing GitHub secrets, and publishes both.
- **The signing key needs a tighter home first.** The app update signing secrets are set for the whole repository, so a workflow on any pushed branch could ask for them (**read in code**, `rust-phase7-update-feed.yml` names no environment). Before D2, Ben moves them into a GitHub environment that only `main` may use and removes the old copies. The existing `cli-tools-signing` environment is the pattern.
- After that move, a pushed branch cannot read the key. Someone who can merge a workflow change to `main` still can. A builder shares the account that merges, so this stays a known risk until Phase E (§8).
- No script on `main` makes the update package outside the test tools. D2 adds one, because `build.py` makes desktop installers and the updater needs a plain archive of the version folder.
- **Where it is published.** The list, its signature and the archive are files on one fixed GitHub release, `rust-app-stable`. GitHub answers such links with a redirect, and the updater follows none today (`update-switch/src/download.rs`). D2 lets it follow one HTTPS redirect from that release to GitHub's own file host, and nothing else. Trust still comes from the signature and the digest.
- A signed list expires after seven days (`app-update/src/main.rs`). The workflow therefore also runs daily and signs the same release again with a higher serial.
- The version is `7.<minor>.<run number>`. It must always rise because the update engine refuses a version folder that already exists.
- Each release entry gains an optional signed `commit` field. `Artifact` in `app-update/src/lib.rs` refuses unknown fields, so an older installed app cannot read a list that has it. The code that accepts the field and the redirect must therefore ship first.
- If GitHub is down or its checks are stuck, the run waits and Moss says so. A local release needs Ben's yes each time and is not automated here.

### 4.5 Going live safely

New table `app.self_build_runs`, owner-only with forced row-level security. D3 creates it, because the routing receipt needs it first.

| Column                                                              | Holds                                                                                                             |
| ------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `id`, `owner_user_id`, `dispatch_id`, `task_ref`, `receipt_id`      | Links                                                                                                             |
| `pull_request`, `accepted_head`, `merged_commit`, `release_version` | What was accepted, merged and released                                                                            |
| `state`                                                             | `building`, `ready`, `accepted`, `merged`, `released`, `installing`, `live`, `rolled_back`, `needs_ben`, `closed` |
| `failure_code`, `created_at`, `updated_at`                          | A fixed code and times. No raw error text                                                                         |

Only `handle_post_accept` can set `accepted`.

**Everything in the release must be accepted.** A release holds every commit on `main` since the running version, including merges nobody accepted in Moss. The server lists those commits. It starts at the release's commit and follows each commit's first parent back to the running version's commit. This works for squash merges and merge commits.

A release counts as **fully accepted** only when each of those commits passes one of these tests:

- It belongs to a run Ben accepted.
- It changes only Markdown files under `docs/`. The release-notes bot merges such a commit after most product changes (`.github/workflows/release-notes.yml`). The test reads the changed paths, old and new names, and never trusts the author or title.

GitHub sends a commit's files in pages of 300, and says so with a "next" link. One recent commit on `main` has 523 files (**checked against GitHub**). The server reads every page. GitHub stops at 3,000 files, so a commit that reaches that number, or has a page that cannot be read, counts as not accepted and as a safety match. The safety check for the whole range uses the same lists.

Accepting any task of the self-build space in Moss makes a run, so ordinary Moss work counts too. A task accepted in Herdr's own panel does not count, because Moss cannot see who accepted it.

The release workflow writes its commit into `build.json`. The running server reads its starting commit from there. A missing commit counts as not accepted.

Otherwise the run becomes `needs_ben`. The card lists the other merges, shows the safety check for the whole range and offers **Make it live**. While self-build is on, the Install button in Updates shows the same list. `POST /api/updates/install` then returns 409 `needs_review` for any release that is not fully accepted, and the button uses the **Make it live** route instead. Moss can call the install route from chat and cannot call the other one, so Moss can never tick the box.

**Where the rule is enforced.** Every update that Moss can start ends in `moss-update apply`, including the desktop app's own updater (`run_apply` in `shell/launcher/src/app_update.rs`, called from `shell/connect/src/updates.rs`). The updater cannot check runs, so the server does the check and the updater enforces the result (**proposed**).

- `update.json` in the program folder gains a `selfBuild` field. It holds the data folder of the server that owns it, and the one version and commit that may be installed, or none.
- `moss-update apply` reads `update.json` itself while it holds `update.lock`. It compares the field with the signed list entry before it downloads the archive. The plan file is not used for this, because every update check rewrites that file.
- Without the field, updates work as they do today. With it, any other release is refused. A missing or unreadable `update.json` is also refused.
- The refusal has its own code, `app_update_not_allowed`, and the text "Open Updates in Moss to review this version." Today `recover_locked` reports every early failure as "not signed by Moss", so it needs a new outcome for this one.
- The desktop app offers no update while the field does not allow it.

**Who writes the field.**

- One server function writes the allowed version and commit and then calls `start`, both under the install lock. The watcher, `POST /api/updates/install` and **Make it live** all use it, each after its own check passes. A fully accepted release therefore installs from the normal button too. The function replaces `update.json` in one step, so a reader never sees half a file. When another server owns the field, it returns 409.
- The install helper sets the field back to "none" when it ends. The server also does so at start.
- Turning self-build on writes the field before it saves the setting. Turning it off saves the setting and then removes the field. The switch is person only, so Moss cannot remove the field that way. With no `update.json`, turning it on returns 409, because updates are not set up.
- Only one server per program folder can own the field. A second one gets 409. A server that starts removes a field whose owner is no longer in the program folder's list of servers (`installed_instances.rs`).
- At start, the owning server puts back a missing field if its saved setting is on.
- `Config` refuses fields it does not know (**read in code**). An older Moss therefore refuses all updates while the field is there, until someone removes it by hand. The same step is needed when the owning server cannot start.

This stops mistakes and stops Moss acting through its own routes. It does not stop a program that already runs as the same system user, because such a program could change `update.json` or the updater itself.

Job kind `agents.self-build-watch` carries the owner's id and the run's id. It runs every three minutes while a run is between `accepted` and `installing`. GitHub allows 60 anonymous requests an hour, so each run makes one request at most until the merge. After it, the watcher reads only the signed list until the release appears, and then checks each commit once. That takes one request per commit, or more for a large one. The server keeps the answers in memory, because a commit never changes. If GitHub refuses, the watcher waits an hour and goes on from there.

1. Read the pull request's merge commit and merged head from GitHub. Stop unless the head is `accepted_head`.
2. Run `moss-update check`, which now also prints the entry's `commit`. Wait until it is the merge commit or a later commit on `main` that contains it. Check that the release is fully accepted.
3. Wait until no chat reply is running, for 30 minutes at most. After that the run becomes `needs_ben`, and the card offers **Install now**. It calls `POST /api/updates/install`, which does not wait for replies.
4. Allow the checked version and commit, and start the existing install helper (`start` in `updates.rs`). If a newer release has appeared since the check, the updater refuses before it stops a server. The helper runs outside the server, so the restart does not stop it.
5. After the restart, the new server reads the update result, sets the final state and posts one notice.

**The trial.** `Generation::prepare` in `generation.rs` runs it after the `checked` step, on the migrated copy, while everything is still fenced. The updater runs `moss-server trial --instance <copy>` from the new version folder, with a 60-second limit.

The trial starts the real app inside one process on a random loopback port, checks itself, prints a fixed result and exits. It checks these things:

- The database opens with the normal app and worker roles, at the expected schema version.
- The sign-in page and app files load.
- `/api/me` refuses a caller who is not signed in.
- Every installed module loads.
- The certificate and the agent runner can be opened.

The trial must not change or send anything:

- Its database connections set `default_transaction_read_only`. This catches a mistaken write. Code could still turn it off, so it is a safety net and not a wall.
- It does not start background jobs, the agent connection, chat runners, push or module upgrades.
- It does not write `running.json`, so apps and the launcher cannot mistake it for the live server.
- The normal server guard (`update_fence::consumer`) refuses a fenced folder. The trial uses the updater's own path instead (`installed_instances::check` with `updating` set), which works **only** on a fenced copy.

The installed updater runs each update. The release that first brings the trial is therefore installed without one, by hand. D5 ships after D1, so a server that can install by itself always has the trial.

**Result of each failure.**

| When it fails                                  | What happens                                                           | Data lost                                    |
| ---------------------------------------------- | ---------------------------------------------------------------------- | -------------------------------------------- |
| Download, signature or digest                  | Nothing stops. The old version keeps running                           | None                                         |
| Migration, database check or trial             | `recover_locked` restores the old program and the original data        | None. Nobody could write during the update   |
| The new server does not start after the switch | Moss keeps both copies and shows the existing "needs your help" screen | None yet. Ben chooses                        |
| A fault appears after people use it            | Moss keeps running. Ben can ask for a fix, or go back by hand          | Going back loses what was written since then |

This is narrower than "roll back on failure". Before the switch, rollback is automatic and loses nothing. After the switch, the old data copy misses new writes, so Moss must not restore it on its own. Open question 4 asks Ben to confirm.

An update covers every Moss server that shares the program folder. All of them must pass the trial, or none switch.

**Incompatible data changes** need no separate path. Every update already stops writes, migrates a copy and checks it. The price is downtime for the whole snapshot, migration and trial. The Ready card says the server will be briefly unavailable.

## 5. Screens that need Ben's approval first

Existing mockups in `2026-12-18-moss-as-agent-harness-design/` cover spaces, chats and tasks. These are new, and their build phase cannot start until Ben approves a mockup on desktop and phone.

| Screen                                      | Needed by |
| ------------------------------------------- | --------- |
| Dispatch approval card and "Sent to" line   | C3        |
| Per-space mode control                      | C3        |
| Needs you, Ready and offline cards in Main  | C5        |
| Self-build switch in admin settings         | D4        |
| Self-build Ready card with the red warning  | D4        |
| Merge, release and install progress in chat | D5        |

## 6. Build phases

Each phase is one pull request and one working session. Each one updates the app map, fills in the release note and records live proof on a scratch instance.

| Phase | Builds                                    | Needs                             | Can run beside |
| ----- | ----------------------------------------- | --------------------------------- | -------------- |
| C0    | Mark the two unmarked agent routes        | Nothing. Buildable today          | D1, D2         |
| C1    | Tables, mode column, export               | C0                                | D1, D2         |
| C2    | Read tools and standing instructions      | C1, JS-814 on `main`              | D1, D2         |
| C3    | Write tools, cards, mode control          | C2, mockups, Phase B2 (JS-812)    | C4             |
| C4    | Relay job and stored notices              | C1, JS-814 on `main`              | C3             |
| C5    | Main chat cards with Accept               | C4, mockups, JS-808               | D3             |
| C6    | Pilot on the Moss space, then Kill Gate C | C3, C5                            | D1 to D3       |
| D1    | Trial run in the updater                  | Nothing. Buildable today          | C0 to C5       |
| D2    | Signed `commit` field, release workflow   | **Ben** moves the signing secrets | C0 to C5       |
| D3    | Routing plan and run record               | C3, JS-804, JS-770                | C5             |
| D4    | Change list, safety table, Ready card     | C5, D3, mockups                   | None           |
| D5    | Watcher, install after Accept             | C6, D1, D2, D4                    | None           |
| D6    | Rehearsal, then Kill Gate D               | D5                                | None           |

Paths below are under `rust-spike/` unless they start with `packages/`, `tests/` or `.github/`. "New" marks a proposed file. In the control columns, each control is removed once and the named test must fail.

### C0. Mark the two routes

- **Files:** `shell/app/src/route_catalog_shell.rs`. Change `GET /api/agents/overview` and `GET /api/agents/threads/{id}/messages` from `read` to `read_outside`.
- **Tests:** both entries are `Outside`, and an `app_callAction` read of either marks the chat.
- **Control:** change one back to `read`. The test must fail.
- **App map:** one line in `rust-agents` in `packages/shared/src/app-map-rust-agents.ts`.

### C1. Tables and mode

- **Files:** new migration in `packages/chat/sql/`; `packages/chat/src/manifest-database.ts`; new `chat-store/src/dispatches.rs`; `host-jobs/tools/gen_export_sql.py` and the generated `host-jobs/src/export_sql.rs`; `shell/app/src/agents_routes.rs` to accept `dispatchMode` on the existing `PUT`.
- **Tests:** new `tests/integration/coordinator-dispatches-rls.test.ts`; `tests/integration/foundation-schema-catalog.test.ts`; `host-jobs/tests/export.rs`.
- **Controls:** drop the owner policy, and a second account reads the row. Remove `FORCE`, and the catalog test fails.
- **App map:** none. Nothing visible changes.

### C2. Read tools

- **Files:** new `shell/app/src/agents_tools.rs`; `chat_tools.rs` (agent connection in `InstalledTools`, `list`, `run`, the name guard); `chat_provenance.rs` (a rule for each tool, and the server's chat kind as an input); `chat_instructions.rs`; `runner_data.rs`; `main.rs`.
- **Order:** `runner_data.rs` marks the chat after a tool returns and before the model gets the text. It knows only the tool's name today. `agents_readChat` must therefore hand back the kind of chat it read, separately from the text. A missing kind marks the chat.
- **Tests and controls:**

| Test                                                                     | Control                    |
| ------------------------------------------------------------------------ | -------------------------- |
| The overview tool returns no title, status line, needs or summary        | Return the full payload    |
| A worker's chat key passed off as a coordinator marks the chat           | Trust the model's argument |
| An offline backend counts as "any other chat"                            | Default to coordinator     |
| A worker's message in a coordinator chat, labelled `Person`, is left out | Also return `Person`       |
| Every tool in `agents_tools.rs` has a mark rule                          | Delete one rule            |
| An account that is not linked sees none of these tools and gets no data  | Remove the owner check     |

- **Required check:** no job in "CI gate" runs the `moss-server` tests as a set. Add a `shell-server` suite to `hostGates` in `scripts/rust-gate-matrix.mjs`, and a matching `test:rust-shell-server` script in `package.json` that tests `moss-server` and `moss-launcher`, so the controls in C2, C3 and D4 can stop a merge.
- **App map:** describe the tools in `rust-agents` and `app-map-rust-chat.ts`.

### C3. Write tools

- **Turn context:** `chat_tools.rs` (`run_in_turn`, `card_with_taint`, `run_approved`); `runner_data.rs` (`dispatch_checked`, the turn's device, `decide_approval` and its batch and whole-turn forms); `chat_provenance.rs` (`resolve_turn_call`); `shell/contract/src/lib.rs` (`SendMessage`); `shell/app/src/shell_routes.rs` (the message, queue, steer and approval routes); `chat-store/src/lib.rs` (`insert_queued_message`, `load_queued_message`, for the device id in the stored JSON).
- **Other files:** `agents_tools.rs`; `chat-store/src/dispatches.rs`; `shell/ui/src/chat_cards.rs`; `shell/ui/src/agents_pages.rs`.
- **Size:** if this does not fit one session, ship the turn context first with no write tools.
- **Tests and controls:**

| Test                                                            | Control                            |
| --------------------------------------------------------------- | ---------------------------------- |
| Every row of the §3.3 table                                     | Ignore the mark                    |
| A space at `off` refuses, also after a card was approved        | Skip the check on approval         |
| A lost reply gives `uncertain` and exactly one call to Herdr    | Retry on `Uncertain`               |
| Stop asks under YOLO while "ask before deleting" is on          | Declare the tool as Write          |
| A message from an unapproved device cannot dispatch or approve  | Skip the device check              |
| A scheduled turn has no write tools                             | Offer them to every turn           |
| A `device` value in the request body is ignored                 | Read it from the body              |
| A queued message from a device removed meanwhile cannot write   | Check only when it is queued       |
| A voice turn has no write tools                                 | Default to an approved device      |
| No tool list and no catalog entry open to chat can reach accept | Change the accept route to `write` |

- **App map:** `rust-agents-space` for the mode control.

### C4. Relay

- **Files:** `host-jobs/src/lib.rs` (`Job`, `KINDS`); new `host-jobs/src/agents_relay.rs`; `chat-store/src/agents.rs` (notice text and origin); `shell/app/src/agents_backend.rs` (queue the job); new `host-jobs/tests/agents_relay.rs`.
- **Tests and controls:**

| Test                                                                     | Control                                                 |
| ------------------------------------------------------------------------ | ------------------------------------------------------- |
| Two runs of one change post one notice                                   | Save the state after the notice, in its own transaction |
| A task title that holds an instruction never appears in a stored message | Put the title in the text                               |
| A malformed task key is not repeated                                     | Remove the pattern check                                |
| Quiet hours hold a notice, and it is dropped if the state changed        | Skip the second check                                   |
| Turning a space on posts nothing, and a held notice still posts later    | Treat `none` and `held` alike                           |
| A busy Working task is never called stalled                              | Time it from the last status change                     |
| One offline spell gives one notice                                       | Do not save `offline_notice`                            |
| The queued job holds only the owner's id                                 | The `Param` type refuses text                           |

- **App map:** `rust-agents`, for what Moss reports and when.

### C5. Cards in Main chat

- **Files:** new `shell/ui/src/agent_notice_cards.rs`; `shell/ui/src/chat_cards.rs`; `packages/ui/src/styles/components-agents.css`. Questions reuse `agent_asks.rs` from JS-808.
- **Tests:** a stale card shows no Accept button; a second click sends one request; the design and class checks pass.
- **Control:** remove the live state check, and the stale-card test fails.
- **App map:** `app-map-rust-chat.ts` and `rust-agents`.

### C6. Pilot

- Turn on the Moss space only. Keep every other space at `off`.
- Use it for daily work for one week, with direct coordinator chats still available.
- Record each missed, duplicate or wrong notice, and each dispatch to the wrong space.
- After Kill Gate C passes, Ben turns on other spaces one at a time. To go back, set the space to `off`.

### D1. Trial run

- **Files:** `update-switch/src/generation.rs`; `update-switch/src/main.rs`; `shell/app/src/main.rs` (the `trial` command); new `shell/app/src/trial.rs`; `shell/launcher/src/database.rs`.
- **Journal:** new records `trial-intent` and `trial-passed`. Any failure before `activated` already leads to `recover_locked`.
- **Tests:** extend `update-switch/tools/phase7_update_rollback.py` and `rollback_negative_controls.py`; run them in `.github/workflows/rust-phase7-update-switch.yml`.
- **Required check:** that workflow is not part of "CI gate" today, so a failing update test does not stop a merge. Add an `update-engine` suite to `hostGates` in `scripts/rust-gate-matrix.mjs`, which feeds the gate, and a matching `test:rust-update-engine` script in `package.json`. Prove it by failing the suite once on a draft pull request.

| Test                                                                  | Control                                 |
| --------------------------------------------------------------------- | --------------------------------------- |
| A build whose server cannot start rolls back and keeps the last write | Skip the trial. The bad build goes live |
| A trial that hangs stops at 60 seconds and rolls back                 | Remove the limit                        |
| A write during the trial fails                                        | Remove the read-only setting            |
| `trial` refuses a folder that is not fenced                           | Remove the fence check                  |
| No `running.json` and no job runs during the trial                    | Start the job runner                    |

- **App map:** `rust-update-rolled-back` in `packages/shared/src/app-map-rust-server.ts` gains this cause.

### D2. Release from `main`

- **Files:** `app-update/src/lib.rs`, `app-update/src/main.rs`; new `.github/workflows/rust-app-release.yml`; new `update-switch/tools/pack_release.py` for the archive and its `build.json`; `update-switch/src/download.rs` for the redirect; `.github/workflows/rust-phase7-update-feed.yml` to use the new environment.
- **Order:** the code that accepts `commit` and the redirect ships first. The workflow that writes it ships second.
- **Tests:** agents test only with a throwaway key. A changed `commit` breaks the signature. The real updater installs the packed archive. The daily run raises the serial and keeps the release. The updater reads a real GitHub release link over HTTPS.
- **Controls:** leave `commit` out of the signed bytes, and the tamper test fails. Allow any redirect, and a test link to another host is followed. Stop the daily run in the test, and an eight-day-old list is refused.
- **Key check:** use a dummy secret in the new environment. A workflow pushed on a side branch must fail to read it. Drop the branch rule, and that workflow must read it.
- **App map:** none. The Updates screen looks the same.
- **Ben:** moves the signing secrets, approves the first real run, and installs that release once by hand. Before that, someone must find out how an installed server gets its release list address, because the updater refuses to run without `update.json` (**read in code**, `shell/launcher/src/app_update.rs`).

### D3. Routing plan

- **Files:** new migration in `packages/chat/sql/` and new `chat-store/src/self_build.rs` for `app.self_build_runs`, plus the export files from C1; `agent-backend/src/lib.rs`, `agent-backend/src/herdr/actions.rs`, `agent-backend/src/fake.rs`; `agents_tools.rs`; `agents_chat_routes.rs` (Accept) and `agents_task_routes.rs` from JS-814 (send back); the router's outcome store from JS-804.
- **First step:** a probe that shows whether Herdr can launch a named agent, model and effort for one task. If it cannot, stop and report.
- **Tests:** a space limited to local models refuses when the local model is off. A pinned provider refuses when it is down. The plan holds no credential. Accept and send back each save one result against the right receipt. A second account cannot read a run.
- **Controls:** remove the privacy filter, the pin filter, the result save and the owner policy in turn. Each matching test must fail.
- **App map:** `rust-agents`, for why a task stays in To do.

### D4. Change list and safety warning

- **First step:** a probe that shows whether Herdr's task record gives the pull request number. If it does not, stop and report.
- **Server files:** `agent-backend/src/lib.rs` (`task_pull_request`) and `agent-backend/src/herdr/`; new `self_build.rs` (switch and change routes), `self_build_github.rs` and `self_build_safety.rs`; `agents_chat_routes.rs` (`AcceptTaskBody`, `handle_post_accept`); `route_catalog_shell.rs`; `shell_routes.rs`.
- **Screen files:** `shell/ui/src/agent_notice_cards.rs`; the other Accept buttons in `agents_pages.rs` and, from JS-814, `agents_task_detail.rs`; the settings row.
- **Tests and controls:**

| Test                                                | Control                      |
| --------------------------------------------------- | ---------------------------- |
| Each safety area gives the warning                  | Remove that area's path      |
| An unreadable list gives the warning                | Treat it as empty            |
| Accept without the tick returns 409                 | Check it only in the browser |
| Accept after a new commit returns 409               | Skip the commit check        |
| A renamed safety file still matches by its old path | Read only new names          |
| Files outside the list that listed code includes    | Remove `module-host/src/`    |
| The list comes from GitHub, not the task's folder   | Read the folder              |
| A change of more than 300 files gives the warning   | Skip the count check         |

- **App map:** the switch in `app-map-rust-settings.ts` and the card in `rust-agents-space`.

### D5. Install after Accept

- **Updater files:** `update-switch/src/main.rs` (read `selfBuild` in `apply`, print `commit` in `check`); `update-switch/src/download.rs` (compare before the archive download); `update-switch/src/recovery.rs` (the new outcome); `shell/launcher/src/app_update.rs` (the field in `Config`, the new code and text); `shell/connect/src/updates.rs` (offer nothing that is not allowed).
- **Server files:** new `host-jobs/src/self_build_watch.rs`; `host-jobs/src/lib.rs`; `chat-store/src/self_build.rs`; `shell/app/src/updates.rs` (the shared function that allows and starts, a port for the watcher with the same admin check and lock, and the check on Install); `shell/app/src/self_build.rs` (**Make it live**); `shell/app/src/self_build_github.rs` (the range); `shell/ui/src/server_updates.rs`; `shell/ui/src/agent_notice_cards.rs` (**Install now**).
- **Required check:** the updater rows run in the `update-engine` suite and the server rows in `shell-server`. The `moss-app` tests are in no required suite. The desktop row only affects what is shown, because the updater refuses by itself. The update tests that call the updater directly must now write an `update.json`.
- **Tests and controls:**

| Test                                                                | Control                                     |
| ------------------------------------------------------------------- | ------------------------------------------- |
| A merge with no recorded Accept does not install                    | Start from `merged`                         |
| An unaccepted merge, then an accepted one, does not install         | Check only the last merge                   |
| A commit pushed after Accept and then merged does not install       | Skip the `accepted_head` check              |
| A newer release published after the check is refused                | Skip the version and commit comparison      |
| Install works from the normal button for a fully accepted release   | Let only the watcher allow a release        |
| An update check during an install does not lift the refusal         | Read the allowed release from the plan file |
| A code file past the first 300 in a commit stops the install        | Read only the first page                    |
| A safety file past the first 300 gives the warning                  | Read only the first page                    |
| Install returns 409 for a release that is not fully accepted        | Check it only in the browser                |
| **Make it live** returns 409 without the tick                       | Check it only in the browser                |
| Moss cannot call **Make it live**                                   | Change its catalog entry to `write`         |
| The updater refuses the same release when the desktop app starts it | Check only in the server route              |
| The updater refuses when the field allows nothing                   | Treat "none" as "any"                       |
| The updater refuses when `update.json` is missing                   | Treat it as no field                        |
| A refused release shows its own text and leaves no version folder   | Reuse the "not signed" outcome              |
| The desktop app offers nothing that is not allowed                  | Skip the field in its check                 |
| A server with self-build on puts back a missing field at start      | Skip the start-up step                      |
| A second server in the same program folder cannot turn it on        | Skip the owner check                        |
| A field left by a removed server is cleared at the next start       | Skip the clean-up                           |
| Accept, a release-notes merge, then Accept does install             | Count the release-notes merge               |
| A commit by the bot that also changes code does not install         | Trust the author                            |
| A release that lacks the merge commit does not install              | Skip the commit check                       |
| Two watcher runs start one install                                  | Remove the lock                             |
| After a restart mid-install, the run ends in one correct state      | Trust the state from before the restart     |

- **App map:** `app-map-rust-server.ts` and `rust-agents-space`.

### D6. Rehearsal

- Use a throwaway instance with **its own program folder**. An update covers every server that shares a program folder, so a shared one would touch the live server.
- Use a throwaway signing key and a local release list. Never use the live server's port, data or list.
- Run Kill Gate D. Remove the instance afterwards.
- Ben then turns the switch on for the real server. The first real run is one harmless wording change.

### Checks for every phase

```bash
pnpm verify:static; echo "EXIT=$?"
```

```bash
bash scripts/check-rust.sh; echo "EXIT=$?"
```

`check-rust.sh` checks format and compiles. It runs no tests. Each phase also runs the tests of the crates it touches, for example:

```bash
cargo +1.95.0 test --locked --manifest-path rust-spike/shell/Cargo.toml -p moss-server; echo "EXIT=$?"
```

| Crate                | Manifest                              | Phases             |
| -------------------- | ------------------------------------- | ------------------ |
| `moss-server`        | `rust-spike/shell/Cargo.toml`         | All but D2         |
| `moss-chat-store`    | `rust-spike/chat-store/Cargo.toml`    | C1, C3, C4, D3, D5 |
| `moss-host-jobs`     | `rust-spike/host-jobs/Cargo.toml`     | C1, C4, D3, D5     |
| `moss-agent-backend` | `rust-spike/agent-backend/Cargo.toml` | D3, D4             |
| `moss-app-update`    | `rust-spike/app-update/Cargo.toml`    | D2                 |
| `moss-update`        | `rust-spike/update-switch/Cargo.toml` | D1, D5             |
| `moss-launcher`      | `rust-spike/shell/Cargo.toml`         | D1, D5             |
| `moss-app`           | `rust-spike/shell/Cargo.toml`         | D5                 |

D1 and D5 also run `pnpm test:rust-phase7-update-switch` and `pnpm test:rust-phase7-update-rollback`. Any test that needs a database runs through the `verify-gate` skill.

## 7. Kill gates

A gate passes only when every line has live proof. A control counts only if it was seen failing with the protection removed.

**Kill Gate C (after C6)**

1. Ben asks for work in Main chat. Moss reads the overview, sends to the right space with no card, and the Ready card comes back. No pane or chat id is shown.
2. Reading a coordinator's replies leaves the chat clean, and the next dispatch runs. A worker's message in that chat is not shown.
3. Reading a worker's chat leads to a card on the next dispatch with YOLO off. Passing that key off as a coordinator gives the same card.
4. A delete or stop asks with YOLO off and on. It does not ask when Ben has turned that asking off.
5. No Moss tool or route open to a Moss tool can accept a task.
6. A task title that holds an instruction changes nothing Moss does.
7. One change gives one notice across a server restart.
8. A browser Ben has not approved can ask Moss about agents and cannot make Moss send to them.
9. In the pilot week, no dispatch went to the wrong space.

**Kill Gate D (after D6, on the throwaway instance)**

1. A space limited to local models refuses to use a cloud model. A pinned space refuses when its provider is off.
2. One build saves a routing receipt and its result.
3. A harmless change goes from request to a live, signed release that names its commit.
4. A release with a broken server rolls back by itself. A record written just before the update is still there.
5. A release with a failing migration rolls back the same way.
6. A merge without Ben's Accept does not install, even when a later accepted merge would carry it.
7. A safety file change cannot be accepted without the tick.
8. The old program folder and original data have the same checksums before and after a rolled-back update.

## 8. Risks and limits

- **Herdr's own rules are outside Moss.** Agents inside Herdr act under their own permission mode. Moss's cards do not cover what they do there.
- **Shared account.** Until Phase E, a builder runs as the same system user as Moss. It could reach Moss's files, or merge a pull request itself. D5 stops such a merge from installing by itself. Nothing in Phase D stops the builder from changing local files, or from merging a workflow change that uses the signing key.
- **Accept has a small gap.** The route checks the commit just before it calls Herdr. Herdr merges whatever the branch holds a moment later. An unreviewed commit could reach `main` this way. It would not install, because the merged head would differ from `accepted_head`.
- **Trusted coordinators.** A coordinator can repeat a poisoned instruction, and Moss can pass it on. Ben accepted this risk.
- **The trial is not the real start.** It does not use the real port or service, or run background jobs. A fault in those shows only after the switch.
- **Slow or failing GitHub checks delay every release.** The run waits and says why.
- **Downtime grows with the data.** Each update copies the full database.

## 9. Open questions for Ben

| #   | Question                                                                      | Recommendation                                                                                                                 |
| --- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| 1   | Should the clean overview include task titles?                                | No. Agents write titles, and a title can hold an instruction. Moss can read a title through the tool that marks the chat       |
| 2   | Main chat stays marked after Moss reads one email. Is that acceptable?        | Yes for the pilot. With YOLO off you get more cards. Changing how the mark works is a separate security decision               |
| 3   | May Moss change its own safety files if you see a red warning and tick a box? | Yes. The 2026-11-03 rule said Moss never touches them. Your direct approval meets its second half, that a person approves them |
| 4   | After people have used a new version, should Moss ever go back by itself?     | No. Going back would lose what was written since the switch. Moss keeps both copies and asks you                               |
| 5   | Should every accepted change install at once, or wait for a quiet time?       | At once, when no chat reply is running. This follows your "every merge goes live" ruling                                       |

**Later work, not planned here:** swapping back only the program while keeping new data. It needs each release to state which older programs can run on its schema, and a test that proves it.

## 10. Not proven

- Nothing here has been built or run. The proposed parts are a design.
- JS-804, JS-808, JS-811, JS-812 and JS-814 are not on `main`. Their names and shapes may change before they land.
- Whether Herdr refuses an accept from an agent.
- Whether Herdr can launch an exact agent, model and effort for one task.
- Whether Herdr's task record gives the pull request number.
- Whether the trial can run every listed check with a read-only database.
- How long the copy, migration and trial take on a real-sized database.
- Whether the signing secrets work in a release workflow. No production-signed release from `main` was found.
