# Phase 8 production update F147 (JS-715)

Counts and pass/fail only. No content, names or addresses.

## Updates

| Step                                | Build     | Result                                                                      |
| ----------------------------------- | --------- | --------------------------------------------------------------------------- |
| 1. Program swap                     | 9ea209c24 | Pass. About 4 s down. Modules unchanged (module refresh did not exist yet). |
| 2. Program swap with module refresh | 8feb8f7c5 | Pass. About 3 s down, answers after 2 s, 0 restarts.                        |

Running chat jobs before each swap: 0 (checked twice each).

## Second update results

| Check                                                             | Result                                                                                                                                                        |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Briefings version                                                 | 0.1.3 to 0.1.5, installed digest equals the bundled package: pass                                                                                             |
| Email version                                                     | 0.5.3 to 0.5.4, digest equals bundled: pass                                                                                                                   |
| Connectors version                                                | 0.7.4 to 0.7.5, digest equals bundled: pass                                                                                                                   |
| Other modules (13)                                                | unchanged: pass                                                                                                                                               |
| New module migration (Gmail app password option)                  | applied, 1 row added to each migration table: pass                                                                                                            |
| Tables                                                            | 376 to 385; the 9 new tables are upgrade rollback snapshots                                                                                                   |
| Existing tables                                                   | 369 identical; 3 count changes are the expected migration rows and the new Gmail option; 4 same-count changes are live background work and the module catalog |
| Briefing, connector account, email message and AI provider tables | identical: pass                                                                                                                                               |
| Vault, notes, module folders                                      | file counts and digests equal: pass                                                                                                                           |
| `module_worker_pass_failed` after 19:00                           | 0 new: pass                                                                                                                                                   |
| Errors or warnings since restart                                  | 0: pass                                                                                                                                                       |
| Server answers                                                    | 303: pass                                                                                                                                                     |
| Desktop app connection to the server                              | present after restart: pass                                                                                                                                   |

## Not proven

- A briefing with email run end to end without `fuel_exhausted`. Starting one needs the owner's sign-in, and I never sign in as the owner. The 07:00 run is the check.
- Claude chat turn, and the owner's People, Devices, Updates, Activity, Server log and What's new screens, for the same reason. The AI provider tables are identical, which shows the saved sign-in is untouched.
- Email on arrival (JS-713) and the Gmail app password with IMAP watching (JS-714) with a real account. Only the modules, their versions and the migration are proven loaded.

## Rollback

The program backup (2236 entries) is registered with backup-made. Module upgrades keep a rollback snapshot of each module's tables.
