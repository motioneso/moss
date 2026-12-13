# Rust phase 8 F8: the three Linux chat job rows

All three rows failed in the test harness, not in the Rust app. The old app behaves the same way in each case, so parity holds. The fixes change only the harness, each with a host test that fails without it. After the fixes, all three rows pass on a fresh Ubuntu 24.04 VM, and the reminder row's no-subscription control still fails as it should.

| Row                     | Cause                                                                                                                                                                                                   | Product or harness | Fix                                                                                                                                                                                                             |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `chat.heartbeat-beat`   | A fresh owner with no settings row counts as due, so the real sweep queued its own check-in and the counts read 2 instead of 1. The old app treats a missing settings row the same way.                 | Harness            | Drop the sweep schedule, wait until no sweep or beat is queued, then judge counts against the owner's counts at that point. Fail loudly if the queue never drains.                                              |
| `chat.voice-request`    | Earlier rows left a newer chat in the drawer. The app only answers a voice request in Main when the drawer shows Main, so it deferred and the job still reported done. The old app defers the same way. | Harness            | Stamp Main as the newest drawer chat before planting the request, using the app's own rule (never older than the newest chat). The failure message now names the request state and which chat the drawer shows. |
| `chat.deliver-reminder` | The database sets the due time to insert time plus the delay, and ignores a planted one. The harness used a 60 second delay and queued the job at once, so the app correctly refused it as not yet due. | Harness            | Plant a 1 second delay and wait until the database says the reminder is due before queuing the job.                                                                                                             |

## Before and after (Ubuntu 24.04, one instance)

| Row                                             | Before (old harness)                                   | After (new harness)                    |
| ----------------------------------------------- | ------------------------------------------------------ | -------------------------------------- |
| `chat.heartbeat-beat`                           | fail: 2 check-ins, 2 notification jobs, wanted 1 and 1 | pass                                   |
| `chat.voice-request`                            | fail: reply and replied state 0, wanted 1              | pass                                   |
| `chat.deliver-reminder`                         | fail                                                   | pass                                   |
| Reminder control (`--negative no-subscription`) | not run                                                | fails as it must (0 delivery receipts) |

The "before" runs used the harness from the commit before the fix, on the same instance and package as the "after" runs (the F6 debug package, product commit `103ba5091`).

## Host tests

`rust-spike/cutover/parity/test_f8_chat_rows.py` has six tests. Reverting the four harness files makes them fail (four missing functions and one early queue). With the fix, the parity suites pass (158 tests).

## Not proven

- Fedora was not run.
- Other rows differ between the two runs on the reused instance (`chat.extract-facts`, `integrations.classifier-prepare`, `notifications.push.deliver`). They come from running the whole set twice on one instance (leftover rows and receipts from the first run) and are outside this task. `goals-memory-sync` and `notes.sync` fail in both runs and are unchanged.
- The heartbeat and voice causes are confirmed by the before and after pair and by reading both apps, not by a single receipt that names the competing check-in.
