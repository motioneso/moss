# F126: live server update to current main (combined update, JS-694)

Counts, exit codes and pass/fail only. Same hand-run swap path as F105 to F119.

## Update

| Item            | Result                                                                                 |
| --------------- | -------------------------------------------------------------------------------------- |
| Built from      | `178092186` (local main; adds JS-688, JS-689, JS-690, JS-691, JS-692 over `c8ab3f474`) |
| Package SHA-256 | `d27cf0f489d6...`                                                                      |
| Install files   | 2,069 match the manifest, 0 mismatched, 0 unlisted, 0 missing                          |
| Changed files   | 9 programs, manifest, source pack, 4 web files                                         |
| Server program  | same hash as built (`8a4fbfe31eac...`)                                                 |
| Down time       | about 4 s (stop 23:34:39, answers 303 at 23:34:43)                                     |
| Program backup  | 2,236 of 2,236 entries, registered with `backup-made`                                  |
| Build           | `-j 8`, each step under the shared build lock, own target folder                       |

## Migrations

None. The 338 schema files in the new install are byte-identical to the installed ones, and the
migration runner's source did not change since `c8ab3f474`. Applied migrations: 339 before, 339
after.
No table appeared or disappeared (376 before and after).

## Data checks

| Snapshot pair | Tables | Rows before / after   | Identical | Row count changed    | Content changed, same count |
| ------------- | -----: | --------------------- | --------: | -------------------- | --------------------------- |
| Swap          |    376 | 4,668,094 / 4,668,095 |       372 | job queue (85 to 86) | 3 (see below)               |

Every change is live background work:

- job queue (+1 row) and schedules: the server's own job runner.
- proactive monitor state: the background scan, which runs on its own timer.
- desktop notifier devices: the notifier on this box checked in at 23:34:12, between the two
  snapshots and before the stop.

Installed modules: 16 before and after, none changed. Folder digests (vault 1,812, notes 5,440,
modules 100 files) equal. The service restarted 0 times, and its journal has 0 error lines since
the swap. The server log shows 2 "starting up" answers in the first second and the 4 signed-out
refusals from my route checks. Request failures run at the same rate as before the swap: 14
server errors in about 1,080 requests after, and 45 in the 3,250 requests before.

## Live proof

- **Server answers.** Port 1533 answers 303 within 2 s of the start.
- **Claude sign-in inputs unchanged.** The server decides "signed in" by opening the stored AI
  provider row with its key. The provider rows are digest-identical before and after. So are the
  module settings file that can carry that key, the runner account list and the account home (24
  files). The code that reads them did not change in this update. Nothing in the server log since
  the swap mentions sign-in, credentials or the cipher. No chat was started and no credential
  value was read. The new server actually using the sign-in is under Not proven.
- **New Settings page.** The live server is behind sign-in, and a made-up address answers the same
  as a real one (303 to sign-in), so signed-out route checks prove nothing. The project's own
  Settings live test (`test:rust-settings-frame-server`, via `scripts/run-gate.sh`) ran on a
  throwaway server from this exact build. Its admin has modules installed and background jobs
  running, as on the live server, which has one user and that user is an admin. Result: pass. The
  admin sees Your data, AI, Modules, Sharing, Backups, Updates, Desktop and Servers. A member is
  refused the admin panes and their APIs. The throwaway server logged 503s on module screens it
  had no modules for (scratchpad, goals, commitments). The Settings checks do not depend on them.
- **Backups.** The backup settings file names a folder outside the server folder, and that folder
  exists. The product's own listing code (`moss-backup list`, the same ledger code behind the
  Backups pane) lists 2 backups, both with their archive present. A trace shows it opened the
  ledger in the chosen folder 2 times and in the old default folder 0 times.
- **Desktop app.** The app's saved choice is the live server's address on port 1533. The open app
  window's network process holds 2 established connections to port 1533 after the restart. Every
  connection to the old process closed at the stop, so these reached the new server.

## Left on disk

- The previous version folder sits beside the install for rollback, as on earlier runs. Seven
  older ones from F102 to F119 are still there too, on the nearly full main disk.
- The registered program backup stays until its cleanup date. Build output and the target folder
  were deleted.

## Not proven

- The new server using the Claude sign-in. Proving it needs a chat turn or the owner's AI status
  view, and both need the owner's sign-in. Only its inputs and the code reading them are shown
  unchanged.

- A chat turn, memory recall, background chat jobs and the confirmation prompts in the live UI
  (they need the owner's sign-in).
- The new desktop app program opening the server. The open window still runs the old app program
  until it is restarted.
- The Settings page as the owner sees it on the live server. It was proven on a throwaway server
  from the same build.
