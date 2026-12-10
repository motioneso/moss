# F3: fifteen model-fixture job checks on Linux

Date: 2026-12-10. Task JS-552. Scope: section 1 of the
[kill-gate gaps report](2026-12-10-phase8-kill-gate-parity-gaps.md), follow-up F3.

Fifteen checks are registered. On one fresh Ubuntu 24.04 VM, fourteen jobs produce their
expected saved results and all fourteen controls detect removal. Commitment extraction
completes without a candidate: Notes does not export the text API it requests. F3 is
**partially complete**, with that product gap and its live negative control still open.

## Results

| Positive runs | Pass | Fail | Incomplete |
| --- | --- | --- | --- |
| Fifteen F3 rows | 14 | 1 | 0 |
| Negative controls | 0 | 14 expected failures | 1 |

Every negative first requires a passing baseline, removes its saved effect, and repeats
the identical read and judge. The fourteen expected failures contain `effect removed;`.
The extraction control is incomplete because its baseline never produced an effect.
These are checker sensitivity controls; no handler was removed or rebuilt.

| Job (prefix `job:`) | Saved effect checked | Positive | Control |
| --- | --- | --- | --- |
| backtrack:backtrack.index | This segment's screen passage and non-null vector | pass | expected fail |
| briefings:briefings-run | This definition's successful scheduled briefing | pass | expected fail |
| briefings:briefings-run-now | This definition's successful manual briefing | pass | expected fail |
| commitments:commitments-email-judgement | This cached thread's owed candidate and item judgement | pass | expected fail |
| commitments:commitments-extraction | A newly created Notes promise candidate | **fail: completed, zero candidates** | **incomplete: no effect to remove** |
| host:chat.voice-request | This request's replied state and reserved assistant reply | pass | expected fail |
| host:integrations.classifier-sort | This connection's saved tool risk | pass | expected fail |
| meals:meals-log-estimate | This entry's estimated oatmeal item and calories | pass | expected fail |
| meals:meals-meal-job | This meal's quick replacement recipe | pass | expected fail |
| meals:meals-plan-day | This plan's ready day and saved recipe | pass | expected fail |
| meetings:meetings.recording-memory | This recording's applied receipt and active idea fact | pass | expected fail |
| meetings:meetings.stop-summary | This meeting's automatic summary artifact | pass | expected fail |
| memory:memory.reembed-step | Completed re-embed with a non-null vector under the new model | pass | expected fail |
| memory:memory.vault-ingest-nudge | This private note's passage and non-null vector | pass | expected fail |
| memory:memory.vault-ingest-sweep | This private note's passage and non-null vector | pass | expected fail |

## Coordinator bug list

1. **Notes / Commitments provider gap.** `modules/commitments/src/extract.rs:115` calls
   Notes's `listCommitmentText`. `modules/notes/src/guest.rs:9` enumerates its public APIs
   without that operation. Extraction treats the unavailable provider as a warning and
   completes successfully (`extract.rs:141`), leaving no candidate. The live row fails on
   zero saved candidates, rather than accepting a completed no-op. No product fix here.

## Build and method

The VM was created from a clean Ubuntu cloud image, installed through the existing guest
setup, signed up a synthetic owner, and installed first-party prerequisites through the
catalog's review/execute routes. All debugging and reruns used that same disposable VM.
No production or live development database was used. The VM was shut down after proof.

The existing rehearsal release package was built at
`ad0ba8c229729e61823f1860674af260121df3b5`. Task base:
`d9ec7b4a2c8c4856df456632f7e368c12e63c28b`. The complete tracked diff between those
commits contains only documentation and parity harness files, so the packaged product
sources match this branch. This is reuse of a named build, not a new package build.

Package SHA-256:
`9b0c0167100a204aed9fdc7c9b5c66e1f51d148761fe8364ad345d6f553a6e22`.

The real handlers used the local model fixture over a reverse tunnel. Backtrack, vault
nudge and email judgement use planted internal handoffs; the rest use product routes or
the scheduler. Fixture queue envelopes carry the installed manifest hash. Voice uses the
existing ACP stand-in agent, its credential-free fixture subscription, and a Settings
save that updates the real runner. This does not prove external AI credentials.

Initial harness failures were corrected and rerun: no earlier job envelope on a fresh
install, a repeated integration name, the instance's `modules/private-notes` root,
missing runner account configuration, and a message control that violated the nonempty
body constraint. Vectors are explicitly checked for non-null values. Re-embed waits for
the continuation chain to finish. The final batch uses all fifteen checks together.

The separate fixture CLI also failed under isolated Python because its new sibling import
was not on the path. The path setup fixes the same command; its regression test and the
existing loopback fixture suite pass.

## Local checks

From `~/Jarv1s/rust-spike/cutover/parity`:

```text
python3 -m unittest test_parity test_guest_mac test_guest_windows test_guest_windows_jobs test_model_jobs
Ran 179 tests
OK
```

- Existing fixture loopback suite: 10 tests, OK.
- Job dispositions: zero problems; all negative controls detected.
- Job schedules: 25 schedules, 22 compared, 3 already without Rust schedules; zero problems;
  all negative controls detected.
- Registration tested in all six import orders. Every F3 row has passing, missing-effect,
  and removal-control unit cases; a failed baseline cannot count as a valid control.
- `git diff --check` passes. No JavaScript, TypeScript or Rust product changes.

## Rulings and not proven

Ben's 2026-12-10 rulings remain in force: push and recording-notice proof belongs on a
debug build of the same commit; `people:sync-person-memory` is accepted as not provable.
No such row was changed or counted. Recording summary fixtures can incidentally enqueue
notice work; this report asserts only their summary and memory effects.

Not done / not proven:

- A passing live Notes extraction and its removal control, pending the provider gap.
- Windows execution of these fifteen checks; that remains with the Windows run.
- Fedora, a complete kill-gate rerun, push delivery, recording notices, or people sync.
- Native external model credentials or real mail transport; only synthetic fixture data.
- A new package compilation at the harness commit. No cargo build was needed.
