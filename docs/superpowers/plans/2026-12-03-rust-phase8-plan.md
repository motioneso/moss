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
parts 6j and 6k do. See Parity gaps.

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

| Part / size                                   | Builds                                                                                                                                                                                                                                                                                                                                                                    | Depends on               | Start     | Needs Ben                                                                    | Named proof and why a broken build fails it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | App-map additions                         |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------ | --------- | ---------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| 1 / S Inventory and checklist                 | `moss-docker-export inventory --config <plan>`: reads the catalog, roles, ledgers, job kinds in pg-boss, mounts, captured roots, host units or cron entries that start the Compose project, and host processes with files open under bind-mounted roots, with no fence and a read-only session. Prints counts and names only, no content. Checklist generator for part 6. | Phase 7 parts 16a-c      | Now       | No                                                                           | `phase8_inventory` on a throwaway stack from the last published TypeScript image: the stack keeps serving during and after the run; every table, mount and job kind has a disposition or the run fails. A planted unclassified mount must fail it. A planted systemd unit that runs the Compose project and a planted host writer to a bind-mounted root must both appear.                                                                                                                                                                                                 | None                                      |
| 2 / M Pending work and schedules              | Importer maps pg-boss rows per data rules 120-126 and adds the counts to the reconciliation report.                                                                                                                                                                                                                                                                       | 1                        | Now       | No                                                                           | `phase8_pending_jobs`: planted pending, in-flight, completed-with-receipt and unknown-kind jobs land as one import record, needs reconciliation, suppressed and visible history. A second import adds no duplicate. A non-idempotent in-flight job never runs. Fails if any planted job executes twice or vanishes.                                                                                                                                                                                                                                                        | Reconciliation report rows                |
| 3a / M One-writer guard                       | Activation and release check live Compose project membership, containers mounting source volumes, host processes with files open under bind-mounted source roots, and the inventory's external supervisors, in addition to the receipt IDs.                                                                                                                               | 1                        | Now       | No                                                                           | `phase8_one_writer` in a VM: a replacement container started in the source project after export makes activation refuse; a container mounting a source volume makes it refuse; a host process writing to a bind-mounted vault makes it refuse; after a reboot with a planted unit that starts the project or the host writer, activation refuses until it is disabled. Each case is observed passing with the new checks removed.                                                                                                                                          | None                                      |
| 3b / M Default rollback, before writes        | `release-fence`, the retired mark on the Rust instance, and the 4.3 old-runner check. Old images and volumes are kept from the box's image cleanup.                                                                                                                                                                                                                       | 3a                       | Now       | No                                                                           | `phase8_rollback_before_writes` in a VM: export, import, activate, make no Rust write, verify Rust recorded no accepted writes or effects, roll back. The old app starts on data whose digest matches the pre-export digest; Rust cannot start again. Reboot both sides; still one writer. The old runner started against a copy with Rust ledger rows ignores them. Fails if both ever run.                                                                                                                                                                               | `app_import_rolled_back`                  |
| 4a / M Rollback after writes: branch and list | Freeze Rust, pin a verified backup of the Rust branch with its side-effect receipts, record the watermark and list the records written after it (per module counts and record IDs, shown to the owner, never logged with content).                                                                                                                                        | 3b; phase 7 part 4       | Now       | No                                                                           | `phase8_rollback_after_writes`: writes in three modules after activation appear in the list; the branch restores on its own and shows them. A write made after the freeze is refused. Fails if the list misses a planted write.                                                                                                                                                                                                                                                                                                                                            | Records list on the import report         |
| 4b / M Rollback reconciliation                | The release steps from the rollback reconciliation seam: all old app containers stay stopped, recovery copy cloned from the original, owner acceptance, jobs marked completed and rotated connectors paused in the recovery copy, then the app container starts on the copy. Tested on the real published TypeScript image.                                               | 4a                       | Now       | No                                                                           | `phase8_rollback_reconcile`: the original's digest is unchanged afterwards; a send completed in Rust is not sent again by the resumed app; a connector whose refresh token rotated in Rust makes no refresh with the stale token and is listed for reconnect; an uncertain job waits for the owner. A reboot before acceptance starts no old app container. Fails if the planted send repeats or the original changes.                                                                                                                                                     | Rollback reconciliation rows              |
| 4c / L Reverse converter (only if E1 b)       | Copies Rust writes after the watermark into the old app's database and vault and prints what it cannot carry.                                                                                                                                                                                                                                                             | 4a; E1 (b)               | After E1  | E1                                                                           | `phase8_reverse_converter`: planted writes in every ported module reach the old app or appear in the cannot-carry report; ciphertext, queue and vault formats verified per module.                                                                                                                                                                                                                                                                                                                                                                                         | Reverse-converter report                  |
| 5 / M Keep the address and clients            | Same-computer takeover of the old port and addresses after the fence check. Service worker replacement. Client inventory: phone browser, installed web app, push, Trail Marker, the Android delivery app, Meetings companions. Each gets works, signs in again, or re-pairs.                                                                                              | 3a; E3                   | Now       | E3                                                                           | `phase8_address_takeover`: a phone-sized browser that installed the old web app and its worker loads Rust pages after the move with no stale page; an unsent draft typed before the move survives; an upload interrupted at the move resumes and the stored bytes match; a push sent after the replacement reaches the pre-move subscription under the same signing identity; a companion reconnects after its session expires. A takeover with an unfenced source refuses. Fails if any of these is lost silently.                                                        | Updated Sharing and remote-access entries |
| 5b / M Import screen inputs                   | The import screen offers a placement per captured root and a linked-folder choice, applies the shipped classified path-column list, and sets the shared-account flag from the install's account mode.                                                                                                                                                                     | Phase 7 part 16c         | Now       | Mockup if a new control is needed                                            | `phase8_import_screen_inputs` through the real screen: an archive with a second captured root and two accounts imports; a planted stored folder setting resolves to the destination the owner picked; the shared-account notice shows before approval and to each imported account at first sign-in. Fails on a placement error or a setting still pointing at the Docker path.                                                                                                                                                                                            | Import screen entries                     |
| 6a / M Parity runner, Linux                   | `rust-spike/cutover/parity`: sign-in, chat with tools, one read and one write per module, one job per job kind, backup created and verified on the final package, restore on a second VM, a fresh owner opening real Today, phone access over sharing. Runs on fresh Ubuntu 24.04 and Fedora VMs with the combined CI-built packages.                                     | 1; phase 7 part 13       | Now       | Test accounts for kinds with no fixture                                      | `phase8_parity_linux`: every generated row passes. A job kind with no fixture and no approved test account leaves the gate incomplete; nothing defers to prod. Fails if the generated list has fewer job kinds than the manifests.                                                                                                                                                                                                                                                                                                                                         | None                                      |
| 6b / S Parity, Windows                        | The same runner on the Windows 11 VM, standard user, final package.                                                                                                                                                                                                                                                                                                       | 6o; phase 7 part 15      | Now       | No                                                                           | `phase8_parity_windows`. Also repeats service, sharing and uninstall on the final build.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | None                                      |
| 6c / S Parity, macOS                          | A Mac run sheet for the runner, then Ben's run in the macOS VM on his MacBook.                                                                                                                                                                                                                                                                                            | 6o; phase 7 part 18 Mac  | After Mac | Yes: MacBook run                                                             | `phase8_parity_mac`. Unsigned counts for the prod move gate (E4).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | None                                      |
| 7 / S Rehearsal copy                          | The outbound probe proved on a synthetic VM first. A rehearsal backup and reference inventory of prod at one capture point. Then an isolated-network VM with the local model fixture and receipt-recording test peers, a throwaway stack on prod's exact image ID, the rehearsal backup restored into it, prod's keys added privately.                                    | 1                        | Now       | Yes: approve the read-only prod inventory and copying prod's backup and keys | `phase8_rehearsal_copy`: the synthetic VM's probe succeeds, then the rehearsal VM's probe fails; the copy matches the prod reference inventory on image ID, roles, mounts, captured roots, counts and per-root file digests. A missing role, or a populated vault replaced by an empty folder in a test run, fails it. Proof is counts and digests only.                                                                                                                                                                                                                   | None                                      |
| 8 / M Rehearsal                               | On the copy: exporter, import through the real app screen, reconciliation, activation, moved-copy checks on real data, a second computer through the app, all rollback cases, reboots. Run twice from a fresh copy; the second run times each step to size prod's downtime.                                                                                               | 2, 3b, 4a, 4b, 5, 5b, 7  | Now       | Yes: sign in once on the copy; read the report                               | `phase8_rehearsal`: real-data row and file digests match; every account signs in, or completes a recovery the account owner controls, and old sessions either carry over or are all revoked; one read per module, chat with tools through the local model fixture, and one job per kind on the isolated copy, each outbound kind completing against a test peer that records its receipt; a second VM adds the moved server through the app, compares the certificate code and opens Today; every rollback case passes. Fails on any unmatched digest or stranded account. | None                                      |
| 9 / S Runbook and go                          | Prod runbook, with prod-specific values kept outside the repository. Readiness check: kill gate, decisions, feed key, a verified independent backup off the box.                                                                                                                                                                                                          | 6a-c, 8; phase 7 part 19 | After 19  | Yes: approve the window                                                      | Report only. Coordinator records the kill gate result. Ben approves or picks a fix plan.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | None                                      |
| 10 / M Prod move                              | Run the runbook on Ben's prod: fence, export, import, reconciliation, Ben approves, activate, address takeover, clients, Ben's MacBook connects through the app.                                                                                                                                                                                                          | 9; E5 feed key           | After 9   | Yes: present, holds recovery words, MacBook                                  | `phase8_prod_move`: the moved prod's digests match the export, every account is accounted for, phone and MacBook reach it, a backup verifies. The old Docker install stays fenced across a reboot.                                                                                                                                                                                                                                                                                                                                                                         | None                                      |
| 11 / S Observe                                | First real run of each job kind on prod, connector refreshes, phone and companion use, scheduled backups. The original install, the snapshot, old images and volumes are kept.                                                                                                                                                                                            | 10                       | After 10  | Answers sign-in prompts                                                      | `phase8_observe`: each job kind's first prod run is recorded; any failure opens a fix part.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | None                                      |
| 12 / S Phase exit                             | Phase 8 report with every proof, the app-map check, what stays unproven, the retention handoff and the go plan for phase 9. The go plan names the part that ships the 4.1 move notice (under either E6 choice) and the owner of TypeScript security fixes through the support window.                                                                                     | 11                       | After 11  | No                                                                           | Report only. Names the date the 4.1 support window ends and confirms an independent recovery copy verified.                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Final app-map check                       |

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

| Finding                                                    | Rows               | Cause class                                | Owning part      | Size      | Proof that closes it                                                                                                            | Needs Ben                     |
| ---------------------------------------------------------- | ------------------ | ------------------------------------------ | ---------------- | --------- | ------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- |
| Optional modules cannot install (HTTP 400, no registry)    | 12 F               | Real product gap                           | 6f (new)         | M         | `phase8_install_bundled`: on a fresh install with no registry, each of the six optional modules installs, then reads and writes | E7                            |
| Chat gives sample replies only                             | 1 F                | Real product gap                           | 6g, 6h, 6i (new) | S + M + M | `chat-tools` row: a real tool call records a row through the packaged runner                                                    | 6g mockups; outside account A |
| A fresh owner's Today shows sample data                    | 1 F                | Real product gap                           | 6j, 6k (new)     | S + M     | `today-real` row, rewritten by 6j to match what real Today reads                                                                | 6j look check                 |
| People write returns HTTP 500                              | 1 F                | Real product gap (old app has it too)      | JS-467 (PR 4554) | S         | `module:people:write` passes on a fresh install with no notes folder chosen                                                     | No                            |
| Restore on a second VM not driven                          | 1 I                | Runner or test-setup gap                   | 6m (new)         | M         | `restore-second-vm` passes through the desktop app's restore screen on the second VM                                            | No                            |
| Phone sharing needs the system permission prompt           | 1 I                | Runner or test-setup gap                   | 6m (new)         | M         | `phone-sharing` passes: sharing turned on through the server, the second VM reaches the server                                  | No                            |
| Notes, connectors and web writes have no safe write        | 3 I                | Runner or test-setup gap                   | 6l (new)         | S         | The three write rows pass against a test notes folder, the mail stand-in and a local test page                                  | No                            |
| No way to start or watch a job from outside                | 78 I               | One shared missing piece                   | 6d, 6e (new)     | S + M     | Every job row reaches a pass or fail from the job status route                                                                  | E8                            |
| Model-backed and push job kinds lack fixtures on fresh VMs | (21 + 4 of the 78) | One shared missing piece                   | 6n (new)         | M         | The 25 rows pass against the local model fixture and the receipt-recording push peer                                            | No                            |
| Six kinds no fixture covers                                | (6 of the 78)      | Needs an outside service, or a new fixture | 6n (new)         | (in 6n)   | Each of the six passes against a new local fixture, or Ben approves a test account                                              | Outside accounts B-C          |

The last two lines are subsets of the 78 job rows, so they add no rows to the totals.

### What each cause is

**Optional modules (12 F).** Install asks for a registry and answers 400 when the server has
none (`module_admin.rs:250-255`, `module_sources.rs:62-66`). The module catalog fails the same way
on a fresh install (`module_management.rs:50-56`, HTTP 422), so the owner sees it on screen too.
The package already carries the six optional modules: the release compiles them into the bundle
(`module-publisher/src/release.rs:227-233`, `:267-279`) and first start writes their bytes into
the package cache (`module-host/src/bundle.rs:170-182`), but only default items are installed
(`bundle.rs:139-143`, `:184-206`). The registry spec promised the missing step: optional modules
"are bundled but not installed until someone asks" (registry design spec line 402). No production
registry has been published (phase 6 exit report line 82). This is the shared cause of all 12
rows, not 12 bugs.

**Chat (1 F).** The server uses the real chat path only when started with `--runner`
(`shell/app/src/main.rs:78-92`, `:255`); otherwise it answers from sample data. No launcher or
package passes the flag or ships `moss-runner`. No owner route or screen writes the AI provider
and model tables; only tests insert them (`module-host/tests/meetings_server.rs:633`), while
`module_ai.rs` reads them. Agent sign-in does not exist (phase 3 report, not-proven list). Port
plan 3.5 and phase 3 owned chat, and the phase 3 report disclosed these gaps honestly. The wrong
claim is this plan's chat seam, which assumed a fresh install could chat on the CLI subscription.

**Today (1 F).** `/api/today` always returns sample data, even with the runner
(`runner_data.rs:385-392`). The Rust Today screen shows real calendar, commitments and briefings
sections (`shell/ui/src/today.rs:42-49`) around a sample greeting, timeline and quick actions. The
old Today has no single endpoint: about 46 files under `apps/web/src/today` compose the day plan,
briefings, evening planning, goals and feeds from module routes. Port plan phase 4 owned Today;
the phase 4a and 4b reports labelled it sample data. No later phase built it. This plan's
inherited "fresh owner opening real Today" item treated it as a re-run, which was wrong: it needs
a short spec and a build. The runner's check (a planted task must appear in `/api/today`) assumes
a design nobody chose, so 6j rewrites it.

**People write (1 F).** Inferred from code, not reproduced. The Rust create path reads and writes
the People folder with no folder check (`modules/people/src/notes_service.rs:155-172`) and the
route maps any error to 500 (`routes.rs:33-34`, `:98-100`). The old app does the same: create with
no folder throws an unmapped error (`packages/people/src/routes.ts:78-87`, `:327-345`) that the
central handler turns into 500 (`apps/api/src/error-handling.ts:197-203`). The port is faithful,
but a fresh owner still cannot add a person. JS-467 (PR 4554) fixes it as a product bug: a person
can be created before a notes folder is chosen. The 6o rerun confirms the row.

**Restore and sharing (2 I).** Phase 7 part 18 proved both on real desktops (Linux report lines
36 and 51-55, Windows report lines 42 and 102-107). New-computer restore exists only in the desktop
app (`shell/connect/src/restore.rs`, `--entry restore` at `shell/connect/src/main.rs:306`); the
`moss-backup` tool has backup and verify only (`backup/src/bin/moss-backup.rs:73-82`), and the
server route restores only that machine's own backups. Phase 7 drove the app's restore screen
with `rust-spike/backup/tools/restore-browser.mjs`. Sharing goes through `PUT /api/network`
(`network/src/web.rs:92`), whose firewall step asks for permission through `pkexec`
(`network/src/firewall.rs:1404`); phase 7 used `shell/tools/phase7_sharing_firewall.py` with the
firewall change as explicit test setup. The runner did not reuse either.

**Notes, connectors and web writes (3 I).** Each module has a write the runner skipped
(`parity_core.py` WRITES table). Notes: `PUT /notes-source` with a test folder. Connectors:
`POST /imap/test-connection` or add an account against the mail stand-in (`rust-spike/standins`).
Web research: `POST /read` needs a page to read; a local test page works only if the module
allows a test address, which 6l checks first.

**Jobs (78 I).** The Rust queue has no HTTP route that lists or starts a job
(`platform/jobs/sql/0001_queue.sql`; worker start in `module-host/src/worker.rs`). Its row policy
already lets the app read its own job rows, so a read-only owner status route fits the existing
rules. Most manifest kinds declare no trigger, so each needs a named way to start it: a module
route (for example connectors sync), its schedule, or a planted event. The 38 TypeScript host
queues carry `rust: []` in the classification data, which part 1 authored by reading, not by
running. Spot greps found no Rust code for reminders, push delivery, workflow steps, scheduled
reads, the user export build or the upgrade check. The other 32 were not checked one by one. Port
plan 3.3 promised a test comparing every schedule with the old list; it was not built.

### Install fork (E7)

The brief offered two options; a third fits the spec better.

| Option                                                | For                                                                                          | Against                                                                                                                       |
| ----------------------------------------------------- | -------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| (a) Ship a default registry in the package            | The end state for updates and third-party modules                                            | Needs a published, signed production registry, which does not exist; a fresh install offline still cannot add finance         |
| (b) Point the test machine at a test registry         | No product change; phase 6 already proved registry installs                                  | Hides the gap: a real owner still cannot install finance; the parity row would pass on a setup no user has                    |
| (c) Install an optional module from the bundled cache | Keeps the spec's promise; works offline; bytes and signatures already checked at first start | Crosses a line `bundle.rs:17-19` draws on purpose (bundled installs only before any registry is seen); needs a spec amendment |

Recommendation: (c). An admin can install a cached optional first-party module while no registry
is configured, through the normal review screen, with the same checks bootstrap runs
(`bundle.rs:117-135`). Once a registry is configured, normal registry policy applies, as today.
The registry spec 4.6 gets an amendment line in the same PR. Default if Ben does not answer: (c).

### New parts

They slot between 6a and 6b. 6b and 6c wait for 6o, because the same gaps would fail on Windows
and macOS and the run would only repeat 6a's result.

| Part / size                                | Builds                                                                                                                                                                                                                                          | Depends on                             | Needs Ben                         | Named proof and why a broken build fails it                                                                                                                                                                       | App-map additions                     |
| ------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- | --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------- |
| 6d / S Job kind dispositions               | For each of the 78 kinds: its Rust counterpart, how it starts (route, schedule or event) and which fixture it needs. Each host kind is ported (named), dropped (needs E8) or missing (opens a fix). The port plan 3.3 schedule comparison test. | 6a                                     | E8 for any drop                   | `phase8_job_dispositions`: fails if any TypeScript queue or schedule has no Rust counterpart and no recorded drop ruling. Observed failing with one planted unmapped queue.                                       | None                                  |
| 6e / M Owner job status route              | A read-only owner route listing the caller's recent job runs by kind and outcome, under the existing job row policy. Runner job rows start each kind by its 6d trigger and read the outcome here.                                               | 6d                                     | No                                | Runner job rows: each started kind shows a finished run. A second account sees none of the first account's runs. Fails if a failed job reads as passed (planted failing handler).                                 | Job status entry if shown on a screen |
| 6f / M Install bundled optional modules    | Option E7 (c): admin install of a cached optional first-party module with no registry configured; the catalog lists cached modules instead of failing. Registry spec amendment.                                                                 | 6a; E7                                 | E7                                | `phase8_install_bundled` on a fresh VM with the network blocked: finance, meals, meetings, news, sports and wellness install through the real screen, then read and write. A tampered cached package must refuse. | Module catalog and install entries    |
| 6g / S Spec: chat setup on a fresh install | Spec with mockups: choosing an AI provider and model, agent sign-in for the CLI subscription, and how the packaged server starts the chat runner.                                                                                               | 6a                                     | Yes: mockups                      | Spec approved. No code.                                                                                                                                                                                           | Listed in the spec                    |
| 6h / M Package and start the chat runner   | The packages ship `moss-runner` and start the server with the runner as a supervised service.                                                                                                                                                   | 6g                                     | No                                | `chat-tools` row on a fresh VM with the model fixture: the tool call writes its row. Fails if the server still answers from sample data (the reply carries no recorded tool call).                                | None                                  |
| 6i / M AI model settings and agent sign-in | The screens from 6g, writing the provider and model tables through the owner's own access.                                                                                                                                                      | 6g                                     | No                                | Through the real screen: a configured model drives a module AI job and chat. A second account cannot read the first one's provider secret. Fails if the tables are still only test-seeded.                        | Model settings and sign-in entries    |
| 6j / S Spec: real Today                    | Which Today blocks port and what each reads, taken from the old Today; the rewritten `today-real` check.                                                                                                                                        | 6a                                     | Yes: look check                   | Spec approved. No code.                                                                                                                                                                                           | Listed in the spec                    |
| 6k / M Real Today                          | The blocks from 6j, replacing the sample greeting, timeline and quick actions. The spec may split this into two parts.                                                                                                                          | 6j                                     | No                                | `today-real` as rewritten by 6j, through the real screen. Fails if any block still renders sample text.                                                                                                           | Today entries                         |
| 6l / S Runner setup writes                 | The runner chooses a test notes folder, adds a mail stand-in account and serves a local test page; adds the notes, connectors and web writes.                                                                                                   | 6a                                     | No                                | The three write rows pass. Removing the notes folder setup makes the notes write fail again.                                                                                                                      | None                                  |
| 6m / M Runner restore and sharing          | Restore on the second VM through the desktop restore screen, reusing `restore-browser.mjs`. Sharing with a test-VM permission rule as explicit setup, then a probe from the second VM.                                                          | 6a                                     | No                                | `restore-second-vm` and `phone-sharing` pass. A wrong recovery phrase must fail restore; sharing off must fail the probe.                                                                                         | None                                  |
| 6n / M Fixtures on fresh-install VMs       | The local model fixture and the push test peer from part 7, available to the fresh-install VMs; new local fixtures for news feeds, the release check, meeting recording import and capture upkeep, where 6d confirms they are needed.           | 6d                                     | Only for an outside account below | The 25 model and push rows and the six uncovered rows pass. Stopping a fixture must fail its rows.                                                                                                                | None                                  |
| 6o / S Linux parity rerun                  | 6a's runner on fresh Ubuntu and Fedora with the new packages.                                                                                                                                                                                   | 6e, 6f, 6h, 6i, 6k, 6l, 6m, 6n; JS-467 | No                                | `phase8_parity_linux`: every row passes. This closes 6a.                                                                                                                                                          | None                                  |

Parts 6d, 6f, 6g, 6j, 6l and 6m can start at once. Part 7's model fixture work moves into 6n, so
part 7 reuses it.

### Outside accounts and services

No account was created. These would need Ben's approval if a local fixture cannot stand in:

- A. A CLI subscription sign-in on the test VMs, if chat on fresh installs must use the real
  subscription as the chat seam says, rather than the model fixture.
- B. A transcription service for meeting recording import, and the meeting capture companion app.
- C. Public news feeds and Reddit, and the public code host for the upgrade check. These need no
  account but reach the outside network; 6n's default is local fixtures.

### Appendix: the 78 job rows

Fixture classes come from the classification data (`rust-spike/backup/data/phase8-classification.json`).

| Group                | Manifest kinds | Host queues | Total |
| -------------------- | -------------- | ----------- | ----- |
| No outside service   | 17             | 20          | 37    |
| Model fixture        | 12             | 9           | 21    |
| Stand-in exists      | 7              | 3           | 10    |
| Push test peer       | 0              | 4           | 4     |
| No fixture covers it | 4              | 2           | 6     |
| Total                | 40             | 38          | 78    |

- No outside service, manifest: backtrack.upkeep; calendar-cache-evict-event; connectors
  calendar-monitor, email-monitor, email-refresh-sweep, google-sync-sweep;
  meetings.recording-notice; memory.vault-ingest-sweep, memory.vault-ingest-tick; notes.sync,
  notes.sync-tick; people person-index, sync-person-memory; tasks-deferred-status,
  tasks-recurrence; wellness-export, wellness-medication-reminder.
- No outside service, host: ai-purge-activity-detail, ai-purge-audit-log, chat.archive-day,
  chat.purge-classifier-shadow-records, chat.scheduled-read, chat.scheduled-read-bookkeeping,
  connectors.email-refresh-dispatch, diagnostics.log_purge, export.build, export.cleanup,
  goals-memory-sync, goals-memory-sync-reconcile, notifications.push.summary,
  platform.module-control, proactive-scan-source, rls-probe, system.focus-judgment-purge,
  system.upgrade-notify, workflow.step.deadletter, workflow.step.execute.
- Model fixture, manifest: backtrack.index; briefings-run, briefings-run-now;
  commitments-email-judgement, commitments-extraction; meals-log-estimate, meals-meal-job,
  meals-plan-day; meetings.recording-memory, meetings.stop-summary; memory.reembed-step,
  memory.vault-ingest-nudge.
- Model fixture, host: chat.embed-turn, chat.extract-facts, chat.heartbeat-beat,
  chat.heartbeat-sweep, chat.summarize-conversation, chat.voice-request,
  integrations.classifier-prepare, integrations.classifier-sort, notifications.digest.compose.
- Stand-in, manifest: connectors email-refresh-google, email-refresh-imap, google-sync,
  imap-sync, outlook-calendar; finance.connect-poll, finance.sync-run.
- Stand-in, host: calendar.day-plan-apply, connectors.email-refresh-account,
  connectors.google-sync-continuation.
- Push test peer, host: chat.deliver-reminder, chat.heartbeat-notify, chat.notify-reminder,
  notifications.push.deliver.
- No fixture, manifest: meetings.capture-maintenance, meetings.recording-import, news-refresh,
  news-revalidate.
- No fixture, host: module-build, system.upgrade-check.

## Kill gate (Phase 8 exit, before prod moves)

1. Rehearsal (part 8) on a copy of real data passes both rollbacks as the port plan defines them,
   or as amended under E1 (a). Every case returns cleanly, with old and new never running at once,
   and outside effects reconciled before the old worker restarts.
2. The parity checklist (parts 6a-6c) passes on a fresh install on Ubuntu, Fedora, Windows and
   macOS: sign-in, chat with tools, one read and one write per module, one successful job of every
   module and host job kind, backup and restore, and phone access. Nothing defers to prod.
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

- Which job kinds need an outside service that no fixture provider covers. Owner: part 6d; part 6n builds
  the fixtures. Ben approves a test account for any kind no fixture covers before part 6o closes.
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
  supervisors rest on operator confirmation. Part 3a adds live project, volume and supervisor
  checks.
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
  to 6k.
- 2026-12-04 (JS-466): 6b and 6c wait for the Linux rerun (6o).
