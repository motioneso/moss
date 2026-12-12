# Phase 8 parity runner

Drives a real packaged Moss server over its own HTTP interface and reports one row per
checklist item. No responses are intercepted or faked.

## Parts

| File                                                   | Job                                                                                                            |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------- |
| `parity_core.py`                                       | OS-independent rows. Needs only an origin, a CA cert file and an account.                                      |
| `guest_linux.py`                                       | Linux guest driver: install, key store, start the service, run the core.                                       |
| `phase8_parity_linux.py`                               | Host orchestrator for two fresh VMs (`phase8_parity_linux` in the plan).                                       |
| `test_parity.py`                                       | Unit tests with negative controls (`pnpm test:rust-phase8-parity`).                                            |
| `phase8-job-dispositions.json`                         | One row per job kind: Rust counterpart, trigger, planted data, fixture, result.                                |
| `phase8-e8-rulings.json`                               | Ben's E8 drop rulings. The checklist drops a host row only for a ruled drop.                                   |
| `phase8_job_dispositions.py`                           | Fails on an unmapped TypeScript queue or a server kind with no row (`pnpm test:rust-phase8-job-dispositions`). |
| `phase8-job-schedules.json`, `phase8_job_schedules.py` | Port plan 3.3: each TypeScript schedule against its Rust one (`pnpm test:rust-phase8-job-schedules`).          |

Parts 6b (Windows) and 6c (Mac) add their own guest driver and orchestrator and import
`parity_core` unchanged. The Mac driver is `guest_mac.py`; see "Mac run (part 6c)" below.

## Checklist

The checklist comes from the module manifests and `rust-spike/backup/data/phase8-classification.json`.
A server job kind with no row fails the run. After sign-in and installs, the runner asks the running server for its kinds through `GET /api/jobs/status` (host queues included). A route error, zero kinds, or a kind with no row fails every job row. The ported rows only prove the kind is declared, not that the Rust handler does the same work. Rows: sign-in, chat with tools, one read and one
write per module, one row per job kind, backup create and verify, restore on a second machine,
real Today, phone access over sharing.

## Outcomes and exit codes

| Outcome    | Exit |
| ---------- | ---- |
| pass       | 0    |
| fail       | 1    |
| incomplete | 3    |

Fail beats incomplete. A row that never ran is incomplete. Rows that need an outside service
with no fixture are reported incomplete, never faked and never given a created account.

## Run

```
python3 -I rust-spike/cutover/parity/phase8_parity_linux.py --a USER@HOST --b USER@HOST \
  --package-a PKG --package-b PKG --fixture-a BIN --fixture-b BIN --out DIR
```

Part 6o adds `phase8_restore_share_linux.py` (restore-second-vm and phone-sharing) and `guest_restore_share.py`; see below.

Run it twice, swapping the machines, for the two Linux pairings. Recovery words travel between
the guests through a pipe and never reach the host disk or the results file.

## Restore and sharing on two VMs (part 6o)

Machine A gets the package, an instance and a backup. Machine B gets the package with no
instance, plus node and a browser. B runs `restore-browser.mjs` against the real restore flow
(`restore-dev`, built with `cargo +1.95.0 build --locked -p moss-app --example restore-dev`).
That checks wrong words are refused, a damaged archive is refused, then restores and signs in.

```
python3 -I rust-spike/cutover/parity/phase8_restore_share_linux.py --a USER@HOST --b USER@HOST \
  --ip-a ADDR --package DEB --fixture BIN --restore-dev BIN --out DIR [--negative wrong-words|sharing-off]
```

Explicit test setup, both machines: a polkit rule that pre-approves the package install prompt
and elevated programs from the account's own Moss folder. On A: listen on all interfaces, name
A's address as an origin, regenerate its certificate for that address, turn the firewall on.
Sharing probe from B: refused while off, answered (page plus a real sign-in) after the owner
turns sharing on through the server, refused after it is turned off. Exit 0 both pass, 1 any
fail. The negative flags must exit 1: `wrong-words` fails restore, `sharing-off` fails the probe.
Fedora and both Linux pairings are covered by the [F6 rerun report](../../../docs/superpowers/reports/2026-12-10-phase8-f6-linux-rerun.md). Not covered: the packaged app window itself (the screen runs from `restore-dev`), Windows, Mac.

## Install the bundled optional modules (part 6f)

`phase8_install_bundled_linux.py` runs one scenario on a fresh instance of the real package, with the
outbound network blocked after install and a failed outbound request recorded. The owner installs
finance, meals, meetings, news, sports and wellness through the real install screen
(`install-bundled-browser.mjs`), then each module's read and write probe runs with read-back.

```
python3 -I rust-spike/cutover/parity/phase8_install_bundled_linux.py --vm USER@HOST [--port N] \
  --package DEB --fixture BIN --out DIR --scenario clean|tamper|history \
  [--digest SHA256 --tampered-module ID] [--registry-folder DIR --registry-id ID --registry-root-key KEY]
```

`tamper` changes one cached package first and expects that module to be refused while the other five
install. `history` adds, confirms, refreshes and removes a registry first and expects every module to be
refused. Exit 0 pass, 1 fail, 3 incomplete.

## Setup writes: notes, mail and web research (part 6n)

`phase8_setup_writes_linux.py` runs three rows on one fresh VM of the real release package, with the
guest-only setup the rows need. `guest_setup_writes.py` is its guest side. `run_all` takes the same
setup as `setup=`; with none given these rows stay incomplete.

| Row                       | Setup                                                                | Passes when                                                             |
| ------------------------- | -------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `module:notes:write`      | A folder inside the account's notes root (asked from the app)        | Saving it succeeds and the notes source reads back as that folder       |
| `module:connectors:write` | GreenMail login from `infra/docker-compose.yml` (E9), via SSH tunnel | The connect call returns 201 and the account list shows it, no password |
| `module:web:write`        | None. Read-only row on one stable public page                        | The page text holds a known phrase                                      |

Mail uses the Proton preset, which already points at the guest's own 127.0.0.1:1143 and 1025, so the
release package needs no test-only mail setting. The host runs its own GreenMail container and an SSH
reverse tunnel puts it on those guest ports. The web row title says read-only. A refused page still answers
HTTP 200, so the row looks at the page text and reports the skip reason.

```
python3 -I rust-spike/cutover/parity/phase8_setup_writes_linux.py --vm USER@HOST --package DEB --fixture BIN \
  --out DIR --mail-imap-port N --mail-smtp-port N [--negative no-notes-folder|wrong-mail-password|private-address] [--skip-setup]
```

Each `--negative` flag must exit 1: `no-notes-folder` withholds the folder, `wrong-mail-password` sends a
wrong password, `private-address` points the web row at a private address. `--skip-setup` reuses the
instance a first run made. Exit 0 pass, 1 fail, 3 incomplete.

## How to add a job row

A row proves one job kind does its real work, not only that it ran. The status route `GET /api/jobs/status?kind=<module:kind>` lists the signed-in owner's runs (id, state, attempts, failure code).

1. Find the kind's row in `phase8-job-dispositions.json` (`disposition` ported, `fixture` none).
2. Write `job_<name>(client, ctx)` in `job_rows.py` (the first row lives in `parity_core.py`). Plant the data through a product route, start the kind through its real trigger, then `wait_job` for the run you started. Never insert queue rows by SQL.
3. Read the kind's own result (a row, a page, a saved outcome) and return `judge_run(run, result_is_there, why)`. A run that completed with the result missing must fail.
4. Register it in `JOB_ROWS` under the row id (`job:<module>:<kind>`) and add a unit test with a negative control to `test_parity.py`.

`ctx['sql']` is the guest's database admin. Use it only to move the clock and to plant rows no product route can make. The test VM lets that admin in without a password (`open_admin` in `guest_jobs.py`); the product never does.

Clock moves: `advance_schedule` waits until the server has saved the kind's schedule, then makes it due now. `release_delayed` makes a delayed job due now. Both fail loudly when the server never queued anything.

The one exception to "no queue rows by SQL" is the isolation check. It inserts a finished run for an actor that has no account, because the guard cannot otherwise be tested without a second signed-in user. The guard-removed control swaps the route read for an admin read, so it shows the check can fail, not that the guard works; the check itself shows the guard works.

Mail rows need the GreenMail server on this machine and a tunnel to the guest. Pass `--mail-imap-port` and `--mail-smtp-port` to `phase8_jobs_linux.py`; without them the mail rows stay incomplete.

### What each row proves

| Row                         | Passes when                                                                                                                                                            | Does not prove                                        |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| tasks-deferred-status       | the task holds the new status                                                                                                                                          |                                                       |
| tasks-recurrence            | a stale recurring task moved to today                                                                                                                                  |                                                       |
| wellness-export             | the built export page holds the check-in marker                                                                                                                        |                                                       |
| person-index                | the 15 minute delayed run completes and the people list is unchanged                                                                                                   | any person data: no shipped module provides a source  |
| backtrack.upkeep            | the 40 day old segment is gone and the fresh one stays                                                                                                                 | indexing of stale text                                |
| notes.sync-tick             | the tick completes and a sync run is requested                                                                                                                         | what the sync indexes                                 |
| memory.vault-ingest-tick    | the tick completes and starts a sweep                                                                                                                                  | what the sweep indexes (empty vault)                  |
| email-monitor               | the run saves a status (ok, degraded or gap) and time for the mail account; degraded counts, an error does not                                                         | a message arriving                                    |
| ai-purge-audit-log          | the audit row 100 days old is gone and the one from yesterday stays                                                                                                    | other owners' rows (one owner in the test)            |
| ai-purge-activity-detail    | the expired detail row is gone and the unexpired one stays                                                                                                             |                                                       |
| diagnostics.log_purge       | the 10 day old log row is gone and today's stays                                                                                                                       | the 50000 row cap                                     |
| system.focus-judgment-purge | the 40 day old judgment is gone and the one from yesterday stays                                                                                                       |                                                       |
| export.build                | the file Export my data produces lists a task and a focus judgment planted for the owner                                                                               | other owners' rows and secrets (the Rust gate checks) |
| export.cleanup              | the export's file is deleted after its 24 hours and the job reads expired                                                                                              | other owners' exports (the Rust gate checks)          |
| email-refresh-sweep         | the sweep runs cleanly and the finished refresh stays finished                                                                                                         | recovery of a stuck refresh                           |
| chat.archive-day            | the day's file holds the marker and both turns, and the person's own file of the same name is untouched                                                                | the owner's real time zone rules beyond the saved one |
| chat.notify-reminder        | a delivered reminder gets one chat notice with the reminder text and a link to the reply                                                                               | the push to a phone (no push peer in this run)        |
| email-refresh-dispatch      | the account refresh run is queued, the sweep schedule runs the sweep, and the refresh reads succeeded for that account (the request and sweep share one dispatch step) | a second account due at once                          |
| proactive-scan-source       | all four sources place a card (needs the mail stand-in in the main run, else incomplete)                                                                               | see Proactive scan below                              |

### Rows that need a local stand-in (part 6p)

Pass `--seal <seal-ai-credential binary>` to `phase8_jobs_linux.py` to run four more rows. The host starts a speech server and an https feed and tunnels them to the guest. The server must be built with the proof-only `fixture-web` feature (`moss-server --features fixture-web`), which trusts one throwaway authority for one named site and is off in release builds.

| Row                          | Passes when                                                                                | Planted by SQL (no product route)             |
| ---------------------------- | ------------------------------------------------------------------------------------------ | --------------------------------------------- |
| meetings.recording-import    | an uploaded 25 second recording turns into a transcript holding the speech server's answer | the speech provider, its sealed key and model |
| meetings.capture-maintenance | a capture grant past its end time reads revoked/expired                                    | the grant, and the queued job                 |
| news-refresh                 | the overview lists a story from the local feed                                             | a remembered site verdict                     |
| news-revalidate              | a source marked unavailable reads healthy again                                            | the unavailable mark                          |

Controls (`--negative`): `stop-speech` fails only recording-import, `stop-feed` fails only the two news rows, `live-grant` fails only capture-maintenance. `stop-model` stops the model fixture and fails only chat.summarize-conversation, chat.embed-turn and notes.sync. notes.sync runs in two stages. With no model set up the sync must fail where the person can see it (last sync shows an error, nothing indexed), as in the old app. Then the model fixture is set up and the note must index for the owner only; `notes-unguarded` fails only this row because a second account then reads the owner's chunk. Those three rows read their result (a summary on the thread, a chat chunk with a stored vector, a note chunk) and the model fixture answers on a tunnelled port. Nothing in Rust saves chat turns yet, so the proof inserts the two chat jobs directly. Each must exit 1 with the other rows passing. Two more rows run the same way: chat.extract-facts (a fact saved for the owner only) and integrations.classifier-prepare (setup notes saved on the connection). `stop-model` also fails both, and `facts-unguarded` fails only chat.extract-facts, because a second account then sees the owner's fact. Run them one at a time with `--only <row id>`; a control then judges only the selected rows. Nothing in chat saving queues extract-facts yet (JS-499 not merged); the proof queues it directly. Not proven: that a real capture session starts the maintenance job, and that real speech or real sites work.

Host purge rows open the app first, because the app saves each owner's purge schedules when that owner opens it. They report under the Rust queue name (`ai.purge-audit-log` for the old `ai-purge-audit-log`); `rustQueue` in the dispositions file maps one to the other.

Goals memory sync (`job:goals:goals-memory-sync`, no fixture): plants one goal through the route and renames it (creating queues nothing, as the old route did), then expects a memory entry found by the alias `jarvis_goal:<id>` whose summary is the briefing, and the goal stamped with the version it wrote. Archiving the goal must then forget the entry. A last check blocks goal entries in Memory, renames a second goal, and expects the goal to record an error class (`MemoryError`, or `HostError` when the fault never reaches the module) although the failed attempt rolled back. Controls: `skip-enqueue` makes the queue drop the new job (a save that queued nothing), `changed-briefing` expects a different text. Each must fail only this row, with isolation passing. Run it alone with `--only job:goals:goals-memory-sync`, so another row's failure cannot mark the run incomplete.

Left incomplete, each with its reason in the report: sync-person-memory. meetings.recording-notice runs only in the stand-in harness (below). calendar-cache-evict-event passes as an equivalent (the Rust delete evicts in the same call) while Wellness medication reminders now require a real due-slot notification and saved watermark (JS-591 activates the previously deferred approved seam). The Calendar equivalent passes while nothing is queued.

## Packaged push rows (JS-555)

After preparing a disposable Linux guest with the debug package, run:

```sh
python3 -I rust-spike/cutover/parity/phase8_push_linux.py --vm USER@HOST \
  --build debug --commit SHA --out DIR
```

This separate stand-in batch covers `notifications.push.deliver`,
`notifications.push.summary`, `chat.heartbeat-notify`, and `chat.deliver-reminder`.
Each row needs one receipt at its own push-peer endpoint and the matching saved
device delivery key. Internal queue handoffs and synthetic data use the existing
host-job fixture shapes; this does not prove the upstream UI trigger. The guest
needs Node (already needed for browser checks); only its built-in crypto is used
to seal the public RFC vectors from the host-job tests. No new dependency is installed.
The host claims and releases a dev port and shuts down the peer and tunnel.
The guest removes the test-peer environment setting and restarts before returning.

`--negative no-subscription` omits each device while retaining the same result
check: all four rows must fail with missing endpoint receipts. Ben's 2026-12-10
ruling permits this debug package proof; a release build ignores the redirect.

F6 qualified three rows. The reminder fixture queues a 60-second relative reminder
before it is due, so its delivery result and negative control remain unqualified.
Wait until due and rerun on both debug guests before treating that row as product
evidence. The [F6 report](../../../docs/superpowers/reports/2026-12-10-phase8-f6-linux-rerun.md)
records this timing fault and the separately checked installed payload hashes;
the push driver's commit/build fields are caller labels.

## Recording notice row (JS-515)

`job:meetings:meetings.recording-notice` runs only in the stand-in harness on a debug package: `--rows job:meetings:meetings.recording-notice --seal <seal-ai-credential>`. The model fixture answers the meeting summary prompt with a recording reading (side work, confidence 0.5). The row creates a meeting with a transcript, asks for the summary, waits for the notice job, and reads the stored notice from the chat messages table as the owner, under the runtime role (the packaged server has no chat runner, so `/api/chat/thread` only returns sample text and is not covered). Controls: a transcript containing NOREADING gets no reading and queues no notice, and a second account sees no notice.

## Stand-in job batch (part 6s)

`phase8_standins_linux.py --build release|debug` runs the rows that need a stand-in service.

| Build   | Stand-in                                                                                                    | Rows                                                                                                                                                    |
| ------- | ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| release | GreenMail (`greenmail/standalone:2.1.0`), reached through the Proton preset on guest loopback 1143 and 1025 | imap-sync, email-refresh-imap, email-refresh-account (mail half)                                                                                        |
| debug   | fake Google, fake Outlook (`rust-spike/standins`)                                                           | email-refresh-google, google-sync, google-sync-continuation, calendar-monitor, google-sync-sweep, outlook-calendar, email-refresh-account (both halves) |

- The debug build is the same commit as the release build. The release refuses the stand-in settings, so the debug run swaps the debug binaries into the release package. Compare `commit` in the two results.
- Credentials (mail login, Google and Plaid id and secret) are generated per run. They go to the guest in a 0600 file that is deleted afterwards. The run scans job payloads, schedules, the server log and the result for them.
- Plaid rows (connect-poll, sync-run) save the stand-in keys through the admin Keys form route (`PUT /api/modules/finance/keys/plaid-keys/<field>`), connect a bank, then sync. The `wrong-plaid-secret` control saves a wrong secret and must fail both rows. They run on the debug build only (E9).
- The calendar day-plan apply row (`job:calendar:calendar-day-plan-apply`) also runs there, on the debug build only. `--seal` starts the model fixture on port 5394 and seals its key in the guest, and `--rows a,b` judges only the listed rows. The row plants a Google event that needs prep, runs a real manual briefing with prep task and time block choices on automatic, and waits for the briefing to reserve the plan and queue the apply job itself. It then reads the written event back from the fake Google (`POST /read/google` on the control port). Controls in the same run: planning switched off must reserve and write nothing, and a real second account holding automatic choices must not change the owner's briefing (the owner stays on suggest, so no task, plan or event appears).
- The digest row (`job:host:notifications.digest.compose`, JS-546) is a mail row. It plants an unread notice, saves the digest setting, makes the compose schedule due and requires the saved send watermark to move to or past the notice. The watermark moves only after the mail server accepted the send, so the row proves the send, not a message read back (the owner's own address cannot be read from the stand-in). It runs on the release package, since the mail stand-in is allowed there (E9).
- Controls added by JS-546 for the main run (`phase8_jobs_linux.py --only ROW --negative X --mail-imap-port N --mail-smtp-port N`): `archive-off` fails chat.archive-day (the archive setting stays off), `reminder-not-delivered` fails chat.notify-reminder (the reminder is never marked delivered), `no-dispatch` fails email-refresh-dispatch (the sweep schedule is disabled). The proactive controls `quiet-hours`, `source-off` and `nothing-planted` also work there against the queue row.
- Controls (`--negative`): `wrong-mail-password` and `stop-greenmail` (release) fail the mail rows. `wrong-google-secret` and `outlook-signed-out` (debug) fail the Google and Outlook rows.
- The google-sync-sweep and calendar-monitor rows (JS-517) sign a second person in to the Google stand-in with its own code (`issue-code`), then have the stand-in revoke that sign-in alone (`revoke-code`). Sweep: a healthy account starts no sync; an account whose last sync ended in auth-error is not restarted; an account whose last sync failed (planted by SQL, read back through the accounts route) gets a sync and reads synced with the new event saved; the revoked second account reads failed with auth-error, as the old sync reported, and loses no saved events. Monitor: the owner's health record is ok with nothing planned or created; the revoked account gets its own gap record under its own owner. No route reads the monitor record (the old app had none either), so the row reads it from the table.

## Scheduled update check and notice (part 6u31 and 6u32)

`phase8_upgrade_linux.py` runs two rows on one fresh VM of the real release package, with a local signed release feed standing in for the release source and no outside network.

```
python3 -I rust-spike/cutover/parity/phase8_upgrade_linux.py --vm USER@HOST --package DEB --fixture BIN \
  --tool moss-app-update --commit SHA --out DIR [--skip-setup] [--negative NAME]
```

- Rows: `job:host:system.upgrade-check` (an upgrade record naming the feed's version) and `job:host:system.upgrade-notify` (one notice for the owner, and a second check for the same version adds none).
- The guest serves two signed feeds over https on guest loopback, one newer than the running server and one older, using a throwaway key and authority. The check reads the same signed feed the desktop launch check reads.
- Controls (`--negative`): each must fail both rows, and for the right reason. `stop-release-feed` (connection refused) fails the run and it retries, as the old job threw on a network error. `older-release` finishes with no record. `feed-error` (the feed answers 503) finishes quietly with no record, as the old job skipped on a 403, 429 or 5xx.
- The check stores the release text from the signed feed (optional `notes` on the feed entry, left out of the signed bytes when empty so installed apps that predate the field still read a feed without notes).
- A no-owner or several-owners instance logs the same warnings as the old job.

## Proactive scan (parts 6u28a and 6u28b)

`phase8_proactive_linux.py` runs one row per source (`job:host:proactive-scan-source:tasks`, `:calendar`, `:notes`, `:email`) plus the queue row `job:host:proactive-scan-source`, which passes only when all four pass. It uses one fresh VM of the real release package. Only email needs an outside service (GreenMail, tunnelled like part 6s).

```
python3 -I rust-spike/cutover/parity/phase8_proactive_linux.py --vm USER@HOST --package DEB --fixture BIN \
  --commit SHA --out DIR --mail-imap-port N --mail-smtp-port N [--skip-setup] [--negative quiet-hours|source-off|nothing-planted] [--expect-fail]
```

- For each source in turn, the guest plants one owner with only that source on (the database admin writes the saved settings, because no Rust route saves them yet) and one item that should raise a card. Tasks gets a priority-5 task due in two hours. Calendar gets an event starting in 45 minutes (the admin plants it, because no Rust route creates events). Notes gets a note chunk that mentions a planted priority anchor (the admin plants the index rows, because the embedding model is not part of this run). Email gets a real mail sent to GreenMail and synced through Email.
- It opens the app so the 30-minute schedule is saved, makes it due, and waits for the one run. The cards route must list one card for the item.
- It then clears cards and scan history, presses Refresh cards, and the route must list a card again.
- Control `--negative quiet-hours` plants a quiet window around the run. Every card is held back, so every row must fail.
- Control `--negative source-off` plants the same item but leaves the row's own source switched off. Nothing is scheduled, so every row must fail.
- Control `--negative nothing-planted` switches the source on but plants no item. The scan then logs no signal for it, so every row must fail. Each row also needs the scan to log (counts only) that it received a signal for its source, which is how the notes and email rows show the scan found the planted item.
- Control `--expect-fail` is for a package built from before part a, where Refresh wrote to a table no job read, so no card appeared.

The isolation control is `isolation_check.py`. It passes when the providers read other modules only through
`installer.call`, and fails when the provider source names a table, holds a database handle or runs SQL.
Plant a direct read in a copy of the file and pass its path to see it fail.

Only tasks and calendar rows expect a card. The old scorer gives one notes or email signal at most 20 points for its
type and 20 for an anchor, and a card needs 65, so those two sources stay in the normal band and raise no card (in
the old runtime too). Their rows pass when the scan runs, the source's scan state is saved without an error, and no
card appears. The calendar row plants an anchor named for the event, which lifts the event into the high band. The
quiet-hours control must fail only the aggregate, tasks and calendar rows.

## Mac run (part 6c)

`guest_mac.py all --inputs DIR --out FILE` runs on a clean macOS machine. It mounts the disk image, copies
Moss.app to Applications, creates the test instance with the fixture, moves its keys into the login
Keychain, starts the login service (a LaunchAgent) and calls `guest_linux.run` with the Mac instance
folder, so the rows and the results file are the Linux ones. Standard library only.

The disk image and the fixture can only be built on a Mac. The CI job `mac_package` builds both and
uploads them as the artifact `phase8-mac-parity-inputs`. `phase8_parity_mac_pack.py --out DIR` zips the
runner files, module manifests and classification list into `moss-parity-mac.zip`. `MAC-RUN-SHEET.md` is
the sheet for the person doing the run.

Tests: `test_guest_mac.py` (in `pnpm test:rust-phase8-parity`) checks the Mac paths against the Rust
sources, the install, reset and setup order, and that the Mac results file matches Linux's. A single
VM has no chat model, sharing prompt, second machine or browser, so those rows stay incomplete as on Linux.
Not proven without a Mac: the real hdiutil, Keychain and launchctl calls, and the 20 to 40 minute timing.

## Windows run (part 6b)

`guest_windows.py` is the guest driver and `phase8_parity_windows.py` the host orchestrator. The
core checklist and exit codes match Linux, because the driver calls the shared `guest_linux.run`
with a Windows database, agent installer and instance folder.

The guest is a Windows 11 VM with a standard user. The orchestrator downloads the embeddable Python,
the per-user installer and the instance fixture from a served folder, installs, migrates keys,
starts the login service, runs the rows and fetches `results.json`.

```
python3 -I phase8_parity_windows.py --exec <runs one PowerShell command on the guest> \
  --serve http://10.0.2.2:<port> --serve-dir <folder with the files> --out <results folder> \
  --build-flavor msvc
```

- The core and plain-job drivers run in order. Raw receipts stay separate; `results.json` merges
  their checklist rows and adds job-kind and owner-isolation diagnostics. Missing receipts are incomplete.
- Use `--overlay <zip>` to replace programs before instance creation, and `--build-flavor gnu`
  for GNU results. GNU results still need the Microsoft build rerun. Overlay requires setup.
- The model fixture runs on the host; a guest-loopback relay forwards chat requests to it.
  F7 proved thirteen model rows; F12 later proved the saved voice reply with a targeted control.
  Further release fixtures use `guest_windows_followup.py` on an already running test instance.
- The stand-in agent is installed as `opencode.cmd` next to `standin_agent.py`, so the chat row
  exercises the real agent lookup.
- `guest_windows.py uninstall` stops the service, runs the uninstaller and reports what is left.
- Not ported: the extra `phase8_*_linux.py` scripts, Codex sign-in, and the today-real row (no
  browser on the guest). F12 proved sharing and restore on a second Windows machine; see the
  [F19 row inventory](../../../docs/superpowers/reports/2026-12-12-phase8-f19-windows-parity-gaps.md)
  for the current cumulative Windows counts and each remaining gap.

`guest_windows_followup.py setup --out <receipt>` selects Notes and the read-only Web row;
its controls are `--negative no-notes-folder` and `--negative private-address`. The `jobs`
command requires `--only <comma-separated row IDs>` and accepts the existing fixture controls.
The watchdog removal control is `--negative live-read-lease`, which keeps the lease live.
Before jobs, create the test owner, run `guest_windows_jobs.py fixtures`, and stage the existing
`seal-ai-credential.exe` helper in the test user's `p` directory. Model and speech fixtures run
on guest loopback and close after each invocation. These drivers are only for disposable test
instances, since the shared checkers plant synthetic data through database admin access.

`guest_windows_backup_hold.py --out <receipt>` holds the real module host-lock path throughout
backup creation and verification. Its negative control locks an ordinary user file, then removes
that lock and repeats the positive while retaining the runtime lock. It requires native error 33
before and after each request. The holder is the test process; this does not prove an installer-owned
lock or the installer's timing. Only receipts satisfying both positives and the targeted failure
qualify. See the F19 report for actual guest results, rather than treating driver availability as proof.

## Model job effects (F3, JS-552)

`job_rows_model.py` and `job_rows_model_features.py` register the fifteen model-fixture
kinds listed in section 1 of the kill-gate gaps report. `guest_jobs` explicitly reapplies
their maps after the stand-in import filter, including when Python cached either module.
They install their first-party prerequisites when the model fixture is enabled.

Run one row on a disposable Linux guest with the existing driver, for example:

```sh
python3 rust-spike/cutover/parity/phase8_jobs_linux.py \
  --vm "$VM" --package "$DEB" --fixture "$INSTANCE_FIXTURE" --seal "$SEAL" \
  --out "$F3_SCRATCH/positive" --only job:backtrack:backtrack.index
python3 rust-spike/cutover/parity/phase8_jobs_linux.py \
  --vm "$VM" --package "$DEB" --fixture "$INSTANCE_FIXTURE" --seal "$SEAL" \
  --skip-setup --out "$F3_SCRATCH/negative" --only job:backtrack:backtrack.index \
  --negative model-remove-effect
```

Fourteen rows require both a completed job and their own saved effect. Notes extraction
stays **incomplete**, including in control runs: the old Notes and Chat providers
(`packages/notes/src/commitment-provider.ts`, `packages/chat/src/commitment-provider.ts`)
are stubs returning `[]`. Neither app produces a Notes candidate, so there is no saved
effect to remove. This is not a pass or a Rust parity regression; implementing real
extraction needs a future feature spec (JS-553). This row needs no fixture or guest changes.

For the fourteen effect rows, the control first runs
an intact baseline, removes that effect, then repeats the identical read and judge. Vector
controls remove the vector while leaving the passage. A failed baseline is **not** a
valid control: the orchestrator also requires the `effect removed;` diagnostic. This is a
checker sensitivity control, not a removed-handler build. Use one guest and stop it afterward.

Backtrack, vault nudge and email judgement plant internal queue envelopes with the current
installed manifest hash when no public trigger exists. Voice uses the existing ACP stand-in
agent, a credential-free fixture subscription, and the real Settings save to configure the
runner. No real mail account or model subscription is needed. The private-note fixture uses
the standard instance fixture's `modules/private-notes` root. The tests are Linux proofs;
Windows validation is still separate.

Run the local groups together from this directory:

```sh
python3 -m unittest test_parity test_guest_mac test_guest_windows test_guest_windows_jobs test_phase8_parity_windows test_model_jobs
```
