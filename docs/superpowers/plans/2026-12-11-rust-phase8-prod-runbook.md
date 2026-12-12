# Rust phase 8 part 9: prod move runbook and readiness check

Task JS-567. Draft for coordinator review, then Ben. This document changes no product code and
runs nothing against prod. Updated for JS-574 on 2026-12-12 from the merged follow-up reports.
It is built from what rehearsal runs 3, 4 and 5 actually did
([run 3](../reports/2026-12-10-phase8-part8-rehearsal-run3.md),
[run 4](../reports/2026-12-10-phase8-part8-rehearsal-run4.md),
[run 5](../reports/2026-12-11-phase8-part8-rehearsal-run5.md)), the exporter and importer guides
(`rust-spike/backup/DOCKER-EXPORT.md`, `DOCKER-IMPORT.md`) and the rehearsal runner
(`rust-spike/cutover/rehearsal/`). Plan context: [Phase 8 plan](2026-12-03-rust-phase8-plan.md),
parts 9 and 10, its decision log and its kill gate.

**Verdict: the runbook is ready to review. Readiness is NOT met** (see the checklist). Part 10,
the prod move, is NO-GO until every Partly or Not met row is closed or ruled by Ben.
The timed rehearsal and second-computer gates pass; Linux parity is met with accepted
incomplete rows. Windows, Mac and the remaining readiness gaps below still need closure.

## How to use this document

- Prod-specific values never enter this repository, a PR, chat or a log. Every such value is a
  `<PLACEHOLDER>` below. The real values live in one private file, mode 600, in the task scratch
  folder (`<PRIVATE_VALUES_FILE>`). Section "Placeholders" lists what that file holds.
- Each step names the command or screen, who does it, how to check it worked, and how to undo
  it. "Agent" means the part 10 builder running the command. "Ben" means Ben at the screen.
- Output of every step is counts, digests and pass or fail only. No file name, account name or
  message from prod is copied into a report.
- Timing slots read `T-<step>`. Rehearsal run 5 (JS-564) supplies the "run 5" column. The first
  prod move fills the "prod" column.
- Rollback cases are numbered R1 to R4 and are referred to from each step.

## Placeholders

| Placeholder         | What it stands for                                                              | Where the real value comes from          |
| ------------------- | ------------------------------------------------------------------------------- | ---------------------------------------- |
| `<PROD_HOST>`       | The computer prod runs on                                                       | Ben                                      |
| `<PROD_ADDRESS>`    | The address and port phones and companions use today                            | The part 7 reference inventory (private) |
| `<SOURCE_PROJECT>`  | The old Compose project name                                                    | Part 7 inventory                         |
| `<SOURCE_POSTGRES>` | The old database container                                                      | Part 7 inventory                         |
| `<SOURCE_WRITERS>`  | Every old container that writes (app, worker, sidecars)                         | Part 7 inventory                         |
| `<MOVE_PLAN>`       | The export plan JSON (project, database, writers, mounts, supervisors)          | Built from the inventory, private        |
| `<ARCHIVE>`         | Path of the move archive (`.mossbak`), in a private folder on a disk with space | Agent picks, private                     |
| `<RECEIPT>`         | Path of the fence receipt written beside the archive                            | Created by the exporter                  |
| `<RUST_INSTANCE>`   | The moved server's instance folder                                              | Created by the importer                  |
| `<INSTALL_FOLDER>`  | The Rust install folder                                                         | The package install                      |
| `<RECOVERY_WORDS>`  | The export's recovery key, shown once                                           | Ben only, never recorded                 |
| `<OWNER_ACCOUNT>`   | Ben's own account on prod                                                       | Ben                                      |
| `<BACKUP_REMOTE>`   | The off-box storage for the independent backup (the remote Ben names)           | Ben                                      |
| `<MACBOOK>`         | Ben's MacBook                                                                   | Ben                                      |
| `<PHONE>`           | Ben's phone and installed web app                                               | Ben                                      |
| `<SUPERVISORS>`     | Host units or cron entries that start the old project                           | Part 7 inventory                         |
| `<WINDOW>`          | The approved downtime window                                                    | Ben                                      |

The private values file also holds the old container list, the volume list and the image IDs,
copied from the part 7 inventory. Never copy a value from prod's compose or config files into
this repo. Read those files only to fill the private file.

## Rulings that shape this runbook

| Ruling (Ben)                                                              | Effect                                                                                                                              |
| ------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| E1 (a), 2026-12-04: the move is one way                                   | After Rust takes writes, the answer to a Rust failure is a rebuild. No return to the old app with writes; R3 keeps the Rust branch. |
| E2: prod moves to the same Linux computer, beside the kept Docker volumes | Activation checks live Docker state on the same host.                                                                               |
| E3: keep the address                                                      | The moved server takes over the old port and addresses. Phones keep their link.                                                     |
| E4: unsigned Mac and Windows runs count                                   | Ben's MacBook runs the unsigned app. Signing is raised again before the move.                                                       |
| E5: prod moves only once the update feed key exists                       | **Not met.** Hard stop at the readiness check.                                                                                      |
| E6: no move notice in the old app                                         | Nothing to do in the old app before the move.                                                                                       |
| Ship unsigned for now (2026-12-08)                                        | Gatekeeper and Windows warnings are expected. Not a failure.                                                                        |
| Same-commit debug connector rows count (2026-12-12)                       | F16 recounts F13 under this ruling; failed debug rows still fail.                                                                   |
| Person-memory and commitments-extraction accepted incomplete              | These two rows stay incomplete, not proven passes; no further proof is required by this ruling.                                     |
| Push and recording-notice rows may count from a debug build               | Debug evidence qualifies these rows; it does not qualify unrelated rows.                                                            |
| Parity differences are not minors                                         | Each open parity row blocks, or Ben rules it row by row.                                                                            |

## Readiness checklist

Evidence for Met is a merged report or a recorded result, including an explicit Ben ruling.
Partly means some evidence exists but named gaps remain; Not met means the requirement is
still open. Status as of 2026-12-12, based on the linked reports and rulings; their build
revisions differ, so this does not claim a single newly qualified prod package.

| #   | Item                                    | Status      | Evidence or gap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --- | --------------------------------------- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Kill gate 1: rehearsal, both rollbacks  | **Met**     | [Run 5](../reports/2026-12-11-phase8-part8-rehearsal-run5.md), build `e253232ab`: 17/17 checks pass on a fresh copy in one uninterrupted run, including before-writes rollback and after-writes freeze, pin and verify. Clean downtime measurements; the last two after-writes verify samples fell below 12 GiB, outside downtime; the report says no rerun needed. Reconcile-after-writes remains unproven (row 7).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 2   | Kill gate 2: parity, every OS           | **Partly**  | Linux is met with accepted incomplete rows (row 4). Windows has the F12/F15 closures but other F7 gaps remain (row 5). Mac remains 41 pass, 0 fail, 83 incomplete of 124 (row 6). Agent must prove the remaining Windows rows or obtain row-by-row rulings; Ben must close the Mac evidence decision.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 3   | Kill gate 3: second computer connects   | **Met**     | [Second-computer rehearsal](../reports/2026-12-11-phase8-part8-second-computer.md), December 12: installed Linux desktop app matched the certificate, signed in and opened Today on both synthetic data and a fresh moved copy. Notes search and tool-backed chat also passed; reference unchanged and guests removed.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 4   | Parity 6a (Linux)                       | **Met**     | [F13](../reports/2026-12-11-phase8-f13-linux-parity.md) plus [F16](../reports/2026-12-12-phase8-f16-linux-follow-up.md): Ubuntu and Fedora each 116 pass, 0 fail, 2 incomplete of 118. Product commit `f118be523`: F16 records coordinator-accepted Ubuntu continuation (25/25 messages saved) and four passing release News rows. Diagnostic limits are below. Ben's 2026-12-12 ruling accepts same-product-commit debug connector evidence; debug push and recording-notice evidence also counts. Person-memory and commitments-extraction remain incomplete by accepted rulings, not proven passes.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 5   | Parity 6b (Windows)                     | **Partly**  | [F37](../reports/2026-12-12-phase8-f37-windows-defender-and-release-rows.md) installs within the approved agent-folder exclusion, closes the repeated fact row with isolation controls and recovery, and qualifies ten release rows with their own controls. Cumulative checklist: **99 pass, 0 fail, 19 incomplete of 118** (101/0/19 of 120 with inherited diagnostics), across builds. F23's retained detections name both tooling and the installer temporary child: the unsigned-installer ship finding remains open despite this clean setup. F37's fresh detection affects only a diagnostic PowerShell command line. [F19](../reports/2026-12-12-phase8-f19-windows-parity-gaps.md) retains the host-lock hold proof; [F12](../reports/2026-12-11-phase8-f12-windows-restore-sharing-voice.md) and [F15](../reports/2026-12-11-phase8-f15-windows-backup-fresh-install.md) retain restore/sharing/voice and fixed-build backup proof. Two release, 15 debug-MSVC and two accepted incomplete rows remain; no fresh full Windows qualification or native installer-lock timing proof.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 6   | Parity 6c (Mac)                         | **Not met** | 83 of 124 rows incomplete. Ben must accept the incomplete own-account run as the Mac evidence or complete the click-only run if his MacBook must connect to prod; otherwise Ben must choose to connect the Mac through another computer. No listed follow-up closes this.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 7   | Rehearsal part 8                        | **Partly**  | [Run 5](../reports/2026-12-11-phase8-part8-rehearsal-run5.md) closes clean timing and stage checks; [second-computer rehearsal](../reports/2026-12-11-phase8-part8-second-computer.md) closes app connection, Notes search and tool-backed chat on a fresh moved copy. [F20](../reports/2026-12-12-phase8-part8-rehearsal-gaps-f20.md) proves one Tasks job kind and Finance/Meals writes on the moved synthetic instance, each with a failing result control. Still open: every job kind against test peers; companion and push crossing; repair after earlier adoption and update; external agent sign-in; plain-http drafts; and reconcile-after-writes on real data. F20 also exercises synthetic SQL/stub reconciliation with rejected-digest, duplicate-job, held-job and stale-refresh controls; F20 did not prove installed-app write reconciliation. [F22](../reports/2026-12-12-phase8-part8-client-crossing-f22.md), [F24](../reports/2026-12-12-phase8-part8-client-crossing-f24.md), [F26](../reports/2026-12-12-phase8-part8-client-crossing-f26.md) and [F28](../reports/2026-12-12-phase8-part8-client-crossing-f28.md) remain partial: [F30](../reports/2026-12-12-phase8-part8-client-crossing-f30.md) proves worker replacement and installed relaunch; [F35](../reports/2026-12-12-phase8-part8-client-crossing-f35.md) diagnoses and corrects the sign-in-route reload, then its single clean crossing reaches authenticated Rust files but stops at an empty app and the 45-second chat-button wait; [F36](../reports/2026-12-12-phase8-part8-client-crossing-f36.md) isolates and fixes the shell waiting on first-start module setup (76.34 seconds), then one clean installed-client journey proves the visible app and saved draft with remove/restore controls under the unchanged driver bound; F36 left interrupted-upload retry blocked by the disabled Rust attachment control and POST 405. [F38](../reports/2026-12-12-phase8-part8-client-crossing-f38.md) implements and host-tests image/text/JSON uploads, owner isolation and an interrupted 2 MiB retry with a failing control; [F41](../reports/2026-12-12-phase8-part8-client-crossing-f41.md) fixes attachment-only sends rejected by the database, proves compiled image/text upload, send and reload persistence against a disposable real database, and completes one clean installed-client crossing with a 2 MiB interrupted upload, successful retry, matching stored bytes and an offline failing control. PDF/DOCX parity and attachment history replay remain assigned to F42. [F21](../reports/2026-12-12-phase8-part8-reconcile-jobs-f21.md) matches all 68 runtime declarations to 71 checklist scenarios and proves eight moved-instance job/result-control pairs; an installed Tasks write survives freeze/branch verification and synthetic-state reconcile/return with failing duplicate and hold controls; the other 60 kinds and recovery after real outbound work remain unproven. [F25 part 2](../reports/2026-12-12-phase8-part8-moved-jobs-f25-part2.md) adds 19 moved synthetic job/result-control pairs, including 16 kinds with local outbound receipts, while its other 11 kinds and reconciliation after real outbound work remain open. [F25 part 1](../reports/2026-12-12-phase8-part8-more-jobs-f25-part1.md) adds 13 moved-instance job/result-control pairs, including nine outbound model receipt windows; 17 of its assigned 30 kinds remain unproven. [F27 part B](../reports/2026-12-12-phase8-part8-moved-jobs-f27b.md) adds three of F25 part 2’s remaining eleven kinds with failing result controls and signed-feed receipts for the outbound upgrade check; eight kinds and reconciliation after real outbound work remain unproven. [F27 part A](../reports/2026-12-12-phase8-part8-more-jobs-f27-part-a.md) proves 8 more moved-instance job kinds with their own wrong-result controls and local receipts where outbound, leaving 9 of its assigned kinds unproven. [F29](../reports/2026-12-12-phase8-part8-outbound-reconcile-f29.md) diagnoses the digest fixture and proves completed/interrupted mail-peer sends through freeze/reconcile/return with failing duplicate-effect and unheld-work controls on a moved synthetic copy; real-data reconciliation remains unproven. [F32](../reports/2026-12-12-phase8-part8-news-calendar-f32.md) proves the reserved calendar day-plan apply job with a failing saved-result control and one local Google-peer write; both News jobs remain unproven because the installed client rejects the local feed certificate despite OS trust. [F31](../reports/2026-12-12-phase8-part8-mail-bank-push-f31.md) proves the nine remaining mail, bank and push kinds on the moved synthetic instance using a debug server of the exact release commit, each with its own failing wrong-result control and local peer receipt; this includes the bank stand-in under the same debug ruling and leaves the other row 7 gaps open. [F34](../reports/2026-12-12-phase8-part8-news-debug-f34.md) proves both News kinds on the moved synthetic instance using a debug server of the exact release commit, treating the feed stand-in under the same ruling, each with its own failing wrong-result control and local feed receipt; the other row 7 gaps remain open. [F33](../reports/2026-12-12-phase8-part8-wellness-reminders-f33.md) activates the approved Wellness reminder seam and proves one generic owner notification per due dose on the moved synthetic instance, with a failing missing-notification control; browser rendering and push remain unproven. |
| 8   | Decisions E1 to E9                      | **Met**     | Ruled by Ben: E1 (a), E2 (a), E3 (a), E4 (a), E5 (a), E6 (a), E7 (c), E8-1 to E8-9, E9. Ben ruled E8-7 and E8-8 on 2026-12-11: drop the ten Finance write queues and the Job Search queues. E5 is ruled but its key is not met (row 9).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 9   | Decision E5: app update feed key        | **Not met** | The key does not exist. Ben must generate and store it (Phase 7 D4). The only other route is a new Ben ruling choosing E5 option (b), update prod by hand. This runbook does not assume that.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 10  | Phase 7 exit                            | **Partly**  | [Exit report](../reports/2026-12-11-rust-phase7-exit.md): GO to start the runbook, NO-GO to move. Later Linux parity proves Today, backup creation and verification on the tested packages ([F13](../reports/2026-12-11-phase8-f13-linux-parity.md), [F16](../reports/2026-12-12-phase8-f16-linux-follow-up.md)); these are Phase 8 evidence, not a rerun of the Phase 7 native-package gate. Agent must confirm the package selected for prod has that evidence; AppImage remains unqualified. Ben must close Mac evidence, supply the feed key and revisit signing (rows 6, 9, 13).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 11  | Verified independent backup off the box | **Not met** | No evidence recorded. Ben must name the off-box destination and confirm the recovery words; the part 10 agent must copy the independent backup there, restore that off-box copy into scratch, and record a counts-only comparison to the part 7 reference (Step 0.4). This task did not back up prod.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 12  | Prod facts match the rehearsal shape    | **Not met** | Ben must provide or confirm the private part 7 inventory; the part 10 agent must check it before the window. Reconcile-after-writes supports one database, one app and one worker container, all on Docker volumes. Unclassified inventory items must be zero; Ben must rule on any unsupported shape.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 13  | Signing raised again with Ben           | **Not met** | Ben ruled "ship unsigned for now"; unsigned packages count and signing is deferred, not failing. The exit report still requires raising signing again before the prod move. Ben must reaffirm unsigned shipping for this move or provide signing credentials and require signed-package proof.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 14  | Window approved                         | **Not met** | Ben must approve `<WINDOW>`. Run 5 measures about 20 minutes of essential downtime and a 27-minute rehearsal span; plan 25–30 minutes for the move, with at least a 90-minute window for margin and rollback (see Timings). No window approval is recorded.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |

F16 limits: F13's partial-save cause, isolated manual continuation and a completed Gmail
history checkpoint remain unproven. Ubuntu News refresh passed after a reboot retry for a
clock-related failure. The 116/0/2 totals are the latest evidenced row results, not proof of
these additional diagnostics.

Gate rule: if any check fails, prod does not move. The report says what failed, what fixes it
and what it costs, and Ben decides.

## Roles

| Role        | Does                                                                                                        |
| ----------- | ----------------------------------------------------------------------------------------------------------- |
| Ben         | Present for the whole window. Approves each go point. Holds the recovery words. Signs in at each client.    |
| Agent       | Runs commands, reads results, writes the counts-only record. Never prints a secret. Stops at each go point. |
| Coordinator | Receives status. Does not run commands on prod.                                                             |

## Go points

Four places where the agent stops and Ben answers yes or no in plain words.

| Go point | Before                       | Ben decides                                                                                |
| -------- | ---------------------------- | ------------------------------------------------------------------------------------------ |
| G1       | Step 1.1 (fence)             | Readiness is met and the window starts.                                                    |
| G2       | Step 3.3 (reconciliation)    | The import report is acceptable. Workshop and Food moved preserved and inactive, as ruled. |
| G3       | Step 4.1 (activate)          | Activate. After this, rollback R2 and R3 are the only returns.                             |
| G4       | Step 7.1 (keep or roll back) | Keep the moved server, or roll back.                                                       |

## Phase 0: before the window (no downtime)

Per the task brief, prod is stopped on purpose today. Confirm that with Ben at Step 0.1. If it
is running, the old app is still serving users until Step 1.1; never start it for a check.

### Step 0.1 Readiness check

- Who: Agent, then Ben.
- Do: walk the readiness checklist. Every row must read met, or carry a written ruling from Ben.
- Check: the filled checklist is attached to the window approval.
- Undo: none.

### Step 0.2 Fresh build and tools

- Who: Agent.
- Do: install the Rust package built from the commit run 5 passed on (run 5 tested `e253232ab`), on
  `<PROD_HOST>`. Confirm the commit matches run 5's build record. Place `moss-docker-export` and
  the staged first-party packages beside it.
- Check: the build commit equals the rehearsal commit; the package count equals the rehearsal's
  (20 in run 3).
- Undo: uninstall the package. Nothing else has changed.

### Step 0.3 Inventory and plan

- Who: Agent.
- Do: run the read-only inventory against prod's stopped data (it reads Docker `inspect`, `ps` and
  one read-only database snapshot).

```bash
moss-docker-export inventory --config <MOVE_PLAN>
```

- Check: exit 0, no `inventory_unclassified`. Counts match the part 7 reference (run 4 reference:
  249 tables, 2,209,921 rows, 15 roles, 9 mounts, 2 databases; the live prod numbers come from the
  private reference, not these). Host units, cron entries and host writers are listed under
  `<SUPERVISORS>`.
- Record every declared exclusion (run 3 excluded 1 other source database and 38,564 files across
  2 roots by plan) and Ben confirms each. The export plan lists one database only.
- Undo: none, it is read-only.
- If it prints `inventory_unclassified` or exits 2: stop. Do not move.

### Step 0.4 Independent backup off the box

This task does not run it. It describes the step Part 10 must perform and record.

- Who: Agent for the copy, Ben for the recovery words.
- Do: take a prod backup with the old install's backup script (`scripts/backup-full.sh`, steps in
  `docs/operations/backup.md`, the method the plan's rehearsal-copy seam names). Copy the archive
  and the keys it needs to `<BACKUP_REMOTE>`, off this computer. Restore the off-box copy into a
  throwaway stack in a scratch folder (never prod's volumes), following the same document, then
  compare counts to the part 7 reference. Exact flags come from that script's own usage text; none
  are guessed here.
- Check: row and file counts equal the reference; the restore ran from the off-box copy; the
  record names size and time, no content. Ben confirms the recovery words open the copy.
- Undo: delete the throwaway stack and scratch restore. Keep the off-box copy.

### Step 0.5 Disable the old supervisors

- Who: Agent, with Ben's approval for any host unit.
- Do: disable every host unit and cron entry listed under `<SUPERVISORS>` that starts the old
  project, and stop any host process that writes into a bind-mounted root.
- Check: the inventory's host section lists no enabled unit or cron entry and no open file.

```bash
moss-docker-export check-one-writer <RECEIPT>
```

This needs a receipt, which exists only after Step 1.1. Before the export, read the host
section of the inventory output instead, and run `check-one-writer` again right after the fence.

- Undo: re-enable the units. The old install is untouched.

### Step 0.6 Free space

- Who: Agent.
- Do: confirm free space for the archive, the moved data, the pinned after-writes backup and a
  recovery copy. Run 4 used a 3.1 GB export, a 4.4 GB pinned backup and a full second copy of the
  old data for the recovery path. Size the disk from the live data sizes in the inventory.
- Check: `df` on the destination disks shows the room; the archive path is on a disk with the room.
- Undo: none.

### Step 0.6b Baseline on the old app

- Who: Agent, with Ben's yes, only if the old app may be started for a check.
- Do: as the rehearsal did before export, sign in with a test account and load a page in a phone-sized
  browser. If prod is stopped on purpose, skip this step and say so in the record.
- Check: sign-in and one page load pass; no outside call is made by test actions.
- Undo: stop the old app again, or go straight to Step 1.1.

### Step 0.7 Client list

- Who: Ben.
- Do: list every client in use: phone browser, installed web app, push subscriptions, Trail
  Marker, the Android delivery app, Meetings companions, `<MACBOOK>`. Choose the order to
  reconnect them.
- Check: each client has a line in the private file.
- Undo: none.

## Phase 1: fence and export (downtime starts)

### Step 1.1 Go point G1, then fence and export

- Who: Ben says go. Agent runs.
- Do: take the archive path and run, from a terminal Ben can watch:

```bash
moss-docker-export --config <MOVE_PLAN> --output <ARCHIVE>
```

The exporter checks every file name first (the old app keeps running during this check). A
refused name is listed and nothing has changed. Then it prints that the old app and database
are about to stop. It writes `<RECEIPT>`, sets restart policies to `no`, stops and verifies
every writer, dumps roles and the database, stops the database, and shows the recovery words
once.

- Terminal: the exporter shows the words only on the controlling terminal (or an inherited private
  pipe with `--recovery-fd`), and refuses before it changes anything if neither exists. Ben
  watches that terminal.
- Who holds what: Ben writes the recovery words down privately, apart from the archive. The agent
  never sees them.
- Check: exit 0; `<RECEIPT>` exists with the fenced state; every container in `<SOURCE_WRITERS>`
  is stopped with policy `no`; archive size is recorded (run 4: 3,116,868,358 bytes).
- Timing: `T-export`.
- Undo: R1 (the export never led to an import). If the export stops part way, the receipt stays in
  `fencing`, `start-old-app` refuses it, and the old containers are started by hand (see R1).

### Step 1.2 Check the fence

- Who: Agent.
- Do:

```bash
moss-docker-export check-fence <RECEIPT>
```

- Check: the report shows no new container in the project, none mounting a source volume, no
  host process holding a root open, no enabled supervisor.
- Undo: R1.

### Step 1.3 Source digest at the fence

- Who: Agent.
- Do: the exporter already records the original's row and file digest in the receipt
  (`originalDigest`). Rollback R2 re-takes that digest by starting the old database alone, which
  writes engine housekeeping files (not rows) to the original volume. The rehearsal also took a
  separate digest at the fence (`phase8_rehearsal.py --stage source`); that is a rehearsal tool, not
  a prod command. For prod, check the receipt holds `originalDigest` and record that it does.
- Check: `<RECEIPT>` holds the digest; the old app remains stopped.
- Undo: R1.

## Phase 2: import

### Step 2.1 Open the import screen

- Who: Ben, at `<PROD_ADDRESS>` on the new Rust server's private port (the first start is private,
  not on the old address).
- Do: open the app's import screen. Choose `<ARCHIVE>`, enter `<RECOVERY_WORDS>`. Name a
  destination for every captured folder, or take the defaults (`vault/private` for the vault).
- Check: the screen shows source versions, account count, sizes, and the shared-computer notice.
- Undo: leave the screen. Nothing has been written.

### Step 2.2 Check export

- Who: Ben clicks "check export"; Agent reads the result.
- Check: no file name needs a rename, no name collision, no "damaged" error. Run 4: 49 seconds.
- Timing: `T-screen-check`.
- If a name or size is refused, rename or set aside the named file in the old data under Ben's
  approval, then export again from Step 1.1. Run 1 of the rehearsal needed this for 13 non-ASCII
  names and a carried JSON file over 16 MiB (stand-in rename and set-aside steps). Runs 3 and 4 passed
  those inputs unchanged, so a refusal on prod is new and is a finding.
- Undo: R1.

### Step 2.3 Move

- Who: Ben clicks "move".
- Do: the importer restores an isolated database, compares row and file digests with the export,
  checks credential records, validates migrations, remaps path columns and stages the data. Run 4:
  930 seconds on a quiet start, 1,310 seconds while two other VMs ran.
- Check: the screen reports every table matched, 0 only moved, 0 missing, and the declared
  changes (run 4: 246 match, 2 declared changes).
- Timing: `T-screen-move`.
- Undo: leave the screen. Cleanup of the staged destination is best effort and can leave a fenced folder to remove by hand. The old data is untouched.
  R1 if Ben abandons the move.

## Phase 3: reconcile

### Step 3.1 Reconciliation report

- Who: Ben reads; Agent records counts.
- Check: row counts, folder counts (run 4: 100 module files, 5,161 note files, 1,812 vault files
  matched on the copy), accounts needing sign-in, credentials that need re-entry, inactive
  modules (Workshop and Food preserved and inactive, as ruled), imported jobs and their
  dispositions.
- Undo: R1.

### Step 3.2 Account and sign-in check

- Who: Agent.
- Check: every account is either carried (password record present) or listed as needing recovery.
  Run 4: 2 password records, 0 stranded, 0 live old sessions. **Expect everyone to sign in
  again.** Rust has no password reset, change-password or social sign-in; Ben must hold working
  credentials for every account first.
- Undo: R1.

### Step 3.3 Go point G2

- Who: Ben.
- Decide: accept the report. If the reconciliation lists anything unexplained, stop here.
- Undo: R1.

## Phase 4: activate

### Step 4.1 Go point G3, then activate

- Who: Ben says go and clicks "activate" with the report digest. Agent watches.
- Do: the activation calls the live fence check again (a saved receipt is not enough), starts
  the moved server once, and waits for readiness. A start that is uncertain stays recorded and is
  handled by reconciliation, never retried blindly.
- Check: screen reports active; the old app and database remain stopped; one server answers.
  Run 4: 18 seconds.
- Timing: `T-activate`.
- Undo before any write: R2. After a write: R3.

### Step 4.2 First start and module readiness

- Who: Agent.
- Check: the server logs "modules ready" with Finance listed. Run 4 fixed build: 72 seconds,
  15 checks. **A log that repeats "waiting for owner setup or module installation" for more than
  five minutes is the run 4 failure (permission denied to set a role); stop and roll back.**
- Timing: `T-modules-ready`.
- Undo: R2.

### Step 4.3 Moved digests

- Who: Agent.
- Do: compare row and file digests on the moved server to the export. Run 4: 177 seconds.
- Check: 246 or the prod equivalent match, 2 declared changes, 0 only moved, 0 missing.
- Timing: `T-moved-digest`.
- Undo: R2.

## Phase 5: address takeover

### Step 5.1 Check the address takeover

- Who: Agent. The takeover is part of Step 4.1: activation takes over the old port after the live
  fence check (an unfenced source makes it refuse). This step verifies it; it has no separate
  command.
- What activation did: the moved server takes the old port and serves https there. Plain http to that port gets a
  308 redirect to https. The certificate is regenerated for the old addresses; on failure the
  earlier certificate is put back. Sharing stays off until Ben turns it on; if the old port was
  open to other devices the finished screen says so.
- Check: `<PROD_ADDRESS>` answers over https; plain http redirects; the page worker path returns
  the replacement worker.
- Undo: R2 before writes, R3 after. Retiring the moved server stops it serving the old port; the old
  app takes the port back when it starts, with its own certificate and settings.

### Step 5.2 Sharing

- Who: Ben.
- Do: on the Sharing screen, turn sharing on if the old install was reachable beyond this
  computer.
- Check: a second device reaches the address; the firewall rule is present.
- Undo: turn sharing off.

## Phase 6: verify

### Step 6.1 Reads, reboot, chat

- Who: Agent.
- Check: one read per module returns 200 (run 4: 16 of 16, 8 seconds); reboot the computer and
  confirm the moved server returns by itself and the old containers stay stopped (run 4: 8.5
  seconds); run chat with a tool and check the recorded tool call and its row (the rehearsal used
  a local model fixture; on prod this uses Ben's configured model, so Ben signs in to it first).
- Timing: `T-verify`.
- Undo: R2 or R3.

### Step 6.2 Ben signs in

- Who: Ben, at `<PROD_ADDRESS>` in a browser.
- Check: sign-in as `<OWNER_ACCOUNT>` works; Today, one real item per module he uses, and the
  vault open. Ben states what looks wrong, if anything.
- Undo: R2 or R3.

### Step 6.3 Phone

- Who: Ben, on `<PHONE>`.
- Do: open the same address. The old page worker is replaced on the next visit. Sign in again.
- Check: Rust pages load; no stale page; push arrives on a subscription made before the move.
  Drafts typed in an http-origin page stay behind (known gap).
- Undo: none for the phone. See rollback.

### Step 6.4 Ben's MacBook

- Who: Ben, on `<MACBOOK>`.
- Do: install the unsigned app, open it past the Gatekeeper warning, choose "connect to a
  server" and add `<PROD_ADDRESS>`. Compare the certificate code shown on both screens.
- Check: Today opens through the app. Gatekeeper first-open has never been run on a Mac, so
  expect to find a gap here and record it.
- Undo: remove the server from the app.

### Step 6.5 Other clients

- Who: Ben.
- Do: Trail Marker, the Android delivery app and Meetings companions each sign in or re-pair
  (read from code; never driven in rehearsal).
- Check: each client works or is on the "sign in again" list.
- Undo: none.

## Phase 7: backup verify and decision

### Step 7.1 First backup on the moved server

- Who: Ben at the Backup screen; Agent verifies.
- Do: make a backup from the app, copy it to `<BACKUP_REMOTE>`, and run the restore check on a
  second machine or a scratch instance with Ben's recovery words.
- Check: the restore shows the planted item or the counts match. F13 later proved backup creation and verification on its Linux packages.
  This step still must prove the moved prod instance on the selected final package.
- Timing: `T-backup`.
- Undo: delete the scratch restore. Keep the backup.

### Step 7.2 Go point G4

- Who: Ben.
- Decide: keep, or roll back. After this point the old install, its snapshot, images and volumes
  stay untouched until the support window ends (two supported Rust releases and 90 days after the
  Rust release, whichever is later) and an independent recovery copy is restored and verified.

## Rollback cases

All cases keep the original Docker data untouched and never run old and new at once. Images need
a tag in the keep list or the label `keep-from-prune=true` so cleanup does not remove them.

| Case | When                                                            | Result                                                                                       |
| ---- | --------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| R1   | Export or import abandoned, never activated                     | Old app restarts on the original. Nothing imported.                                          |
| R2   | Activated, Rust accepted no writes                              | Rust retired, old app restarts on the original, digests match the fence.                     |
| R3   | Rust took writes                                                | Rust frozen and pinned as a branch with a list of records the old app lacks. See note below. |
| R4   | The moved server fails at start or does not return after reboot | Stop. Diagnose first. Then R2 if no writes, R3 if writes.                                    |

### R1: nothing imported

- Who: Agent, with Ben's yes.
- Do:

```bash
moss-docker-export start-old-app <RECEIPT> --nothing-imported
```

- The command needs that flag as the owner's confirmation. It starts the database alone, compares
  to the receipt's `originalDigest`, restores policies and networks, then starts app and worker.
  It refuses with `start_data_taken` if activation had marked the data as taken.
- Check: old app answers at the old address with the old data; Rust is not running.
- If the export stopped part way (receipt in `fencing`), `start-old-app` refuses. Start those
  containers by hand, restoring each one's recorded restart policy and networks from the receipt.
- Timing: `T-r1`.

### R2: before any Rust write

- Who: Agent, with Ben's yes.
- Do:

```bash
moss-docker-export retire-instance --instance <RUST_INSTANCE> --install <INSTALL_FOLDER>
```

```bash
moss-docker-export release-fence <RECEIPT> --instance <RUST_INSTANCE>
```

- `retire-instance` compares every imported table with the digests taken at the end of the
  import. Any difference refuses with `rollback_rust_wrote` and names up to six tables; go to R3.
  Otherwise the instance is marked retired and will not start again. `release-fence` starts the old
  database alone, compares row and vault digests to the fence digest (`release_data_changed`
  refuses, leaving the old side stopped), then restores policies and networks and starts app and
  worker.
- Check: old app on the original data, matches the fence digest; reboot; old containers return,
  the Rust server does not.
- Timing: `T-r2` (run 4: retire 101 to 151 s, digest compare 242 to 335 s, release 133 to 192 s).

### R3: after Rust took writes

- Who: Agent, with Ben's yes. Ben decides what happens next.
- Do:

```bash
moss-docker-export freeze-instance --instance <RUST_INSTANCE> --install <INSTALL_FOLDER>
```

```bash
moss-docker-export verify-branch --instance <RUST_INSTANCE> --install <INSTALL_FOLDER>
```

- `freeze-instance` lists every record added, changed or removed since the import by module,
  table and record ID, takes a backup, restores it into a scratch cluster to check it shows the
  same list, pins the backup, sets the database read-only and marks the instance retired with
  writes. It refuses with `rollback_no_writes` (use R2) or `rollback_list_mismatch`.
  `release-fence` then refuses with `release_rust_wrote`. Printed output holds counts only; record
  IDs stay in the branch record and the import report.
- Ben's ruling E1 makes the move one way. The reconcile commands below are built (part 4b) but not
  shown in runs 4 or 5, whose after-writes cases cover freeze, pin and verify only. Treat them as
  unrehearsed on real data. The frozen branch restores on its own and is the
  recovery path for Rust writes. The old app resumes only on a reconciled recovery copy, never on
  the original, and only if Ben decides he wants it:

```bash
moss-docker-export reconcile-prepare <RECEIPT> --instance <RUST_INSTANCE> --install <INSTALL_FOLDER>
```

```bash
moss-docker-export reconcile-accept <RECEIPT> --instance <RUST_INSTANCE> --install <INSTALL_FOLDER> --digest <PLAN_DIGEST>
```

`reconcile-prepare` clones the old
database and vault into a recovery copy with every old container stopped and prints counts only.
`reconcile-accept` marks jobs Rust completed, holds uncertain jobs and sets rotated connectors to
`error` for reconnect, then starts the app and worker clones. A reboot before acceptance starts
no old container. Supported shape: one database, one app and one worker container on Docker
volumes. Held jobs have no screen yet; their IDs are in the private reconcile file.

- Check: the branch restores with matching records and backup ID (run 4: 4,437,505,500-byte
  backup, verified in 620 seconds); a write after the freeze is refused; the original digest is
  unchanged.
- Timing: `T-r3` (run 4: freeze and pin 1,281 s, verify 620 s).

### R4: server fails at start or after reboot

- Do: capture the fixed failure word and the Postgres error code from the logs (never content),
  stop, and ask Ben. Do not edit the moved data. Choose R2 or R3 by whether any write has been
  accepted.
- Known failure in this shape: module startup logs "waiting for owner setup or module
  installation" forever (run 4, fixed in `migrations.rs`); chat fails with a generic agent error
  when the data folder is deep (run 4, fixed with a short socket folder).

## Timings

Seconds, host wall time. "Run 4" is run 4's clean first pass unless marked. Downtime marks steps
that hold the window open. Run 5 values come from its merged report; prod fills the last one.

| Step                                |         Run 4 (first pass) | Run 5  | Prod | Downtime |
| ----------------------------------- | -------------------------: | ------ | ---- | -------- |
| T-export (1.1)                      |                      277.6 | 304.7  |      | yes      |
| T-source-digest (1.3)               |                      276.8 | 218.8  |      | no       |
| T-screen-check (2.2)                |                       49.3 | 44.6   |      | included |
| T-screen-move (2.3)                 |                      929.8 | 791.7  |      | included |
| T-activate (4.1)                    |                       17.9 | 15.9   |      | included |
| Import total                        |                     1002.1 | 856.4  |      | yes      |
| Moved server start                  |                        1.6 | 1.5    |      | yes      |
| T-modules-ready (4.2)               | 72.0 (fixed build, pass 2) | 45.7   |      | yes      |
| T-moved-digest (4.3)                |                      176.8 | 133.8  |      | no       |
| T-verify: one read per module       |               8.1 (pass 2) | 6.5    |      | no       |
| T-verify: reboot                    |               8.5 (pass 2) | 8.3    |      | no       |
| T-verify: chat with a tool          |               2.1 (pass 2) | 1.8    |      | no       |
| T-r2: retire                        |                      100.9 | 93.0   |      | yes      |
| T-r2: old data against fence digest |                      241.9 | 200.0  |      | no       |
| T-r2: release                       |                      133.1 | 110.9  |      | yes      |
| T-r3: freeze and pin                |            1281.1 (pass 2) | 1103.8 |      | yes      |
| T-r3: verify pin                    |             620.2 (pass 2) | 569.7  |      | no       |
| T-backup (7.1)                      |                            |        |      | no       |

[Run 5](../reports/2026-12-11-phase8-part8-rehearsal-run5.md) measured essential downtime:
export 304.7 + import 856.4 + start 1.5 + modules ready 45.7 = about 1,208 seconds
(20 minutes). The export-to-ready span was 1,617 seconds (27 minutes), including
rehearsal-only checks and VM boots. Plan 25–30 minutes for the move, within a window of at
least 90 minutes including margin and rollback. Before-writes rollback adds about 204 seconds
of downtime; after-writes freeze and pin takes about 18 minutes. This does not prove the
optional reconcile-after-writes path. The final two verify samples fell below 12 GiB available;
they were outside downtime and the report says no rerun needed.
Prod's data is the rehearsal's data, so sizes should match; if the live data has grown, scale the
export and import rows by size.

## Known gaps carried into the window

- Everyone signs in again after the move. Rust has no password reset or social sign-in.
- Plain-http drafts and an installed app tied to the http origin do not carry. Https starts fresh.
- Trail Marker, the Android delivery app and Meetings companions were read from code, not driven.
- The rehearsal chat used a local model fixture. No external agent sign-in was proven.
- Finance and Meals reads are proven on the real-data rehearsal; [F20](../reports/2026-12-12-phase8-part8-rehearsal-gaps-f20.md) adds writes with failing controls on synthetic data only.
- An instance adopted earlier and then updated is not repaired by a non-privileged startup audit.
- The after-writes reconcile path supports one database, one app and one worker on Docker volumes.
- Held jobs after a reconcile have no screen.
- Run 3's first-start failure (module reads 500 on Finance and Meals, Postgres 42501) was fixed in
  run 4's build. Its root cause for older adopted instances is open (see above).
- The second-computer app connection is proven on a fresh moved copy (row 3). One job per kind
  and client crossing remain unproven by the listed rehearsal reports.
- Windows and Mac packages are unsigned; Gatekeeper first-open and a notarized launch never ran.
- Every Linux and Windows proof ran in a VM on the build box, not on physical hardware.

## After the window

- Part 11 observes the first real run of each job kind, connector refreshes, phone and companion
  use and scheduled backups. The original install, the frozen snapshot, old images and volumes
  stay until Ben approves deleting them and the support window has ended, after an independent
  recovery copy is restored and verified.
- Record in the move report: every step's counts, digests and timings; each finding; each
  rollback case not used and why. No real-data file goes into the repo or under the shared link
  folder.
