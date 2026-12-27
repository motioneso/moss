# F32: News refresh and calendar day-plan apply (partial)

JS-590, 2026-12-12. **One of the three assigned job kinds is proven on the moved
synthetic installation; both News kinds remain unproven.** Runbook row 7 stays
**Partly**. This report does not authorize a production move.

## Host-first calendar diagnosis

Before booting a guest, the four existing apply-job tests passed. The new test
`the_apply_job_keeps_incomplete_facts_pending_then_writes_on_a_live_retry` then
reproduced a successful queue-handler return with **operation status denied**,
zero provider writes and a pending item when calendar facts were cached. Changing
that same provider to live and retrying the same reservation produced one write
and an applied item; another replay produced no extra write.

The distinction is explicit in `modules/calendar/src/jobs.rs`: a denied execution
report is an `Ok` handler return, so the queue can finish without a calendar write.
`execution.rs` refuses incomplete facts before provider execution and keeps that
batch retryable. No host test showed a completed apply operation silently omitting
an eligible write, so no runtime fix was made. The F27 attempt did not retain its
operation denial reason; this is an explanation of a reproducible failure mode,
not a retrospective finding of its exact cause. Its briefing reservation timeout
is not diagnosed or closed by this work.

## Moved calendar job proof

The installed 7.0.0 server ran on one task-owned 5 GB overlay of the F14 moved
synthetic instance. Only after coordinator clearance and the other lane's paired
guests stopped did this guest boot, above the 17 GB available-memory floor, with
a 12 GB guard. Its clock was synchronized. The app port was reserved before peer
startup. Preloaded Docker images and `PHASE7_DOCKER_OFFLINE=1` were used; the guest
compiled nothing. No production instance or live development database was used.

The private F27A, F27B and F29 runners were copied into `<F32_SCRATCH>/copied`
without editing the originals. Task adapters used the committed parity drivers
and rehearsal `effect_pair` helper from `~/Jarv1s`. The Google and model peers
used claimed guest development ports. No mail or digest peer was needed.

The fixture connected a synthetic Google account, removed other synthetic
calendar accounts, enabled planning and automatic writeback, and planted one
pending reserved input: a plan, a pending block and its apply-batch header. The
worker itself materialized the pending item and performed the provider work.
Neither an applied item nor a completed job was planted. The batch's local day
and its block's start agreed.

| Kind                               | Installed worker result                                                                                                                                                                                        | Own wrong-result control                                                                                                                                                    | Local peer receipt                                                               |
| ---------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| `calendar:calendar-day-plan-apply` | Run `20520223-593c-4262-af32-63c7e91b81a3` completed; the operation read reported an applied item, written calendar mirror and mirrored block; the peer independently held exactly one matching created event. | Reset that operation's item outcome to pending; the same completed run's predicate, including its exact provider event ID, changed from 1 to 0 and the same checker failed. | Exactly one event-creation POST, HTTP 200, inside this run's observation window. |

This proves execution of an explicitly reserved batch, **not** the morning
briefing's plan creation, automatic reservation or dispatch. The host test covers
retry and replay; those are not additional moved-instance claims.

## News TLS diagnosis and Not done

The sealed guest served a synthetic RSS feed on a claimed development port. A
single synthetic public-address alias routed locally, with only its HTTPS port
redirected to the peer; its hostname matched the generated certificate. The
certificate was installed in the guest OS trust store. An ordinary Python HTTPS
client using that store verified the certificate and read the real feed.

After installing the bundled News module, the installed source-preview route
returned HTTP 200 with `status: rejected` and `reason: unreachable`. In that exact
observation window the local peer recorded
`SSLV3_ALERT_CERTIFICATE_UNKNOWN` during TLS negotiation and no HTTP feed request.
An earlier request made before module installation returned an empty HTTP 400;
it is excluded from the TLS diagnosis and from job proof.

The current source explains the trust mismatch: `rust-spike/module-host/Cargo.toml`
selects reqwest's `rustls-tls` feature, which the locked dependency maps to bundled
WebPKI roots. `PublicWeb::default()` has no extra root outside the existing
`fixture-web` build feature. The client builder only adds a root when that
explicit trust value is present; changing the OS/OpenSSL CA store cannot add a
root to this configuration. No installed binary, TLS verification or public-address
guard was changed, and no fixture-enabled replacement was built.

| Kind                   | Why unproven / what Ben would need to decide                                                                                                                                                                                   |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `news:news-refresh`    | The installed client rejects the local feed's OS-trusted certificate before a source can be saved, so Ben would need to choose a fixture-enabled package or supported extra-root configuration before this kind can be proven. |
| `news:news-revalidate` | The same certificate rejection prevents creating its source fixture, so Ben would need to choose a fixture-enabled package or supported extra-root configuration before this kind can be proven.                               |

Neither News job ran through the intended feed fixture; neither has a claimed
wrong-result control or outbound job receipt. This work does not prove the
briefing reservation path, real provider accounts, equivalence of the reused
installed package to a fresh build, or any other runbook gap.

## Checks, retained evidence and cleanup

- `pnpm test:rust-phase8-rehearsal-unit`: **58 passed**.
- Native Calendar tests, locked and offline on Rust 1.95.0: **99 passed**, including
  all **17 execution tests**; no Rust test failed.
- The changed Rust test file was formatted and checked with rustfmt 1.95.0 and
  `max_width=120`; `git diff --check` passed. No JavaScript or TypeScript was added.
- `<F32_SCRATCH>/apply-result.json` records the completed run, exact predicate,
  applied operation read, peer receipt, independent event count and failing control.
- `<F32_SCRATCH>/news-result.json` records the OS-trusted read, installed preview
  rejection and the peer's certificate alert; the two News kinds are false.
- Boot and final external probes both reported `reached: false` and false for
  every attempted external TCP/DNS destination, including after local TLS setup.
- The task peers and installed service were stopped; the guest was shut down;
  its disposable overlay, copied guest key, host port reservation and build target
  were removed. Task scripts, private logs and results remain only in the scratch
  folder named in the brief, outside commits.

The proof artifact contains these real command outputs. Reproduction requires
the retained F14 synthetic base and its existing fixture setup, followed by the
copied runners and F32 adapters; the committed helpers alone are not a complete
standalone fixture. No product behavior changed, so no app-map declaration changed.
