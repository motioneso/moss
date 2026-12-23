# F114: live server update to current main (third update, JS-682)

Counts, exit codes and pass/fail only. Same hand-run swap path as F105 and F108.

## Updates

| Item            | Swap 1                          | Swap 2                                          |
| --------------- | ------------------------------- | ----------------------------------------------- |
| Built from      | `f387e8d80` (JS-678, JS-680)    | `2bd2256ff` (adds JS-683 and the app fix below) |
| Package SHA-256 | `602397e63c06...c74d6`          | `a7e2705a705730...aa78`                         |
| Install files   | 2,068 match, 0 unlisted/missing | 2,068 match, 0 unlisted/missing                 |
| Server program  | same hash as built              | same hash as built                              |
| Down time       | about 6 s (09:50:15 to :21)     | about 3 s (10:30:17 to :20)                     |
| Program backup  | 2,234 of 2,234 entries          | 2,235 of 2,235 entries                          |

Backups were registered with `backup-made`. Build used `-j 2`, output under the task work folder.

## Start limit (JS-678)

The hand swap does not run the product's unit refresh, so the swap script rewrote the two limit
lines of the live unit (same text the product writes) and ran `daemon-reload` and `reset-failed`
before starting. systemd then showed `StartLimitIntervalSec=10min`, `StartLimitBurst=5`. No start
was refused.

## Data checks

| Snapshot pair | Tables | Rows before / after   | Identical | Row count changed                              | Content changed, same count                    |
| ------------- | -----: | --------------------- | --------: | ---------------------------------------------- | ---------------------------------------------- |
| Swap 1        |    376 | 4,667,986 / 4,667,991 |       369 | chat messages 2506 to 2507; job queue 52 to 56 | 5                                              |
| Swap 2        |    376 | 4,667,999 / 4,667,998 |       372 | job queue 59 to 58                             | 3 (notifier devices, monitor state, schedules) |

All changes are live use by the running server (a chat message, queue churn, sessions). Installed
modules: 16 before and after, none changed. Folder digests (vault 1,812, notes 5,440, modules 100
files) equal in both swaps. Modules show no "waiting for owner setup" state change.

## Live proof

- Port 1533 answers after each swap (303 within 2 s).
- Claude sign-in held: a chat at 09:51 logged the owner credential as sent (value redacted), no
  "not signed in" error.
- Standing instructions (JS-680) were built for that chat: `lines=9, bytes=682`, digest only.
- The chat then ended because the coordinator stopped a stuck chat. It was not caused by the
  instructions.

## Desktop app opened a new server (found 09:53)

Cause. On launch the app opens the server named in its own saved list (`app/servers.json`, field
`last`). The Docker import made the live server without writing that list, so the app showed the
first-run page. Its "This computer" button always creates a server named `default`, even when
another local server exists.

Fix (`store.rs`, `main.rs`). With no saved choice, the app opens the only server it finds, shows the
server list when it finds several, and shows first-run only when it finds none. "This computer"
follows the same rule, counting only servers on this computer, before it creates anything. Review
found that first version counted saved remote servers too; fixed. Tests
`an_existing_server_opens_before_first_run` and `this_computer_ignores_saved_remote_servers` pass
(7 store and restore tests pass). A launch with no saved choice and several servers now shows the
server list instead of first-run. The live server runs the first version of the fix (swap 2); the
remote-server correction ships with the next combined update.

Reset, approved by the owner. The `default` server made at 09:52 had no service, no server log, 0
sessions and 0 chat rows. The app was closed, its own database stopped with the product's stop
command, the `default` folder and its one installed-servers registry entry removed. The live
server was untouched.

## Not proven

- The fixed app opening the live server by hand-click: the owner has not opened it yet.
- The launch and This computer paths themselves are not tested, only the choice they call.
- Backup folder move: needs the owner to press Change folder in Settings, Backups.
