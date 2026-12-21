# F50: no rollback; start over from the original

JS-607, 2026-12-12. **Documentation only. Row 7 stays Partly; production remains NO-GO.**

The owner's 2026-12-12 ruling is that the move to Rust will never be rolled back.
If a move goes wrong, start over from the untouched original instead. This report
applies that ruling to the [F43 ledger][ledger] and [production runbook][runbook],
after reading [F44][f44] and [F46][f46]. Neither historical report is rewritten;
its observations and proof limits still describe the run it recorded.

Three whole ledger rows move from Still open to Not needed. They are dispositions,
not newly proven passes. Two mixed rows stay open with an explicit safety scope.
No runtime code, rollback code or app-map declaration changes.

## Changed ledger items

For every retired rollback-only obligation, the disposition is:
**not needed: owner ruling 2026-12-12, no rollback; start over from the untouched original instead**.

| Item                                              | Old status and requirement                                                                                                                                             | New status and boundary                                                                                                                                                                                                                                                                                                                    |
| ------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Fresh real-data reconciliation after writes       | Still open — approved real-data write/freeze/reconcile/return with controls.                                                                                           | **Not needed** — the disposition above retires this rollback journey only. Finance/Meals real-data writes and general real-data migration/start-over safety stay open separately.                                                                                                                                                          |
| Every reconciliation fault and reboot behavior    | Still open — complete F44/F46's exhaustive rollback matrix; repeat with the patched exporter, explain the rollback credential refusal and finish intermediate reboots. | **Not needed** — the disposition above retires the unused rollback workflow's remaining faults, reboots and qualification. Original integrity, fencing and refusal before fresh acceptance remain required under general migration safety.                                                                                                 |
| Owner completes held work after recovery          | Still open — supported owner workflow, saved result and failing control for jobs held in a rollback copy.                                                              | **Not needed** — the disposition above removes that rollback-only completion workflow. Uncertain external sends still require hold/refusal before a fresh attempt is accepted.                                                                                                                                                             |
| Every outbound handler through reconciliation     | Still open — completion/interruption recovery, per-handler receipt and duplicate/hold controls beyond F29's digest.                                                    | **Still open, narrowed** — rollback-only replay receives the disposition above. Keep per-handler completed-send suppression and uncertain-send hold/refusal for starting over; the no-rollback ruling does not permit repeated sends.                                                                                                      |
| Other platforms and real-data migration generally | Still open — separate approved platform and real-data rehearsals.                                                                                                      | **Still open, clarified** — explicitly retain original digest unchanged, one writer, refusal before fresh acceptance and no repeated sends on a disposable start-over attempt. General startup/keyring behavior after reboot is uncertain after F46, so keep that safety scope open. Separate platform and real-data approval still apply. |

The last two rows are conservative: the historical rollback receipts do not prove
that a fresh move can safely suppress all already-completed external effects or
hold uncertain ones. F46's unexplained credential refusal does not establish a
general startup cause or safe restart. This task neither closes those questions
nor requires another exhaustive run of the unused rollback matrix.

## Counts

The starting counts are the checked-in ledger after F45 and F48, rather than the
older totals recorded inside F44/F46. No tracked row is added or removed; no closed
row is relabelled. Existing narrower source-digest, wrong-digest refusal, duplicate,
held-job and stale-refresh controls remain closed only in their recorded scope.

| Scope                           | Before: tracked / closed / not needed / open | After: tracked / closed / not needed / open |
| ------------------------------- | -------------------------------------------- | ------------------------------------------- |
| Recovery and coverage           | 23 / 14 / 0 / 9                              | **23 / 14 / 3 / 6**                         |
| Row 7 (first four ledger areas) | 133 / 95 / 0 / 38                            | **133 / 95 / 3 / 35**                       |
| Full ledger                     | 176 / 106 / 0 / 70                           | **176 / 106 / 3 / 67**                      |
| Runtime kinds                   | 68 / 65 proven / 3 incomplete                | **Unchanged: 65 of 68 proven**              |

Windows remains 37 tracked, 11 closed, 26 open; Ben-only prerequisites remain six
open. Scheduled-read lease/retry/isolation, installed Wellness long-outage recovery,
automatic imported-digest scheduling/disposition, legacy scenarios, historical
repair, real-data writes and all other unrelated open rows stay open. Recovery
from an ordinary scheduler outage is not rollback after an accepted move.

## Changed runbook items

| Item                                                   | Old instruction/status                                                                                                  | New instruction/status                                                                                                                                                                                                                                     |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Row 7                                                  | Partly; 133 tracked, 95 closed, 38 open, with older F44/F46 rollback follow-ups still required.                         | **Partly**; 133 tracked, 95 closed, 3 not needed, 35 open. Names the retired obligations and retained safety requirements; full ledger counts agree.                                                                                                       |
| Ruling and G3/G4 decisions                             | Choose rollback after activation; keep or roll back at the final decision.                                              | Apply the dated no-rollback ruling; keep or stop and plan a fresh move from the original. Correct G4's reference to Step 7.2.                                                                                                                              |
| Failure instructions in phases 4–7                     | R2 restarts the original old app; R3 may run old-app clones after reconciliation.                                       | R2–R4 stop the failed attempt, keep old writers fenced and require an approved safe fresh move. No restart of the old app after activation, no merge back, no promise to retain Rust-only writes in a new import.                                          |
| Rollback section                                       | Commands to retire/release, freeze/verify and reconcile/accept; old app can return after acceptance.                    | **Start over from the original**. Remove operational rollback commands and the held-work completion promise. Preserve failed data for diagnosis and require original integrity, single-writer fencing and no-repeat/refusal checks before a fresh attempt. |
| R1 before activation                                   | Owner-confirmed abort can restart the old app; partial fencing has a manual restart bypass.                             | Keep the pre-acceptance abort and digest/activation refusal. An incomplete fence stops for diagnosis; no manual bypass. This is not a return after an accepted move.                                                                                       |
| Rows 1/12, free space, timing and known-gap references | Historical rollback proof treated as a current obligation; recovery topology and timing implied the old recovery route. | Retain historical measurements as historical. Keep source inventory/shape and window approval open; remove unused rollback-only requirements and state that start-over duration/safety is unproven.                                                        |
| After-window record                                    | List unused rollback cases.                                                                                             | Record failures and whether a fresh attempt was needed; retention and independent-backup prerequisites remain.                                                                                                                                             |

## Checks and limits

- `pnpm test:rust-phase8-rehearsal-unit`: **65 tests passed**, exit 0, on this worktree.
- Ledger arithmetic, unchanged tracked item identities and closed statuses, exactly
  three retired rows, the two retained mixed safety rows and runbook count agreement:
  checked from the documents and base diff.
- Local report links, new-report Prettier formatting, public-data scan and
  `git diff --check`: passed. Existing ledger/runbook table padding is retained
  outside changed cells rather than formatting unrelated rows.

No VM, server, browser or Cargo build was started. No production or live development
database, container or volume was used. Scratch scripts, command output and the
proof recipe remain outside the repository in the task's assigned scratch folder;
there is no task-owned Cargo target to retain.

**Not proven:** a safe fresh start-over execution, real-data writes or migration,
all outbound-handler no-repeat controls, general post-reboot credential behavior,
remaining platform/client/job gates, final-package qualification or a production
move. No rollback proof is added, and no production action is authorized.

[ledger]: 2026-12-12-phase8-row7-ledger-f43.md
[runbook]: ../plans/2026-12-11-rust-phase8-prod-runbook.md
[f44]: 2026-12-12-phase8-recovery-f44.md
[f46]: 2026-12-12-phase8-rollback-faults-f46.md
