# F63: calendar, push and first-start diagnostics

JS-620, 2026-12-12. This is diagnostic evidence on a disposable synthetic moved
installation, not permission to move production. The original calendar and push
inner causes are not established. No product code or app-map declaration changed.

## F27 calendar reservation timeout exact cause

The retained F27A `guest_run.py` raises `briefing reserved no plan` when its
240-second poll cannot read `source_metadata.dayPlanAuto.operationId`. That is
an observation deadline in the rehearsal, not proof that a reservation call
itself timed out. F27's original guest disk and the retry's briefing/queue state
are unavailable. F54's successful fresh triggers do not reconstruct them.

F63 used the installed release server, the retained F27/F54 local peers and the
same real manual morning-briefing helper. It enabled planning and automatic
writeback, planted source events at the provider and let the application create
plans and reservations. It planted no briefing result, plan or reservation.

- One baseline trigger saved a succeeded briefing and a reservation in **4.653
  seconds**, measured from before the helper's provider/sync/definition setup.
- Three further fresh triggers on the same account accumulated source events
  and existing plans. The first reserved; the next two each exhausted **four
  handler attempts**, with no saved briefing or reservation. The **256.090-second**
  observation expired. Nine model receipts cover these attempts. This is a
  repeat-trigger/accumulated-state experiment, not an isolated concurrency or
  CPU-load benchmark; the module worker processes jobs serially.
- A separate model peer delayed each response by **260 seconds**. Its four
  delayed-request receipts identify the injected condition; the job exhausted
  four handler attempts, saved no briefing and reserved nothing by the
  **246.464-second** observation. This reproduces the poll symptom with a known
  artificial delay, not the old cause. The host call budget and six-minute
  briefing deadline are distinct from the rehearsal's 240-second poll.

The code explains why the poll cannot classify the cause. In
`modules/briefings/src/run_job.rs`, composition, the deadline check and automatic
planning precede persistence; an error leaves no briefing row.
`modules/briefings/src/auto_plan.rs` records only a reservation with an operation
ID. Planning off, empty signals, suggestion-only work and a lost revision race
can also legitimately produce no operation. `modules/calendar/src/auto_plan.rs`
handles those cases separately from errors. Finally, the module worker reports
a fixed failure event, and `Queue::finish` stores the generic `handler` code.
Neither is the original inner error. F63 inspected these error paths, the
retained F27 retry traceback, and the fresh run/queue state and model receipts.
It did not retain the fresh calendar worker journal or an inner-error trace
before deleting the disposable guest; that limits the fresh failure diagnosis.

**Disposition: keep this diagnostic open.** F63 reproduced the missing-reservation
symptom under accumulated fixture state, but has not identified its inner cause
or connected it to the historical retry. No runtime bug fix or failing-then-fixed
product regression is claimed. Recommend investigating the repeat-trigger failure
before accepting this diagnostic as non-blocking; the owner decides move readiness.

## F27 historical push inner handler error

A bounded scan of **247 retained text evidence files** in the F27A, F27B, F31,
F32 and F54 scratch folders found F27B's two `run ended failed (handler)` results
and copies in its review/proof material. The key-opening evidence belongs to
F31's later host experiment. No original inner-error record was recovered.
The search covered log/JSON/text/Markdown files up to 8 MB, excluding copied
source, dependency and build trees; it was not an exhaustive disk recovery.

`rust-spike/host-jobs/src/sender.rs` distinguishes unavailable setup, an unreadable
signing key and client construction errors. Per-device TLS/network errors become
`Outcome::Temporary`; malformed subscriptions and refusal have other outcomes.
`push_jobs.rs` maps sender-level failures to `Error::Unavailable` and also returns
that error for temporary sends or lost delivery claims. Database and payload
errors are additional possibilities. `rust-spike/platform/jobs/src/lib.rs`
reduces unsuccessful handler results to `failure_code = 'handler'`. Thus neither
F31's private-CA incompatibility nor its separate key-ID control identifies
F27's historical inner error.

F63 also repeated both real host queue kinds on the moved fixture, using F31's
same-source debug server and its local push-peer override. This is scoped debug
stand-in evidence, not qualification of the unchanged release's public push path.

| Controlled condition                    | Deliver job                    | Summary job | Peer receipts / delivery key         |
| --------------------------------------- | ------------------------------ | ----------- | ------------------------------------ |
| Unknown signing-key envelope ID         | `failed`, attempt 1, `handler` | Same        | 0; neither key saved                 |
| Matching envelope ID and accepting peer | `completed`, attempt 1         | Same        | 1 then 2 cumulative; both keys saved |
| Matching envelope ID, peer stopped      | `failed`, attempt 1, `handler` | Same        | 0; neither key saved                 |

The test route returned **503, “The push signing key could not be opened”** in
all three conditions, even when the worker delivered successfully. The route and
worker did not share a valid positive key configuration in this fixture; that
route result is not a diagnosis of the stopped-peer jobs. The positive worker
receipts and delivery keys distinguish worker failure controls. Each created
failed job was removed after its first observed failure to avoid later retries.
The release binary was restored before the startup run.

**Disposition: keep the historical diagnostic open.** Recommend that this missing
historical detail alone not block the move, given F31's scoped successful delivery
proof. This recommendation does not close pre-move subscription continuity, real
public push services or final-package qualification; the owner decides.

## Per-step server installation/compilation timing

The original F36 **76.34 seconds** is a retained total with no internal trace.
F63 cannot retroactively allocate that run's seconds. A new first-start timing
uses external, timestamp-only Linux entry/return probes on synchronous functions
in the unchanged installed release binary. Probe addresses come from that
binary's symbols and are translated through its ELF load segments to file
offsets. Async future constructors are excluded. The rehearsal tools, not the
product, own this instrumentation.

The measured binary SHA-256 is
`c4d5eb3f517fe2d9945b31e4db9f6ea379be837b9cd40ee93d7afd97a2b2dc64`.
After seeding the installed package, the probes were attached to that exact
binary and inode. The new synthetic Docker source was exported, fenced, imported
and activated into a fresh destination. No module bootstrap marker or destination
compilation cache was reused. Export/import and package registration precede the
measured service-start window; this is server first-start attribution, not installer
or Rust compiler build time. The guest had two virtual CPUs and 5 GiB memory.

Navigation first reported ready at **90.57 seconds**, across 43 samples roughly
two seconds apart. Shell and catalog-view requests also returned 200. The trace
contains **402 of 402 events, 201 paired calls, no unmatched returns or entries**.
An earlier untraced fresh move reached ready at **74.27 seconds**; neither new run
is an exact allocation of F36's historical 76.34 seconds or a controlled overhead
benchmark.

| Non-overlapping wall-clock allocation                         |    Seconds |
| ------------------------------------------------------------- | ---------: |
| Inside `Host::compile` calls (compile/cache path)             |     81.530 |
| Database migration spans outside compile spans                |      0.643 |
| Remaining bundled install work outside the above              |      6.022 |
| Remaining bundle bootstrap work                               |      0.478 |
| Two `modules::application` calls outside the above            |      0.743 |
| Remaining `modules::retry_until_open` work                    |      0.385 |
| Service launch and readiness observation outside traced spans |      0.769 |
| **Total observed**                                            | **90.570** |

These are interval unions, not CPU time. Overlapping intervals are assigned in
the table's order, so they are counted once. Inclusive spans provide a check:
`retry_until_open` **89.400 s**, bundle bootstrap **88.272 s**, 14
`install_bundled_with` calls **7.318 s**, and 14 lifecycle migration calls
**0.643 s**. The 106 compile/cache calls sum to **81.563 s** before overlap is
removed. That function checks in-memory/disk caches and creates a Wasmtime
component on a miss; its full duration is not an isolated raw-compiler timer.
The bundle validates all packages, including optional ones, before installing
defaults. This explains why compilation/validation dominates the fresh startup
and why adding inclusive validation, compilation and installation spans would
misstate the total.

**Disposition: close the per-step timing diagnostic for this scoped fresh
measurement.** Original F36 step timings remain unrecoverable. Recommend no
additional move block for attribution alone; startup performance expectations and
final-package qualification remain separate owner decisions. No product change
or performance fix is claimed.

## Checks, evidence and limits

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed**.
- Locked, offline Rust 1.95.0 native suites: **63 passed** — Calendar auto-plan
  and execution **27**, Briefings auto-plan, follow-through and morning **36**.
  These use host test doubles, not the installed Wasm execution path. No Rust
  test source changed.
- All scripts, raw logs, trace mapping and diagnostic JSON are retained under
  `<F63_SCRATCH>`, the task's private scratch folder. `evidence-search.json`
  records search coverage; `baseline-calendar.json`, `concurrent-calendar.json`
  and `slow-calendar.json` retain the fresh run/queue state and model receipts.
  `push-diagnostic.json` retains the six worker controls; `timing-proof.json`,
  `timing-result.json`, `matched-probe-map.json` and `timing2-startup.trace`
  retain the timing split, individual spans, binary mapping and raw trace.
- Reproduction needs those private adapters plus the retained F14 synthetic
  installation and its guest key; this report is not a standalone fixture kit.
- No production service, live development database or real provider account was
  used. Both F14 disk copies passed image checks before the task-owned guest
  booted; the originals were not booted. The management MAC was preserved,
  the clock synchronized, and a 12 GiB memory guard ran. The guest used preloaded
  Docker images with `PHASE7_DOCKER_OFFLINE=1`. The owned guest and peers were
  stopped, copied disks and guest key deleted, task build targets removed and
  claimed host port released; `cleanup-result.json` records the checks.

## Not done

- The historical F27 reservation cause and the fresh repeat-trigger inner cause;
  no product fix is claimed without that diagnosis.
- Recovery of the original push inner error.
- Qualification of a newly built final installer, another platform, real services
  or the unrelated ledger rows.
