# F140: live server update to current main (combined update, JS-708)

Counts, exit codes and pass/fail only. Same hand-run swap path as F105 to F136.

## Update

| Item            | Result                                                                                         |
| --------------- | ---------------------------------------------------------------------------------------------- |
| Built from      | `2f6d5a1ee` (local main; adds JS-705, JS-706, JS-707 over `525d3e8d4`)                         |
| Package SHA-256 | `4aab58c7c687...`                                                                              |
| Install files   | 2,069 match the manifest, 0 mismatched, 0 unlisted, 0 missing                                  |
| Changed files   | 4 programs (server, app, launcher, updater), manifest, source pack, 2 web files                |
| Server program  | same hash as built (`d693ef283de3...`)                                                         |
| Down time       | about 4 s (stopped 15:26:34, answering 303 at 15:26:38)                                        |
| Program backup  | 2,236 of 2,236 entries, registered with `backup-made`                                          |
| Build           | `-j 8`, each step under the shared build lock, own target folder                               |
| Chat jobs       | 0 running markers before the snapshot and again right before the stop; nothing was interrupted |

## Migrations

None. No schema or migration file changed between `525d3e8d4` and `2f6d5a1ee`, and the schema
folder in the new install is byte-identical to the installed one. The database supervisor's start
record after the swap: 0 applied, 333 already applied. No table appeared or disappeared (376
before and after).

## Data checks

| Snapshot pair | Tables | Rows before / after   | Identical | Row count changed    | Content changed, same count |
| ------------- | -----: | --------------------- | --------: | -------------------- | --------------------------- |
| Swap          |    376 | 4,668,148 / 4,668,147 |       374 | job queue (119, 118) | schedules                   |

Both changes are the server's own job runner. Installed modules: 16 before and after, none
changed. Folder digests (vault 1,812, notes 5,440, modules 100 files) equal. The service
restarted 0 times and its journal has 0 error lines since the swap. Server errors run at the same
rate: 120 of 5,986 requests in the hour before (2.0%), 10 of 482 after (2.1%). The module host
reported running.

## Live proof

- **Server answers.** Port 1533 answers 303 (sign-in redirect) within 2 s of the start.
- **Claude sign-in inputs unchanged.** The AI provider tables are among the 374 identical tables.
  In the runner folder only the handshake secret was rewritten (the launcher does this on every
  start). The server log has 0 lines about sign-in, credentials or the cipher. No chat was started
  on the live server and no credential value was read.
- **Updates pane: Check now, and a second Check.** The project's Updates live test
  (`test:rust-updates-pane-server`, through `scripts/run-gate.sh`) ran on a throwaway server from
  this exact build. As an administrator the pane's Check now finds a signed release.
  I added a step to that test (commits `bf6c7ab3a` and `a6052a7ad`): a Check held open by a slow update feed, then a
  second Check. The second answers 200 with "Moss is already checking or installing an update." and
  the first still finishes with the release (status 200, not failed). A failed check keeps the found release, and a member
  is refused the pane and every update action. All checks pass.
- **Activity, Server log, What's new.** `test:rust-activity-log-server` passed on a throwaway server
  from this build, with a real Claude chat on the cheapest model. Its first run failed one check
  (the member's own chat line counted 0 straight after their chat). The rerun passed every check.
  The cause of the first failure is not known; no Activity code changed in this update.
- **Settings panes.** `test:rust-settings-frame-server` passed (51 checks) on a throwaway server
  from this build. The administrator's menu printed Profile, Appearance, Assistant, Alerts, Your
  data, Activity, What's new, AI, People, Modules, Sharing, Backups, Updates, Devices and Server
  log (the test asserts Sharing, Backups and Updates; the browser hides the desktop-only Desktop
  group). A member is refused the admin panes and their APIs.
- **People and Devices.** The test needs a debug server build and was not rerun. No People or
  Devices code changed since F136, where it passed (68 checks); the only change is a small test
  edit.
- **Backups.** The product's listing code (`moss-backup list`) lists 3 backups on the live server,
  3 of 3 archives present in the chosen folder.
- **Desktop app.** The open app window's network process (started 2026-12-16) holds an established
  connection to port 1533. The server process started at 15:26:36 and the old one is gone, so the
  connection reaches the new server.

## Left on disk

- The previous version folder sits beside the install for rollback, as on earlier runs.
- The registered program backup stays until its cleanup date.
- Build output, the target folder and the run's scratch are deleted, except the program backup.

## Not proven

- The new server using the Claude sign-in. Proving it needs a chat turn or the owner's AI status
  view, and both need the owner's sign-in. Only its inputs are shown unchanged.
- Check now and the second-Check answer on the live server itself. They need an admin sign-in, so
  they were proven on a throwaway server from the same build.
- The People and Devices, Activity, Server log and What's new screens as the owner sees them on
  the live server. Signed-out route checks on the live server cannot stand in, because it refuses
  every signed-out request before it looks at the address.
- The new desktop app program opening the server. The open window still runs the old app program
  until it is restarted. The Mac app menus (JS-705) need nothing on the server and were not
  exercised.
- The faster module first start (JS-706) is for debug builds; release builds are unchanged.
