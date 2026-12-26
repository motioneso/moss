# Phase 8: module adoption repair

Task JS-548. **Partial: synthetic adoption and recovery are repaired; the complete moved-server rehearsal remains unproven.** This report supplements the run-2 report, whose failed startup result still stands.

## Cause and scope

A fresh private copy of the part-7 source database has 187 application tables owned by `jarvis_migration_owner`, 24 by `jarvis_mod_finance_install`, 20 by `jarvis_mod_meals_install`, seven by `jarvis_mod_job_search_install`, and three by `jarvis_mod_food_install`. These are schema metadata counts, not row contents. The old external-module broker creates these restricted per-module install roles. Rust's adoption and snapshot recovery accepted the shared migration owner but rejected these old install owners.

The synthetic reproduction fails before the patch with `A declared table belongs to a different owner`. This is a host validation failure, **not a Postgres SQL error**. The generic install failure shown to people also covers such validation failures. This identifies a real defect with the copied ownership layout; it does not establish the first failing statement in run 2. No first imported-copy SQL statement or Postgres error has yet been captured.

The repair accepts old install owners only for the module/table pairs in the compiled frozen inventory. It preserves their ownership and existing policies. Pending frozen external-module SQL runs as the corresponding restricted old install owner when that role exists; new installations retain the shared migration owner. Adoption rejects roles with superuser or RLS-bypass privileges. Recovery uses the same inventory-bound ownership rule.

## Startup delay

Snapshot creation used `CREATE TABLE ... (LIKE ... INCLUDING ALL)` and then `INSERT ... SELECT`. That builds every index on each shadow table and maintains it while copying the data. Recovery already records and rebuilds index definitions separately. Shadow copies now use `INCLUDING ALL EXCLUDING INDEXES`.

A transactional comparison on the fresh source copy, using the same `app.memory_chunks` rows:

| Measurement                 |        Result |
| --------------------------- | ------------: |
| Rows copied                 |       226,115 |
| Heap bytes                  | 1,456,619,520 |
| Index bytes                 |   916,946,944 |
| Indexed INSERT              |     970.781 s |
| Index-free INSERT           |      19.497 s |
| Improvement for this INSERT |    49.8 times |

Both transactions rolled back. The source has 226,115 rows; run 2's moved table had 224,994, so this is not the exact run-2 input. Other builds ran on the box. This proves a large avoidable snapshot cost in our code, not that all 766.6 seconds in run 2 had this cause. A complete first-start duration and a production downtime estimate remain unavailable.

## Checks

The database test constructs synthetic Finance rows with the copied table owner and the frozen table shape. Before the repair: five existing tests pass, this new test fails at owner validation. After the initial repair: all six pass, including recovery from deliberately invalid SQL `CREATE INDEX finance_failure_bad ON app.finance_failure (missing_column)` with Postgres `42703`. Recovery preserves the original owner, row, forced RLS, policy and index, removes the failed schema change, and shadow tables have zero indexes.

Independent review caught missing coverage for a pending frozen migration. The test now also creates `finance_accounts` and replays the frozen `institution_name` ALTER as the old install role before injecting the failure. Final validation results are recorded below when complete.

The app-map integrity suite passed 23 tests. The changed app-map declaration passed ESLint and Prettier. Only changed Rust files are formatted with Rust 1.95.0.

## Not proven

- First failing statement and Postgres error on a fresh import.
- Complete first-start timing after the repair.
- Module mounts, navigation, one successful read per module, and chat reaching a tool on the moved server.
- Full cutover/export/import integration and the remaining phase-8 rehearsal requirements.

The next rehearsal must repeat the actual import and these checks before accepting module readiness or sizing downtime. This code repair alone does not turn run 2 green.
