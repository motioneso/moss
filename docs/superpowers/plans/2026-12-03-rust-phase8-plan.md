# Rust phase 8: cutover from the Docker install to the native Rust install

Task JS-460. Part of #4027 (board task JS-68). **Draft for coordinator review, then Ben.** This PR
plans work. It changes no product code. Sizes mean complexity, not duration. Each numbered part is
one session and one reviewable PR. No part starts from this document alone; the coordinator
confirms each part's contracts against the previous part's evidence first.

## Sources and baseline

- [Port plan](../specs/2026-11-06-rust-port-plan.md): Phase 8 (line 602), 4.1 people who do
  nothing (421), 4.2 how data moves (429), 4.3 rolling back (451), fork 7.8 (fresh sign-in).
- [Data and install rules](../specs/2026-11-06-rust-port-data-and-install-rules.md): move sequence
  (106-118), jobs and side effects (120-126), data that cannot move (128-134), compatibility and
  cutover (277-287), gates G5, G8 and G9 (300-304).
- [Server and app split](../specs/2026-11-08-rust-server-and-app-split-design.md): 5.1 adding
  another computer (121), 6 sign-in and certificates (141), 11 phase changes (line 261 adds the
  second computer to Phase 8).
- [Phase 7 plan](2026-11-25-rust-phase7-plan.md), its kill gate and rulings ledger.
- Phase 7 part 18 results: [Linux report](../specs/2026-12-02-rust-phase7-linux-kill-gate-report.md)
  (JS-455), [Windows report](../reports/2026-12-03-phase7-part18-windows-unsigned-rehearsal.md)
  (JS-459), [Mac run sheet](2026-12-02-phase7-part18-mac-run-sheet.md) (JS-456, not yet run).
- Shipped Docker move code: `rust-spike/backup/DOCKER-EXPORT.md`, `rust-spike/backup/DOCKER-IMPORT.md`,
  `rust-spike/backup/src/docker.rs`, `rust-spike/backup/src/import/`,
  `rust-spike/shell/connect/src/docker_import.rs`.
- `.claude/skills/plan-build/SKILL.md`, `CLAUDE.md`, `docs/DEVELOPMENT_STANDARDS.md`.
- Code read at main `90d6f594e` on 2026-12-03. Bounded source reads only. No Rust build, database
  gate or full suite was run for this plan. No production data, production database or live dev
  database was opened.

## Where phase 7 leaves us

Phase 7 is not formally closed. Done and merged: parts 1-16c, the Linux part 18 run and the
unsigned Windows part 18 rehearsal. Still open:

| Open item                             | Blocks in phase 8                                                      |
| ------------------------------------- | ---------------------------------------------------------------------- |
| Part 18 Mac (Ben's MacBook run)       | Part 6c only                                                           |
| Part 17a and 17b signing (Ben's keys) | The prod move waits only for the app update feed key (decision E5)     |
| Part 19 phase 7 exit report           | Parts 9 and 10 (the runbook and the prod move), not the rehearsal work |

Phase 8 inherits these "Not proven" items from part 18. Part 6 closes them by running on the
final packages.

- Linux (`2026-12-02-rust-phase7-linux-kill-gate-report.md:181`): a fresh owner opening real
  Today, and one combined CI-built package containing JS-457.
- Windows (`2026-12-03-phase7-part18-windows-unsigned-rehearsal.md:167`): service, sharing and
  uninstall repeated on the final build.

## Stock-take

Paths are repository-relative. A citation anchors the seam; it does not claim a fresh pass.

| Area                   | What exists at `90d6f594e`                                                                                                                                                                                                             | Gap phase 8 must close                                                                                                                                                                       |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Exporter               | `rust-spike/backup/src/docker.rs:242` fences, dumps and seals the source. `check_fence` (`:174`) inspects every container through the local Docker daemon (`:194`).                                                                    | No read-only inventory mode. Not in any package; built from source on the Docker host. A full host reboot is unproven (`DOCKER-EXPORT.md:138-139`).                                          |
| Undo the fence         | `DOCKER-EXPORT.md:80`: the exporter never brings the source back online; the receipt keeps prior policies and networks "for deliberate recovery".                                                                                      | No command releases the fence. Default rollback (4.3) has no tool.                                                                                                                           |
| Import                 | `import/mod.rs:239` preflight, `:284` stage; `import/activation.rs:36` reconciliation, `:77` activate with a live fence check. Screen in `shell/connect/src/docker_import.rs`.                                                         | Pending jobs are kept inactive only (`import/mod.rs:373`). Data rules line 123 requires one import record per pending source job.                                                            |
| Moved server's address | `docker_import.rs:221-242`: a moved computer starts private, on a new port, with a new certificate and sharing off.                                                                                                                    | Phones, the installed web app and companions point at the old address. Data rules line 283 says keep the external origin where possible.                                                     |
| Sessions and push      | `import/database.rs:357-361` carries the session signing secret and both keyrings.                                                                                                                                                     | Whether old sessions survive is unmeasured (fork 7.8). The old web app registers a service worker (`apps/web/src/pwa/register-service-worker.ts`) that may serve stale pages after the move. |
| Rollback after writes  | Native update rollback in `rust-spike/update-switch`.                                                                                                                                                                                  | Nothing freezes a moved Rust instance, keeps its data as a separate branch and lists the records the old app will not have. No reverse converter exists.                                     |
| Old runner, new rows   | Port plan 4.3 cites `packages/db/src/migrations/sql-runner.ts:59` and `pending.ts:46`.                                                                                                                                                 | Port plan says phase 8 checks this on a real copy, not by reading code.                                                                                                                      |
| Parity checklist       | `rust-spike/shell/linux-packages/check_first_start.py:9-31` checks required modules and three screens on a packaged server. `rust-spike/parity/run-parity.sh` compares TypeScript and Rust answers for 11 Tasks and safety case files. | No runner covers sign-in, chat with tools, one read and one write per module, one job per job kind, backup and restore, and phone access.                                                    |
| Job kinds              | 20 manifests under `modules/*/moss.module.json`; 15 declare `jobs`, 40 job kinds in total.                                                                                                                                             | Host-level job kinds are not listed in one place. The checklist must read both at run time so it cannot drift.                                                                               |
| Copy of real data      | `docs/operations/backup.md:155` runs the Docker full backup: a database dump and the vault, without keys (phase 7 plan line 45).                                                                                                       | Running the exporter on prod stops prod, so it cannot make the rehearsal copy. The rehearsal needs a throwaway stack built from a prod backup.                                               |
| Modules not ported     | Rust ships the 20 manifests above.                                                                                                                                                                                                     | Workshop and Food are not ported (Ben, 2026-11-07); their data moves preserved and inactive. Any other installed module on prod surfaces in the part 1 inventory.                            |

## Seams and decisions

| Needed seam           | Anchor                                                    | Decision                                                                                                                                                                                                                                              |
| --------------------- | --------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Rehearsal copy        | `docs/operations/backup.md:155`; data rules 107-108       | Restore the latest Docker full backup plus prod's keys into a throwaway stack on prod's exact image, inside a virtual machine with no outbound network. The real exporter then runs against that stack. Prod keeps running.                           |
| No outbound effects   | Data rules 108 and G9; install rules 120-126              | The rehearsal machine has no route out. A probe to a public address must fail before any worker starts, on both the old and new side. A refreshed provider token on the copy could otherwise sign prod out of a connector.                            |
| Fence release         | `DOCKER-EXPORT.md:80`; `docker.rs:174`                    | Add `moss-docker-export release-fence <receipt>`. It restores the recorded restart policies and networks, then starts the old containers. It refuses unless the moved Rust instance is stopped, its user service is removed and it is marked retired. |
| One writer            | Port plan 4.3; data rules 285-286                         | Old and new never run at once. Release refuses while the Rust instance can start; activation refuses while the source is unfenced (already shipped). Both sides are rebooted in the proof.                                                            |
| Pending work          | Data rules 120-126; `import/mod.rs:373`                   | The importer reads pg-boss and writes one import record per source job, keyed by source installation and job ID. Known kinds map to Rust kinds; in-flight non-idempotent work becomes needs reconciliation; unknown kinds stay visible history.       |
| Keep the address      | Data rules 283; `docker_import.rs:221-242`                | On the same computer, after the fence is verified, the moved server takes over the old port and the addresses phones use (decision E3). On another computer it stays private as today.                                                                |
| Stale web app         | `apps/web/src/pwa/register-service-worker.ts`             | The Rust server answers the old service worker path with a worker that clears its caches and unregisters, so a phone loads Rust pages on its next visit. No draft text is lost silently; the proof checks that.                                       |
| Parity checklist      | `check_first_start.py:9-31`; `modules/*/moss.module.json` | One runner, `rust-spike/cutover/parity`, generates its checklist from the manifests and the running server's job kinds, then drives the real API and screens. It reuses the part 18 VMs.                                                              |
| Chat with tools       | Plan-build section 3                                      | The chat check passes on the recorded tool call and the row it wrote, never on the model's wording. It uses the cheapest model on the CLI subscription.                                                                                               |
| Rollback after writes | Data rules 286-287                                        | Freeze Rust, keep its full data as a pinned backup branch, show the watermark and the list of records the old app will not have, then do the default rollback. No reverse converter (decision E1).                                                    |

**Two readings of "both rollbacks".** Port plan 4.3 names a default rollback and keeping writes
made in Rust. Data rules 285-287 name rollback before Rust accepted writes and rollback after it
did. This plan rehearses the data rules' pair: both return to the untouched original, and the
second keeps the Rust writes as a separate branch. Keeping the writes inside the old app needs a
reverse converter. That is decision E1.

**Determinism boundary.** Every status, report and result renders from records: the fence
receipt, the import report, the reconciliation, the rollback branch record and the parity run
log. No model has a role in the move or the rollback. The one model check is chat with tools,
and it passes on the recorded tool call and row, never on model text. The two-job model budget
is unused.

**Screens.** No new screen is planned. Part 4's records list and part 5's address takeover reuse
the M7 import report and the existing Sharing screen. If a builder finds a new control is
unavoidable, it stops and asks for a mockup first. Every product PR updates its app-map entries
in the same PR.

## Ordered parts

Platform order is Linux, then Windows, then macOS, because the Mac depends on Ben's MacBook.
"Now" means the part can start before phase 7 closes.

| Part / size                        | Builds                                                                                                                                                                                                                                                                       | Depends on               | Start     | Needs Ben                                      | Named proof and why a broken build fails it                                                                                                                                                                                                                                                                                                   | App-map additions                         |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------ | --------- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| 1 / S Inventory and checklist      | `moss-docker-export inventory --config <plan>`: reads the catalog, ledgers, job kinds in pg-boss and mounts with no fence and a read-only session. Prints counts and names only, no content. Checklist generator for part 6.                                                 | Phase 7 parts 16a-c      | Now       | No                                             | `phase8_inventory` on a throwaway stack from the published image: the stack keeps serving during and after the run; every table, mount and job kind has a disposition or the run fails. A planted unclassified mount must fail it.                                                                                                            | None                                      |
| 2 / M Pending work and schedules   | Importer maps pg-boss rows per data rules 120-126 and adds the counts to the reconciliation report.                                                                                                                                                                          | 1                        | Now       | No                                             | `phase8_pending_jobs`: planted pending, in-flight, completed-with-receipt and unknown-kind jobs land as one import record, needs reconciliation, suppressed and visible history. A second import adds no duplicate. A non-idempotent in-flight job never runs. Fails if any planted job executes twice or vanishes.                           | Reconciliation report rows                |
| 3 / M Default rollback             | `release-fence`, the retired mark on the Rust instance, and the 4.3 old-runner check. Old images and volumes are kept from the box's image cleanup.                                                                                                                          | 1                        | Now       | No                                             | `phase8_default_rollback` in a VM: export, import, activate, write in Rust, roll back. The old app starts on untouched data; the Rust write is absent there and kept in Rust; Rust cannot start again. Reboot both sides; still one writer. The old runner started against a copy with Rust ledger rows ignores them. Fails if both ever run. | `app_import_rolled_back`                  |
| 4 / M Rollback after writes        | Freeze Rust, pin a verified backup of the Rust branch, record the watermark and list the records written after it (per module counts and record IDs, shown to the owner, never logged with content). Then part 3's release.                                                  | 3; phase 7 part 4        | Now       | No                                             | `phase8_rollback_after_writes`: writes in three modules after activation appear in the list; the branch restores on its own and shows them. A write made after the freeze is refused. Fails if the list misses a planted write.                                                                                                               | Records list on the import report         |
| 5 / M Keep the address and clients | Same-computer takeover of the old port and addresses after the fence check. Service worker replacement. Client inventory: phone browser, installed web app, push, Trail Marker, the Android delivery app, Meetings companions. Each gets works, signs in again, or re-pairs. | 3; E3                    | Now       | E3                                             | `phase8_address_takeover`: a phone-sized browser that installed the old web app and its worker loads Rust pages after the move with no stale page. A takeover with an unfenced source refuses. Push signing identity survives. Fails if the browser shows a cached old page.                                                                  | Updated Sharing and remote-access entries |
| 6a / M Parity runner, Linux        | `rust-spike/cutover/parity`: sign-in, chat with tools, one read and one write per module, one job per job kind, backup and verify, restore on a second VM, phone access over sharing. Runs on fresh Ubuntu 24.04 and Fedora VMs with the final packages.                     | 1; phase 7 part 13       | Now       | No                                             | `phase8_parity_linux`: every generated row passes or is recorded failed. Kinds that need an outside account run against an existing fixture provider or are marked "needs a real account" and move to part 11. Fails if the generated list has fewer job kinds than the manifests.                                                            | None                                      |
| 6b / S Parity, Windows             | The same runner on the Windows 11 VM, standard user, final package.                                                                                                                                                                                                          | 6a; phase 7 part 15      | Now       | No                                             | `phase8_parity_windows`. Also repeats service, sharing and uninstall on the final build.                                                                                                                                                                                                                                                      | None                                      |
| 6c / S Parity, macOS               | A Mac run sheet for the runner, then Ben's run in the macOS VM on his MacBook.                                                                                                                                                                                               | 6a; phase 7 part 18 Mac  | After Mac | Yes: MacBook run                               | `phase8_parity_mac`. Unsigned counts for the prod move gate (E4).                                                                                                                                                                                                                                                                             | None                                      |
| 7 / S Rehearsal copy               | A no-network VM, a throwaway stack on prod's exact image ID, the latest prod full backup restored into it, prod's keys added privately. Outbound probe as a negative control.                                                                                                | 1                        | Now       | Yes: approve copying prod's backup and keys    | `phase8_rehearsal_copy`: the copy's own inventory matches prod's last backup counts; the outbound probe fails; with the block removed the probe must succeed, proving the probe works. Proof is counts and digests only.                                                                                                                      | None                                      |
| 8 / M Rehearsal                    | On the copy: exporter, import through the real app screen, reconciliation, activation, moved-copy checks on real data, a second computer through the app, both rollbacks, reboots. Run twice from a fresh copy; the second run times each step to size prod's downtime.      | 2, 3, 4, 5, 7            | Now       | Yes: sign in once on the copy; read the report | `phase8_rehearsal`: real-data row and file digests match; every account signs in or is listed for fresh sign-in; one read per module on real data; a second VM adds the moved server through the app, compares the certificate code and opens Today; both rollbacks pass. Fails on any unmatched digest.                                      | None                                      |
| 9 / S Runbook and go               | Prod runbook, with prod-specific values kept outside the repository. Readiness check: kill gate, decisions, feed key, a verified independent backup off the box.                                                                                                             | 6a-c, 8; phase 7 part 19 | After 19  | Yes: approve the window                        | Report only. Coordinator records the kill gate result. Ben approves or picks a fix plan.                                                                                                                                                                                                                                                      | None                                      |
| 10 / M Prod move                   | Run the runbook on Ben's prod: fence, export, import, reconciliation, Ben approves, activate, address takeover, clients, Ben's MacBook connects through the app.                                                                                                             | 9; E5 feed key           | After 9   | Yes: present, holds recovery words, MacBook    | `phase8_prod_move`: the moved prod's digests match the export, every account is accounted for, phone and MacBook reach it, a backup verifies. The old Docker install stays fenced across a reboot.                                                                                                                                            | None                                      |
| 11 / S Observe                     | First real job of every kind, connector refreshes, phone and companion use, scheduled backups. No pruning of the snapshot, old image or volumes.                                                                                                                             | 10                       | After 10  | Answers sign-in prompts                        | `phase8_observe`: every job kind marked "needs a real account" in part 6 has run once on prod or is listed with a reason.                                                                                                                                                                                                                     | None                                      |
| 12 / S Phase exit                  | Phase 8 report with every proof, the app-map check, what stays unproven and the go plan for phase 9.                                                                                                                                                                         | 11                       | After 11  | No                                             | Report only.                                                                                                                                                                                                                                                                                                                                  | Final app-map check                       |

**Kill gate after part 1.** The coordinator reads the inventory of a stack built from prod's own
image version. If it finds a table, mount or job kind with no disposition, or a job kind that
part 2 cannot map, stop and resize parts 2 and 8 before anything else depends on them.

**Prod data stays private.** Parts 7, 8, 10 and 11 keep real data on the box. Their proofs carry
counts, digests and pass or fail lines only. No real-data file goes under the shared proof link
folder, into the repository or into an artifact.

## Kill gate (Phase 8 exit, before prod moves)

1. Rehearsal (part 8) on a copy of real data passes both rollbacks: before Rust writes and after
   Rust writes, each returning to the untouched original, with old and new never running at once.
2. The parity checklist (parts 6a-6c) passes on a fresh install on Ubuntu, Fedora, Windows and
   macOS: sign-in, chat with tools, one read and one write per module, one job per job kind,
   backup and restore, and phone access.
3. A second computer connects to the moved copy through the app (part 8).

If any check fails, prod does not move. The gate is a measurement: the report says what failed,
what fixes it and what it costs, and Ben decides the next step.

### Who runs what

| Work                                       | Who                                                 |
| ------------------------------------------ | --------------------------------------------------- |
| Parts 1-5, 6a, 6b                          | Agents alone, on throwaway stacks and the box's VMs |
| Part 7 copy of prod's backup and keys      | Agents, after Ben approves in writing               |
| Part 8 sign-in on the copy, report reading | Ben, one sitting                                    |
| Part 6c Mac parity                         | Ben, on his MacBook, from a run sheet               |
| Part 10 prod move                          | Ben present; he keeps the recovery words            |
| E5 app update feed key (phase 7 D4)        | Ben generates and stores it                         |

### Verification policy for builders

Each part names a new test; none exists yet. Builders register a focused runner and record its
exact unpiped command and exit code. Example shape, expected exit 0:

```bash
LANE=js-000-part3; RUSTUP_HOME="$HOME/.rustup" CARGO_TARGET_DIR="/media/$USER/Downloads/unity-scratch/$LANE/target" pnpm test:rust-phase8-rollback > "/tmp/p8-$LANE.log" 2>&1; echo "EXIT=$?"
```

- Read `.claude/skills/verify-gate/SKILL.md` before any database-touching run.
- Parts 1-6 use throwaway stacks or fresh VMs. Never the production install, never the live dev
  database.
- Every safety claim (one writer, no outbound traffic, no plaintext key, no duplicate job) has a
  negative control observed failing with its guard removed.
- Screen checks use the real app or Playwright against a real instance, with no intercepted
  responses.

## Decisions for Ben

| #   | Decision                                            | Choices                                                                                                                                                                                             | Cost                                                                                                    | Holds up       | Recommendation |
| --- | --------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- | -------------- | -------------- |
| E1  | If you roll back, what happens to Rust writes       | (a) Kept as a separate Rust branch with a list of what the old app lacks; nothing is copied back. (b) Build a reverse converter that copies them into the old app and reports what it cannot carry. | (a) part 4, size M. (b) a program of its own: schema, vault, queue and key differences, each with tests | 4, 8           | (a)            |
| E2  | Where prod moves                                    | (a) The same Linux computer, beside the kept Docker volumes. (b) Another computer.                                                                                                                  | (b) needs Docker access from the new computer for the live fence check (`docker.rs:174-194`)            | 5, 9, 10       | (a)            |
| E3  | Keep the address phones use                         | (a) The moved server takes over the old port and addresses. (b) New address; re-point every phone and companion.                                                                                    | (b) every client changes by hand                                                                        | 5              | (a)            |
| E4  | Is an unsigned Mac parity run enough to move prod   | (a) Yes; signed Mac runs again before any public release. (b) Wait for Apple signing.                                                                                                               | (b) ties the prod move to Apple enrollment                                                              | 9              | (a)            |
| E5  | Prod moves only once the app update feed key exists | (a) Yes, so prod can take signed updates from day one. (b) No; update prod by reinstalling packages by hand.                                                                                        | (a) one sitting for Ben (phase 7 D4)                                                                    | 10             | (a)            |
| E6  | A move notice for other Docker installs (4.1)       | (a) Out of phase 8, unless Ben knows of other installs. (b) Add it to the TypeScript app and package the exporter.                                                                                  | (b) breaks the TypeScript freeze                                                                        | Phase 9 timing | (a)            |

**Why E1 (a) over (b).** The case for a converter is real: Ben uses prod daily, and after a
rollback any week of Rust writes would be missing from the old app. It loses here for three
reasons. The schemas, vault layout, job queues and stored keys differ, so the converter needs its
own full test matrix (data rules 287). It is a large build for a path we hope never to use. And
option (a) destroys nothing, because the Rust branch restores on its own and its list names
every record the old app lacks.

**Already settled.** Workshop and Food move preserved and inactive (Ben, 2026-11-07); Ben confirms
that line when he reads the reconciliation. A fresh sign-in for everyone is the accepted fallback
(fork 7.8); part 8 measures whether sessions survive.

## Open questions

- Which job kinds need an outside account that no fixture provider covers. Owner: part 1
  builder; the answer sets part 11's list.
- Prod's exact image version and installed modules. Owner: part 1 builder, read from the backup
  in part 7, kept private.
- Downtime for the prod move. Owner: part 8 second run.

## Rulings ledger

- 2026-12-03: running the exporter on prod stops prod, so the rehearsal copy comes from a prod
  backup restored into a throwaway stack (`DOCKER-EXPORT.md:80`).
- 2026-12-03: the live fence check calls the local Docker daemon (`docker.rs:194`), so
  activation works on the Docker host or a computer with access to its Docker.
- 2026-12-03: the importer keeps pg-boss inactive only (`import/mod.rs:373`); data rules line 123
  needs per-job import records. Part 2 closes it.
- 2026-12-03: a moved instance starts private on a new port and certificate
  (`docker_import.rs:221-242`). Part 5 adds the same-computer takeover.
