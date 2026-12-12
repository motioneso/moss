# Phase 8 part 8: remaining rehearsal gaps (F20)

Task JS-576. **In progress: runbook row 7 remains Partly.** This extends
[run 5](2026-12-11-phase8-part8-rehearsal-run5.md) and the
[second-computer rehearsal](2026-12-11-phase8-part8-second-computer.md), against
[plan part 8](../plans/2026-12-03-rust-phase8-plan.md).

## Order for the production move

| Priority | Gap                                                         | Why it matters                                                                                                                                                                 | Evidence in this task                                                                                      |
| -------- | ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------- |
| 1        | Reconcile after Rust has accepted writes                    | A return to the old app must preserve the frozen branch, avoid duplicate outbound effects and hold uncertain work; an ordinary before-writes rollback does not establish this. | Synthetic backend attempt stopped during provisioning; completion and real-data rehearsal pending.         |
| 2        | One job per kind, with receipts for outbound kinds          | A successful sign-in and module reads cannot expose a stranded queue or a duplicate delivery.                                                                                  | One Tasks kind proven with a wrong-result control; full inventory and outbound kinds remain open.          |
| 3        | Old installed app, same-origin draft and interrupted upload | These carry unfinished work across the move; loading Today on a fresh desktop profile does not test them.                                                                      | Not yet driven.                                                                                            |
| 4        | Repair of an earlier-adopted, then updated instance         | Fresh import readiness does not establish that a non-privileged audit repairs old module grants.                                                                               | No such historical instance tested.                                                                        |
| 5        | Finance and Meals writes                                    | Reads cannot show that module runtime roles can create and retrieve new records.                                                                                               | Both pass on the moved synthetic instance, with withheld-write controls. Real-data writes remain unproven. |
| 6        | Companion sign-in and a pre-move push subscription          | These exercise device sessions and delivery state that a fresh browser sign-in omits, including retired-key envelopes.                                                         | Not yet driven through a move.                                                                             |
| 7        | External agent sign-in                                      | Local model/tool proof establishes the runner path, but not a public provider's interactive authentication.                                                                    | Not proven.                                                                                                |
| 8        | Plain-http drafts                                           | The documented move changes the origin to HTTPS, leaving HTTP storage behind; this is a known continuity limitation rather than an assumed draft transfer.                     | Behavior documented in the importer guide, not observed here.                                              |

The ordering puts rollback safety and unattended effects before client continuity, then the
remaining adoption and daily-use checks. It does not waive any part 8 requirement.

## Synthetic evidence collected now

The task booted a disposable overlay of the second-computer rehearsal's synthetic server.
It reused that rehearsal's installed package and move binaries; this is not a new build or a
new uninterrupted export/import rehearsal. The generated account and imported instance
were selected from private guest files. No copy of real data was created, and no production
or live development database was accessed.

The restricted guest's three external TCP probes and DNS probe all failed before checks.
The fixture keyring was unlocked using the previous driver after cold boot, then the moved
server was started through its installed launcher. Checks used authenticated product API
routes on that server; these are API proofs, not new screen or installed-client proofs.

| Check                         | Positive result                                                                                                   | Failing control                                                                                   |
| ----------------------------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `tasks:tasks-deferred-status` | Created a task, queued its status change, waited for that job and read the selected task back as done; exit 0.    | Read a different real task after the job completed; the result judge failed, exit 1.              |
| Finance write                 | Created a new manual account through the module API and found its fresh marker on the accounts read-back; exit 0. | Withheld the create request and retained the real read-back; the fresh marker was absent, exit 1. |
| Meals write                   | Saved a new household through the module tool route and found its fresh marker in the kitchen read-back; exit 0.  | Withheld the save request and retained the real read-back; the fresh marker was absent, exit 1.   |

Each module control ran after its successful write, so an earlier marker could not satisfy
the control. One concurrent control attempt failed at sign-in before reaching its judge;
the isolated repeat above reached the judge and failed for the intended missing result.

The current canonical parity checklist contains 71 job rows after its recorded dispositions;
the moved server reported 59 kinds after the optional module checks. Only the selected
Tasks row was executed here. Neither inventory is a claim that all kinds passed.

## Provisioning failure and host fix

The existing reconciliation backend driver attempted `docker pull` inside the sealed guest
and stopped before creating its source stack. The task has not counted that attempt as a
reconciliation pass or weakened isolation to make it run.

The fixture helper now accepts explicit `PHASE7_DOCKER_OFFLINE=1`. Images must already have
been loaded in the disposable guest before sealing; the helper inspects both cached images
and refuses a missing one without a pull fallback. The default online behavior still pulls.
Two host regression assertions failed against the previous helper. With the fix,
`pnpm test:rust-phase8-rehearsal-unit` passed all 18 tests, including the moved-instance
adapter, its result controls and the existing inventory/socket/domain checks.

The coordinator requested a box-wide pause during this work. The guest is suspended; no
build is running. Reconciliation and further live checks wait for resume clearance.

## Not done / decisions that need a person

- Reconcile after writes is not yet proven here even on synthetic data; complete the backend
  case and its controls before requesting a separately approved fresh real-data copy.
- Full job-kind coverage and client crossing are still agent work; no Ben decision is needed
  merely to continue their synthetic fixtures.
- The old adopted/update repair needs a representative historical install; Ben would need
  to decide which affected history must be supported if no preserved fixture supplies it.
- A real external-agent sign-in cannot be completed against a public provider from the
  sealed rehearsal; Ben would need to choose the provider/account and authorize its
  interactive sign-in on a separate synthetic install.
- Physical companion behavior cannot be established by the server-only guest; Ben would
  need to choose the companion/device that must be demonstrated or accept that omission.
- Plain-http draft transfer is documented as unavailable; Ben would need to accept leaving
  those drafts behind or require a separate recovery mechanism, after the browser case is
  actually demonstrated.
- Real-data reconciliation needs coordinator approval, at least 150 GB free and an independent
  disposable copy; no approval or real-data result is implied by these synthetic checks.

Initial proof is published in Herdr artifact `rust-phase-8-follow-up-f-82ef`. Cleanup, final
reference checks, final proof update and final review remain pending while the guest is suspended.
