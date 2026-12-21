# Sandboxed persistent workspace and Library

- **Status:** Draft for Ben's approval. No product code written. No build starts until Ben approves
  this spec (Phase 0a), answers section 10, and approves the screen mockups (Phase 0b).
- **Task:** JS-742. No GitHub task issue yet; the coordinator opens one before Phase 1 (plan-build
  gate 0).
- **Date:** 2026-12-21
- **Scope:** Rust Moss (`rust-spike/`), a new owning SQL package (`packages/library/sql/`), Rust
  app-map declarations (`packages/shared/src/`)
- **Builds on:**
  - Internal research note on persistent-computer assistants (2026-12-20, kept outside this public
    repo)
  - [Moss as the agent harness](2026-12-18-moss-as-agent-harness-design.md) (JS-719), sections 2.2,
    3.2 and 3.5
  - [Harness stage 1](2026-12-18-moss-harness-stage1-spec.md) (JS-722), sections 1 and 7.4
  - [Agent-authored custom connectors](2026-12-21-agent-authored-custom-connectors-design.md)
    (JS-734), which already places connector docs in the account's confined workspace
  - [Moss runs itself](2026-11-03-moss-runs-itself-design.md), piece 4 (approved 2026-11-03)

Every security statement carries a mark:

- **read in code**: the file and line were opened on 2026-12-21 in `~/Jarv1s`;
- **stated**: a spec, README or comment says so, but the acting code was not followed;
- **searched, not found**: a search of the Rust tree found nothing that does it;
- **proposed**: this spec introduces it.

## Ask

Give each person a durable workspace where Moss can keep files and run commands, and a Library where
the documents, PDFs, pages and small interactive apps Moss makes for them live and keep their state.
Keep today's confinement and approval model intact, and leave a clean seam for "Moss builds Moss".

After the full build, the person can:

- ask Moss for a report, a printable PDF, a tracker page or a small calculator app, and find it in
  **Library** in the sidebar, next time and every time after;
- open a Library app, change something in it, and see the change still there tomorrow;
- see each item's versions and go back to an earlier one;
- know that Moss's work folder is theirs alone, survives restarts and backups, and that commands Moss
  runs there are fenced in.

## 1. What already exists

| Seam                        | What it does today                                                                                                                                                                                                             | Where                                                                     | Mark                |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------- | ------------------- |
| Per-account agent folders   | Each account gets `accounts/<id>/work`, `agent-home` and `run` under the runner root, made 0700                                                                                                                                | `agents/src/runner.rs:59`, `:217`, `:347-355`                             | read in code        |
| Runner root location        | Set by a server launch option, so whether it sits inside the instance folder depends on the install                                                                                                                            | `shell/app/src/main.rs:264`                                               | read in code        |
| File confinement (Linux)    | `moss-confine` applies a Landlock allow list to itself, then becomes the agent. Everything the agent starts inherits it                                                                                                        | `agents/src/confine.rs:1-8`, `:65`, `:161`                                | read in code        |
| What confinement allows     | System folders read-only; a few device nodes; the account's `work`, `agent-home`, `run` and sign-in folder writable                                                                                                            | `agents/src/confine.rs:33`, `:44`; `agents/src/runner.rs:398-419`         | read in code        |
| What confinement leaves     | Files only, Landlock ABI V3. No network rules. `/proc` readable. Session bus reachable. No new pseudo-terminals. Shared `/tmp` withheld; private TMPDIR instead                                                                | `agents/src/confine.rs:37-43`, `:91-100`, `:134`; `runner.rs:376`         | read in code        |
| Other systems               | macOS and Windows confine nothing; `status()` says so                                                                                                                                                                          | `agents/src/confine.rs:9-15`, `:101-123`                                  | read in code        |
| Shell commands              | Agent shell tools always ask                                                                                                                                                                                                   | `agents/src/policy.rs:75`, `:394`                                         | read in code        |
| Tool gateway                | Moss tools reach the agent through `moss-tool-gateway`, which the agent starts as its tool server, so it runs inside the agent's confinement                                                                                   | `agents/src/runner.rs:400`, `:492-493`; `confine.rs:4-6`                  | read in code        |
| Terminals                   | A real pseudo-terminal with the same confinement, used today only for agent sign-in                                                                                                                                            | `agents/src/terminal.rs:1-4`; `shell/app/src/agent_signin.rs:889`         | read in code        |
| Server file access          | `VaultContext` confines server I/O to the acting user's vault, follows no links, writes 0600. Known gap: a folder swapped for a link between check and open                                                                    | `vault/src/lib.rs:1-17`, `:341`, `:346`                                   | read in code        |
| Sandboxed screens           | Module screens load in an iframe with `sandbox allow-scripts allow-forms` (opaque origin, no cookies) and a CSP of `default-src 'none'`. The parent holds the session and makes API calls for the frame through a message port | `module-host/src/frame.rs:14`, `:75`; `module-ui/web/host-bridge.mjs:1-5` | read in code        |
| Agents Artifacts tab        | Lists herdr's artifacts for the linked account (id, title, space, time, author). Moss stores none of them                                                                                                                      | `agent-backend/src/lib.rs:82-95`; `shell/ui/src/agents_pages.rs:1079`     | read in code        |
| Backup                      | Copies the whole instance folder except a fixed list                                                                                                                                                                           | `backup/src/lib.rs:31-51`, `:83`                                          | read in code        |
| Account export              | Includes only `.md` files from the owner's vault                                                                                                                                                                               | `host-jobs/src/export_vault.rs:15`                                        | read in code        |
| Library, app state, publish | Nothing                                                                                                                                                                                                                        | —                                                                         | searched, not found |

## 2. Rulings this design keeps

| Ruling                                                                                                           | Source                                       |
| ---------------------------------------------------------------------------------------------------------------- | -------------------------------------------- |
| People are kept apart by a server account per person, later. Today's file confinement is a convenience inside it | Harness note 2.2 (direction draft)           |
| Live terminals, running a program and writing a file are the Drive level: approved device plus fresh sign-in     | Harness note 3.2                             |
| Moss copies no record herdr already serves                                                                       | Stage 1 spec, section 1                      |
| Moss never edits itself while running; code changes go through an admin-approved proposed change                 | Moss runs itself, piece 4                    |
| Warn, never refuse, on size                                                                                      | Ben, "no caps that block features"           |
| Private by default, no admin bypass, secrets never in files or payloads                                          | `CLAUDE.md` hard invariants                  |
| A new screen needs agreed mockups before build                                                                   | `docs/DEVELOPMENT_STANDARDS.md`, design gate |

## 3. Workspace

### 3.1 Fork: which boundary the workspace sits behind

| Option                                                                                                           | For                                                                                  | Against                                                                                        |
| ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------- |
| **A. A folder contract that today's Landlock folder meets now, and a harness account meets later** (recommended) | Ships on code that exists. Nothing above the contract changes when the harness lands | Linux only. Files only: no network or process boundary until a later phase                     |
| B. Wait for per-person harness accounts                                                                          | Strongest boundary from day one                                                      | Blocks the Library on harness stages 4-5, which have no spec yet                               |
| C. A container or VM per person                                                                                  | Process, network and file isolation in one                                           | Needs a container engine per install, which grants root (harness note 2.3); heavy on a desktop |

The steelman for B is that a files-only fence invites people to trust it more than it deserves.
Option A answers that by making the person-visible claims match `status()` exactly (W7) and by
keeping unasked shell behind a network-confinement kill gate (3.3).

### 3.2 Folder contract

The workspace is the account's existing `work` folder. Its layout becomes a contract.

```text
accounts/<id>/work/
  library/        drafts Moss is building; nothing here is shown until published
  connectors/     connector docs and scripts (JS-734)
  projects/       anything else Moss keeps between conversations
```

- **Durable** means files. Running processes, installed system packages and open terminals end with
  the agent; long work runs as a scheduled job (harness note 2.4). This matches the older desktop
  design's settled decision 3 (`2026-10-23-moss-computer-persistent-desktop.md`).
- Backup covers it only if the runner root sits inside the instance folder. Phase 1 makes that true
  for new installs and adds a check that refuses to report a backup as complete when it does not
  (proposed).
- Account export gains the `library/` and `projects/` trees (proposed; today only vault notes go).
- Account removal deletes `accounts/<id>/` (proposed; not checked today).
- Size: the Library screen shows space used and warns past a threshold the person sets. Nothing is
  refused (section 10, Q5).

### 3.3 Shell

| Who                   | Today                    | This design                                                                                                                              |
| --------------------- | ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------- |
| Moss's agent          | Every shell command asks | Unchanged in Phases 1-2. Phase 3 may let commands run unasked **only** inside a confined process that also has no network (kill gate K2) |
| The person (terminal) | Only for agent sign-in   | A workspace terminal is Drive level. It waits for the harness device check (harness note 3.2) and is not built here                      |

Why network decides it: a fenced command that can still reach the internet can upload anything in
the workspace. Landlock V3 has no network rules (read in code, `confine.rs:134`). V4 matches TCP
ports only, not addresses, and does not cover UDP (stated, JS-734 section 4.4). A network namespace
does, but this server restricts unprivileged namespaces (stated, harness note 2.2, table row C).
So K2 must prove a working no-network fence on Ben's server before any shell loosening is offered.

## 4. Library

### 4.1 Kinds

| Kind     | Made from                          | Shown as                                                               |
| -------- | ---------------------------------- | ---------------------------------------------------------------------- |
| Document | Markdown                           | Moss's own renderer; no scripts                                        |
| PDF      | A `.pdf` file                      | Viewer approach is a Phase 2 spike (Assumed, not proven)               |
| Page     | One HTML file plus assets          | Sandboxed frame, no scripts                                            |
| App      | HTML, scripts and a small manifest | Sandboxed frame with scripts, saved state and, later, approved actions |

### 4.2 Fork: how bytes get from the workspace into the Library

The agent can put anything in `work/`, including links into other folders. The server is not
confined. So the server must never serve, or even open, a Library file by path from an
agent-writable folder.

| Option                                                                                                                                          | For                                                                        | Against                                                                   |
| ----------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| **A. The agent calls a `library_publish` tool; the gateway reads the files inside the agent's confinement and streams the bytes** (recommended) | The reader can see only what the agent can see. No server path walk at all | Bytes cross the gateway socket; large files need chunking                 |
| B. The server opens the agent's folder through a vault `Root`                                                                                   | Reuses no-link opening                                                     | Runs unconfined; the known swap-for-a-link gap (`vault/src/lib.rs:15-17`) |

The server stores each publish as a new immutable version through `VaultContext` under
`library/<item>/<version>/`, and records it in owner-only rows (4.5).

### 4.3 Showing an item

- A new route, sibling to the module frame, serves a published version's files by item id and
  version, never by a path from the request (proposed).
- Its CSP is tighter than the module frame's: `default-src 'none'`, scripts and styles only from the
  version's own path, `img-src` only the version's own path and `data:`, **no `connect-src`**,
  `form-action 'none'`, `frame-ancestors 'self'`. Pages get no script source at all.
- The frame keeps `sandbox allow-scripts allow-forms` with no `allow-same-origin`, so it has no
  cookies, storage or session (read in code for module frames, `frame.rs:14`; proposed here).
- The parent screen talks to an app through the existing message-port bridge, extended with three
  calls: read state, write state, and (Phase 3) ask to run a Moss tool.

### 4.4 App state

- State is one JSON document per app item, stored in an owner-only row, not in the app's files.
- Writes carry the revision they read; a stale write gets a clear refusal, not a silent overwrite.
- Publishing a new version keeps the state. Restoring an old version keeps it too, with a note if
  the old version declares a different state shape.
- Size warns, never refuses (Q5).

### 4.5 Data (decision-level DDL, owner-only)

```sql
CREATE TABLE app.library_items (
  id          uuid PRIMARY KEY,
  owner_id    uuid NOT NULL,
  kind        text NOT NULL CHECK (kind IN ('document','pdf','page','app')),
  title       text NOT NULL,
  current_version int NOT NULL,
  origin_chat_id  uuid,            -- the conversation that made it, if any
  archived_at timestamptz,
  created_at  timestamptz NOT NULL,
  updated_at  timestamptz NOT NULL
);
CREATE TABLE app.library_versions (
  item_id     uuid NOT NULL REFERENCES app.library_items(id) ON DELETE CASCADE,
  version     int  NOT NULL,
  owner_id    uuid NOT NULL,
  bytes       bigint NOT NULL,
  digest      text NOT NULL,       -- sha-256 of the stored file list
  note        text,
  created_at  timestamptz NOT NULL,
  PRIMARY KEY (item_id, version)
);
CREATE TABLE app.library_app_state (
  item_id     uuid PRIMARY KEY REFERENCES app.library_items(id) ON DELETE CASCADE,
  owner_id    uuid NOT NULL,
  revision    bigint NOT NULL,
  state       jsonb NOT NULL,
  updated_at  timestamptz NOT NULL
);
-- All three: ENABLE + FORCE ROW LEVEL SECURITY, owner-only policies.
```

The new folder `packages/library/sql/` joins the migrator's list
(`FOLDERS` in `rust-spike/bundled-db/src/migrate.rs:19-47`, read in code). Job payloads that touch these rows
carry item and owner ids only.

### 4.6 Fork: Library and the Agents Artifacts tab

| Option                                                                                                                                       | For                                                        | Against                                                         |
| -------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- | --------------------------------------------------------------- |
| **A. Library holds what Moss publishes. Agents keeps herdr's list until the harness owns artifacts, then both read one store** (recommended) | Keeps the "copy no herdr record" ruling. Small first build | Two lists for the linked account until the harness lands        |
| B. Library also shows herdr's artifacts live, read through, under an Agents filter                                                           | One place to look now                                      | Depends on herdr being reachable; herdr artifacts have no state |
| C. Copy herdr artifacts into the Library                                                                                                     | One place, works offline                                   | Breaks the stage 1 ruling                                       |

### 4.7 Fork: core screen or module

Core, recommended. The Library needs the agent gateway, the vault and a frame route that only the
server can serve. A module package runs in its own sandbox and reaches none of those.

## 5. Groundwork for "Moss builds Moss"

- An app's manifest uses the same screen fields as a UI-only module package, so a Library app can
  later be packaged without rewriting (proposed; the package format is read in code,
  `module-host/src/frame.rs:16-21`).
- Turning an app into an installed module, or changing Moss's own code, goes through the approved
  "proposed change" flow (Moss runs itself, piece 4). This spec builds neither.
- The `projects/` folder is where a separate working copy of Moss's source would live for that flow.

## 6. Invariants

- **W1** The server never opens a Library or workspace file by a path that came from the agent or
  the browser. Library files are read by item id and version only.
- **W2** Library items, versions and app state are owner-only under row-level security. No admin
  route reads another person's Library.
- **W3** A Library frame has no session, no cookies and no network. Everything it reads or saves goes
  through the parent and the person's own session.
- **W4** An app's request to run a Moss tool goes through the same approval path as chat, marked as
  coming from that app. The app cannot approve itself.
- **W5** No secret is written to the workspace, the Library or app state. Publish runs Moss's secret
  cleaner over text files and refuses on a hit, naming the file.
- **W6** Job payloads carry ids only.
- **W7** Screens claim only the confinement `status()` reports for this system. On an unenforced
  system the workspace says so in plain words (Q4).
- **W8** Shell commands keep asking until kill gate K2 passes and Ben rules on Q2.

## 7. Screens that need mockups (Phase 0b)

1. **Library list**: sidebar item, items by kind, search, last opened, space used and the warning.
   Empty, loading and broken states.
2. **Item view**: document, page, app and PDF, with versions, restore and archive.
3. **App action ask**: the approval card when an app asks to run a Moss tool (Phase 3).
4. **Chat card**: what Moss posts when it publishes an item, with Open.
5. **Workspace status**: where the folder lives, confinement status for this system, space used,
   backup coverage. Inside the Library screen or under You (Q6).

Each mockup names the `jds-*` primitives it uses, per the design-system skill.

## 8. App map

Each phase updates the map in the same pull request:

- a new file `packages/shared/src/app-map-rust-library.ts` declaring `rust-library` (`/library`)
  and `rust-library-item` (`/library/{id}`), with errors and remediations for publish refusals,
  stale state writes and an unenforced workspace;
- `RUST_APP_SCREENS` in `packages/shared/src/app-map-core.ts:76`;
- the expected Rust route list in `tests/unit/app-map-integrity.test.ts:119`.

## 9. Determinism boundary

- Publish confirmations, version lists, sizes, warnings and confinement status render from records,
  never from model output.
- The chat card for a published item renders from the item row.
- The model gets two jobs: write the files, and call `library_publish` with a title and kind. Tool
  guidance stays under 150 words.
- Model-written titles pass a length and character check at the boundary.

## 10. Questions for Ben

Recommendation first in each.

1. **Boundary (3.1).** (a) Folder contract on today's Landlock folder now, harness account later.
   (b) Wait for harness accounts. (c) Container per person.
2. **Unasked shell.** (a) Keep every command asking; revisit only after K2 passes. (b) After K2,
   commands inside the no-network fence run unasked; anything needing network still asks. (c)
   Unasked now, with today's files-only fence.
3. **Library and Agents artifacts (4.6).** (a), (b) or (c) as ranked.
4. **macOS and Windows, where nothing is confined.** (a) Workspace and apps work only on a
   one-account install, with a plain notice. (b) Off until confinement exists there. (c) On
   everywhere with the notice.
5. **Space.** (a) Warn at a threshold the person sets, default 5 GB, never refuse. (b) No warning.
6. **Workspace status screen.** (a) A section on the Library screen. (b) Under You.
7. **Sharing by link.** (a) Not now; Library items stay private. (b) Read-only share links in a
   later phase, with their own spec.

## 11. Phased build and verification

Each phase ships alone and is judged before the next is planned in detail.

| Phase | Builds                                                                                                                                                     | Exit proof                                                                                                                                                                                                                                                                                                                  |
| ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0a    | This spec approved; Q1-Q7 answered; task issue opened                                                                                                      | Ben's approval on the pull request                                                                                                                                                                                                                                                                                          |
| 0b    | Mockups of section 7                                                                                                                                       | Ben's approval                                                                                                                                                                                                                                                                                                              |
| 1     | Folder contract; runner root inside the instance folder for new installs; backup coverage check; tables; `library_publish`; Library list and document view | Live: Moss writes a report in one chat, it appears in Library, survives a server restart and a backup-restore, and a second account cannot list or open it (403). Negative controls observed failing with each guard removed: publish of a link pointing outside `work/`, another account's id, a secret sentinel in a file |
| 2     | Pages and apps in the frame route; app state; versions and restore; PDF spike result                                                                       | Live: an app saves state, the browser is closed, state is back next day; a script in a page does not run; an app's `fetch` to any address is blocked by CSP (observed in the browser console); restore of an old version keeps state                                                                                        |
| 3     | App tool calls through approvals; chat card; workspace status screen                                                                                       | Live: an app's tool call raises the normal approval card and does nothing on refuse                                                                                                                                                                                                                                         |
| 4     | Only if K2 passes and Q2 says so: unasked shell inside a no-network fence                                                                                  | A confined command cannot reach any network address (TCP, UDP, DNS), observed failing with the fence removed                                                                                                                                                                                                                |

Every gate command in the plan is unpiped with an expected exit code, and DB-touching runs go through
the `verify-gate` skill. Browser proof runs through the Rust app on a live dev instance (live-path
gate).

### Kill gates

- **K1, after Phase 1 (owner: Ben).** If Ben does not open a published item within two weeks of
  daily use, stop before Phase 2 and ask why.
- **K2, before Phase 4 (owner: the builder reports, Ben decides).** If no fence on Ben's server
  blocks all network for a confined command without root setup Ben refuses, Phase 4 is dropped and
  shell commands keep asking.

## Assumed, not proven

- The gateway can stream a multi-megabyte publish within its socket protocol, or chunking is small.
- A PDF can be shown inside a sandboxed, no-session frame (a bundled viewer may be needed).
- Moving the runner root inside the instance folder breaks no existing install's agent sign-ins.
- The harness's per-person account can host the same folder contract without change.
- A no-network fence for confined commands is possible on this server without new root setup.

## Not in scope

- A live terminal for the person (harness Drive level).
- Long-running services, background processes or installed system packages that persist.
- Share links, published public pages, or Library items shared with other accounts.
- Turning a Library app into an installed module, or Moss editing its own code.
- A shared Windows or macOS server.
