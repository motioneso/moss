# Phase 8 F9: Linux mail, backup, Notes and firewall rows

Three of the five items were test-harness faults, one was a real installer gap, and one could not be reproduced. The old app behaves the same way in every harness case, so no expectation was loosened.

## Results

| Row                             | Cause                                                                                                                                                                           | Fix                                                                                                                                                               | Before                                                                                  | After                                |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- | ------------------------------------ |
| `email-refresh-imap`            | Harness. One mail account exists per provider, so a later run reuses it. The sync that connecting queued then fetched the planted mail first, so the refresh counted 0.         | The row waits for that sync to finish before planting mail. The failure text now reports count, marker, refresh status and account separately.                    | Fail on Ubuntu release (0 messages counted, marker not read back)                       | Pass                                 |
| `proactive-scan-source`         | Harness. Each run planted a task and never removed it. Later runs found older tasks and the card went to one of them, so the new task got no card.                              | The scenario clears earlier scan-proof tasks first.                                                                                                               | Fail, 0 cards for the tasks source, with old and new harness alike on a reused instance | Pass                                 |
| `notes.sync`                    | Harness. An earlier row leaves an embedding model set, so the "no model" stage did not run without one.                                                                         | The row clears the embedding setting before linking the notes folder.                                                                                             | Not reproduced on the rerun VM (passed both times)                                      | Pass                                 |
| `backup-create`                 | Not reproduced. On a fresh Ubuntu release install of the unfixed package the row passes. The F6 failure was HTTP 422 `app_backup_failed`, and its server log line was not kept. | Backup capture now skips a file that disappears while the backup runs and records it in the manifest's `skipped` list. Verify and restore already read that list. | Pass on fresh install                                                                   | Not rerun. No new package was built. |
| Firewall, installed but stopped | Real product gap. `firewall-cmd` exits 252 when firewalld is installed but not running, and the installer treated that as fatal.                                                | The installer finishes setup, prints a warning and writes no rule. Restore does the same.                                                                         | Fedora 45: `RuntimeError: Installer command failed: firewall-cmd (252)`, exit 1         | Fedora 45: warning, exit 0           |

Receipts are in the F9 scratch folder under `receipts/` and `run/`.

## Host tests

Each fix has a test that fails without it.

| Test                                                   | Without fix                      | With fix |
| ------------------------------------------------------ | -------------------------------- | -------- |
| Notes row clears the embedding setting first           | fails                            | passes   |
| Mail row waits out the reused account's sync (3 tests) | 4 errors                         | passes   |
| Proactive scenario clears old scan-proof tasks         | fails                            | passes   |
| Stopped firewalld, 3 installer tests                   | 1 failure, 2 errors              | passes   |
| Backup skips a vanished file                           | fails (`gone.tmp: No such file`) | passes   |

## Not proven

- The backup cause is a guess. The vanished-file race fits the symptom, but the original log line is gone and the row passed on a fresh install. The fix is defensive.
- No release package was rebuilt, so the backup fix has not run in a VM.
- The Notes row passed on the rerun VM before the fix, so the fix was not seen turning a fail into a pass. The old Ubuntu `ingested=0/skipped=1` result is unexplained.
- The stopped-firewalld fix writes no rule, so phones cannot reach the server until setup is repeated with firewalld running. Writing the rule while the daemon is stopped would need an offline method and is not done. Removal while the daemon is stopped is also not covered.
- The runs used the F6 packages on reused VMs. Fedora was used only for the firewall item.
