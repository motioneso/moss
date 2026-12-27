# F136: live server update to current main (combined update, JS-704)

Counts, exit codes and pass/fail only. Same hand-run swap path as F105 to F131.

## Update

| Item            | Result                                                                                                                                           |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Built from      | `525d3e8d4` (local main; adds JS-699, JS-700, JS-701, JS-702, JS-703 over `57381eb53`)                                                           |
| Package SHA-256 | `3dd00c216b98...`                                                                                                                                |
| Install files   | 2,069 match the manifest, 0 mismatched, 0 unlisted, 0 missing                                                                                    |
| Changed files   | 5 programs (server, database supervisor, app, launcher, updater), manifest, source pack, 3 web files; runner, tool gateway and confine unchanged |
| Server program  | same hash as built (`ff8557f7cf12...`)                                                                                                           |
| Down time       | about 4 s (stopped 10:20:35, answering again at 10:20:39)                                                                                        |
| Program backup  | 2,236 of 2,236 entries, registered with `backup-made`                                                                                            |
| Build           | `-j 8`, each step under the shared build lock, own target folder                                                                                 |
| Chat jobs       | 0 running markers at 09:38 and again inside the swap script, just before the stop                                                                |

## Migrations

None. The schema files in the new install are byte-identical to the installed ones, and no
migration or schema file changed between `57381eb53` and `525d3e8d4`. The database supervisor's
start record after the swap: 0 applied, 333 already applied. No table appeared or disappeared (376
before and after). Open sign-ups reads an existing settings flag; People, Devices, Activity and
the server log use existing tables.

## Email understanding fix (JS-703)

- **The fixed query works on the live data.** A read-only check built the query text from the
  fixed source and ran it against the live database for the one account, printing counts only.
  The old time zone expression fails with Postgres error 22023 (the same "time zone not
  recognized" error). The new one resolves to a known zone, not the UTC fallback, and the whole
  pending-mail query returns its 10-message batch.
- **The live server carries the fixed query.** The new server program contains the fixed SQL text
  (1 match); the old one has 0. The email code is built into the server program. It has not run
  for real yet (see Not proven).
- **Postgres log.** 28 "time zone" errors before the swap: 27 from the 07:00 and 19:00 runs since
  2026-12-15, and 1 from the read-only check above, which ran the old expression on purpose. The
  next run that reads mail is the 19:00 briefing. A timer at 19:06 counts new errors and analysed
  messages and sends the result to the coordinator. See Not proven.

## Data checks

| Snapshot pair | Tables | Rows before / after   | Identical | Row count changed    | Content changed, same count         |
| ------------- | -----: | --------------------- | --------: | -------------------- | ----------------------------------- |
| Swap          |    376 | 4,668,137 / 4,668,138 |       373 | job queue (108, 109) | desktop notifier devices, schedules |

Every change is live background work: the server's own job runner (queue and schedules) and the
desktop notifier on this box checking in. Installed modules: 16 before and after, none changed.
Folder digests (vault 1,812, notes 5,440, modules 100 files) equal. The service restarted 0 times,
and its journal has 0 error lines since the swap. Server errors run at the same rate as before:
1,861 of 109,914 requests in the server log before the swap (1.7%), 64 of 4,529 in the first half
hour after (1.4%).

## Live proof

- **Server answers.** Port 1533 answers with its sign-in redirect within 2 s of the start.
- **Modules started.** The live server's log shows one module-host start attempt at 10:20:38, which
  succeeded at once. The server errors since the swap (see Data checks) are spread across the half
  hour, not bunched at startup.
- **Sign-ups stay off.** The live server's signed-out sign-up status answers `{"open":false}`. No
  sign-up was tried.
- **Claude sign-in inputs unchanged.** The four AI tables (provider configs, configured models,
  action requests, terminal password) are among the 373 identical tables. Of the 33 files in the
  runner folder, only the server-to-runner handshake secret was written; the launcher replaces it
  on every start. The code that stores and reads the sign-in did not change in this update (the
  AI settings file only gained two server-log writes on save). No chat was started on the live
  server and no credential value was read.
- **Activity, Server log, What's new.** `test:rust-activity-log-server` passed on a
  throwaway server from this exact build through `scripts/run-gate.sh`, before the swap. The
  owner sees their own Activity, the Server log and What's new; a member sees only their own
  Activity and is refused the Server log. It ran a real Claude chat on the cheapest model.
- **Updates.** `test:rust-updates-pane-server` passed (29 checks) the same way: Check now
  finds a signed release, Install asks first, a cancelled install writes nothing, and a member is
  refused the pane and every update action.
- **People and Devices.** `test:rust-people-devices-server` passed (68 checks) on a
  throwaway server from this build's server code (debug build) through `scripts/run-gate.sh`,
  after the swap. The first run failed 3 of 68, all on the newly approved second account's Today
  page. In that run the throwaway server's module host failed its first start and only came up
  about four minutes later; Today showed load errors in that window. The cause is not known (box
  load was about the same on the passing rerun), so this may be an intermittent startup fault.
  The rerun passed every check, including those three.
- **Backups.** The product's listing code (`moss-backup list`) lists 3 backups after the swap,
  each with its archive present in the chosen folder. The newest is today's 03:00 run.
- **Desktop app.** The app's saved last choice is the live server's address on port 1533. The
  open app window's network process (started 2026-12-16) holds 2 established connections to
  port 1533. The server process started at 10:20:37 and the old one is gone, so these reach the
  new server.

## Left on disk

- The previous version folder sits beside the install for rollback, as on earlier runs. Nine
  older ones from F102 to F131 are still there too, on the nearly full main disk.
- The registered program backup stays until its cleanup date (14 days).
- The build target folder and the run's scratch are deleted once the proof is published, except
  the 19:06 check script, the email baseline it reads and the result file it writes, which stay
  until the check has run.

## Not proven

- **No new time zone errors from a real email run.** The swap finished at 10:20 and the next run
  is at 19:00. The fixed query was run read-only against the live data instead, and the 19:06
  timer reports the real run to the coordinator.
- The new server using the Claude sign-in. Proving it needs a chat turn or the owner's AI status
  view, and both need the owner's sign-in. The 19:00 briefing is the first scheduled model use.
- The new Settings screens as the owner sees them on the live server. They were proven on
  throwaway servers from the same commit (People and Devices on a debug build of the server, the
  rest on the installed release programs). Signed-out checks on the live server cannot stand in,
  because it refuses every signed-out request before it looks at the address.
- The desktop app's window itself. The proof is its saved server choice and two live connections
  to the new server; nobody looked at the screen.
- The new desktop app program opening the server. The open window still runs the old app program
  until it is restarted.
