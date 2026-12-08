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

| Open item                             | Blocks in phase 8                                                                                                                                                                                                                                        |
| ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Part 18 Mac (Ben's MacBook run)       | Part 6c directly; parts 9 and 10 through part 19                                                                                                                                                                                                         |
| Part 17a and 17b signing (Ben's keys) | Part 10 directly through the app update feed key (E5). Parts 9 and 10 through part 19, because phase 7 requires part 17b for the Mac and Windows part 18 runs (phase 7 plan lines 122 and 154-156), unless Ben accepts unsigned runs for that exit (E4). |
| Part 19 phase 7 exit report           | Parts 9 and 10 (the runbook and the prod move), not the rehearsal work                                                                                                                                                                                   |

Unsigned rehearsal work (parts 1-8) starts now and does not wait for signing.

Phase 8 inherits these "Not proven" items from part 18. Part 6 names each one as an assertion and
closes it on the final packages.

- Linux (`2026-12-02-rust-phase7-linux-kill-gate-report.md:181-186`): backup creation and verify
  on the final native payload; a fresh owner opening real Today; one combined CI-built package
  containing JS-457.
- Windows (`2026-12-03-phase7-part18-windows-unsigned-rehearsal.md:167`): service, sharing and
  uninstall repeated on the final build.

Correction (JS-466): "a fresh owner opening real Today" is not a re-run. No phase built real Today;
parts 6l and 6m do. See Parity gaps.

## Stock-take

Paths are repository-relative. A citation anchors the seam; it does not claim a fresh pass.

| Area                   | What exists at `90d6f594e`                                                                                                                                                                                                                                                                        | Gap phase 8 must close                                                                                                                                                                                                                                                                                                                                   |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Exporter               | `rust-spike/backup/src/docker.rs:242` fences, dumps and seals the source.                                                                                                                                                                                                                         | No read-only inventory mode. Not in any package; built from source on the Docker host. A full host reboot is unproven (`DOCKER-EXPORT.md:138-139`).                                                                                                                                                                                                      |
| Fence check            | `check_fence` (`docker.rs:172-198`) inspects the container IDs saved in the receipt through the local Docker daemon. The import screen passes it as the only source check (`docker_import.rs:194-202`).                                                                                           | A replacement container in the same Compose project, or one mounting the source volumes, is not seen. External supervisors and host processes writing to a bind-mounted vault rest on an operator confirmation flag, not a check (`DOCKER-EXPORT.md:62-65`, `docker.rs:257-259`).                                                                        |
| Undo the fence         | `DOCKER-EXPORT.md:80`: the exporter never brings the source back online; the receipt keeps prior policies and networks "for deliberate recovery".                                                                                                                                                 | No command releases the fence. Default rollback (4.3) has no tool.                                                                                                                                                                                                                                                                                       |
| Import                 | `import/mod.rs:239` preflight, `:284` stage; `import/activation.rs:36` reconciliation, `:77` activate with a live fence check.                                                                                                                                                                    | Pending jobs are kept inactive only (`import/mod.rs:373`). Data rules line 123 requires one import record per pending source job.                                                                                                                                                                                                                        |
| Import screen inputs   | `docker_import.rs:69-87` sends one `vault` placement, no path-column mappings and `shared_os_user: false`. The exporter's manifest carries mounts, files and catalog, not path columns (`docker.rs:461`); the importer rewrites only the classified columns it is given (`import/mod.rs:84-103`). | The backend refuses a captured root with no matching placement (`import/mod.rs:117-131`, `:147-153`) and shows the shared-account notice only when the flag is true (`:266`). A real install with a second captured root, or accounts sharing one computer account, cannot import through the screen, and a stored folder setting keeps its Docker path. |
| Moved server's address | `docker_import.rs:221-242`: a moved computer starts private, on a new port, with a new certificate and sharing off.                                                                                                                                                                               | Phones, the installed web app and companions point at the old address. Data rules line 283 says keep the external origin where possible.                                                                                                                                                                                                                 |
| Sessions and push      | `import/database.rs:357-361` carries the session signing secret and both keyrings.                                                                                                                                                                                                                | Whether old sessions survive is unmeasured (fork 7.8). The old web app registers a service worker (`apps/web/src/pwa/register-service-worker.ts:16`) that may serve stale pages after the move.                                                                                                                                                          |
| Rollback after writes  | Native update rollback in `rust-spike/update-switch/src/recovery.rs:108`.                                                                                                                                                                                                                         | Nothing freezes a moved Rust instance, keeps its data as a separate branch, lists the records the old app will not have, or reconciles outside effects before the old workers restart. No reverse converter exists.                                                                                                                                      |
| Old app startup        | Prod Compose runs `scripts/start-jarv1s.ts` as the app container's command (`infra/docker-compose.prod.yml:150`). It migrates, then starts the CLI runner, worker and API together (`scripts/start-jarv1s.ts:179-201`).                                                                           | Starting the old web app also starts its worker. Rollback reconciliation must finish while every old app container is stopped.                                                                                                                                                                                                                           |
| Old runner, new rows   | Port plan 4.3 cites `packages/db/src/migrations/sql-runner.ts:59` and `pending.ts:46`.                                                                                                                                                                                                            | Port plan says phase 8 checks this on a real copy, not by reading code.                                                                                                                                                                                                                                                                                  |
| Parity checklist       | `rust-spike/shell/linux-packages/check_first_start.py:9-31` checks required modules and three screens on a packaged server. `rust-spike/parity/run-parity.sh:30-38` compares TypeScript and Rust answers for 11 Tasks and safety case files.                                                      | No runner covers sign-in, chat with tools, one read and one write per module, one job per job kind, backup and restore, and phone access.                                                                                                                                                                                                                |
| Job kinds              | 20 manifests under `modules/*/moss.module.json`; 15 declare `jobs`, 40 job kinds in total.                                                                                                                                                                                                        | Host-level job kinds are not listed in one place. The checklist must read both at run time so it cannot drift.                                                                                                                                                                                                                                           |
| Copy of real data      | `docs/operations/backup.md:155` runs the Docker full backup. `scripts/backup-full.sh:83-108` dumps one database and copies one vault, and creates an empty vault when the folder is missing.                                                                                                      | Running the exporter on prod stops prod, so it cannot make the rehearsal copy. The backup records no image ID, roles, mounts or expected counts, so a copy checked only against its own export can pass with prod inputs missing.                                                                                                                        |
| Modules not ported     | Rust ships the 20 manifests above.                                                                                                                                                                                                                                                                | Workshop and Food are not ported (Ben, 2026-11-07); their data moves preserved and inactive. Any other installed module on prod surfaces in the part 1 inventory.                                                                                                                                                                                        |

## Seams and decisions

| Needed seam             | Anchor                                                                      | Decision                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ----------------------- | --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Rehearsal copy          | `docs/operations/backup.md:155`; data rules 107-108                         | Restore a rehearsal backup of prod plus prod's keys into a throwaway stack on prod's exact image, inside a virtual machine. The real exporter then runs against that stack. Prod keeps running.                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| Reference inventory     | Part 1 command; `scripts/backup-full.sh:83-108`; data rules 113-116         | With Ben's approval, part 7 takes the rehearsal backup and the read-only inventory of prod at one capture point, with no fence: the inventory opens a read-only snapshot and the database dump uses that same snapshot, so table, role and job-kind counts describe the same state. Each captured root gets a file count and content digest from prod and from the backup copy in the same run; files changed after the snapshot time are listed, not failed. It stays private. The copy must match it, not only its own export. A missing role, or an empty folder standing in for a populated vault, fails the copy.                             |
| No outbound effects     | Data rules 108-109 and G9; install rules 120-126                            | The probe's positive control runs on a synthetic VM before any prod data exists: the probe reaches a public address there. The rehearsal VM then sits on an isolated network that reaches only its test peers (the second-computer VM). The network also holds a local model fixture that answers chat through the real provider path, and test peers that record receipts for outbound job kinds. A public probe must fail before any worker starts, old or new, and stays failing throughout. A refreshed provider token on the copy could otherwise sign prod out of a connector.                                                               |
| One writer              | Port plan 4.3; data rules 285-286; `docker.rs:172-198`                      | Old and new never run at once. Activation and release check live Docker state, not only the receipt: no running container in the source Compose project, no running container mounting a source volume, no host process holding a file open under a bind-mounted source root, and every external supervisor listed by the inventory disabled. Both sides are rebooted in the proof.                                                                                                                                                                                                                                                                |
| Fence release           | `DOCKER-EXPORT.md:80`; `docker.rs:172-198`                                  | Add `moss-docker-export release-fence <receipt>`. It refuses unless the moved Rust instance is stopped, its user service is removed and it is marked retired. Before Rust writes, it restores the recorded restart policies and networks and starts the old app on the untouched original. After Rust writes, it does the same on the reconciled recovery copy, never the original.                                                                                                                                                                                                                                                                |
| Rollback reconciliation | Port plan 4.2-4.3 (433-437, 453-455); data rules 285-287, G9 (304)          | The original stays frozen and untouched. While every old app container stays stopped, release clones the original database and vault into a TypeScript recovery copy and shows the owner: records written in Rust that the old app will lack, outside effects Rust completed (sends and provider receipts), jobs with uncertain outcome, and connectors whose refresh token rotated in Rust. After the owner accepts, release marks the matching jobs completed in the recovery copy by import record ID and pauses the listed connectors there until the owner reconnects them. Only then does the old app container start, on the recovery copy. |
| Pending work            | Data rules 120-126; `import/mod.rs:373`                                     | The importer reads pg-boss and writes one import record per source job, keyed by source installation and job ID. Known kinds map to Rust kinds; in-flight non-idempotent work becomes needs reconciliation; unknown kinds stay visible history.                                                                                                                                                                                                                                                                                                                                                                                                    |
| Import screen inputs    | `docker_import.rs:69-87`; `import/mod.rs:84-153`, `:266`; port plan 447-449 | The screen offers one placement per captured root in the manifest, and the owner picks the destination of each linked folder. Path columns come from a classified list shipped with the Rust install, built from the module manifests' folder settings, never from the archive. The shared-account flag comes from the install's account mode; when set, the notice shows before approval and to each imported account at first sign-in.                                                                                                                                                                                                           |
| Keep the address        | Data rules 283; `docker_import.rs:221-242`                                  | On the same computer, after the fence is verified, the moved server takes over the old port and the addresses phones use (decision E3). On another computer it stays private as today.                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Stale web app           | `apps/web/src/pwa/register-service-worker.ts:16`; data rules 282-283        | The Rust server answers the old service worker path with a worker that hands unsent drafts to the new page, clears its caches and unregisters, so a phone loads Rust pages on its next visit. Existing push subscriptions and the push signing identity carry over.                                                                                                                                                                                                                                                                                                                                                                                |
| Parity checklist        | `check_first_start.py:9-31`; `modules/*/moss.module.json`                   | One runner, `rust-spike/cutover/parity`, generates its checklist from the manifests and the running server's job kinds, then drives the real API and screens. It reuses the part 18 VMs. Every job kind must succeed on every OS before prod moves. Kinds that need an outside service run against a fixture provider or a test account Ben approves.                                                                                                                                                                                                                                                                                              |
| Chat with tools         | Plan-build section 3                                                        | The chat check passes on the recorded tool call and the row it wrote, never on the model's wording. On fresh installs it uses the cheapest model on the CLI subscription. On the isolated rehearsal network it uses the local model fixture, which drives the same chat, tool and database path.                                                                                                                                                                                                                                                                                                                                                   |
| Rollback after writes   | Data rules 286-287                                                          | Freeze Rust, keep its full data and side-effect receipts as a pinned backup branch, show the watermark and the list of records the old app will not have, reconcile outside effects, then release. Keeping the writes inside the old app needs a reverse converter (decision E1).                                                                                                                                                                                                                                                                                                                                                                  |

**Two rollback definitions.** Port plan 4.3 and its phase 8 kill gate (port plan lines 453-459
and 604-610) name a default rollback and keeping writes made in Rust through a tested reverse
converter. Data rules 285-287 name rollback before Rust accepted writes and rollback after it did.
Both data-rule cases leave the original untouched and resume the old app without the Rust writes
(after writes, on a reconciled recovery copy of the original), so they test the port plan's
default rollback twice with different starting states. They do not test keeping writes. Under E1 (a) the
port plan's gate is amended to the data rules' pair; the amendment goes into the port plan in the
PR that records Ben's ruling, before part 9. Under E1 (b), part 4c builds the converter and the
gate stays as written.

**Determinism boundary.** Every status, report and result renders from records: the fence
receipt, the import report, the reconciliation, the rollback branch record and the parity run
log. No model has a role in the move or the rollback. The one model check is chat with tools,
and it passes on the recorded tool call and row, never on model text. The two-job model budget
is unused.

**Screens.** No new screen is planned. Part 4a's records list, part 4b's rollback reconciliation
and part 5's address takeover reuse the M7 import report and the existing Sharing screen. Part 5b
changes inputs on the existing import screen. If a builder finds a new control is unavoidable, it
stops and asks for a mockup first. Every product PR updates its app-map entries in the same PR.

## Ordered parts

Platform order is Linux, then Windows, then macOS, because the Mac depends on Ben's MacBook.
"Now" means the part can start before phase 7 closes.

| Part / size                                   | Builds                                                                                                                                                                                                                                                                                                                                                                    | Depends on               | Start     | Needs Ben                                                                    | Named proof and why a broken build fails it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | App-map additions                         |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------ | --------- | ---------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| 1 / S Inventory and checklist                 | `moss-docker-export inventory --config <plan>`: reads the catalog, roles, ledgers, job kinds in pg-boss, mounts, captured roots, host units or cron entries that start the Compose project, and host processes with files open under bind-mounted roots, with no fence and a read-only session. Prints counts and names only, no content. Checklist generator for part 6. | Phase 7 parts 16a-c      | Now       | No                                                                           | `phase8_inventory` on a throwaway stack from the last published TypeScript image: the stack keeps serving during and after the run; every table, mount and job kind has a disposition or the run fails. A planted unclassified mount must fail it. A planted systemd unit that runs the Compose project and a planted host writer to a bind-mounted root must both appear.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | None                                      |
| 2 / M Pending work and schedules              | Importer maps pg-boss rows per data rules 120-126 and adds the counts to the reconciliation report.                                                                                                                                                                                                                                                                       | 1                        | Now       | No                                                                           | `phase8_pending_jobs`: planted pending, in-flight, completed-with-receipt and unknown-kind jobs land as one import record, needs reconciliation, suppressed and visible history. A second import adds no duplicate. A non-idempotent in-flight job never runs. Fails if any planted job executes twice or vanishes.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Reconciliation report rows                |
| 3a / M One-writer guard                       | Activation and release check live Compose project membership, containers mounting source volumes, host processes with files open under bind-mounted source roots, and the inventory's external supervisors, in addition to the receipt IDs.                                                                                                                               | 1                        | Now       | No                                                                           | `phase8_one_writer` in a VM: a replacement container started in the source project after export makes activation refuse; a container mounting a source volume makes it refuse; a host process writing to a bind-mounted vault makes it refuse; after a reboot with a planted unit that starts the project or the host writer, activation refuses until it is disabled. Each case is observed passing with the new checks removed.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | None                                      |
| 3b / M Default rollback, before writes        | `release-fence`, the retired mark on the Rust instance, and the 4.3 old-runner check. Old images and volumes are kept from the box's image cleanup.                                                                                                                                                                                                                       | 3a                       | Now       | No                                                                           | `phase8_rollback_before_writes` in a VM: export, import, activate, make no Rust write, verify Rust recorded no accepted writes or effects, roll back. The old app starts on data whose digest matches the pre-export digest; Rust cannot start again. Reboot both sides; still one writer. The old runner started against a copy with Rust ledger rows ignores them. Fails if both ever run.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | `app_import_rolled_back`                  |
| 4a / M Rollback after writes: branch and list | Freeze Rust, pin a verified backup of the Rust branch with its side-effect receipts, record the watermark and list the records written after it (per module counts and record IDs, shown to the owner, never logged with content).                                                                                                                                        | 3b; phase 7 part 4       | Now       | No                                                                           | `phase8_rollback_after_writes`: writes in three modules after activation appear in the list; the branch restores on its own and shows them. A write made after the freeze is refused. Fails if the list misses a planted write.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Records list on the import report         |
| 4b / M Rollback reconciliation                | The release steps from the rollback reconciliation seam: all old app containers stay stopped, recovery copy cloned from the original, owner acceptance, jobs marked completed and rotated connectors paused in the recovery copy, then the app container starts on the copy. Tested on the real published TypeScript image.                                               | 4a                       | Now       | No                                                                           | `phase8_rollback_reconcile`: the original's digest is unchanged afterwards; a send completed in Rust is not sent again by the resumed app; a connector whose refresh token rotated in Rust makes no refresh with the stale token and is listed for reconnect; an uncertain job waits for the owner. A reboot before acceptance starts no old app container. Fails if the planted send repeats or the original changes.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Rollback reconciliation rows              |
| 4c / L Reverse converter (only if E1 b)       | Copies Rust writes after the watermark into the old app's database and vault and prints what it cannot carry.                                                                                                                                                                                                                                                             | 4a; E1 (b)               | After E1  | E1                                                                           | `phase8_reverse_converter`: planted writes in every ported module reach the old app or appear in the cannot-carry report; ciphertext, queue and vault formats verified per module.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Reverse-converter report                  |
| 5 / M Keep the address and clients            | Same-computer takeover of the old port and addresses after the fence check. Service worker replacement. Client inventory: phone browser, installed web app, push, Trail Marker, the Android delivery app, Meetings companions. Each gets works, signs in again, or re-pairs.                                                                                              | 3a; E3                   | Now       | E3                                                                           | `phase8_address_takeover`: a phone-sized browser that installed the old web app and its worker loads Rust pages after the move with no stale page; an unsent draft typed before the move survives; an upload interrupted at the move resumes and the stored bytes match; a push sent after the replacement reaches the pre-move subscription under the same signing identity; a companion reconnects after its session expires. A takeover with an unfenced source refuses. Fails if any of these is lost silently.                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Updated Sharing and remote-access entries |
| 5b / M Import screen inputs                   | The import screen offers a placement per captured root and a linked-folder choice, applies the shipped classified path-column list, and sets the shared-account flag from the install's account mode.                                                                                                                                                                     | Phase 7 part 16c         | Now       | Mockup if a new control is needed                                            | `phase8_import_screen_inputs` through the real screen: an archive with a second captured root and two accounts imports; a planted stored folder setting resolves to the destination the owner picked; the shared-account notice shows before approval and to each imported account at first sign-in. Fails on a placement error or a setting still pointing at the Docker path.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Import screen entries                     |
| 6a / M Parity runner, Linux                   | `rust-spike/cutover/parity`: sign-in, chat with tools, one read and one write per module, one job per job kind, backup created and verified on the final package, restore on a second VM, a fresh owner opening real Today, phone access over sharing. Runs on fresh Ubuntu 24.04 and Fedora VMs with the combined CI-built packages.                                     | 1; phase 7 part 13       | Now       | Test accounts for kinds with no fixture                                      | `phase8_parity_linux`: every generated row passes. A job kind with no fixture and no approved test account leaves the gate incomplete; nothing defers to prod. Fails if the generated list has fewer job kinds than the manifests.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | None                                      |
| 6b / S Parity, Windows                        | The same runner on the Windows 11 VM, standard user, final package.                                                                                                                                                                                                                                                                                                       | 6q; 6k; phase 7 part 15  | Now       | No                                                                           | `phase8_parity_windows`. Also repeats service, sharing and uninstall on the final build.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | None                                      |
| 6c / S Parity, macOS                          | A Mac run sheet for the runner, then Ben's run in the macOS VM on his MacBook.                                                                                                                                                                                                                                                                                            | 6q; phase 7 part 18 Mac  | After Mac | Yes: MacBook run                                                             | `phase8_parity_mac`. Unsigned counts for the prod move gate (E4).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | None                                      |
| 7 / S Rehearsal copy                          | The outbound probe proved on a synthetic VM first. A rehearsal backup and reference inventory of prod at one capture point. Then an isolated-network VM with the local model fixture and receipt-recording test peers, a throwaway stack on prod's exact image ID, the rehearsal backup restored into it, prod's keys added privately.                                    | 1; 6h                    | Now       | Yes: approve the read-only prod inventory and copying prod's backup and keys | `phase8_rehearsal_copy`: the synthetic VM's probe succeeds, then the rehearsal VM's probe fails; the copy matches the prod reference inventory on image ID, roles, mounts, captured roots, counts and per-root file digests. A missing role, or a populated vault replaced by an empty folder in a test run, fails it. Proof is counts and digests only.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | None                                      |
| 8 / M Rehearsal                               | On the copy: exporter, import through the real app screen, reconciliation, activation, moved-copy checks on real data, a second computer through the app, all rollback cases, reboots. Run twice from a fresh copy; the second run times each step to size prod's downtime.                                                                                               | 2, 3b, 4a, 4b, 5, 5b, 7  | Now       | Yes: sign in once on the copy; read the report                               | `phase8_rehearsal`: real-data row and file digests match; every account signs in, or completes a recovery the account owner controls, and old sessions either carry over or are all revoked; one read per module, chat with tools through the local model fixture, and one job per kind on the isolated copy, each outbound kind completing against a test peer that records its receipt; a second VM adds the moved server through the app, compares the certificate code and opens Today; every rollback case passes. Client crossing (moved here from part 5): through export, import and activation on the copy, a phone-sized browser with the real old installed app loads Rust pages and the chat drawer shows the old draft; an upload interrupted before the move resumes after it; a companion signs back in; a push reaches a subscription made before the move, including one sealed under a retired AI key. Fails on any unmatched digest or stranded account. | None                                      |
| 9 / S Runbook and go                          | Prod runbook, with prod-specific values kept outside the repository. Readiness check: kill gate, decisions, feed key, a verified independent backup off the box.                                                                                                                                                                                                          | 6a-c, 8; phase 7 part 19 | After 19  | Yes: approve the window                                                      | Report only. Coordinator records the kill gate result. Ben approves or picks a fix plan.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | None                                      |
| 10 / M Prod move                              | Run the runbook on Ben's prod: fence, export, import, reconciliation, Ben approves, activate, address takeover, clients, Ben's MacBook connects through the app.                                                                                                                                                                                                          | 9; E5 feed key           | After 9   | Yes: present, holds recovery words, MacBook                                  | `phase8_prod_move`: the moved prod's digests match the export, every account is accounted for, phone and MacBook reach it, a backup verifies. The old Docker install stays fenced across a reboot.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | None                                      |
| 11 / S Observe                                | First real run of each job kind on prod, connector refreshes, phone and companion use, scheduled backups. The original install, the snapshot, old images and volumes are kept.                                                                                                                                                                                            | 10                       | After 10  | Answers sign-in prompts                                                      | `phase8_observe`: each job kind's first prod run is recorded; any failure opens a fix part.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | None                                      |
| 12 / S Phase exit                             | Phase 8 report with every proof, the app-map check, what stays unproven, the retention handoff and the go plan for phase 9. The go plan names the part that ships the 4.1 move notice (under either E6 choice) and the owner of TypeScript security fixes through the support window.                                                                                     | 11                       | After 11  | No                                                                           | Report only. Names the date the 4.1 support window ends and confirms an independent recovery copy verified.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Final app-map check                       |

**Kill gate after part 1.** The coordinator reads the inventory of a stack built from the last
published TypeScript image. If it finds a table, mount or job kind with no disposition, or a job
kind that part 2 cannot map, stop and resize parts 2 and 8 before anything else depends on them.
Part 7 repeats the check against the prod reference inventory.

**Prod data stays private.** Parts 7, 8, 10 and 11 keep real data on the box. Their proofs carry
counts, digests and pass or fail lines only. No real-data file goes under the shared proof link
folder, into the repository or into an artifact.

**Retention.** The original Docker install, the frozen snapshot, old images and volumes stay until
the owner approves deleting them, and never before the 4.1 support window ends: two supported
Rust releases and 90 days after the Rust release, whichever is later (port plan 421-427 and
460-461). Before any deletion, an independent recovery copy is restored and verified.

## Parity gaps (JS-466)

Part 6a (PR 4553, `rust-spike/cutover/parity`) ran on fresh Ubuntu and Fedora with the CI-built
packages: 27 pass, 15 fail, 83 incomplete, identical in both pairings. This section sorts the 98
failing and incomplete rows by cause and adds the parts that close them. Runner code is cited by
path on PR 4553, because the branch is not on `main` yet.

### Gap table

Rows: F = fail, I = incomplete. Every row id appears in exactly one line; the counts add to 15 F
and 83 I. The 78 job rows are listed by kind in the appendix below.

| Finding                                                 | Rows           | Cause class                                | Owning part      | Size    | Proof that closes it                                                                                         | Needs Ben                |
| ------------------------------------------------------- | -------------- | ------------------------------------------ | ---------------- | ------- | ------------------------------------------------------------------------------------------------------------ | ------------------------ |
| Optional modules cannot install (HTTP 400, no registry) | 12 F           | Real product gap                           | 6f (new)         | M       | `phase8_install_bundled`, then each optional module's read and write rows pass with read-back                | E7                       |
| Chat gives sample replies only                          | 1 F            | Real product gap                           | 6g, 6i, 6j, 6k   | S+M+M+M | `chat-tools`: a real chat turn on the transport 6g picks, with the tool's unique row read back               | 6g mockups and criterion |
| A fresh owner's Today shows sample data                 | 1 F            | Real product gap                           | 6l, 6m (new)     | S + M   | `today-real` as rewritten by 6l: each former sample block reacts to planted data or a real click             | 6l look check            |
| People write returns HTTP 500                           | 1 F            | Real product gap (old app has it too)      | JS-467 (PR 4554) | S       | A uniquely named person created with no notes folder is fetched back by its id with the same name            | No                       |
| Restore on a second VM not driven                       | 1 I            | Runner or test-setup gap                   | 6o (new)         | M       | `restore-second-vm` passes through the desktop app's restore screen on the second VM                         | No                       |
| Phone sharing needs the system permission prompt        | 1 I            | Runner or test-setup gap                   | 6o (new)         | M       | `phone-sharing` passes: sharing turned on through the server, the second VM reaches the server               | No                       |
| Notes, connectors and web research writes               | 3 I            | Runner or test-setup gap                   | 6n (new)         | S       | Notes and connectors writes read back; web research becomes a read-only row in the kill gate                 | E9                       |
| Job rows never attempted                                | 78 I           | Runner gap, plus one shared missing piece  | 6d, 6e, 6r, 6s   | S+M+M+M | Every job row passes on a kind-specific result, never on "the job finished"                                  | E8, E9                   |
| Model and push job kinds lack fixtures on fresh VMs     | (28 of the 78) | One shared missing piece                   | 6h, 6r (new)     | M + M   | The model fixture and push peer run on the fresh-install VMs; 6r's rows then pass against them               | No                       |
| Six kinds no fixture covers                             | (6 of the 78)  | Needs a new fixture, or an outside account | 6p (new)         | M       | Each of the six runs and shows its own result against a local fixture, or Ben rules a drop or a test account | E8; services B-C         |

The last two lines are subsets of the 78 job rows, so they add no rows to the totals.

### What each cause is

**Optional modules (12 F).** Install asks for a registry and answers 400 when the server has
none (`module_admin.rs:250-255`, `module_sources.rs:62-66`). The catalog screen
(`/api/modules/catalog-view`) answers 200 but flags a source error when the registry file is
missing (`module_catalog_view.rs:46-48`, `:62-67`, `:78`), so the owner sees no way to add them. The package
already carries the six optional modules: the release compiles them into the bundle
(`module-publisher/src/release.rs:227-233`, `:267-279`) and first start writes their bytes into
the package cache (`module-host/src/bundle.rs:170-182`), but only default items are installed
(`bundle.rs:139-143`, `:184-206`). The registry spec promised the missing step: optional modules
"are bundled but not installed until someone asks" (registry design spec line 402). Phase 6 left
production registry publication out of scope (phase 6 exit report line 82), and no later part
published one. Once install works, seven more rows surface: the runner has no write probe for any
of the six modules and no read probe for meals (`parity_core.py` WRITES and READS tables), so 6f
adds them.

**Chat (1 F).** The server uses the real chat path only when started with `--runner`
(`shell/app/src/main.rs:78-92`, `:255`); otherwise it answers from sample data. No launcher or
package passes the flag or ships `moss-runner`. The runner reads each account's program and model
from a configuration file at start (`agents/src/bin/moss-runner.rs:92-124`), while module AI reads
the provider and model tables (`module_ai.rs:64-69`, `:102-110`). No owner route or screen writes
those tables; only tests insert them (`module-host/tests/meetings_server.rs:633`). Agent sign-in
does not exist (phase 3 report, not-proven list). Windows has no chat path: the server's transport returns an error (`runner_data.rs:283-285`), the runner binds a Unix listener only (`moss-runner.rs:148`), and the tool gateway exits on Windows (`agents/src/bin/moss-tool-gateway.rs:171-174`). The runner's chat row calls nothing and fails by
design (`parity_core.py` `run_chat`). Port plan 3.5 and phase 3 owned chat, and the phase 3 report
disclosed these gaps honestly. The wrong claim is this plan's chat seam, which assumed a fresh
install could chat on the CLI subscription.

**Today (1 F).** `/api/today` always returns sample data, even with the runner
(`runner_data.rs:385-392`). On screen, that feeds only the hero greeting, the quick actions and
the quiet line (`shell/ui/src/today.rs:28-58`). The calendar timeline, commitments, briefings and
goals sections are already real module sections; the calendar one reads the saved day plan and
events (`modules/calendar/ui/src/today.rs:112-126`). The old Today has no single endpoint: about
46 files under `apps/web/src/today` compose it from module routes. Port plan phase 4 owned Today;
the phase 4a and 4b reports labelled it sample data, and no later phase replaced the remaining
sample blocks. This plan's inherited "fresh owner opening real Today" item treated it as a
re-run, which was wrong. In the old app the quiet line is fixed copy shown only while the personal sections are empty (`apps/web/src/today/today-quiet-line.tsx:4-9`), and the Rust quick-action buttons have no click handlers (`shell/ui/src/today.rs:125-131`). The runner's check (a planted task must appear in `/api/today`) assumes
a design nobody chose, so 6l rewrites it.

**People write (1 F).** Inferred from code, not reproduced. The Rust create path reads and writes
the People folder with no folder check (`modules/people/src/notes_service.rs:155-172`) and the
route maps any error to 500 (`routes.rs:33-34`, `:98-100`). The old app does the same: create with
no folder throws an unmapped error (`packages/people/src/routes.ts:78-87`, `:327-345`) that the
central handler turns into 500 (`apps/api/src/error-handling.ts:197-203`). The port is faithful,
but a fresh owner still cannot add a person. JS-467 (PR 4554) fixes it as a product bug: a person
can be created before a notes folder is chosen. The 6q rerun confirms the row.

**Restore and sharing (2 I).** Phase 7 part 18 proved both on real desktops (restore: Linux
report line 36, Windows line 42; sharing: Linux line 39, Windows line 46). New-computer restore
exists only in the desktop app (`shell/connect/src/restore.rs`, `--entry restore` at
`shell/connect/src/main.rs:306`). The `moss-backup` tool has no new-computer restore command
(`backup/src/bin/moss-backup.rs:73-120`), and the server route restores only that machine's own
backups. Phase 7 drove the app's restore screen with `rust-spike/backup/tools/restore-browser.mjs`.
Sharing goes through `PUT /api/network` (`network/src/web.rs:92`), whose firewall step asks for
permission through `pkexec` (`network/src/firewall.rs:1404`); phase 7 used
`shell/tools/phase7_sharing_firewall.py` with the firewall change as explicit test setup. The
runner did not reuse either.

**Notes, connectors and web research (3 I).** The runner passes a write on its HTTP status alone
(`parity_core.py` module rows). Notes: `PUT /notes-source` with a test folder, then read the
setting back. Connectors: an IMAP test connection answers 200 even when sign-in fails
(`modules/connectors/src/imap.rs:50-77`), so the probe adds an account and reads it back. The mail and Plaid stand-ins (`rust-spike/standins`) work only in a debug build: the release server refuses them (`shell/app/src/modules.rs:426-430`, `:622-626`), and the packages are release builds (`shell/build.sh:35`). Decision E9 settles how stand-in-backed rows prove. Web research has no write: `POST /read` reads a page
(`modules/web-research/src/lib.rs:29-40`), and a blocked address still answers 200 with a skipped
result (`module-host/src/public_web.rs:316-344`). The release resolver refuses private addresses (`public_web.rs:47`, `:131`), so a page served from a test VM fails. Its row becomes a read-only row that must return the content of a stable public page (service C), and kill gate item 2 records the exception.

**Jobs (78 I).** The runner marks every job row incomplete without trying a trigger (`parity_core.py` job rows), so the 78 are first a runner gap. Some kinds already have a trigger: News exposes `POST /refresh`, and its installed test follows the queued work to its result (`modules/news/host/tests/installed.rs:687-706`). The shared missing piece is narrower: the Rust queue has no HTTP route that lists or starts a job
(`platform/jobs/sql/0001_queue.sql`; worker start in `module-host/src/worker.rs`). Its row policy
already lets the app read its own job rows, so a read-only owner status route fits the existing
rules. A finished job does not prove the work happened: the worker marks a job completed whenever
the handler returns success and drops its reply (`module-host/src/jobs.rs:263-275`), and Meetings
returns success with a failed status when transcription is unavailable
(`modules/meetings/src/ring_import.rs:43-51`, `:122-125`). So each job row must check its own result (a row,
a transcript, a receipt). Most manifest kinds declare no trigger, so each needs a named way to
start it. Optional-module kinds exist only once the module is installed, because the worker loads declarations from installed, unblocked modules only (`module-host/src/jobs.rs:226-232`), so those rows wait for 6f. The runner compares its checklist with the server's kinds only when given them, and the
Linux guest does not pass them (`guest_linux.py`), so a shipped kind missing from the checklist
goes unnoticed. The 38 TypeScript host queues carry `rust: []` in the classification data, which
part 1 authored by reading, not by running. Spot greps found no Rust code for reminders, push
delivery, workflow steps, scheduled reads or the user export build. The desktop app checks for
updates at launch (`shell/connect/src/main.rs:479-482`); whether that replaces the old scheduled
upgrade check is a 6d question. The other host queues were not checked one by one. Port plan 3.3
promised a test comparing every schedule with the old list; it was not built. Three kinds part 1 filed under "no outside service" reach out when they have work: the push summary sends a web push (`packages/notifications/src/push-worker.ts:309`), a scheduled read asks the model for its report (`packages/chat/src/scheduled-reads/report-generation.ts:75`), and the vault sweep embeds new files (`module-host/src/memory_vault.rs:353`). The appendix moves them, and each job row plants enough data for its kind to do real work.

### Install fork (E7)

The brief offered two options; a third fits the spec better.

| Option                                                | For                                                                                          | Against                                                                                                                       |
| ----------------------------------------------------- | -------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| (a) Ship a default registry in the package            | The end state for updates and third-party modules                                            | Needs a published, signed production registry, which does not exist; a fresh install offline still cannot add finance         |
| (b) Point the test machine at a test registry         | No product change; phase 6 already proved registry installs                                  | Hides the gap: a real owner still cannot install finance; the parity row would pass on a setup no user has                    |
| (c) Install an optional module from the bundled cache | Keeps the spec's promise; works offline; bytes and signatures already checked at first start | Crosses a line `bundle.rs:17-19` draws on purpose (bundled installs only before any registry is seen); needs a spec amendment |

Recommendation: (c). An admin can install a cached optional first-party module through the
normal review screen, with the same checks bootstrap runs (`bundle.rs:117-135`), only while the
install has never seen a registry. Removing every registry from settings does not count: the
registry's replay and revocation history stays (`module-host/src/registry_manager.rs:75-91`), and
the bundled installer already refuses once that history exists (`bundle.rs:42-45`). The registry
spec 4.6 gets an amendment line in the same PR. 6f proves the rule with a negative control: on
two fresh instances, the same never-installed module installs from cache on the untouched one and
is refused for registry history on the one where a registry was added, refreshed and removed.
Default if Ben does not answer: (c).

### Stand-ins on the final package (E9)

The release server refuses the mail and Plaid stand-ins, which back the connectors write and the
10 stand-in job rows.

- (a) Ben approves test accounts (a test mailbox, a test Google account, the Plaid sandbox). The
  shipped package runs unchanged, but the rows depend on outside services.
- (b) The stand-in rows run on a debug build of the same commit, beside the release run, and kill
  gate item 2 records the exception. No accounts, but those rows do not test the shipped binary.

Recommendation: (a) for mail, because a test mailbox is cheap and the shipped mail path is what
real owners hit; (b) for Google and Plaid, whose sandboxes need developer sign-ups. Default if Ben
does not answer: (b) for all, recorded in the gate.

### New parts

They slot between 6a and 6b. 6b and 6c wait for 6q, because the same gaps would fail on Windows
and macOS and the run would only repeat 6a's result. 6b also waits for 6k.

| Part / size                                                     | Builds                                                                                                                                                                                                                                                                                                                                                                                                                                                | Depends on                                     | Needs Ben                            | Named proof and why a broken build fails it                                                                                                                                                                                                                                                                                                                               | App-map additions                  |
| --------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- | ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| 6d / S Job inventory and dispositions                           | Inventory only. For each of the 78 kinds: its Rust counterpart, how it starts (route, schedule or event), the data it needs planted, its fixture and the result its row checks. Each host kind is ported (named), dropped (E8) or missing. Each missing port gets its own build part added to this plan. The checklist generator reads the E8 rulings. The guest passes the server's kinds to the runner. The port plan 3.3 schedule comparison test. | 6a                                             | E8 for any drop                      | `phase8_job_dispositions` fails on a planted unmapped TypeScript queue and on a planted server kind missing from the checklist. The schedule test fails when a schedule is removed or changed while its kind stays. All observed failing.                                                                                                                                 | None                               |
| 6e / M Job status route, runner job framework, no-outside batch | A read-only owner route listing the caller's job runs by kind and outcome, under the existing job row policy. The runner's job framework: plant data, start the kind by its 6d trigger, wait on the route, check the 6d result. Rows for the 34 kinds that need no outside service; optional-module kinds after 6f.                                                                                                                                   | 6d; 6f; the build parts 6d opens               | No                                   | The 34 rows pass. A planted handler that returns success with a failed status must fail its row. A second account sees none of the first account's runs (separate assertion).                                                                                                                                                                                             | Job status entry if shown          |
| 6f / M Install bundled optional modules                         | E7 (c): admin install of a cached optional first-party module on an install that has never seen a registry; the catalog screen lists cached modules. Read and write probes with read-back for the six modules. Registry spec amendment.                                                                                                                                                                                                               | 6a; E7                                         | E7                                   | `phase8_install_bundled` on a fresh VM with the network blocked: the six install through the real screen and their rows pass. A tampered cached package refuses. Negative control on two fresh instances: the same never-installed module installs on the untouched one and is refused for registry history on the one where a registry was added, refreshed and removed. | Module catalog and install entries |
| 6g / S Spec: chat on a fresh install                            | Spec with mockups: choosing an AI provider and model, agent sign-in for the CLI subscription, how the choice reaches the runner's per-account configuration, and whether the fresh-install chat check uses the subscription or the model fixture (the chat seam above says subscription).                                                                                                                                                             | 6a                                             | Yes: mockups and the chat criterion  | Spec approved. No code.                                                                                                                                                                                                                                                                                                                                                   | Listed in the spec                 |
| 6h / M Fixtures on fresh-install VMs                            | The local model fixture and the push test peer, provisioned for the fresh-install VMs. Part 7 reuses them on the rehearsal network.                                                                                                                                                                                                                                                                                                                   | 6a                                             | No                                   | A smoke call to each fixture from a fresh VM records a receipt. Stopping a fixture makes the smoke call fail.                                                                                                                                                                                                                                                             | None                               |
| 6i / M Package and start the chat runner                        | The packages ship `moss-runner` and start the server with the runner as a supervised service, writing its per-account configuration from the 6g choice. The runner's chat row sends a real chat turn.                                                                                                                                                                                                                                                 | 6g; 6h                                         | No                                   | `chat-tools` on a fresh Linux VM, on the transport 6g picks: with the model fixture, the fixture records the selected model; with the subscription, the run records the signed-in agent. Either way the tool's unique row is read back. Fails if the server answers from sample data.                                                                                     | None                               |
| 6j / M AI model settings and agent sign-in                      | The screens from 6g, writing the provider and model tables through the owner's own access and updating the runner's configuration.                                                                                                                                                                                                                                                                                                                    | 6g; 6i                                         | No                                   | Through the real screen: the chosen model drives a module AI job and a chat turn, both seen at the fixture. The same account fails a chat turn before sign-in and succeeds after it. A second account cannot read the first one's provider secret. Fails if the tables are only test-seeded.                                                                              | Model settings and sign-in entries |
| 6k / M Windows chat                                             | The Windows chat path end to end: the server's transport, a runner daemon without a Unix listener, the tool gateway, and their service packaging in the Windows installer.                                                                                                                                                                                                                                                                            | 6i                                             | No                                   | `chat-tools` on a fresh Windows VM from the installer, same assertions as 6i. Fails if any of the three pieces is missing.                                                                                                                                                                                                                                                | None                               |
| 6l / S Spec: real Today                                         | Which remaining sample blocks (hero, quick actions, quiet line) port and what each reads, from the old Today; the rewritten `today-real` check.                                                                                                                                                                                                                                                                                                       | 6a                                             | Yes: look check                      | Spec approved. No code.                                                                                                                                                                                                                                                                                                                                                   | Listed in the spec                 |
| 6m / M Real Today                                               | The blocks from 6l, replacing the sample hero, quick actions and quiet line. The calendar, commitments, briefings and goals sections stay as they are.                                                                                                                                                                                                                                                                                                | 6l                                             | No                                   | `today-real` through the real screen: each replaced block reacts to planted data (the quiet line shows on an empty account and disappears once data is planted), and each kept quick action is clicked through to its saved effect. Fails if any block shows sample text or a button does nothing.                                                                        | Today entries                      |
| 6n / S Runner setup writes                                      | The runner chooses a test notes folder and adds a mail account per E9; notes and connectors writes read back; web research's row becomes a read-only row against a stable public page.                                                                                                                                                                                                                                                                | 6a; E9                                         | E9                                   | The three rows pass. Removing the notes folder setup fails the notes write; a wrong mail password fails the connectors write; a private address fails the web research row.                                                                                                                                                                                               | None                               |
| 6o / M Runner restore and sharing                               | Restore on the second VM through the desktop restore screen, reusing `restore-browser.mjs`. Sharing with a test-VM permission rule as explicit setup, then a probe from the second VM.                                                                                                                                                                                                                                                                | 6a                                             | No                                   | `restore-second-vm` and `phone-sharing` pass. A wrong recovery phrase must fail restore; sharing off must fail the probe.                                                                                                                                                                                                                                                 | None                               |
| 6p / M Fixtures for the six uncovered kinds                     | Per kind, from 6d: recording import adapts the local speech server (`module-host/tests/transcribe_service.rs`); capture upkeep adapts the planted grant (`modules/meetings/host/tests/capture.rs`); news refresh and revalidate get a local feed fixture; the upgrade check and module build follow their 6d disposition. Kinds Ben rules dropped are exempt.                                                                                         | 6d; 6e; 6f; 6h                                 | E8 for drops; services B-C if needed | Each kept kind runs through the 6e framework and shows its own result. Stopping a fixture must fail its row.                                                                                                                                                                                                                                                              | None                               |
| 6r / M Model and push job batch                                 | Rows for the 28 kinds that need the model fixture or the push peer, through the 6e framework. Optional-module kinds after 6f.                                                                                                                                                                                                                                                                                                                         | 6e; 6f; 6h; 6i                                 | No                                   | The 28 rows pass. Stopping the model fixture fails a model row; stopping the push peer fails a push row.                                                                                                                                                                                                                                                                  | None                               |
| 6s / M Stand-in job batch                                       | Rows for the 10 stand-in kinds through the 6e framework, on the build E9 picks.                                                                                                                                                                                                                                                                                                                                                                       | 6e; 6f; E9                                     | E9                                   | The 10 rows pass. A wrong stand-in or account credential fails its row.                                                                                                                                                                                                                                                                                                   | None                               |
| 6q / S Linux parity rerun                                       | 6a's runner on fresh Ubuntu and Fedora with the new packages.                                                                                                                                                                                                                                                                                                                                                                                         | 6e, 6f, 6i, 6j, 6m, 6n, 6o, 6p, 6r, 6s; JS-467 | No                                   | `phase8_parity_linux`: every row passes, stand-in rows as ruled under E9. This closes 6a.                                                                                                                                                                                                                                                                                 | None                               |

Parts 6d, 6f, 6g, 6h, 6l and 6o can start at once; 6n starts once E9 is ruled.

### Job dispositions (6d)

Part 6d is inventory only. `rust-spike/cutover/parity/phase8-job-dispositions.json` holds one row
for each of the 78 kinds: its Rust counterpart, how it starts, the data to plant, its fixture and the
result its row checks. It was written by reading the code, and the 6e, 6r and 6s rows confirm each
entry by running it. `phase8_job_dispositions.py` keeps it honest (see below).

| Disposition | Count | Meaning                                                                                                             |
| ----------- | ----- | ------------------------------------------------------------------------------------------------------------------- |
| Ported      | 44    | 40 manifest kinds, plus 4 host kinds that Rust folded into a named kind or crate                                    |
| Missing     | 34    | No Rust counterpart found. Each has its own part below                                                              |
| Dropped     | 0     | Only Ben can rule a drop (E8). The checklist reads `phase8-e8-rulings.json`; no row leaves it until a drop is ruled |

Findings that change the plan:

- The 78 miss queues the TypeScript source declares. Finance has 10 write queues beyond its two
  kinds, and the archived Job Search module has 10 queues and 2 schedules. They are listed as
  extra TypeScript queues in the data file and carry E8-7 and E8-8.
- `integrations.classifier-prepare` is declared in Rust but nothing queues or handles it.
  `proactive-scan-source` is queued by Rust but nothing consumes it.
- Of the 38 host queues, 4 have a Rust counterpart (the two email refresh steps, the Google
  sync continuation, and the classifier sort). The other 34 do not.
- The packaged server has no way to list its own job kinds. The guest passes the kinds its
  shipped manifests declare, or a file given with `--server-kinds`. 6e's job status route lets the
  guest ask the running server instead.
- Port plan 3.3 schedule comparison: `phase8_job_schedules.py` compares every TypeScript cron
  with the Rust cron for the same kind. Eleven TypeScript schedules have no Rust one (nine host schedules and two Job Search ones, listed in
  `phase8-job-schedules.json`); each belongs to a missing port above.

#### Missing job ports

Every part here needs a fixture from 6h or 6i, and proves through the 6e framework (6r for model
and push kinds). Size follows complexity: S needs no fixture, M needs one.

| Part / size | Builds the Rust counterpart of                                                                                               | Proof fixture | E8   |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------- | ---- |
| 6u01 / S    | `ai-purge-activity-detail`: the row is gone and newer rows stay                                                              | none          |      |
| 6u02 / S    | `ai-purge-audit-log`: the row is gone and newer rows stay                                                                    | none          |      |
| 6u03 / M    | `calendar.day-plan-apply`: the event exists at the calendar service                                                          | standin       |      |
| 6u04 / M    | `chat.archive-day`: the day's archive file exists with both turns, a person's file is untouched                              | none          |      |
| 6u05 / M    | `chat.deliver-reminder`: the push peer records one receipt                                                                   | push          |      |
| 6u06 / M    | `chat.embed-turn`: the turn has an embedding row                                                                             | model         |      |
| 6u07 / M    | `chat.extract-facts`: a memory fact row                                                                                      | model         |      |
| 6u08 / M    | `chat.heartbeat-beat`: a heartbeat entry row from the model                                                                  | model         |      |
| 6u09 / M    | `chat.heartbeat-notify`: the push peer records one receipt                                                                   | push          |      |
| 6u10 / M    | `chat.heartbeat-sweep`: a beat job queued for the owner                                                                      | model         |      |
| 6u11 / M    | `chat.notify-reminder`: a notification row for the reminder                                                                  | push          |      |
| 6u12 / S    | `chat.purge-classifier-shadow-records`: the record is gone                                                                   | none          | E8-3 |
| 6u13 / M    | `chat.scheduled-read`: a report row from the model                                                                           | model         |      |
| 6u14 / M    | `chat.scheduled-read-bookkeeping`: a stuck read finishes as failed, its next run moves; build with 6u13, after 6u05 and 6u11 | none          |      |
| 6u15 / M    | `chat.summarize-conversation`: a summary row                                                                                 | model         |      |
| 6u16 / M    | `chat.voice-request`: a reply row from the model                                                                             | model         |      |
| 6u17 / S    | `diagnostics.log_purge`: the row is gone and newer rows stay                                                                 | none          |      |
| 6u18 / S    | `export.build`: an export file listing both                                                                                  | none          | E8-4 |
| 6u19 / S    | `export.cleanup`: the file is gone                                                                                           | none          | E8-4 |
| 6u20 / M    | `goals-memory-sync`: a memory entry for the goal, found by its alias                                                         | none          |      |
| 6u21 / -    | `goals-memory-sync-reconcile`: dropped, nothing queues it                                                                    | none          | E8-9 |
| 6u22 / M    | `integrations.classifier-prepare`: the connection is ready to sort                                                           | model         |      |
| 6u23 / M    | `module-build`: a built package                                                                                              | uncovered     | E8-1 |
| 6u24 / M    | `notifications.digest.compose`: a digest row summarising both                                                                | model         |      |
| 6u25 / M    | `notifications.push.deliver`: the push peer records one receipt                                                              | push          |      |
| 6u26 / M    | `notifications.push.summary`: the push peer records one summary receipt                                                      | push          |      |
| 6u27 / S    | `platform.module-control`: the module changes state                                                                          | none          | E8-1 |
| 6u28 / M    | `proactive-scan-source`, part a: switch refresh to the real queue, scanner, schedule, tasks provider: a card row on Today    | none          |      |
| 6u28b / M   | `proactive-scan-source`, part b: calendar, notes and email providers: a card per source                                      | none          |      |
| 6u29 / S    | `rls-probe`: the probe reports the row rules hold                                                                            | none          | E8-2 |
| 6u30 / S    | `system.focus-judgment-purge`: the row is gone                                                                               | none          |      |
| 6u31 / M    | `system.upgrade-check`: an upgrade record naming that version                                                                | standin       | E8-5 |
| 6u32 / S    | `system.upgrade-notify`: a notification row                                                                                  | none          | E8-5 |
| 6u33 / S    | `workflow.step.deadletter`: a dead-letter row                                                                                | none          | E8-6 |
| 6u34 / S    | `workflow.step.execute`: the step shows its result                                                                           | none          | E8-6 |

### Outside accounts and services

No account was created. These would need Ben's approval if a local fixture cannot stand in:

- A. A CLI subscription sign-in on the test VMs, if 6g keeps the fresh-install chat check on the
  real subscription rather than the model fixture.
- B. A transcription service for meeting recording import, and the meeting capture companion app.
- C. Public news feeds and Reddit, and the public code host for the upgrade check. These need no
  account but reach the outside network; 6p's default is local fixtures.

An approved account only gives access. A row still closes only when its job runs and shows its
result.

### Appendix: the 78 job rows

Fixture classes come from the classification data (`rust-spike/backup/data/phase8-classification.json`).

| Group                | Manifest kinds | Host queues | Total |
| -------------------- | -------------- | ----------- | ----- |
| No outside service   | 16             | 18          | 34    |
| Model fixture        | 13             | 10          | 23    |
| Stand-in exists      | 7              | 3           | 10    |
| Push test peer       | 0              | 5           | 5     |
| No fixture covers it | 4              | 2           | 6     |
| Total                | 40             | 38          | 78    |

- No outside service, manifest: backtrack.upkeep; calendar-cache-evict-event; connectors
  calendar-monitor, email-monitor, email-refresh-sweep, google-sync-sweep;
  meetings.recording-notice; memory.vault-ingest-tick; notes.sync,
  notes.sync-tick; people person-index, sync-person-memory; tasks-deferred-status,
  tasks-recurrence; wellness-export, wellness-medication-reminder.
- No outside service, host: ai-purge-activity-detail, ai-purge-audit-log, chat.archive-day,
  chat.purge-classifier-shadow-records, chat.scheduled-read-bookkeeping,
  connectors.email-refresh-dispatch, diagnostics.log_purge, export.build, export.cleanup,
  goals-memory-sync, goals-memory-sync-reconcile,
  platform.module-control, proactive-scan-source, rls-probe, system.focus-judgment-purge,
  system.upgrade-notify, workflow.step.deadletter, workflow.step.execute.
- Model fixture, manifest: backtrack.index; briefings-run, briefings-run-now;
  commitments-email-judgement, commitments-extraction; meals-log-estimate, meals-meal-job,
  meals-plan-day; meetings.recording-memory, meetings.stop-summary; memory.reembed-step, memory.vault-ingest-nudge, memory.vault-ingest-sweep.
- Model fixture, host: chat.embed-turn, chat.extract-facts, chat.heartbeat-beat,
  chat.heartbeat-sweep, chat.scheduled-read, chat.summarize-conversation, chat.voice-request,
  integrations.classifier-prepare, integrations.classifier-sort, notifications.digest.compose.
- Stand-in, manifest: connectors email-refresh-google, email-refresh-imap, google-sync,
  imap-sync, outlook-calendar; finance.connect-poll, finance.sync-run.
- Stand-in, host: calendar.day-plan-apply, connectors.email-refresh-account,
  connectors.google-sync-continuation.
- Push test peer, host: chat.deliver-reminder, chat.heartbeat-notify, chat.notify-reminder, notifications.push.deliver, notifications.push.summary.
- No fixture, manifest: meetings.capture-maintenance, meetings.recording-import, news-refresh,
  news-revalidate.
- No fixture, host: module-build, system.upgrade-check.

## Kill gate (Phase 8 exit, before prod moves)

1. Rehearsal (part 8) on a copy of real data passes both rollbacks as the port plan defines them,
   or as amended under E1 (a). Every case returns cleanly, with old and new never running at once,
   and outside effects reconciled before the old worker restarts.
2. The parity checklist (parts 6a-6c) passes on a fresh install on Ubuntu, Fedora, Windows and
   macOS: sign-in, chat with tools, one read and one write per module (a read-only module such as web research proves a read that returns real content, in a row named for that read), one successful job of every module and host job kind (stand-in rows as ruled under E9), backup and restore, and phone access. Nothing defers to prod.
3. A second computer connects to the moved copy through the app (part 8).

If any check fails, prod does not move. The gate is a measurement: the report says what failed,
what fixes it and what it costs, and Ben decides the next step.

### Who runs what

| Work                                                               | Who                                                 |
| ------------------------------------------------------------------ | --------------------------------------------------- |
| Parts 1-5b, 6a, 6b                                                 | Agents alone, on throwaway stacks and the box's VMs |
| Part 6a test accounts for job kinds with no fixture                | Ben approves or supplies each                       |
| Part 7 read-only prod inventory and copy of prod's backup and keys | Agents, after Ben approves in writing               |
| Part 8 sign-in on the copy, report reading                         | Ben, one sitting                                    |
| Part 6c Mac parity                                                 | Ben, on his MacBook, from a run sheet               |
| Part 10 prod move                                                  | Ben present; he keeps the recovery words            |
| E5 app update feed key (phase 7 D4)                                | Ben generates and stores it                         |

### Verification policy for builders

Each part names a new test; none exists yet. Builders register a focused runner and record its
exact unpiped command and exit code. A database-touching runner goes through the gate script:

```bash
scripts/run-gate.sh start --gate test:rust-phase8-rollback
```

```bash
scripts/run-gate.sh wait --follow
```

The second command runs as one background call. Its exit code is the verdict: 0 passed, 1 failed,
2 dead. A runner with no database records its own exit code directly, never through a pipe or a
trailing `echo`.

- Read `.claude/skills/verify-gate/SKILL.md` before any database-touching run.
- Parts 1-6 use throwaway stacks or fresh VMs. Never the production install, never the live dev
  database.
- Every safety claim (one writer, no outbound traffic, no plaintext key, no duplicate job, no
  repeated send) has a negative control observed failing with its guard removed.
- Screen checks use the real app or Playwright against a real instance, with no intercepted
  responses.

## Decisions for Ben

| #   | Decision                                              | Choices                                                                                                                                                                                                                                                                                                    | Cost                                                                                                                           | Holds up       | Recommendation |
| --- | ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | -------------- | -------------- |
| E1  | If you roll back, what happens to Rust writes         | (a) Kept as a separate Rust branch with a list of what the old app lacks; nothing is copied back. Amends the port plan's phase 8 kill gate to the data rules' two rollback cases. (b) Build a reverse converter that copies them into the old app and reports what it cannot carry. Gate stays as written. | (a) parts 4a-4b and a port plan amendment. (b) adds part 4c, size L: schema, vault, queue and key differences, each with tests | 4c, 8, 9       | (a)            |
| E2  | Where prod moves                                      | (a) The same Linux computer, beside the kept Docker volumes. (b) Another computer.                                                                                                                                                                                                                         | (b) needs Docker access from the new computer for the live fence check (`docker.rs:172-198`)                                   | 5, 9, 10       | (a)            |
| E3  | Keep the address phones use                           | (a) The moved server takes over the old port and addresses. (b) New address; re-point every phone and companion.                                                                                                                                                                                           | (b) every client changes by hand                                                                                               | 5              | (a)            |
| E4  | Are unsigned Mac and Windows runs enough to move prod | (a) Yes, for phase 7 part 19 and phase 8 part 6c; signed runs repeat before any public release. (b) Wait for Apple and Windows signing.                                                                                                                                                                    | (b) ties the prod move to signing enrollment                                                                                   | 9              | (a)            |
| E5  | Prod moves only once the app update feed key exists   | (a) Yes, so prod can take signed updates from day one. (b) No; update prod by reinstalling packages by hand.                                                                                                                                                                                               | (a) one sitting for Ben (phase 7 D4)                                                                                           | 10             | (a)            |
| E6  | The 4.1 move notice for Docker installs               | (a) Amend 4.1 for phase 8: no notice now, because prod is the only known install; it ships before the public Rust release. (b) Add it to the TypeScript app and package the exporter now.                                                                                                                  | (b) breaks the TypeScript freeze                                                                                               | Phase 9 timing | (a)            |
| E7  | How optional modules install on a fresh install       | (a) Ship a default registry. (b) Test machines use a test registry. (c) Install from the bundled cache while no registry is set; default (c). See Parity gaps, Install fork.                                                                                                                               |                                                                                                                                |                |                |
| E8  | Host job kinds dropped on purpose                     | Part 6d lists any TypeScript job kind with no Rust counterpart that should stay dropped; each drop amends kill gate item 2.                                                                                                                                                                                |                                                                                                                                |                |                |
| E9  | How stand-in-backed rows prove on the final package   | (a) Test accounts: mailbox, Google, Plaid sandbox. (b) Run those rows on a debug build of the same commit; the gate records it. Recommended (a) for mail, (b) for Google and Plaid; default (b). See Parity gaps, E9.                                                                                      |                                                                                                                                |                |                |

**E8 questions (from part 6d).** Each lists a TypeScript job kind with no Rust counterpart. Part 6d decides none of them; the proposal is only a starting point.

- **E8-1** (`module-build`, `platform.module-control`). The Rust server installs modules through its catalog and registry, not through a build queue or a control queue. Drop these two TypeScript kinds? Proposal: Drop. Basis: module_install.rs and module_admin.rs handle install, enable and removal without a queue.
- **E8-2** (`rls-probe`). The TypeScript server runs a row-rule probe through the queue. Rust tests the same rules in its own suites. Drop the runtime probe? Proposal: Drop. Basis: The Rust row rules are tested in platform/harness; the probe has no owner-visible result.
- **E8-3** (`chat.purge-classifier-shadow-records`). The TypeScript source already names this queue retired. Drop it? Proposal: Drop. Basis: RETIRED_CHAT_PURGE_SHADOW_RECORDS_QUEUE in packages/chat/src/jobs.ts.
- **E8-4** (`export.build`, `export.cleanup`). Owners can export their data today. Rust has full backups but no per-owner export. Keep it and build it, or rely on backups? Proposal: Keep and build, each as its own part. Basis: A drop would remove an owner-facing feature.
- **E8-5** (`system.upgrade-check`, `system.upgrade-notify`). The desktop app checks for updates at launch (shell/connect/src/main.rs:479). Does that replace the scheduled check and its notice? Proposal: Drop both if the launch check covers a server that runs with no app open; otherwise build. Basis: A headless server never runs the launch check.
- **E8-6** (`workflow.step.execute`, `workflow.step.deadletter`). The workflow engine has no Rust counterpart and the project rules say not to build one casually. Drop these two kinds? Proposal: Drop. Basis: CLAUDE.md scope guardrails list a workflow engine as not to be built.
- **E8-7** (`finance.categorize-apply`, `finance.budget-apply`, `finance.share-apply` and more). Ten TypeScript finance write queues are outside the 78. Rust finance has two job kinds. If each write now happens inside its request, drop the ten as job kinds? Proposal: Drop, after 6e shows each write works through the real screen. Basis: Rust finance manifest lists only finance.sync-run and finance.connect-poll as jobs.
- **E8-8** (`job-search.crawl-run`, `job-search.crawl-sweep`, `job-search.match-state` and more). Job Search was archived on 2026-10-21 and is not in the Rust port list. Drop its ten queues and two schedules? Proposal: Drop. Basis: Job Search is in neither the ported nor the kept-inactive module list.
- **E8-9** (`goals-memory-sync-reconcile`). Drop this TypeScript kind? Proposal: Drop. Basis: no code, schedule or route in the old app ever queues it; 6u20's retries cover failed syncs.

**Rulings (Ben, 2026-12-04).**

- **E1: (a), and stronger.** The move to Rust is one-way. If Rust fails after the move, the answer is a rebuild, not a return to the old app. No reverse converter; part 4c is dropped. Parts 4a and 4b stay as built.
- **E3: (a).** The moved server keeps the same port and the same link phones and companions use.
- **E7: (c).** Fresh installs install optional modules from the bundled cache while no registry is set.
- **E8: as proposed.** E8-1, E8-2, E8-3 and E8-6 drop. E8-4 (per-owner export) and E8-5 (scheduled update check and notice, since a headless server never runs the launch check) are built, each as its own part. E8-7 and E8-8 follow their proposals (drop) and were not on Ben's card; flagged to him on 2026-12-04. **E8-9: drop** (Ben, 2026-12-06: "Drop it"). `goals-memory-sync-reconcile` is not built.
- **E9: mail uses the GreenMail test server** (`infra/docker-compose.yml`), a real IMAP and SMTP server, so mail rows prove on the release package without a real mailbox. Google and Plaid rows run on a debug build of the same commit, and the gate records that.
- **Part 7 (rehearsal copy): approved.**

**Why E1 (a) over (b).** The case for a converter is real: Ben uses prod daily, and after a
rollback any week of Rust writes would be missing from the old app. It loses here for three
reasons. The schemas, vault layout, job queues and stored keys differ, so the converter needs its
own full test matrix (data rules 287). It is a large build for a path we hope never to use. And
option (a) destroys nothing, because the Rust branch restores on its own and its list names
every record the old app lacks. Choosing (a) changes what the port plan's gate promises, so it
needs Ben's explicit ruling, not a default.

**Already settled.** Workshop and Food move preserved and inactive (Ben, 2026-11-07); Ben confirms
that line when he reads the reconciliation. A fresh sign-in for everyone is the accepted fallback
(fork 7.8), with old sessions revoked consistently; part 8 measures whether sessions survive. The
retention floor comes from port plan 4.1 and 4.3.

## Open questions

- Which job kinds need an outside service that no fixture provider covers. Owner: part 6d; part 6p builds
  the fixtures. Ben approves a test account for any kind no fixture covers before part 6q closes.
- Prod's exact image version, installed modules and external supervisors. Owner: part 7, from the
  read-only prod inventory, kept private.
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
- 2026-12-04: the fence check covers receipt container IDs only (`docker.rs:172-198`); external
  supervisors rest on operator confirmation. Part 3a (built) adds live project, volume, host-process
  and supervisor checks to `check_fence`, which activation calls. The release fence is part 3b and
  reuses `check_fence`; it is not built in 3a.
- 2026-12-04: the import screen sends a fixed one-vault plan (`docker_import.rs:69-87`). Part 5b
  builds it from the manifest.
- 2026-12-04: the old app container starts its worker together with the API
  (`scripts/start-jarv1s.ts:179-201`), so rollback reconciliation runs with every old container
  stopped, on a recovery copy, never on the original.
- 2026-12-04: the exporter's manifest carries no path columns (`docker.rs:461`). The import screen
  takes them from a classified list shipped with the Rust install.
- 2026-12-04: Ben ruled E1 to E6 all option (a). E1 (a): rollback after writes keeps Rust as a
  separate branch and the port plan's phase 8 kill gate is amended to the data rules' two cases
  (done in the port plan, 4.3 and Phase 8). Part 4c is dropped. E2 same computer, E3 keep the
  address, E4 unsigned Mac and Windows runs count for the prod move, E5 prod moves only once the
  update feed key exists, E6 (a): the move notice is dropped from the TypeScript app and ships
  with the public Rust release (port plan 4.1 amended).
- 2026-12-04 (Part 2): the importer writes one record per old queue job and schedule into its own
  `moss_import` schema, keyed by source installation (`docker-project:<project>`) and source job
  ID, and never writes the old queue tables. A separate release step
  (`platform/jobs/src/import.rs`) hands ready records to the Rust queue after activation, using
  the source job ID as the idempotency key. Server startup does not call it yet.
- 2026-12-04 (Part 2): the old queue has no generic domain receipt, so a completion receipt means a
  completed job with the same queue name, non-null singleton key, start time and payload. The old
  app reuses singleton keys across separate runs, so the key alone is not a receipt. The old queue
  forbids a pending and a finished job in the same time slot, so the slot is not compared.
- 2026-12-04 (Part 2): a queue is idempotent only when `phase8-classification.json` says so;
  undeclared means non-idempotent. A non-idempotent job that has started, retried or is not in
  `created` needs reconciliation and never reaches the Rust queue. A never-started `created`
  non-idempotent job runs once after activation.
- 2026-12-04 (Part 2): only ready records keep their payload; every other record stores none.
  Per-kind checking of ready payloads, and passing the old retry limit, delay and backoff to the
  Rust queue, belong to the server's release resolver. The records keep them. A second import never
  refreshes an existing record, so a job that changed state between two backups of one
  installation is not re-evaluated; Part 3a's single-writer fence is what prevents that case.
- 2026-12-04 (Part 2): the receipt rule only fires when the pending job and its finished twin share
  an explicit start time, so a never-started non-idempotent job whose twin started at a slightly
  different time is released and can run a second time. That direction is the safer failure than
  suppressing real work, and Part 3a's single-writer fence is the guard for it. Jobs with no
  payload never match a receipt.
- 2026-12-04 (JS-466): the 12 optional-install failures share one cause. Install needs a
  registry (`module_admin.rs:250-255`) though the package already caches the six optional modules
  (`bundle.rs:170-182`). Decision E7; part 6f.
- 2026-12-04 (JS-466): the People write 500 matches the old app, which also returns 500 for create
  with no folder (`packages/people/src/routes.ts:78-87`). JS-467 (PR 4554) fixes it as a product bug.
- 2026-12-04 (JS-466): no phase built real Today (`runner_data.rs:385-392`), an AI model settings
  screen, or agent sign-in; the port plan 3.3 schedule comparison test was not built. Parts 6d, 6g
  to 6m.
- 2026-12-04 (JS-466): 6b and 6c wait for the Linux rerun (6q); 6b also waits for the Windows
  chat transport (6k, `runner_data.rs:283-285`).
- 2026-12-04 (JS-466 review 1): a completed job is not proof its work happened. The worker marks
  a job done whenever the handler returns success (`module-host/src/jobs.rs:263-275`), and
  Meetings returns success with a failed status (`modules/meetings/src/ring_import.rs:43-51`, `:122-125`).
  Job rows check a kind-specific result.
- 2026-12-04 (JS-466 review 1): removing every registry from settings keeps the registry's trust
  history (`registry_manager.rs:75-91`); E7 (c) applies only to an install that has never seen a
  registry.
- 2026-12-04 (JS-466 review 2): the release server refuses the mail and Plaid stand-ins
  (`shell/app/src/modules.rs:426-430`, `:622-626`), so stand-in rows cannot pass on the shipped
  package as built; decision E9.
- 2026-12-04 (JS-466 review 2): the 78 job rows were never attempted by the runner, and News
  already has a trigger (`POST /refresh`); the jobs gap is mainly the runner's. Three kinds part 1
  filed as needing no outside service do reach out: push summary, scheduled read, vault sweep.
- 2026-12-04 (JS-468, part 6d): dispositions for the 78 job kinds are in
  `rust-spike/cutover/parity/phase8-job-dispositions.json`. 44 are ported and 34 are missing, each
  with its own part (6u01 to 6u34). The source also names 20 queues outside the 78 (Finance 10, Job
  Search 10), now E8-7 and E8-8. The checklist reads Ben's drop rulings from
  `phase8-e8-rulings.json` and the guest passes the shipped kinds to the runner. Drops proposed: E8-1
  to E8-8, none decided.
