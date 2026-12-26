# F131: live server update to current main (combined update, JS-698)

Counts, exit codes and pass/fail only. Same hand-run swap path as F105 to F126.

## Update

| Item            | Result                                                                                                         |
| --------------- | -------------------------------------------------------------------------------------------------------------- |
| Built from      | `57381eb53` (local main; adds JS-693, JS-695, JS-696 over `178092186`)                                         |
| Package SHA-256 | `7ee25c1a1fd8...`                                                                                              |
| Install files   | 2,069 match the manifest, 0 mismatched, 0 unlisted, 0 missing                                                  |
| Changed files   | 7 programs (server, runner, tool gateway, app, launcher, confine, updater), manifest, source pack, 3 web files |
| Server program  | same hash as built (`045eb83f66d1...`)                                                                         |
| Down time       | about 4 s (stop 03:12:47, answers 303 at 03:12:51)                                                             |
| Program backup  | 2,236 of 2,236 entries, registered with `backup-made`                                                          |
| Build           | `-j 8`, each step under the shared build lock, own target folder                                               |
| Timing          | Swap held until the 03:00 daily backup finished (3 backups listed at 03:07)                                    |

## Migrations

None. The 384 schema files in the new install are byte-identical to the installed ones, and no
migration or schema file changed between `178092186` and `57381eb53`. No table appeared or
disappeared (376 before and after). The new settings use existing tables (users, preferences).

## Owner's saved settings against the new code

The new screens and the chat instructions read settings the owner saved in the old app. A
read-only check on the live database (true/false only, no values read out) found 5 such rows, and
every check passed: assistant name is text under 80 characters, own instructions are text under
4,000, answer length is one the new code knows, theme and colour mode are known values, time zone
is a known zone, region and date format are allowed values. The account name is under 60. The
preferences table has the unique key the new save path relies on. No alert level or quiet hours
are saved yet, so those screens show their defaults.

## Data checks

| Snapshot pair | Tables | Rows before / after   | Identical | Row count changed                    | Content changed, same count |
| ------------- | -----: | --------------------- | --------: | ------------------------------------ | --------------------------- |
| Swap          |    376 | 4,668,107 / 4,668,107 |       372 | chat messages (+1), preferences (-1) | job queue, schedules        |

- Job queue and schedules: the server's own job runner.
- Chat messages +1 and preferences -1: **the restart stopped one running chat job.** A chat
  message sent at 23:57 started a background job. At the swap, 3 h 15 min later, it was still
  marked running, with 5 steps done, 19 failed and 76 still in progress. On start, the product's
  own recovery closed it: it added the reply "Stopped: Moss restarted." and removed the job's
  running marker (a preference row). 0 running markers remain. Whether that job was still making
  progress or already stuck is not known; the runner log has no timestamps.

Installed modules: 16 before and after, none changed. Folder digests (vault 1,812, notes 5,440,
modules 100 files) equal. The service restarted 0 times, and its journal has 0 error lines since
the swap. Server errors run at the same rate as before: 108 of 5,904 requests in the hour before,
14 of 619 after.

## Live proof

- **Server answers.** Port 1533 answers 303 within 2 s of the start.
- **Claude sign-in inputs unchanged.** The stored AI provider rows are in the 372 identical
  tables. The other 32 files in the runner folder (account list and account home) were not modified by the restart; the only
  file written is the server-to-runner handshake secret, which the launcher replaces on every
  start. The code that stores and reads the sign-in did not change in this update (the new
  session code is for app sign-ins, not the Claude account). No chat was started and no
  credential value was read.
- **Profile, Appearance, Assistant, Alerts.** The project's own live tests ran on throwaway
  servers from this exact build through `scripts/run-gate.sh`:
  `test:rust-profile-appearance-server` (rc 0) and `test:rust-assistant-alerts-server` (rc 0, 28
  checks, with a real Claude chat on the cheapest model). Each save settles into its saved line,
  survives a reload and a new browser, and stays with its own person; the saved assistant name
  and own instructions reach a real chat reply. Ben's own rows were checked against the new
  code's rules as above.
- **Backups.** The product's listing code (`moss-backup list`) lists 3 backups after the swap
  (2 before the 03:00 run, 3 after it), each with its archive present in the chosen folder.
- **Desktop app (indirect).** The app's saved choice is the live server's address on port 1533,
  and it is the last one opened. The open app window's network process holds an established
  connection to port 1533 after the restart, and the old server process is gone, so that
  connection is to the new server. Nobody looked at the window.

## Left on disk

- The previous version folder sits beside the install for rollback, as on earlier runs. Eight
  older ones from F102 to F126 are still there too, on the nearly full main disk.
- The registered program backup stays until its cleanup date (14 days). Everything else in the
  run's scratch folder, and the build target folder, was deleted after the proof was published.

## Lesson for the next update

Check for a running chat job before swapping, and wait for it or tell the owner first. The
product closes an interrupted turn cleanly, but the owner loses the work in flight.

## Not proven

- The new server using the Claude sign-in. Proving it needs a chat turn or the owner's AI status
  view, and both need the owner's sign-in. No scheduled job that uses the model ran between the
  swap and this report (the next is the 07:00 briefing).
- The four settings screens as the owner sees them on the live server. They were proven on
  throwaway servers from the same build, and the owner's saved values were checked against the
  rules. Signed-out route checks on the live server cannot stand in: every API path, real or
  made up, answers 401 before routing.
- The new desktop app program opening the server. The open window still runs the old app program
  until it is restarted.
- Whether the stopped chat job was still making progress.
