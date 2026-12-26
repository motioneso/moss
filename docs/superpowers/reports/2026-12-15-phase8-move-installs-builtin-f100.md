# Phase 8 F100: the move turns on features built into the old app

## Result

A move now installs a built-in old feature on first start when the moved data has rows for it.
Meetings, News, Sports and Wellness are covered. Food, Job Search and the redos probe stay off.

## Rule

Install a built-in optional module when any of its old tables has more than 0 rows in the
archive. Zero rows means not turned on. The tables per module are in
`rust-spike/backup/data/phase8-classification.json` under `builtInOptional`. They are each
module's owned tables that also existed in the old app (`coreTables`). Tables added only in the
Rust port (for example medication reminders) do not count.

The import report gains `modulesTurnedOn`. Those ids are added to `modulesActive`, which the
import writes to the moved-modules file. First start installs them through the existing
optional-module install path, with no SQL shortcut.

## Module comparison (20 Rust modules)

| Group                         | Modules                                                                                                                       | Behaviour                               |
| ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| Always installed (required)   | backtrack, briefings, calendar, commitments, connectors, email, goals, memory, notes, people, scratchpad, tasks, weather, web | Nothing to do                           |
| Old install list              | finance, meals                                                                                                                | Already carried by the old install list |
| Built in, optional (this fix) | meetings, news, sports, wellness                                                                                              | Installed when data moved               |
| Kept inactive on purpose      | food, job-search, redos-probe, workshop                                                                                       | Unchanged                               |

Meetings needs calendar, memory, notes, people and tasks, all always installed.

## What the user sees

The import check screen and the result screen show a "Will turn on at first start" line. The
wording is "will", because the install happens at first start. The app map and runbook (Steps
3.1 and 4.2) say the same.

## Proof

| Test                                                                                                                                                             | Result                                                                                           |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| New unit test: four built-in modules with data, one with zero rows                                                                                               | Failed before the fix (active list was only `["tasks"]`), passes now                             |
| Unit test: a module already installed is not listed twice                                                                                                        | Passes                                                                                           |
| Unit test: the table lists match the module manifests                                                                                                            | Passes                                                                                           |
| Rust gate: tests for the backup crate (68 pass), clippy with warnings denied, rehearsal Python tests (98 pass)                                                   | Green                                                                                            |
| Synthetic move: real old-app Docker stack, one synthetic row each in Meetings, Wellness, Sports and News, real export, real import code over its HTTPS endpoints | Report lists exactly the four as turned on, all four active, moved-modules file carries all four |

All data was synthetic. The live server and the production copy were not touched.

## Not proven

- A real first start on a rebuilt server installing the four modules and a member reading them.
  The install step reuses the optional-module path that F96 proved for Wellness.
- A zero-row control on a real archive. The unit test covers it.
- The live move. Ben installs the four on the live server himself.
