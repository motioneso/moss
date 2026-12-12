# F33 — Wellness medication reminders

JS-591 activates the approved reminder seam after Ben's “build it” ruling and approval of a generic owner notification. The old TypeScript queue was deferred, not a working sender; see the [port note](../specs/2026-12-12-rust-wellness-medication-reminders-port.md).

## Behavior

An active, opted-in medication arms its next scheduled dose. A due, pending dose creates one owner notification through `notify.post`, with generic text and a link to Wellness. Disabled, inactive, changed, taken, skipped, future and previously handled slots do not notify. Exports keep their own handler. The manifest's medication feature now describes this behavior; no screen or setting was added.

Queue parameters contain only the medication ID. The host supplies actor and idempotency metadata. An owner-only SQL table stores pending and handled slots, so notification and watermark writes commit together. KV does not share that SQL transaction. A per-medication daily maintenance fire arms sparse schedules beyond the nearby-day lookahead.

## Host checks from this work

- Before implementation, five new reminder tests failed with `Export id missing`; the existing export case passed.
- The restored native suite passed all 58 tests, including nine reminder cases. Four deliberate wrong-code controls each failed their assertion: export dispatch, early delivery, handled-slot suppression and generic notification text.
- `scripts/run-gate.sh start --gate test:rust-wellness --no-sweep`, with isolated scratch targets and the required cargo/memory guard, finished with `FINAL rc=0`: 58 native, seven package and nine real installed tests. All five existing privacy controls failed with their protection removed, and restored assertions passed.
- The installed reminder test proves future and foreign-owner fires do not post; a trigger fault after `notify.post` rolls back the notification and watermark; retry posts once; repeat preserves its read state; job parameters contain only the medication ID; disabling reminders and deleting account data remove the actual schedule. The first run exposed a test-fixture role mistake; the corrected test selects the new table with Wellness's restricted runtime role, as the real host does.
- All 23 app-map integrity tests passed. All 298 parity Python tests passed; the job-disposition checker and its controls passed. Changed JSON and the port note passed Prettier; `git diff --check` passed.

## Review follow-up

The first fresh Claude review found a major lifecycle bug: the host's schedule lookup returns no ID, so the initial cancellation did nothing. The corrected implementation saves the ID returned by schedule creation, removes it on disable/delete, and locks and rereads medications before reminder state. With the real host response shape, both schedule-cleanup and stale-row tests failed before the fix and passed after; the installed test checks the actual schedule table.

Two advisory findings remain below the major threshold: the formatter repadded the runbook table without changing its other cells; listing medications surfaces a scheduling failure so unsuccessful reminder arming is visible and can be retried. Neither changes the approved notification content or access rules.

## Moved synthetic instance

One sealed 5 GiB guest ran from a task-owned copy of the F14 server disk. The original disk was never booted or written. The copied guest used its existing moved instance and account; no fresh replacement database was created. An ephemeral signed test registry installed this Wellness package through the normal review/execute API. Only the disposable copy's public first-party publisher pin was changed for this fixture; private signing keys stayed in memory.

The test creates an opted-in medication through its real API. It moves that synthetic pending instant to today's actual scheduled minute and releases only that medication's delayed job. The exact released job must complete, and SQL then requires exactly one generic notification for the medication's owner plus the matching handled-slot watermark.

```text
PASS installed changed Wellness package on the moved synthetic instance through review/execute
{"case": "due medication reminder", "result": "pass", "judge": {"completed": true, "resultPresent": true}}
{"case": "wrong-result control", "result": "fail", "judge": {"completed": true, "resultPresent": false}}
PASS completed worker required a real generic owner notification; deleting that saved result made the same judge fail
PASS final moved-guest external TCP and DNS seal
```

The control deletes the real saved notification after the worker completes, then runs the same result judge. It does not fake a successful worker or a response. The handler posts locally to Moss's notification feed; it does not send outward, so no peer receipt or push delivery is claimed. External TCP and DNS probes failed before and after the run.

Built component SHA-256: `aa522fe6b91309f262c336395b4a8f4a494b049381198ac2c2054cf805d88350`. Signed fixture package digest: `1530c5c7e4bda0f52c02c4f2e758ab52b6174d642b69cf6ed5c99ed7279198df`. Scripts, logs and recipe proof stay in task scratch and are excluded from commits.

## Not proven

- Browser rendering of the notification and the medication form; the command proof verifies the installed worker and saved notification, not a screenshot.
- Mobile or browser push, which this handler does not invoke.
- Recovery after a long server outage or changes to real user data.
