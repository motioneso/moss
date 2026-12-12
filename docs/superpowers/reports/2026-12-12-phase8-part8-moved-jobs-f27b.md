# F27 part B: remaining F25 part 2 jobs (partial)

JS-585, 2026-12-12. **Two of the eleven assigned kinds are proven so far; reconciliation after real outbound work remains unproven.** This is the brief's permitted partial result, not completion of runbook row 7.

## Method

The [F25 part 2 report](2026-12-12-phase8-part8-moved-jobs-f25-part2.md) defines this lane's eleven kinds. Its scratch runners were copied, without editing the originals, into the scratch folder named in JS-585. The committed rehearsal result controls and parity drivers were reused. No F27 part A kinds were deliberately exercised. No production instance or live development database was used.

Checks used one disposable 5 GB guest and the installed server on the moved F14 synthetic instance. The guest resumed only after the coordinator's clearance and the other lane's pair was running; its clock was reset and a 12 GB host-memory guard remained active. Docker used preloaded images with `PHASE7_DOCKER_OFFLINE=1`. No compilation was needed. This does not prove a newly built package matches current source.

## Proven kinds

| Kind | Saved effect and wrong-result control | Peer evidence |
| --- | --- | --- |
| `host:system.upgrade-check` | A completed run saved the signed feed's offered version and notes; deleting that setting made the same completed run's result judge fail. | Four signed-feed requests during the two-check scenario: index and signature for each check. |
| `host:system.upgrade-notify` | A completed run created one notice for that version; deleting it made the same result judge fail, and checking the same release again created no second notice. | Local notice; no outbound claim for this kind. |

The release fixture used the existing release signer, a throwaway signing key and CA, and a claimed development port. Only the release index and signature were requested; this does not prove an update download or installation.

## Reconciliation attempted first, not proven

A fresh synthetic Docker source was exported and fenced, then imported through the real import flow and started by the installed launcher. Two source digest jobs had separate owners. The fixture manually enqueued a pending Rust digest job linked to the first real imported source-job ID; it did not plant a completed or uncertain Rust job. That explicit enqueue is not proof of automatic imported-job release: digest import classification remains visible history.

The Rust job completed after one attempt, but the local mail peer received **zero requests** and the owner's send watermark did not advance. The checker rejected this attempt. Completion alone is not evidence of an outbound effect. The second owner's interruption, freeze/reconcile/return, duplicate-effect control and unheld-work control were not reached, so none is claimed. The no-send cause remains unresolved.

## Not done

| Kind or requirement | Why / what is needed |
| --- | --- |
| `host:notifications.digest.compose` | The real completed attempt produced no peer receipt or saved send watermark, so Ben would need a diagnosed sending fixture before deciding whether this is a runtime defect. |
| `host:notifications.push.deliver` | The push fixture has not yet produced a successful peer-backed result and wrong-result pair. |
| `host:notifications.push.summary` | The push summary fixture has not yet produced a successful peer-backed result and wrong-result pair. |
| `host:proactive-scan-source` | All four source/result-control pairs have not yet passed. |
| `news:news-refresh` | The local HTTPS feed/result-control pair has not yet passed. |
| `news:news-revalidate` | The local HTTPS health/result-control pair has not yet passed. |
| `people:person-index` | The shipped provider path needs a configured `collectPersonSignals` provider to produce a person effect, so Ben would need to decide whether to commission that provider or accept the missing-provider no-op. |
| `people:sync-person-memory` | The worker deliberately deserializes the command without writing memory, so Ben would need to accept that no-op or commission memory synchronization. |
| `wellness:wellness-medication-reminder` | Wellness routes every job to the export handler, which requires an export ID, so Ben would need to remove the reminder declaration or specify and implement reminder dispatch. |
| Reconciliation after real outbound work | No mail effect reached the peer, so neither real completed/interrupted outbound recovery nor the required duplicate/unheld controls is proven. |

The three implementation limits above were checked in `modules/people/src/jobs.rs` and `modules/wellness/src/{lib,export}.rs`; source inspection is not live job proof. Physical devices, real provider accounts, real-data reconciliation and all other runbook rows remain outside this evidence.

## Checks and reproduction

The proof artifact contains this work's real outputs and receipts. Task-specific runners, logs and fixtures remain outside the public repository in the JS-585 scratch folder; they require the synthetic base image and copied JS-582 helpers. The committed helpers alone are not a self-contained runner.

`pnpm test:rust-phase8-rehearsal-unit` passed all 58 tests before the guest checks. Final verification and cleanup are recorded in the final version of this report.
