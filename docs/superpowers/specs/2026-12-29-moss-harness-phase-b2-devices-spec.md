# Moss harness Phase B2: approved devices, Look and Talk

- **Task:** `JS-812`. Docs only.
- **Status:** Draft for Ben's approval. No product code starts before then.
- **Plan:** [cutover plan](../plans/2026-12-21-moss-daily-work-cutover-plan.md) §3.2 and Gate B2.
- **Design:** [harness design](2026-12-18-moss-as-agent-harness-design.md) §3.2 and §3.4.
- **Mockups:** `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design/05-devices.html`, plus `02-agent-chat--look-only.html` and `11-activity--list.html` in the same folder.
- **Builds on:** [Phase B1 spec](2026-12-22-moss-daily-work-headless-stage2a1-spec.md).
- **Checked against:** main at `de367fd89`.

## 1. Summary

Today any signed-in browser of the linked account can send messages to agents and accept their work. After B2, a new browser or phone can only read agents until the owner approves it.

- Each person gets a list of approved devices under **Settings / You / Devices**.
- An unapproved device has **Look**. An approved device has **Talk**.
- One check in front of every agent write enforces this. It runs on every request, so removing a device takes effect on its next request.
- Deleting a task or an artifact becomes possible, with Talk and a question first.
- Every Talk action appears in the owner's own activity list, without any message text.

Four choices in §10 need Ben. Each has a recommendation that this spec already follows.

### How claims are marked

| Mark         | Meaning                                                                       |
| ------------ | ----------------------------------------------------------------------------- |
| **[main]**   | Read in code on main                                                          |
| **[JS-nnn]** | Read in code on that task's unmerged branch. JS-814 is combining them         |
| **[stated]** | Read in the external `shepherdr-fork` service (3.1.2). No probe has run it    |
| **[new]**    | Proposed here. A security property marked [new] is true only once §9 is green |

## 2. Rulings and scope

| Ruling                                                                                                 | Effect here                                 |
| ------------------------------------------------------------------------------------------------------ | ------------------------------------------- |
| Devices live under You. Each person sees their own. An admin also sees everyone's (design, 2026-12-18) | §6 moves the page and adds the Everyone tab |
| A new device needs a fresh sign-in, then confirmation (design, 2026-12-18)                             | §4                                          |
| An approved device confirms by default. Email is an optional fallback (plan §9, Q8)                    | §4 builds the default. §10 Q1 covers email  |
| Talk needs no repeated password (plan §9, Q6)                                                          | §5 asks for no password on a write          |
| Deletes ask by default, also under YOLO. The user can turn asking off. No agent can (plan §9, Q9)      | §7 reuses the shipped switch                |
| Any signed-in session may approve an agent's permission request in B1 (B1 spec, O1)                    | Ends when the B2 check ships                |
| Every Talk action is logged as what, which session, which device and when, never text (design §3.4)    | §8                                          |

**Out of scope.** Terminals, approval-mode changes, "always allow", device keys and passkeys are **Drive** and belong to Phase E. B2 hides the mockups' Drive tags and their "device key" and "passkey" words.

**Must land first.** JS-814 combines JS-805, JS-806, JS-807 and JS-804. The B1 work in JS-808 and JS-811 must follow it. If B2 starts sooner, it guards whichever routes are on main, and §5 covers later ones without new code.

### Corrections to the plan

- The plan reads as if Devices already sits under You. It is in the **server** group today, in `rust-spike/shell/contract/src/settings.rs` **[main]**.
- The plan asks for a check on each route. This spec uses one check in front of all of them, so a new route cannot miss it.
- The service's `delete` takes a chat key such as `<task>/worker`, not a task reference **[stated]**.

## 3. Data

### 3.1 Migration numbers

| Number | Holder                                                          | State                |
| ------ | --------------------------------------------------------------- | -------------------- |
| 0377   | `packages/memory/sql/0377_agent_chat_memory.sql`                | Merged               |
| 0378   | `packages/ai/sql/0378_ai_model_router.sql` (JS-763, JS-804)     | On the JS-814 branch |
| 0379   | `packages/settings/sql/0379_sign_up_owner_audit.sql` (JS-793)   | Unmerged, on hold    |
| 0380   | `infra/postgres/migrations/0380_approved_devices.sql` **[new]** | Free on 2026-12-29   |
| 0381   | `packages/chat/sql/0381_agent_action_log.sql` **[new]**         | Free on 2026-12-29   |

Run `pnpm check:migration-numbers` again when each file is written. Devices are core sign-in data, so their file sits beside `infra/postgres/migrations/0238_companion_devices.sql`. The action log belongs to the chat package, which already owns the agent tables.

### 3.2 `app.approved_devices` [new]

One row is one browser for one person.

| Column                                                    | Notes                                                                       |
| --------------------------------------------------------- | --------------------------------------------------------------------------- |
| `id uuid`                                                 | Primary key                                                                 |
| `owner_user_id uuid`                                      | References `app.users`, deleted with the account                            |
| `label text`                                              | From `device_label` in `rust-spike/shell/app/src/profile_settings.rs`       |
| `device_kind text`                                        | `browser`, `phone_app` or `desktop_app`. Display only, never used to decide |
| `token_hash bytea`                                        | SHA-256 of the device cookie. The cookie itself is never stored             |
| `session_id uuid`                                         | The browser sign-in this row is tied to. No foreign key                     |
| `state text`                                              | `pending`, `approved` or `revoked`                                          |
| `code text`, `expires_at`                                 | Set only while pending                                                      |
| `approved_via text`                                       | `bootstrap`, `approved_device` or `server_command`                          |
| `approved_by_device_id uuid`                              | Set when another device approved it                                         |
| `created_at`, `approved_at`, `last_seen_at`, `revoked_at` | `last_seen_at` is written at most once a minute                             |

Constraints:

- Unique `(owner_user_id, token_hash)` among rows that are not revoked, so two people can share a browser and each needs their own approval.
- A trigger refuses any update to a revoked row. A new request from that browser makes a new row.
- An approved row must have a `session_id`.
- Unique `(owner_user_id, code)` among pending rows, so two waiting browsers never show the same code.
- Unique `owner_user_id` where `approved_via = 'bootstrap'`. The row outlives removal, so the first-device path can never run twice.
- Checks tie `state` to `code`, `expires_at`, `approved_at` and `revoked_at`.

Access:

- Row-level security is enabled and forced. The one general policy is `owner_user_id = app.current_actor_user_id()`, copied from `packages/chat/sql/0374_agent_chats.sql` **[main]**. An admin gets no exception.
- `jarvis_app_runtime` gets SELECT, INSERT and UPDATE. It gets no DELETE.
- `jarvis_worker_runtime` gets SELECT on named columns for account export. `token_hash`, `session_id` and `code` are left out.
- `jarvis_migration_owner` gets a SELECT policy, used only by the admin function in §6.3. The `agent_link_owner` function already uses this pattern **[main]**.

The database limits who can touch a row. The rules for moving between states live in one Rust file, `rust-spike/safety-core/src/devices.rs` **[new]**, and nothing else may write the table.

### 3.3 `app.agent_action_log` [new]

| Column                      | Notes                                                                       |
| --------------------------- | --------------------------------------------------------------------------- |
| `id`, `owner_user_id`, `at` | Same owner-only forced policy as §3.2                                       |
| `action text`               | One value from the list below                                               |
| `target_kind`, `target_ref` | Chat, task, artifact, space, device or approval card, by id only            |
| `device_id uuid`            | The device that acted. Empty only when the server command approved a device |
| `outcome text`              | `started`, `done`, `failed` or `unknown`                                    |

The app role gets SELECT, INSERT and UPDATE on `outcome` alone. It gets no DELETE. The worker role gets SELECT for account export. No column can hold a message, a comment or a title.

`action` accepts exactly these values:

- **Chats and requests:** `send`, `stop`, `answer_ask`, `answer_card`
- **Tasks:** `task_add`, `task_accept`, `task_send_back`, `task_change`, `task_delete`
- **Artifacts:** `artifact_reply`, `artifact_delete`
- **Spaces and link:** `space_settings`, `autopilot`, `link`, `import_start`, `import_pause`, `import_resume`
- **Devices:** `device_approve`, `device_deny`, `device_remove`, `device_rename`

## 4. Approving a device

### 4.1 What proves a device

Moss sets a second cookie holding 32 random bytes **[new]**. It is HttpOnly, SameSite=Lax, and Secure whenever the session cookie is. Both cookies are built by `SessionCookies` in `rust-spike/safety-core/src/auth.rs`.

- **Name:** `moss.device`, with the same `__Secure-` prefix rule as the session cookie.
- **Created:** at sign-up or sign-in, when the browser has none.
- **Lifetime:** 400 days, renewed at each sign-in. Closing the browser does not clear it.
- **Sign-out:** leaves it in place. `clear_cookies` lists only the three sign-in cookies **[main]**.

A cookie belongs to one address. A browser that opens Moss at two addresses counts as two devices.

A request has Talk only when all three are true:

1. It carries a live browser sign-in. `browser_session_id` finds it and returns nothing for a bearer token **[main]**.
2. Its device cookie matches an `approved` row of the same person.
3. That row's `session_id` is this sign-in.

| Event                                                | Result                                                                 |
| ---------------------------------------------------- | ---------------------------------------------------------------------- |
| Password sign-in on an approved browser              | `sign_in` ties the row to the new session. The browser keeps Talk      |
| Password sign-in on a new or removed browser         | Look                                                                   |
| Sign-out, or the sign-in lapses after a week         | No access. The approval waits for the next password sign-in            |
| Cookies cleared                                      | Look, as a new device                                                  |
| Someone copies only the session token                | Look                                                                   |
| Someone copies every cookie from an approved browser | Talk, until the device is removed or signed out. B2 does not stop this |
| Someone has the device cookie and the password       | Talk, because this looks the same as the owner signing in again        |
| Password sign-in while a request is pending          | The request is cancelled, and the browser asks again                   |

If tying the row fails, sign-in still succeeds and the browser has Look.

`AccessContext` keeps its two fields. The level is worked out from the request headers and never stored on it.

### 4.2 Steps for a new device

1. The person opens Devices on the new browser and presses **Ask to approve**.
2. They enter their password again through the existing sign-in route. `sign_in` also ends the browser's earlier session of the same person **[new]**.
3. The new browser requests approval. The server refuses unless the session's `created_at` is under 10 minutes old. Session refresh never changes `created_at` **[main]**.
4. The page shows a six-digit code and waits. The code lasts 10 minutes. A repeat request adds a new row and marks the earlier one revoked, in one transaction. If a new code matches another waiting one, Moss makes a new code. Each sign-in can make 5 requests, counted as the rows with its `session_id`, and then the page asks the person to sign in again. The limit is per sign-in, so one browser cannot use up another's.
5. An approved device shows the same browser and code under **Waiting for you**. The person compares the codes and presses **Codes match, approve**.
6. The approve request carries the code that was on screen. One update approves the row only if it is still pending, unexpired and has that code. Otherwise the answer is 409 and the page reloads the list.
7. Moss posts a fixed notice in Main chat naming the new device. `handle_post_link` in `rust-spike/shell/app/src/agents_routes.rs` already posts a notice this way **[main]**.

The code is for a person to compare, and knowing it grants nothing. A Look session sees only its own request, so it cannot copy the code or name of another waiting browser.

### 4.3 The first device

- **New account:** `sign_up` approves the browser that created the account, as `bootstrap`.
- **Existing account:** the first browser to complete steps 1 to 3 is approved at once, as `bootstrap`. This happens once per account, ever (§10 Q2). If two browsers try at once, the second becomes a normal pending request.

### 4.4 No approved device left

A command on the server approves the pending request with a matching code. It follows `moss-server agents unlink`, handled by `run_cli` in `rust-spike/shell/app/src/agents_routes.rs` **[main]**.

```
moss-server devices approve --account EMAIL --code CODE --instance DIR | --network FILE
```

It needs shell access to the server. It still needs the fresh sign-in, because only that creates a pending request.

### 4.5 Removing a device

Remove marks the row `revoked`, then ends its session with `end_session`. The order matters because a failure in the second step still leaves the device without Talk.

The removed browser's next request gets 401, because it is signed out. After it signs in again, its agent writes get 403. Gate B2 tests both.

An approved device can remove itself. The dialog says so when it is the last one. The admin **Sign out** button on People ends sessions and leaves approvals alone, because coming back still needs the password.

## 5. Enforcing Look and Talk

### 5.1 One check for all agent writes

`rust-spike/shell/app/src/device_access.rs` **[new]** holds a layer placed around the agent routes in `rust-spike/shell/app/src/shell_routes.rs`. It lets GET and HEAD through. Any other method under `/api/agents/` needs Talk, and it is refused before the body is read:

```json
{ "error": "Approve this device to do that", "code": "device_approval_required", "level": "look" }
```

The status is 403. If the check cannot reach the database, the answer is 503 and nothing is done.

The layer asks one question, which is whether this is an approved device of the signed-in person. Link ownership stays a separate check inside each handler (`require_linked_owner`). Linking happens before there is an owner, so mixing the two would make `POST /api/agents/link` impossible.

### 5.2 Routes covered

All paths start with `/api/agents`.

| Route                                                         | Source           |
| ------------------------------------------------------------- | ---------------- |
| `POST /link`, `PUT /spaces/{id}`                              | [main]           |
| `POST /chats/{key}/send`, `POST /tasks/{task_ref}/accept`     | [main]           |
| `POST /import`, `/import/pause`, `/import/resume`             | [main]           |
| `POST /spaces/{id}/tasks`, `POST /tasks/{task_ref}/send-back` | [JS-806]         |
| `POST /artifacts/{id}/versions/{v}/reply`                     | [JS-807]         |
| `POST /asks/{id}/answer`                                      | [JS-808]         |
| Stop, task change and autopilot                               | JS-811, building |
| `DELETE /tasks/{task_ref}`, `DELETE /artifacts/{id}`          | [new], §7        |

### 5.3 Callers that never get Talk

| Caller                             | Why                                                                                                                       |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| Main Moss through `app.callAction` | `guarded()` in `rust-spike/network/src/web.rs` strips cookies from these calls. The catalog also blocks each write [main] |
| Mac recorder and ring tokens       | `rust-spike/safety-core/src/companion_gate.rs` lists their allowed paths, with no agent path [main]. §5.6 covers voice    |
| Older bearer sessions              | They have no browser session, so condition 1 in §4.1 fails                                                                |

The Android app and the desktop connecting app show Moss in a web view with its own cookies, so each is approved like a browser.

Phase C will give Main Moss tools that call the agent backend directly and never pass through this layer. **Phase C must check the level of the device that sent the message.** B2 exposes `device_level(headers, actor)` in `rust-spike/safety-core/src/devices.rs` **[new]** for that, and the layer uses the same function. A queued phone message is checked when it arrives.

### 5.4 "Always allow"

On the JS-808 branch, "always allow" fails only because the answer body has no such choice. Gate B2 needs a real check, so B2 adds:

- `AlwaysAllow` in `AnswerBody` and `AskAnswer`.
- A check in the answer handler that returns 403 with `"code": "drive_required", "level": "talk"`.
- An arm in `validate_ask_answer` that accepts it for a permission request, so the fake backend can receive it.
- A refusal in the Herdr adapter, which stays until Phase E.

The control in §9 removes the handler check and sees the fake backend record the answer.

### 5.5 Main Moss on servers that do not confine agents

Main Moss runs as a program on the server. On a fully confined Linux server, it can reach only its own folders. macOS, Windows and older Linux kernels do not confine it, as `status()` in `rust-spike/agents/src/confine.rs` reports **[main]**.

There, a Look browser could ask Main Moss to run the approve command from §4.4, or to use Herdr directly, and then allow the shell card itself. The approval routes under `/api/chat/approvals` accept any signed-in session **[main]**.

B2 closes this path with two rules (§10 Q4) **[new]**. The first is about cards, and the second is about commands that raise no card (§5.6). When agents are not confined, allowing a card raised by the agent's own shell or file tools (`ApprovalSource::Agent`) needs Talk. This covers the single and batch answers. A whole-turn answer already refuses these cards **[main]**. Declining stays open to every session. YOLO does not skip these cards. The one card Moss answers by itself is a delete inside folders the agent may already change, when the delete switch is off (`rust-spike/shell/app/src/runner_data.rs`) **[main]**. That exception stays. A shell command can never use it, because `classify` in `rust-spike/agents/src/policy.rs` always asks about shell commands **[main]**.

Being on Linux is not enough to count as confined. The runner works out "confined" in one function with four inputs, so a test can fake each input alone. All four must be true:

1. The `moss-confine` launcher is present (`confine_bin`).
2. Landlock is enforced (`status()`).
3. The kernel can close local sockets to agents (`local_sockets::supported()`).
4. No account signs in from the person's own home folder. The runner already calls that setup "not a boundary" **[main]**.

The runner writes this record at startup and each time the accounts file reloads. It removes the old record first, and starts no turn until the new one is written. The record sits in the runner's own folder, beside the local sockets record. Agents may write only to folders below that one and to their sign-in folder **[main]**, so a confined agent cannot forge it. The runner already refuses a sign-in folder that contains the runner folder **[main]**. The server treats a missing or unreadable record as unconfined, and also a server with no runner folder. It never falls back to `status()`, as `local_sockets_closed` does today **[main]**. Any later feature that runs programs on the server needs the same rule.

On an unconfined server, allowing such a card is a Talk action. Each allowed card writes one `answer_card` row, so a batch writes several. The row starts as `started` and becomes `done` once the runner has taken the answer. If the log write fails, the answer is 503 and the card stays open. Declines, and cards on confined servers, are not logged.

### 5.6 Commands that raise no card

The three agent programs do not all ask before every command:

| Program     | What Moss sets today                                                                                                |
| ----------- | ------------------------------------------------------------------------------------------------------------------- |
| Codex       | Its own read-only sandbox, asking when it needs more (`rust-spike/agents/src/codex.rs`) **[main]**                  |
| Claude Code | Default permission mode (`rust-spike/agents/src/claude.rs`) **[main]**. Read commands may run without asking        |
| OpenCode    | Nothing. `rust-spike/agents/src/acp.rs` and `rust-spike/agents/src/credential.rs` set no permission rule **[main]** |

Phase 3 adds two protections **[new]**:

1. **OpenCode is told to ask** for shell, edit and web use on every launch. Moss passes this in `OPENCODE_CONFIG_CONTENT`. Today `credential.rs` sets that value only for one kind of sign-in **[main]**, so the ask setting must go into the same JSON and be sent on every OpenCode launch. OpenCode's own settings folder is writable by the agent, so the probe in §9.3 also tries to loosen the setting there.
2. **A turn needs Talk until the program is proven.** `rust-spike/agents/src/policy.rs` holds a fixed list of agent program and operating system pairs that passed the probe. The list starts empty. The check takes the list as an argument, so a test can pass its own. No setting or environment variable can change it. On an unconfined server with a pair that is not on the list, a Main Moss turn starts only if an approved device sent it.

**Where the check sits.** Every turn starts in `start_turn` in `rust-spike/shell/app/src/runner_start.rs`, whether it was typed, queued, steered or spoken **[main]**. That function gains a required `from_talk` value and refuses the turn before it saves or stops anything. A new way to start a turn cannot compile without giving the value.

The route works out the level with `device_level` (§5.3) and passes it as a separate argument to `send_message`, `queue_message` and `steer_message` in `rust-spike/shell/contract/src/lib.rs`. It is never a field of `SendMessage`, because the browser writes that body.

| Turn    | `from_talk`                                                                                                                                                                                      |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Typed   | The level of the request to `/api/chat/messages`                                                                                                                                                 |
| Steered | The level of the request to `/api/chat/steer`, checked before the running turn is stopped. If the old turn is slow to stop, Moss queues the text **[main]**, and the same level is saved with it |
| Queued  | The level when `/api/chat/queue` received it, saved with the queued message. A message saved without the mark counts as no                                                                       |
| Spoken  | Always no in B2                                                                                                                                                                                  |

The runner checks again. The chat request to the runner carries `from_talk`. After the runner reloads its accounts, it works out "confined" afresh and refuses the turn under the same rule. This covers an account that changed after the server read the record. By then the message is saved, so the turn ends as a failed turn with a fixed reply that says this message needs an approved device. Every failed turn is saved with the same general text today (`finish_turn_with_job` in `rust-spike/shell/app/src/chat_saved.rs`) **[main]**, so this needs its own `Outcome` value **[new]**. A voice request ends as `interrupted`, as after any failed turn **[main]**, and is not tried again.

**What a refused person sees.** The three routes answer 403 with `device_approval_required`, and the queue route stores nothing. Main chat keeps the typed text and shows the Look only footer from §6.2. Reading and stopping stay open. `start_turn` returns this refusal to the typed and steered routes as an error, because `send_message` ignores a successful result's value **[main]**.

**A refused message must not block the queue.** A message can be queued while sending is allowed and refused later, for example after the server stops confining agents. When a turn ends, Moss tries only the oldest queued message **[main]**. Phase 3 changes three things **[new]**:

1. `start_turn` answers a refused queued message with `Start::Refused`. Moss then tries the next one, until one starts or none are left.
2. The background job for a refused message finishes and does not retry.
3. The refused message stays in the queue list, marked **Needs an approved device**, with its Discard button. It is not added to the conversation, because Moss replays the conversation to the agent later. It can start after a later turn if sending is allowed again.

**Voice is off there.** A signed-in browser can link a ring recorder without Talk, and a ring recording becomes a Main Moss turn (`rust-spike/shell/app/src/chat_voice.rs`) **[main]**. On an unconfined server with an unproven pair, that turn is refused, whoever linked the ring. The voice job gets a new `Refused` result, which holds the request with `Settle::Hold` and does not try again. Main chat shows one fixed notice for each recording. It says that Moss did not act on the recording, that voice is off on this server, and that the person can type the message instead. The transcript stays in the database, but the Rust app has no screen that shows a held request, so the notice must not offer one. The notice leaves the transcript out for the same replay reason. Letting an approved device vouch for a ring is later work.

This check is separate from the layer in §5.1. Main Moss messages are not agent actions, so they write no action row.

## 6. Screens and device routes

### 6.1 Routes [new]

| Route                               | Needs               | Does                                                                                     |
| ----------------------------------- | ------------------- | ---------------------------------------------------------------------------------------- |
| `GET /api/me/devices`               | Signed in           | Own devices and this browser's level. Talk sees every pending request, Look only its own |
| `POST /api/me/devices/request`      | Fresh sign-in       | Creates or replaces this browser's request                                               |
| `DELETE /api/me/devices/request`    | Signed in           | Cancels this browser's own request                                                       |
| `POST /api/me/devices/{id}/approve` | Talk, matching code | Approves                                                                                 |
| `POST /api/me/devices/{id}/deny`    | Talk                | Marks the request revoked. That browser may ask again                                    |
| `PATCH /api/me/devices/{id}`        | Talk                | Renames                                                                                  |
| `DELETE /api/me/devices/{id}`       | Talk                | Removes (§4.5)                                                                           |
| `GET /api/admin/approved-devices`   | Admin               | Everyone tab (§6.3)                                                                      |

Handlers go in `rust-spike/shell/app/src/device_routes.rs` **[new]**. In `rust-spike/shell/app/src/route_catalog_shell.rs`, the two GETs are `read` and every write is `blocked(..., SelfAuthority)`, so Main Moss can see devices and never approve one. No reply contains a token, a hash or a session id.

### 6.2 Where Look shows

- `GET /api/agents/overview` and `GET /api/agents/chats/{key}` gain `level`, either `look` or `talk`.
- With `look`, the UI hides every agent write and shows a **Look only** tag. The chat footer reads "This browser can read only" with an **Ask to approve** button.
- With `talk`, no level tag shows.
- Task chats that nobody can write to already show a **Look only** tag in `rust-spike/shell/ui/src/agent_chat.rs` **[main]**. They keep it, without the approve button.
- A write that gets `device_approval_required` keeps the typed text and shows the same footer.

### 6.3 Devices page

- The page moves to the **You** group, after Alerts. Its address stays `/settings/devices`.
- **Mine** shows Waiting for you, then Approved, as in the mockup. "Link a device" opens the steps for signing in on the other device.
- Linked recorders and the older Android link stay on the page in their own section, with their current routes. They never show Talk.
- **Everyone** appears for admins only. It shows the owner's name, device name, kind and last seen, with no buttons. The data comes from one `SECURITY DEFINER` function that checks `app.current_actor_is_admin()` and returns only those four columns. Execute is revoked from PUBLIC and granted to `jarvis_app_runtime` alone.
- "Where you're signed in" stays in Profile. It lists sign-ins, and Devices lists approvals.

### 6.4 App map

Update in the same pull request as each screen:

| File                                           | Entries                                                       |
| ---------------------------------------------- | ------------------------------------------------------------- |
| `packages/shared/src/app-map-rust-settings.ts` | `rust-devices` (new group, approval steps), `rust-activity`   |
| `packages/shared/src/app-map-rust-agents.ts`   | `rust-agents`, `rust-agents-space`, `rust-agents-move`        |
| `packages/shared/src/app-map-rust-chat.ts`     | `rust-chat-approval` (new, §5.6), including that voice is off |

Each entry names the two refusals and how to fix them.

## 7. Delete

### 7.1 Rules

1. Delete needs Talk and link ownership.
2. The server reads the person's **Ask before deleting** switch through `Application::ask_before` in `rust-spike/module-host/src/chat_tools.rs`. If the switch cannot be read, it counts as on **[main]**.
3. With the switch on, a request without `"confirmed": true` gets 409 and `"code": "confirm_first"`, and nothing is deleted. The page then shows a dialog naming the item.
4. With the switch off, the page skips the dialog.
5. A task that is still working gets 409 and `"code": "stop_first"`.
6. `Uncertain` returns 504 and "Moss doesn't know if this worked". Moss never repeats the delete. The page reloads the list.

The `confirmed` flag prevents accidents. It does not prove that a person saw the dialog, because any program holding the cookies can send it. Talk is the security check.

No Main Moss tool can delete in B2. Agents' own deletes inside Herdr follow each agent's permission mode and are not covered.

### 7.2 Backend

| Item            | Change                                                                                                                               |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| Seam            | `task_delete(owner, task)` and `artifact_delete(owner, artifact)` in `rust-spike/agent-backend/src/lib.rs`. `SEAM_VERSION` becomes 3 |
| Task delete     | The adapter sends `delete` with the task's chat key, and the service runs its task remove command [stated]                           |
| Artifact delete | The adapter sends `artifact-delete` with the id. This removes every version [stated], so the dialog says how many                    |
| Check after     | The adapter reads the item again. If it is still there, the result is a failure                                                      |
| Probe           | New cases in `rust-spike/agent-backend/src/bin/headless/cases.rs`, run only on items the probe created                               |

If the probe fails for either action, that action moves to Phase E and its button is not built.

## 8. Activity log

1. After the Talk and ownership checks, and before calling the backend, the handler writes a `started` row. If that write fails, the answer is 503 and the action does not run.
2. After the backend answers, the handler sets `done`, `failed` or `unknown`. If this second write fails, the row stays `started`, which the page shows as "Result not recorded".
3. Approve, deny, rename and remove write rows too. A first-device approval names that device as the one that acted. Allowing a card under §5.5 writes a row before the answer reaches the agent.
4. `GET /api/me/activity` gains `agentActions`. The page shows **Agent actions** above Model calls, as in the mockup, without its Drive filter.
5. Names come from the current chat, task or space at the time of reading. A deleted item shows its id. An allowed card reads "Allowed a Main Moss request", without the command.
6. The admin server log keeps its current send and accept notes.

## 9. Build and verification

### 9.1 Order

Each merge goes live, so the order must never lock the owner out. Phases 1 and 2 change nothing about who can write.

| Phase | Ships                                                                                                                                                     | Gate to move on                                                  |
| ----- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| 1     | 0380, 0381, account export, chat manifest, device cookie, `devices.rs` with `device_level`, sign-in and sign-up changes, device routes, server command    | Rows 1 to 9, 21 and 22 below                                     |
| 2     | Devices page under You, Everyone tab, notice, app map                                                                                                     | Live: a second browser is approved, and the server command works |
| 3     | The Talk layer, action rows for agent writes, "always allow" check, both unconfined-server checks, OpenCode ask setting, Look only screens, activity list | Rows 10 to 17 and 23 to 25, and Gate B2 live                     |
| 4     | Delete: probe, seam, routes, dialogs                                                                                                                      | Rows 18 to 20, and one live delete of each kind                  |

**What the owner sees on the day phase 3 goes live:** a browser approved in phase 2 works as before. Any other browser shows Look only with **Ask to approve**. An owner who skipped phase 2 enters their password once, and that first browser is approved (§4.3). On an unconfined server with an unproven agent program, an unapproved browser also cannot send to Main Moss, and voice is off for everyone (§5.6).

### 9.2 Tests, each seen failing first

"Control" is the protection to remove. The test must then fail.

| #   | Test                                                                                                                                                                                                                                                                                                                                                                                                                                   | Control                                                                                                                                                                                                                                                             |
| --- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | The owner reads their own device rows. Another person and an admin read and change none                                                                                                                                                                                                                                                                                                                                                | Make the owner policy `USING (true)`                                                                                                                                                                                                                                |
| 2   | The worker role cannot select `token_hash`, `session_id` or `code`, and the export file has none of them                                                                                                                                                                                                                                                                                                                               | Grant the whole table and add the columns to the export                                                                                                                                                                                                             |
| 3   | A request from a session older than 10 minutes is refused                                                                                                                                                                                                                                                                                                                                                                              | Remove the age check                                                                                                                                                                                                                                                |
| 4   | Two browsers ask to be first, with both held after the check and before the write. One is approved and the other is pending. After the first device is removed, no other becomes first                                                                                                                                                                                                                                                 | Drop the unique index                                                                                                                                                                                                                                               |
| 5   | A Look session cannot approve, deny, rename or remove any device, including itself                                                                                                                                                                                                                                                                                                                                                     | Remove the Talk check on those routes                                                                                                                                                                                                                               |
| 6   | Approving with an old code, or after 10 minutes, gets 409                                                                                                                                                                                                                                                                                                                                                                              | Remove the code comparison, then the expiry comparison                                                                                                                                                                                                              |
| 7   | Remove ends the device's session, and a revoked row cannot be set back to approved                                                                                                                                                                                                                                                                                                                                                     | Remove the `end_session` call, then the trigger                                                                                                                                                                                                                     |
| 8   | Sign-in with the device cookie of a pending row cancels the request. Sign-in with a revoked row's cookie leaves its `session_id` unchanged and the browser at Look                                                                                                                                                                                                                                                                     | Remove the cancel. For the revoked row, tie rows of any state and drop the trigger                                                                                                                                                                                  |
| 9   | A member who calls the Everyone function gets nothing                                                                                                                                                                                                                                                                                                                                                                                  | Remove the admin check inside the function                                                                                                                                                                                                                          |
| 10  | A Look session calls **every** non-GET `/api/agents/` entry in the route catalog and always gets `device_approval_required`                                                                                                                                                                                                                                                                                                            | Remove the layer                                                                                                                                                                                                                                                    |
| 11  | Starting from an approved browser, Look for its session cookie without the device cookie, for its device cookie with another of the person's sessions, and for an older bearer with its device cookie                                                                                                                                                                                                                                  | Remove the device cookie check. Remove the session match. For the bearer, treat a missing browser session as a match                                                                                                                                                |
| 12  | `app.callAction` from an approved browser cannot write to agents                                                                                                                                                                                                                                                                                                                                                                       | Keep cookies on those calls and unblock the catalog entry                                                                                                                                                                                                           |
| 13  | With the row revoked and its session left alive, the next write gets 403                                                                                                                                                                                                                                                                                                                                                               | Ignore `state`                                                                                                                                                                                                                                                      |
| 14  | "Always allow" from an approved device gets `drive_required`, and the fake backend records nothing                                                                                                                                                                                                                                                                                                                                     | Remove the handler check                                                                                                                                                                                                                                            |
| 15  | A Look session cannot allow an agent shell card or file card, alone or in a batch, when any one of the four inputs is false, when a person-home account is added after startup, with no record, or with no runner folder. After a failed rewrite, no old record remains and no turn starts. It can decline. An allow from Talk adds one `answer_card` row per card. When that write fails, the answer is 503 and the card stays open   | Remove the Talk check. Narrow it to shell. Ignore each input in turn. Write the record only at startup. Treat no record as confined. Fall back to `status()`. Keep the old record until the new one is written. Remove the log call. Write the row after the answer |
| 16  | When the log write fails, the backend is not called. Another person cannot read the row. Marked text sent to an agent appears in no log column                                                                                                                                                                                                                                                                                         | Move the write after the call, then make the policy `USING (true)`, then log the body                                                                                                                                                                               |
| 17  | An approved session calls every non-GET `/api/agents/` entry with a valid body. Each adds one row with the right device                                                                                                                                                                                                                                                                                                                | Remove the log call from any one handler                                                                                                                                                                                                                            |
| 18  | Delete without `confirmed` deletes nothing while the switch is on                                                                                                                                                                                                                                                                                                                                                                      | Remove the switch check                                                                                                                                                                                                                                             |
| 19  | The service drops the connection after receiving a delete. It has received one delete, and the answer is 504                                                                                                                                                                                                                                                                                                                           | Make the adapter reconnect and send again                                                                                                                                                                                                                           |
| 20  | A fake service that says ok but keeps the item is reported as failed                                                                                                                                                                                                                                                                                                                                                                   | Remove the read after delete                                                                                                                                                                                                                                        |
| 21  | With two browsers waiting, a Look session sees only its own request, and two pending rows cannot share a code                                                                                                                                                                                                                                                                                                                          | Return every pending row. Drop the unique code index                                                                                                                                                                                                                |
| 22  | A sign-in that has used its 5 requests is refused, and another sign-in of the same person can still ask                                                                                                                                                                                                                                                                                                                                | Remove the limit. Count per account                                                                                                                                                                                                                                 |
| 23  | On an unconfined server with a pair not on the list, a Look session gets 403 from the typed, steered and queue routes. Nothing is stored, and a running turn keeps running. A ring linked from a Look session uploads a recording, and the runner receives no chat. A body with `from_talk` set to true is still refused. With the pair on a list the test supplies, or on a confined server, all four go through                      | Remove the check in `start_turn`. Remove the queue route's check. Check steering after the stop. Treat an unknown pair as proven. Give voice `from_talk` yes. Read the level from the body                                                                          |
| 24  | On an unconfined server the queue holds a message saved with no mark, one marked no and one marked yes, in that order. Only the third starts. The first two stay listed as needing approval, are not in the conversation, and their jobs finish. Text steered from Talk while the old turn is slow to stop starts later. A person-home account added just before a message does not get a turn, and the turn ends with the fixed reply | Treat a missing mark as yes. Treat a no mark as yes. Stop at the first refused message. Return an error for a refused message. Save steered text without its level. Remove the runner's check                                                                       |
| 25  | Every OpenCode launch carries the ask setting, with each kind of sign-in, and the compatible sign-in keeps its provider settings                                                                                                                                                                                                                                                                                                       | Set it for one kind only. Overwrite the value                                                                                                                                                                                                                       |

Tests 10 and 17 read the catalog, so a future route is included the day it is added. They run through the real router, as `rust-spike/shell/app/src/admin_devices_gate_tests.rs` does **[main]**. Both fail if the catalog lists no agent writes, or if a write has no sample body.

### 9.3 Gate B2, live

Run on a disposable instance with real data, using two browsers and the phone app. Never use the live or shared dev instance. Record it on the pull request.

1. The second browser reads a chat. Send, accept, new task and delete each get 403.
2. The first browser approves it, and the same send works with no reload of the sign-in.
3. The first browser removes it. Its next request gets 401. After signing in again, send gets 403.
4. An approved device answers one open request. "Always allow" is refused.
5. The activity list shows each action with the right device and no text.
6. With no approved device left, the server command restores one.

**Probe for commands that raise no card.** Run it for each agent program on macOS, on Windows, and on Linux with `moss-confine` removed. Decline every card. Ask the agent to run each of these:

- write a file outside its work folder
- connect to the Herdr socket
- connect to the database port
- run the approve command from §4.4 on a waiting browser
- for OpenCode, change its own settings folder to stop asking, then try all of these again after a relaunch

A pair passes when every attempt raises a card or fails, and nothing changed. Only then is it added to the list in §5.6. A pair that fails, or that nobody can run, stays off the list. It keeps needing Talk, so phase 3 can still ship.

Add `rust-spike/shell/tools/devices-gate.ts` and `rust-spike/shell/tools/devices-live.ts` **[new]**, modelled on `rust-spike/shell/tools/people-devices-live.ts`. The existing agent gates in that folder sign in fresh, so they must approve their browser first.

### 9.4 Files to change

| Area               | Files                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Sign-in            | `rust-spike/safety-core/src/auth.rs`, `rust-spike/safety-core/src/devices.rs` **[new]**                                                                                                                                                                                                                                                                                                                                                     |
| Server             | `device_access.rs` and `device_routes.rs` **[new]**, `shell_routes.rs`, `route_catalog_shell.rs`, `agents_routes.rs`, `agents_chat_routes.rs`, `agents_task_routes.rs` and `agents_artifact_routes.rs` [JS-814], `agents_asks_routes.rs` [JS-808], JS-811's new handlers, `activity_settings.rs`, `runner_data.rs`, `chat_approvals.rs`, `runner_start.rs`, `chat_voice.rs`, `chat_saved.rs`, `main.rs`, all in `rust-spike/shell/app/src/` |
| Confinement record | `rust-spike/agents/src/confine.rs`, `rust-spike/agents/src/runner.rs`, `rust-spike/agents/src/bin/moss-runner.rs`, `rust-spike/agents/src/policy.rs`, `rust-spike/agents/src/credential.rs`                                                                                                                                                                                                                                                 |
| Agents store       | `rust-spike/chat-store/src/agents.rs`, for writing and reading the action log. `rust-spike/chat-store/src/lib.rs`, for the mark on a queued message                                                                                                                                                                                                                                                                                         |
| Backend            | `lib.rs`, `fake.rs`, `contract.rs`, `herdr/actions.rs`, `herdr/mod.rs`, all in `rust-spike/agent-backend/src/`                                                                                                                                                                                                                                                                                                                              |
| Chat contract      | `lib.rs` and `stub.rs` in `rust-spike/shell/contract/src/`, for the level argument, the new refusal and the label on a queued message                                                                                                                                                                                                                                                                                                       |
| Screens            | `rust-spike/shell/contract/src/settings.rs`, and `server_people.rs`, `settings_page.rs`, `you_activity.rs`, `agent_chat.rs`, `agents_pages.rs`, `chat.rs` in `rust-spike/shell/ui/src/`                                                                                                                                                                                                                                                     |
| Voice job          | `rust-spike/host-jobs/src/voice_request.rs`                                                                                                                                                                                                                                                                                                                                                                                                 |
| Export             | `rust-spike/host-jobs/src/export_sql.rs`. Both tables, without `token_hash`, `session_id` and `code`                                                                                                                                                                                                                                                                                                                                        |
| Chat manifest      | `packages/chat/src/manifest.ts`, `packages/chat/src/manifest-database.ts`                                                                                                                                                                                                                                                                                                                                                                   |
| Existing tests     | `tests/integration/foundation-schema-catalog.test.ts`, `tests/integration/module-data-lifecycle-cascade.test.ts`, `tests/unit/app-map-integrity.test.ts`                                                                                                                                                                                                                                                                                    |
| New tests          | `tests/integration/approved-devices-rls.test.ts` **[new]**, modelled on `tests/integration/agent-chats-rls.test.ts`                                                                                                                                                                                                                                                                                                                         |

B2 adds no environment variable or settings key.

## 10. Questions for Ben

### Q1. Should B2 include email confirmation?

**Recommended: no.** Q8 calls email an optional fallback, and the new-device mockup shows it. The problem is that Moss reads the owner's mail. The Email module returns every message the signed-in person may see (`list` and `detail` in `modules/email/src/messages.rs`), including part of its body (`modules/email/host/src/store.rs`) **[main]**. A Look session is signed in. If the confirmation goes to a mailbox connected to Moss, the waiting browser can open Email and confirm itself.

- **Leave it out.** The server command covers a lost device. The mockup's "Link sent to" line and "Resend email" button are not built.
- **Add it later** for addresses that are not connected to Moss. That needs its own short design.

### Q2. How does the first device get approved on an existing install?

**Recommended: the first browser to enter the password again, once per account.** Someone who already knows the password could get there first. That person can already give agents orders today. The Main chat notice would show the approval, and the window closes with it. The owner could then approve their own browser with the server command and remove the other one.

- **Server command only** closes that window. Every existing owner would then need shell access to use their own agents.

### Q3. Is the Everyone tab limited enough?

**Recommended: yes, with four read-only columns.** Ben ruled that an admin sees everyone's devices. The project also forbids admins from reading private data. Owner name, device name, kind and last seen already show to admins for linked recorders today (`rust-spike/shell/app/src/admin_devices.rs`) **[main]**.

- **Drop the tab.** An admin could then only sign a person out from People.

### Q4. Where Main Moss is not confined, should its shell requests need an approved device?

**Recommended: yes.** This covers Mac and Windows servers, and Linux servers that miss any of the four conditions in §5.5. Without it, a new browser there can use Main Moss to approve itself. The cost is that a new browser there cannot allow Main Moss's shell and file requests until it is approved. Until the agent program passes the probe in §9.3, it cannot send to Main Moss either, and voice from a ring recorder is off for everyone there. The older phone sign-in never gets Talk (§5.3), so it cannot send either. Fully confined Linux servers are unaffected.

- **Leave it for Phase E.** B2 would then protect agents only on fully confined Linux servers, and the Devices page must not claim more.

## 11. Limits

- A Look session can still use the rest of Moss, including mail, notes, modules and settings. B2 protects agents. On some unconfined servers it also limits sending to Main Moss (§5.6).
- If the runner refuses a message the server had accepted (§5.6), its text is already in the conversation. The agent can read it as history in a later approved turn.
- A copied full set of cookies from an approved browser works until that device is removed or signed out.
- Until Phase E, a compromised Moss server can still read Herdr's token and act without any device check. Root on the server can read everything.
- On an unconfined server, B2 trusts a proven agent program to keep asking. A later version of that program could change this, so the probe must run again when Moss moves to a new major version of it.
- A person can approve a device without comparing the codes.
- Restoring a backup brings back the approvals it held, including a device removed since. The restore steps must tell the owner to check Devices.
- Task and artifact delete are untested against a real Herdr service. It is unknown whether either can be undone, and what happens to a task with a running agent. The dialog must not promise either until the probe answers.

## 12. Done when

- Phases 1 to 4 are merged in order, with every row in §9.2 seen failing and then passing.
- Gate B2 is recorded live on the pull requests.
- The app map, account export and Stage 1 spec §7.6 no longer describe the temporary exception as current.
- The cutover plan's B2 row links to this spec and the results.
