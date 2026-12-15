# F99: the prod move (runbook Part 10)

JS-667, run 2026-12-15 01:15–01:57 local time. Follows the
[prod runbook](../plans/2026-12-11-rust-phase8-prod-runbook.md) from Step 0.2 through Phase 5.
Prod now runs on Rust Moss at its usual port. G4 (keep or start over) waits for Ben.
Counts, digests, pass/fail and timings only. No names, content, hostnames, addresses or keys.

## Ben's morning list

Install these modules to see your data. The data moved, but these features were built into the
old app and are not installed on the new server yet:

| Module   | Moved rows | Tables with rows | Largest tables                                                            |
| -------- | ---------: | ---------------: | ------------------------------------------------------------------------- |
| Meetings |     14,046 |               15 | 10,692 history segments, 1,581 recording chunks, 1,325 transcript batches |
| Wellness |        331 |                3 | 288 medication logs, 38 check-ins, 5 medications                          |
| Sports   |         24 |                6 | 8 follows                                                                 |
| News     |         23 |                6 | 9 preferences, 9 source verdicts                                          |

Then, in order:

1. Sign in with your usual password. Your account and its password moved; all old sessions
   were ended, so every device signs in again.
2. Update the app to main `8f40bf6` or later before signing in to Claude. This build
   (`b31f108ba`) lacks the Claude sign-in fix.
3. Sign in again to the command-line model tools. Their sign-ins were tied to the old computer.
4. Take the new server's own backup recovery words from the Backup screen, then make the first
   backup (Step 7.1).
5. Install the Linux package with `sudo apt install` on the qualified `.deb` (path in the
   coordinator's handoff). Moss runs today from a user-level copy of the same 7.0.0 package; the
   system package adds the sharing helper.
6. Turn sharing on (Step 5.2) if your phone, MacBook or companions should reach Moss.
7. Phone, MacBook and companions: sign in on each (Steps 6.3–6.5).
8. Notes folder: Moss now reads a copy of your notes taken at export. The live notes folder and
   the Moss copy drift apart until you decide whether to point Moss back at the live folder.
9. Media apps were paused from 01:16:13 to 01:56:21 so the move could fence the old data, then
   put back. The one that was stopped before stays stopped.
10. G4: keep, or start over from the untouched original.

## Rulings that applied

- Ben, 2026-12-14 ~23:00: "you don't need to stop for me because I don't prod's just me. I'm
  the only one using it, so just go ahead and flip the switch." ... "we don't need to back
  anything up really ... So let's just flip the switch and get the new MOS running so I can use
  it again, because I haven't been using the Docker version."
- Step 0.4 (off-box backup): **waived** by Ben under that ruling. The untouched original stays
  the fallback.
- G1, G2 and G3 were answered by the coordinator once all checks passed. G3 carried one flag,
  ruled harmless (below). G4 waits for Ben.

## Build

| Item          | Value                                                              |
| ------------- | ------------------------------------------------------------------ |
| Commit        | `b31f108bae30ad6cc4ee4c6bc2b5bea14839dd12`                         |
| Package       | `moss-launcher_7.0.0_amd64.deb`                                    |
| SHA-256       | `e7c8f0938ad32c99ad55025d92753e78fc09efd0b24e802ebe765485f03dcb2f` |
| Modules       | 20 of 20 match their source and the copies embedded in the server  |
| Install files | 2,068 manifest files match                                         |

## Before the window

- Read-only measure of the old data: database, vault, modules and both sign-in folders match
  the part 7 reference in files, bytes and digest. Notes differ (5,427 files against 5,161):
  live notes drift, accepted by the coordinator.
- Inventory (Step 0.3): 249 tables, 2,209,921 rows, 0 differing tables, 15 roles equal,
  1 account. The first run stopped on unclassified items. Coordinator classification rules
  cleared the module, Job Search table and module queue items. The 3 folder roots the inventory
  cannot measure with the app stopped were measured separately, read-only, and matched. None
  stayed unexplained.
- Old project: only its database container ran, for the export. No app or worker started.

## Findings from the dry runs

Five dry runs on a throwaway copy of the stack found four problems. Each was fixed in the
private runner before prod, and dry run 5 passed end to end.

| Finding                                                                                      | Fix                                                                                        |
| -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| The one-writer check refused: 8 media containers mount parent folders of the data read-write | Pause them for the move (restart policy off, stop), restore after activation or on failure |
| The notes sync units would fail the same check                                               | Disable them just before export, re-enable after activation or on failure                  |
| The moved database was started inside the runner's own unit and died with it                 | Stop it after activation, so the server's service starts and owns it                       |
| The runner crashed after G3 on a closed input pipe                                           | Fixed in the runner                                                                        |

The coordinator approved the pause. The media containers were changed only with
`docker update --restart` and `docker stop`/`start`: no removal, no compose down, no mount or
config change. Their state and policies were written to a restore file before any change.

## The move

| Step                    | Result                                                                                                     |
| ----------------------- | ---------------------------------------------------------------------------------------------------------- |
| Pause media apps        | 8 recorded, 7 running; all stopped with restart policy off                                                 |
| Notes units off         | 2 of 2 disabled and stopped                                                                                |
| 1.3 Source digest       | 248 tables, 2,187,845 rows (partitions excluded), 2 path-rewrite parts; roots 100 / 1,812 / 5,440 files    |
| 1.1 Export              | 3,153,215,874 bytes; receipt written; every writer stopped with restart off                                |
| 1.2 Fence check         | Pass; original digest matches the receipt                                                                  |
| 2.2 Check export        | Pass                                                                                                       |
| 2.3 Move                | Pass                                                                                                       |
| 3.1 Reconciliation (G2) | See below                                                                                                  |
| 4.1 Activate (G3)       | "This Moss is active"                                                                                      |
| Restore                 | Notes units enabled and active; media apps back, 7 running, 1 stopped as before; policies match the record |
| Server start            | Server service owns the database; https answers                                                            |
| 4.2 Module readiness    | Module host running, warm-up passed, 0 "waiting for owner setup" lines                                     |
| 4.3 Moved digest        | See below                                                                                                  |
| 5.1 Address takeover    | Port held by the new server; https 303 to sign-in; plain http 308; page worker 200 `text/javascript`       |
| Old app                 | 0 old containers running                                                                                   |

### G2 reconciliation

| Check           | Result                                                                                                  |
| --------------- | ------------------------------------------------------------------------------------------------------- |
| Accounts        | 1 of 1 moved; 1 password sign-in carried; 0 need recovery                                               |
| Sessions        | 88 ended                                                                                                |
| Tables          | 249 source, 250 moved, 245 identical                                                                    |
| Explained       | Job partitions counted apart; 2 import-only tables; sessions, 1 import notice, 2 declared path rewrites |
| Files           | 7,352 copied, 7,352 hashed, 0 name collisions, 0 unportable names                                       |
| Credentials     | 27 opened; 1 unportable kind (command-line sign-ins)                                                    |
| Modules         | Finance and Meals active; Food, Job Search and one test module kept inactive                            |
| Pending jobs    | 22,076: 4 ready, 2,530 suppressed, 19,542 history; 0 need reconciling                                   |
| Schedules       | 22: 9 ready, 13 history                                                                                 |
| Workers started | No                                                                                                      |

### G3 flag

A watchdog timer restarted a separate notes sync service 39 seconds after the runner stopped it.
The unit stayed disabled. It syncs a different folder from the one Moss reads its notes from
(checked by path comparison), and in that time it only uploaded 22 new files and downloaded none.
The notes connector, which feeds Moss's folder, stayed off. The fence check passed with it
running. The coordinator ruled the flag harmless and left the watchdog alone.

### 4.3 Moved digest

| Check           | Result                                                                               |
| --------------- | ------------------------------------------------------------------------------------ |
| Tables          | 248 compared, 244 identical                                                          |
| Declared change | Sessions 88 → 0; notifications 203 → 204; Rust migrations 333 → 339                  |
| First start     | Module migrations 84 → 88: 4 new Finance migrations applied by the server            |
| Path rewrite    | 1 table, only the declared rows changed                                              |
| Missing / extra | 0 / 0                                                                                |
| Folder roots    | Modules 100 = 100, notes 5,440 = 5,440, vault 1,812 = 1,812 files; all digests match |

The first start also logged that digest schedules were retried and that one heartbeat save
failed and then succeeded. Neither repeated.

### Modules after the move

Old prod had 5 registry modules installed: Finance, Food, Job Search, Meals and one test module.
Every other feature was built into the old app. The new server has 16 of the 20 Rust modules
installed: Backtrack, Briefings, Calendar, Commitments, Connectors, Email, Finance, Goals, Meals,
Memory, Notes, People, Scratchpad, Tasks, Weather and Web. Meetings, Wellness, Sports and News
are not installed, though their data moved (top of the morning list). Row counts come from the
source digest, mapped to each module by the tables its declared migrations create.

## Timings

Seconds, host wall time.

| Step                        |   Prod |
| --------------------------- | -----: |
| Pause media apps            |     33 |
| T-source-digest (1.3)       |  252.1 |
| T-export (1.1)              |  407.9 |
| Fence check (1.2)           |    2.0 |
| T-screen-check (2.2)        |   47.9 |
| T-screen-move (2.3)         | 1522.2 |
| Reconciliation report (3.1) |    1.5 |
| T-activate (4.1)            |   23.6 |
| Import total                | 1595.6 |
| Moved server start          |    4.2 |
| T-modules-ready (4.2)       |     70 |
| T-moved-digest (4.3)        |  185.7 |

- Fence to modules ready: 01:15:40 to 01:57:34 (module warm-up done, server log), 2,514 seconds (42 minutes), including about
  2 minutes of waiting at G2 and G3.
- The source digest ran inside the fence, before export, so it held the window for 252 seconds.
- The move took 1,522 seconds against run 5's 792; the data and host load differed.
- Media apps paused 01:16:13 to 01:56:21 (2,408 seconds). Notes units off 01:16:16 to 01:56:17.
- Free space on the system disk fell by 9.2 GB (8.6 GiB).

## Not done

- Phase 6 and 7 (reads, reboot, chat, Ben's sign-in, phone, MacBook, companions, first backup)
  and G4. They are Ben's morning steps.
- Sharing. It stays off until Ben turns it on.
- The system package is not installed; Moss runs from a user-level copy of the same package.
- No signed-in read through the screens: Ben signs in himself.
