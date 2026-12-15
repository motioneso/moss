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

**Part 10 ran on 2026-12-15 under Ben's 2026-12-14 ruling ([F99](../reports/2026-12-14-phase8-prod-move-f99.md)).** Prod moved through Phase 5;
Phases 6–7 and G4 wait for Ben. The text below is kept as it stood before the move, except
readiness rows 7, 11, 12 and 14 and the Prod timings column, which F99 updated. The verdict below
is the pre-move verdict; Part 10 ran under Ben's ruling.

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
- Failure cases are numbered R1 to R4. After activation, stop and start over from the
  untouched original under a fresh approved plan; there is no rollback. If a move fails after
  the new app started, expect that some emails or notifications may repeat when we start over
  (accepted risk, Ben 2026-12-12, JS-613).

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
| E1 (a), 2026-12-04: the move is one way                                   | Superseded by the 2026-12-12 no-rollback ruling below.                                                                              |
| No rollback, 2026-12-12                                                   | If the move goes wrong, start over from the untouched original. No old-app restart or reconciled old-app recovery after acceptance. |
| E2: prod moves to the same Linux computer, beside the kept Docker volumes | Activation checks live Docker state on the same host.                                                                               |
| E3: keep the address                                                      | The moved server takes over the old port and addresses. Phones keep their link.                                                     |
| E4: unsigned Mac and Windows runs count                                   | Ben's MacBook runs the unsigned app. Signing is raised again before the move.                                                       |
| E5: prod moves only once the update feed key exists                       | **Met** (2026-12-14, F97). Keys exist; release builds pin them.                                                                     |
| E6: no move notice in the old app                                         | No notice is added to the old app; the owner tells each user to preserve unfinished chats before fencing (Step 0.8).                |
| Ship unsigned for now (2026-12-08)                                        | Gatekeeper and Windows warnings are expected. Not a failure.                                                                        |
| Same-commit debug connector rows count (2026-12-12)                       | F16 recounts F13 under this ruling; failed debug rows still fail.                                                                   |
| Person-memory and commitments-extraction accepted incomplete              | These two rows stay incomplete, not proven passes; no further proof is required by this ruling.                                     |
| Push and recording-notice rows may count from a debug build               | Debug evidence qualifies these rows; it does not qualify unrelated rows.                                                            |
| Parity differences are not minors                                         | Each open parity row blocks, or Ben rules it row by row.                                                                            |

Additional owner rulings, 2026-12-12 ([F69](../reports/2026-12-12-phase8-http-draft-warning-f69.md)):

- **"warn before the move"**: accept that unfinished chats stay in the old browser;
  the owner asks every user to send or copy them before the fence (Step 0.8).
  The new app repeats the warning before export and activation. No draft export/import.
- **"Accept it, the apps match"**: accept G21's missing-provider People indexing
  no-op, matching the old app. This closes its runtime and final scenario disposition;
  it does not prove a saved person search row.
- **"Yes, ship unsigned"**: accept unsigned Windows shipping after the clean F40
  manual install with protection on, Edge's Keep anyway warning and unexplained F23
  detections. The historical F23 rows remain open.
- **"Yes, accept it"** (JS-613): accept that a failed attempt's already-sent emails or
  notifications may repeat after a start-over. This closes the F56 cross-attempt
  completed-send suppression and uncertain-send hold requirement as an accepted risk;
  it does not prove handler safety.

## Readiness checklist

Evidence for Met is a merged report or a recorded result, including an explicit Ben ruling.
Partly means some evidence exists but named gaps remain; Not met means the requirement is
still open. Status as of 2026-12-12, updated 2026-12-14 for rows 5, 7 and 9 to 14 (F97) and 2026-12-15 for rows 11, 12 and 14 (F99), based on the linked reports and rulings; their build
revisions differ, so this does not claim a single newly qualified prod package.

<!-- prettier-ignore -->
| #   | Item                                    | Status      | Evidence or gap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| --- | --------------------------------------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Kill gate 1: retained rehearsal evidence  | **Met**     | [Run 5](../reports/2026-12-11-phase8-part8-rehearsal-run5.md), build `e253232ab`: 17/17 checks pass on a fresh copy in one uninterrupted run, including before-writes rollback and after-writes freeze, pin and verify. Clean downtime measurements; the last two after-writes verify samples fell below 12 GiB, outside downtime; the report says no rerun needed. These rollback observations are historical; F50 removes the requirement to complete rollback-only proof. Source safety remains required (row 7).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 2   | Kill gate 2: parity, every OS           | **Partly**  | Linux is met with accepted incomplete rows (row 4). Windows has the F12/F15 closures but other F7 gaps remain (row 5). Mac is 113 pass, 1 fail, 4 incomplete of 118 (row 6, [F95](../reports/2026-12-14-phase8-mac-qualification-f95.md)). Agent must prove the remaining Windows rows or obtain row-by-row rulings; Ben must close the Mac evidence decision.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 3   | Kill gate 3: second computer connects   | **Met**     | [Second-computer rehearsal](../reports/2026-12-11-phase8-part8-second-computer.md), December 12: installed Linux desktop app matched the certificate, signed in and opened Today on both synthetic data and a fresh moved copy. Notes search and tool-backed chat also passed; reference unchanged and guests removed.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 4   | Parity 6a (Linux)                       | **Met**     | [F13](../reports/2026-12-11-phase8-f13-linux-parity.md) plus [F16](../reports/2026-12-12-phase8-f16-linux-follow-up.md): Ubuntu and Fedora each 116 pass, 0 fail, 2 incomplete of 118. Product commit `f118be523`: F16 records coordinator-accepted Ubuntu continuation (25/25 messages saved) and four passing release News rows. Diagnostic limits are below. Ben's 2026-12-12 ruling accepts same-product-commit debug connector evidence; debug push and recording-notice evidence also counts. Person-memory and commitments-extraction remain incomplete by accepted rulings, not proven passes.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 5   | Parity 6b (Windows)                     | **Partly**  | [F37](../reports/2026-12-12-phase8-f37-windows-defender-and-release-rows.md) closes the repeated fact row and ten release rows. [F39](../reports/2026-12-12-phase8-f39-windows-debug-adapters.md) qualifies all 15 assigned debug rows on the verified same-commit MSVC fixture package, each with its own failing control and fresh recovery. Cumulative checklist: **116 pass, 0 fail, 2 incomplete of 118** (118/0/2 of 120 with inherited diagnostics), across builds. Both additional update rows close in debug scope under Ben’s JS-630 ruling that debug-build rows count; [F72](../reports/2026-12-12-phase8-digest-release-f72.md#windows-update-dispositions) applies F39’s existing pass/control/recovery without a new Windows run. Update payload installation is not qualified. Accepted-commitments and person-memory remain accepted incomplete. Ben closed the unsigned-installer ship-decision row on 2026-12-12: "Yes, ship unsigned" ([F69](../reports/2026-12-12-phase8-http-draft-warning-f69.md#unsigned-windows-ship-ruling)); fixture archive staging still does not qualify installation, shortcuts or uninstall. [F40](../reports/2026-12-12-phase8-f40-windows-manual-install.md) records the real unsigned Edge/installer/first-run/sign-in path with real-time and behavior protection enabled and no exclusions; its recovery-key fields used a disclosed one-shot accessibility helper. Edge required Keep and Keep anyway for an Unknown publisher; no separate blue SmartScreen dialog appeared. Ben accepted unsigned shipping after reviewing this evidence; this does not dismiss historical installer detections. F40 also credits F39's 15 debug rows in F43: Windows 27 closed/10 open of 37; full ledger 132 closed/4 not needed/40 open of 176. Original F23 events are unrecoverable. F19, F12 and F15 retain earlier proof. At that earlier checkpoint, fresh full Windows, physical-hardware and native installer lock timing were unqualified; F80 below subsequently proves the native lock observation only. [F67](../reports/2026-12-12-phase8-windows-console-windows-f67.md) adds the first-launch terminal/foreground finding, now closed by [F68](../reports/2026-12-12-phase8-windows-first-launch-proof-f68.md): a fresh protected normal-user install of the F67 release (run 49052047922) puts Moss in front with no visible terminal windows and reaches real sign-in, while a fresh exact-F40 control shows the old Moss console. Four hidden helper console hosts remain under the database, server and runner processes; Windows creates them for console programs started without a window, and no user sees them, so the coordinator closed the item on the user-visible result. Current F43 totals after F72 are Windows 31 closed/7 open of 38 and full ledger 139 closed/4 not needed/34 open of 177. The historical F23 event-history and detection-discrepancy rows remain open. [F80](../reports/2026-12-12-phase8-windows-full-qualification-f80.md) records a new native fixture-enabled installer over local main df0e59dea, its digest, normal protected installation, untouched focus and fixture sign-in. The first backup verifies. Native installer-owned lock timing now closes: the actual server image holds the lock during Finance installation, a competing byte-lock fails, then succeeds after completion. F80 completed the fresh matrix on that one installer: 115 pass, 1 fail, 2 accepted incomplete of 118. Native restore controls, original owner and Scratchpad pass, but restored Tasks returns an empty HTTP 400 and cannot load. [F87](../reports/2026-12-13-phase8-restored-tasks-f87.md) reproduces the empty Tasks HTTP 400 before backup on a host fixture, isolates fuel exhaustion and declares the Tasks 0.1.11 budget. This does not establish F80’s particular Windows cause. [F88](../reports/2026-12-13-phase8-windows-restored-tasks-f88.md) repeats the native fresh-copy restore journey on replacement run 49126014440 with Tasks 0.1.11: forty Tasks return HTTP 200 with identical immediate pre-backup/restored bytes and the restored Tasks screen opens. Damaged-backup and wrong-word refusals publish no restored instance; correct restore, original owner and saved Scratchpad pass. The remaining F80 matrix rows were not repeated on this installer, so fresh full qualification stays open. At F88, ledger totals were 177 tracked, 143 closed, 4 not needed, 30 open; Windows 32 closed/6 open of 38. Historical cumulative 116/0/2 across builds is unchanged. [F90](../reports/2026-12-13-phase8-windows-final-qualification-f90.md) completes the fresh full Windows matrix and sequential clean-copy restore journey on one verified fixture-enabled native installer (62b4a101e70d79617f99b404f07dfa11e81617d4ebd178496b52b2ad24f749a8, run 49157327675 on 3e5d8fca6, paired release unchanged): **116 pass, 0 fail, 2 accepted incomplete of 118**, including untouched first launch, native installer-owned lock timing, five-phase external-peer sharing, byte-lock backup contention, uninterrupted damaged-backup and wrong-word restore refusals with zero published directories, byte-identical immediate pre-backup/restored forty-Tasks HTTP 200 reads (Tasks 0.1.11, 19,491 bytes) and the opened restored Tasks screen with Defender protection on and only the approved C:\mossagent helper exclusion. Fresh full Windows qualification on one build now closes in fixture-enabled native installer scope: current ledger totals are **177 tracked, 144 closed, 4 not needed, 29 open**; Windows **33 closed/5 open of 38**. Row 5 stays Partly because physical Windows hardware, release-profile runtime qualification, update payload installation, packaged Windows attachment workers, accepted-incomplete Commitments/person-memory scope and the historical F23 Defender rows remain open. F97 (Ben, 2026-12-14): D4, VM results are enough, so physical Windows hardware is not needed; D3, the historical F23 Defender event-history and installer-detection rows are accepted as unrecoverable; D1, ship unsigned for the move. Those rows are closed as not needed; release-profile runtime qualification, update payload installation, packaged attachment workers and accepted-incomplete scope stay as stated above. Windows is now 33 closed/3 not needed/2 open of 38. [F97](../reports/2026-12-14-phase8-ben-answers-f97.md). |
| 6   | Parity 6c (Mac)                         | **Partly** | [F95](../reports/2026-12-14-phase8-mac-qualification-f95.md) ran the matrix on Ben’s MacBook: 113 pass, 1 fail, 4 incomplete of 118, and the packaged attachment and parser workers pass. Met: everything except the Calendar day-plan row and the two rows that need Ben. Still needs Ben: phone sharing (the operating system permission prompt) and the new-computer restore (needs the desktop restore screen, and a browser library he must approve installing on the Mac). The one failure is the Calendar day-plan apply row, the briefing reserved no plan on the Mac although it does on the Linux guest (F54), and the cause is not yet isolated. Ben must accept these rows as the Mac evidence or choose to connect the Mac through another computer.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 7   | Rehearsal part 8                        | **Partly**  | [F43 ledger](../reports/2026-12-12-phase8-row7-ledger-f43.md), updated through [F88](../reports/2026-12-13-phase8-windows-restored-tasks-f88.md): **135 row-7 items, 118 closed in stated scope, 9 not needed and 8 open**; 65/68 runtime kinds proven, 1 accepted matching no-op and 2 incomplete. Full ledger: **179 tracked, 155 closed, 13 not needed, 11 open**. The owner’s 2026-12-12 ruling retires real-data rollback reconciliation, exhaustive rollback faults/reboots and held-work resolution after rollback. [F44](../reports/2026-12-12-phase8-recovery-f44.md) and [F46](../reports/2026-12-12-phase8-rollback-faults-f46.md) retain historical bounded evidence; their rollback-only follow-ups are not required. Original digest, one-writer fencing, refusal before fresh acceptance remains required; repeated sends after a start-over are an accepted risk (Ben, JS-613); general start-over proof stays open. [F52](../reports/2026-12-12-phase8-recovery-f52.md) closes installed Wellness long-outage recovery with maintenance, exactly-one notice, handled-slot and wrong-result controls. Scheduled-read causal attempt-two recovery and bounded lease/account controls pass; F53 below completes the branch/removal matrix. Remaining job limits, the install gap for built-in features, companion/pre-move push, external sign-in and final-package qualification remain open. F69 closes the draft and last scenario dispositions under the owner rulings below. [F72](../reports/2026-12-12-phase8-digest-release-f72.md) closed the two Windows update rows outside row 7. [F73](../reports/2026-12-12-phase8-digest-release-fix-f73.md) closes automatic digest continuity in host-fixture scope: startup restores one schedule per safe owner without app open; completed sends are suppressed and uncertain sends remain held. Installed-package, provider and general start-over qualifications stay separate. [F45](../reports/2026-12-12-phase8-part8-client-crossing-f45.md) retains three document closures and [F48](../reports/2026-12-12-phase8-notifications-follow-up-f48.md) closes the Wellness browser row. Separate Windows/Mac limits and key, backup, signing, inventory and window prerequisites remain. [F49](../reports/2026-12-12-phase8-installed-documents-follow-up-f49.md) closes the installed PDF/DOCX crossing with exact retry bytes, initial reads, fresh-runner saved replay, both offline failures and a missing-manifest failure/restore control. [F51](../reports/2026-12-12-phase8-news-browser-follow-up-f51.md) closes News catalog/source/overview and saved-preference browser controls on the retained Linux fixture. [F54](../reports/2026-12-12-phase8-calendar-agent-jobs-f54.md) closes real morning briefing plan creation, reservation and automatic dispatch with one provider write and its own failing result control. [F57](../reports/2026-12-12-phase8-scenario-audit-f57.md) audits all 71 legacy scenarios; [F59](../reports/2026-12-12-phase8-connector-scenario-gaps-f59.md) closes G01–G09, G13 and G14 with moved release/debug result controls and explicit monitor/refresh predicates: 59 Proven, 2 Accepted incomplete and 10 Gaps. The other gaps stay listed; the scenario row stays open and ledger counts do not change. Calendar monitor model-created changes are not applicable: neither implementation has this behavior; parity holds. This is the fourth not-needed disposition; F57 cites the legacy worker, context read and Rust health-only branch. [F63](../reports/2026-12-12-phase8-diagnostics-f63.md) splits a fresh 90.57-second first start: 81.53 seconds inside compile/cache calls; original F36 attribution is unavailable. [F65](../reports/2026-12-12-phase8-calendar-repeat-trigger-f65.md) identifies the fresh repeated-calendar failure as Calendar Wasm fuel exhaustion before briefing persistence, adds a bounded package budget and a failing-before/passing-after Wasm test, and reserves on the moved fixture after changing only that budget. Original F27 attribution stays open because its failed state is unavailable; signed-package upgrade qualification is separate. Push pass/fail controls do not recover the old inner error. The owner decides move readiness. [F53](../reports/2026-12-12-phase8-recovery-f53.md) closes the scheduled-read branch/account matrix in its installed Linux and host-test scope: retries, lost follow-ups, exhaustion, deadlines/destinations, repeats, renewal tokens, late attempts and independent account controls; final installed fixes remain unqualified. [F55](../reports/2026-12-12-phase8-heartbeat-branches-f55.md) closes heartbeat source/mute/allowance predicates with 31 host removal controls and 18 installed Tasks/mute/settled-state/allowance cases, each with a failing saved-effect control and restored pass. The other four live module reads, allowance concurrency/account guard removals and push are outside this closure. [F56](../reports/2026-12-12-phase8-outbound-fresh-move-f56.md) inventories all 68 runtime kinds and adds partial fresh-attempt activation/digest diagnostics; every-handler completed-send suppression and uncertain-send hold/refusal stay open, with counts unchanged. [F58](../reports/2026-12-12-phase8-adopted-update-repair-f58.md) closes historical grant repair in the approved reconstructed earlier-adoption/current-host-update scope, with a broken-grant control and no elevated module audit. It does not qualify a preserved real installation or final installer. [F61](../reports/2026-12-12-phase8-model-path-jobs-f61.md) closes chat receipt-to-worker attribution for five dedicated peers, including the separate bookkeeping recovery worker, and model-based News approval/refusal with four independent saved-decision controls. News retains F34 same-source debug scope; final release qualification stays open. [F60](../reports/2026-12-12-phase8-remaining-scenario-gaps-f60.md) closes nine remaining scenario gaps: **68 Proven, 2 Accepted incomplete, 1 Gap**. F69 records Ben's 2026-12-12 ruling, "Accept it, the apps match": G21's matching missing-provider no-op is accepted. Current scenario dispositions are **68 Proven, 3 Accepted incomplete, 0 Gaps**. G21 was the last gap, so the scenario and person-index ledger rows close by acceptance; no saved indexing effect is claimed. [F62](../reports/2026-12-12-phase8-plain-http-draft-f62.md) completes the plain-HTTP draft browser proof: HTTP storage retains the saved text, HTTPS shows none, and exact-record planting/removal/restoration controls pass. F69 records Ben's 2026-12-12 ruling, "warn before the move": **Closed: accepted limitation with pre-move warning (Ben 2026-12-12)**. The real import screen warns before export and activation, and Step 0.8 requires the owner to tell every user to send or copy unfinished chats before fencing. No draft export/import is provided. F69 also records "Yes, ship unsigned" for the Windows ship-decision row; historical F23 limits remain open. [F71](../reports/2026-12-12-phase8-final-gates-f71.md) retains the full inventory and ignored-test source audit; [F74](../reports/2026-12-12-phase8-gate-fixes-f74.md) records follow-up repairs. [F76](../reports/2026-12-12-phase8-full-gates-f76.md) records a partial rerun with passing static checks, compiled first-start UI, exact database controls and isolated unit reruns. [F78](../reports/2026-12-12-phase8-gate-findings-f78.md) follows up the scoped Clippy and network/platform findings and reruns Weather with separate targets. [F79](../reports/2026-12-12-phase8-long-gates-f79.md) adds long-gate receipts, isolated prerequisite reruns and scoped lint repairs. The full-gates row remains open: source commits and build prerequisites vary across the execution, and unfinished or red full-suite/workspace/script/selector commands still need one selected-final-commit pass. Overall counts at F97 are 178 tracked / 149 closed / 12 not needed / 17 open; row 7 is 134 tracked / 113 closed / 9 not needed / 12 open. F97 closes eight rows by Ben ruling or acceptance only (D2 Wellness push, the five D3 historical rows, D4 physical Windows, and external agent sign-in), plus ledger prerequisite rows 9, 12 and 13 and claims no new runtime proof or full-suite/final-package pass. Ben approved real-data writes (D5), which [F96](../reports/2026-12-14-phase8-real-data-writes-f96.md) ran on a private real-data copy; he also approved test accounts for real mail, push and feed services, and Ben’s phone for the companion and push device, and those stay open until a separate task runs them during the move. The outside model for attachments is still pending Ben. |
| 8   | Decisions E1 to E9                      | **Met**     | Ruled by Ben: E1 (a), E2 (a), E3 (a), E4 (a), E5 (a), E6 (a), E7 (c), E8-1 to E8-9, E9. Ben ruled E8-7 and E8-8 on 2026-12-11: drop the ten Finance write queues and the Job Search queues. E5 is ruled and its key is met (row 9, F97).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 9   | Decision E5: app update feed key        | **Met** | Ben generated both signing keys with the F93 command on 2026-12-14; the four GitHub secrets exist. The public halves are now compiled into release builds ([F97](../reports/2026-12-14-phase8-ben-answers-f97.md)). Release app update checks pin the app key unless an install names its own key, and the module registry's defaults and publication check pin the registry key. Tests show a release build rejects the old test key. The release workflows now refuse to publish if the stored secrets do not match the pinned keys. E5 option (a) stands, so the E5 key blocker closes. |
| 10  | Phase 7 exit                            | **Partly**  | [Exit report](../reports/2026-12-11-rust-phase7-exit.md): GO to start the runbook, NO-GO to move. Later Linux parity proves Today, backup creation and verification on the tested packages ([F13](../reports/2026-12-11-phase8-f13-linux-parity.md), [F16](../reports/2026-12-12-phase8-f16-linux-follow-up.md)); these are Phase 8 evidence, not a rerun of the Phase 7 native-package gate. Agent must confirm the package selected for prod has that evidence; AppImage remains unqualified. Ben must close Mac evidence, supply the feed key and revisit signing (rows 6, 9, 13).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 11  | Verified independent backup off the box | **Met** (waived by Ben) | Ben deferred the off-box destination on 2026-12-14 ("don’t worry for now") and confirmed the recovery words are saved. This task did not back up prod. [F97](../reports/2026-12-14-phase8-ben-answers-f97.md). Ben waived Step 0.4 for the move on 2026-12-14 ~23:00 ("we don't need to back anything up really ... So let's just flip the switch"). The untouched original is the fallback; the off-box copy is still wanted before the original can be retired. [F99](../reports/2026-12-14-phase8-prod-move-f99.md). |
| 12  | Prod facts match the rehearsal shape    | **Met** | Ben confirmed on 2026-12-14 that the private production inventory is complete ([F97](../reports/2026-12-14-phase8-ben-answers-f97.md)). The part 10 agent still checks the inventory against the live shape before the window; unclassified inventory items must be zero and Ben rules on any unsupported shape. The fresh move must protect the untouched original and use a supported import shape. F99 ran it: 249 tables, 2,209,921 rows, 0 differing, 15 roles, 1 account. The first run stopped on unclassified items; coordinator classification rules cleared the module, Job Search table and module queue items, and the 3 folder roots it cannot measure with the app stopped were measured separately, read-only and equal. None stayed unexplained. [F99](../reports/2026-12-14-phase8-prod-move-f99.md). |
| 13  | Signing raised again with Ben           | **Met** | Ben reaffirmed on 2026-12-14 (D1): ship unsigned for the move, with no Apple or Windows code signing. Unsigned packages count and signing stays deferred, not failing. [F97](../reports/2026-12-14-phase8-ben-answers-f97.md). |
| 14  | Window approved                         | **Met** | Ben said on 2026-12-14 that prod can be down at any time; the coordinator still confirms the exact `<WINDOW>` with Ben before the move. Run 5 measures about 20 minutes of essential downtime and a 27-minute rehearsal span; plan 25–30 minutes for the move, with at least a 90-minute window for margin (see Timings); a failed attempt needs a newly approved window. [F97](../reports/2026-12-14-phase8-ben-answers-f97.md). Ben approved the window on 2026-12-14 ~23:00 ("just go ahead and flip the switch"). The move ran 2026-12-15 01:15–01:57. [F99](../reports/2026-12-14-phase8-prod-move-f99.md). |

F16 limits: F13's partial-save cause, isolated manual continuation and a completed Gmail
history checkpoint remain unproven. Ubuntu News refresh passed after a reboot retry for a
clock-related failure. The 116/0/2 totals are the latest evidenced row results, not proof of
these additional diagnostics.

For the remaining static/native pass, include Module UI's `--features ssr` markup test
and Backtrack host's `--features package-tests --test package` with the component built
and `BACKTRACK_COMPONENT_WASM` set. Bare native commands omit these declared feature
targets. The owning Backtrack database gate builds its prerequisites and enables the
package tests; run it only through `scripts/run-gate.sh`. See the
[F82 setup and lint report](../reports/2026-12-13-phase8-remaining-lint-f82.md).
The full static/live-database ledger row remains open for F83's final-commit pass.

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

| Go point | Before                        | Ben decides                                                                                |
| -------- | ----------------------------- | ------------------------------------------------------------------------------------------ |
| G1       | Step 1.1 (fence)              | Readiness is met and the window starts.                                                    |
| G2       | Step 3.3 (reconciliation)     | The import report is acceptable. Workshop and Food moved preserved and inactive, as ruled. |
| G3       | Step 4.1 (activate)           | Activate. On failure, stop and start over from the untouched original (R2–R4).             |
| G4       | Step 7.2 (keep or start over) | Keep the moved server, or stop and plan a fresh move from the untouched original.          |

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
- Do: select a complete Linux installer built from a recorded main commit with all 20 bundled
  modules rebuilt, then repeat the required move checks on that exact installer. Record its
  SHA-256 digest and each installed module version before selecting it for `<PROD_HOST>`.
  Place the matching `moss-docker-export` and first-party packages beside it.
- Check: the installed package digest, source commit and all 20 module versions match the
  fresh-package rehearsal record. The older run 5 commit/package record alone is insufficient.
  [F77](../reports/2026-12-12-phase8-final-installer-f77.md) qualifies the Debian installer from
  `b55775175152d6f710dbcb24ff1662336f03ea0a`, including JS-631/JS-632, with source-audited reuse
  of F70/F75's rebuilt module packages and PostgreSQL. Its SHA-256 is
  `e926633fa2e2a01067cd938093ff3bc401fefed67aa6dac32e34f398c9c58d6f`.
  All 20 source/bundled/installed versions match. The sealed Linux fixture passes move,
  all-account and negative controls, independent row/file comparison, second native desktop,
  source integrity, restart, local chat and backup checks. Digest startup precedes sign-in;
  the same canonical schedule creates a new completed worker job after move and restart.
  The exact warning lookup failure was a test-role bug, corrected without changing the app.
  The installer row closes in that scope; real accounts/providers, mail delivery, full static/live
  gates and production readiness remain separate. Sharing can pause after reboot when UFW's rule
  is unreadable without root; explicitly resume through authenticated settings and recheck clients.
  [F81](../reports/2026-12-12-phase8-linux-attachment-workers-f81.md) qualifies packaged Linux
  attachment admission/deadline controls, PDF/DOCX/image/text reads and saved replay into a fresh
  local fixture model session on that exact Debian package, with observed worker paths/digests.
  The cross-platform packaged-worker row is closed in stated scope on Linux, Windows and Mac ([F95](../reports/2026-12-14-phase8-mac-qualification-f95.md));
  external models and UI crossing remain separate qualifications.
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
- Do: confirm free space for the archive, moved data, retained failed-attempt data and a
  fresh disposable copy if starting over is needed. Run 4 used a 3.1 GB export; its 4.4 GB
  pinned backup and recovery-copy sizes are historical rollback measurements. Size the
  current plan from the live inventory without requiring the unused rollback backup.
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

### Step 0.8 Preserve unfinished chats

- Who: Ben tells each user before G1, while the old app is still available.
- Do: ask everyone to send or copy every unfinished chat message in each browser,
  profile and device they use. Unsent text stays in the old browser and will not
  appear in the new app after the move; there is no draft export/import.
- Check: each user confirms their messages were sent or their copied text is saved.
  Do not fence the old app until everyone has confirmed.
- Undo: none; keep any copied text so it can be pasted into the new app.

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
- Undo: R1 (the export never led to activation). If the export stops part way, the receipt
  stays in `fencing` and `start-old-app` refuses it. Stop and diagnose; never bypass the refusal.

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
  (`originalDigest`). Preserve it for comparison before any fresh attempt; do not restart the
  old app or change the original as a failure response. The rehearsal also took a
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
  The "Will turn on at first start" line lists the built-in features of the old app that held
  data (Meetings, News, Sports, Wellness) and now install on first start ([F100](../reports/2026-12-15-phase8-move-installs-builtin-f100.md)).
  A feature with no data in the old app is not listed and stays off.
- Undo: R1.

### Step 3.2 Account and sign-in check

- Who: Agent.
- Check: every account is either carried (password record present) or listed as needing recovery.
  Run 4: 2 password records, 0 stranded, 0 live old sessions. **Expect everyone to sign in
  again.** Rust has no password reset, change-password or social sign-in; Ben must hold working
  credentials for every account first.
- Undo: R1.

Digest continuity now uses server-start preference reconciliation ([F73](../reports/2026-12-12-phase8-digest-release-fix-f73.md)): when the activated server starts, each safe owner’s enabled digest resumes at its saved cadence and time zone without opening the app. One canonical schedule is shared with app-open reconciliation; individual old digest jobs and schedules are never released. Completed sends keep their watermark; active uncertain sends, uncovered completed failed or unknown results even with an older watermark, and sent receipts without a usable watermark leave the owner’s digest paused. Proven empty skipped runs and terminal attempts strictly covered by a later saved watermark resume. Held accounts stay paused until a later reconciliation feature; this change adds no resolution screen and the ordinary settings can still show the enabled preference. Ordinary digest setting saves do not clear these holds. Check the import report’s reconciliation counts and qualify the chosen final package separately; a manual enqueue is not startup proof.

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
- Failure response: R2 before writes, R3 after writes; both stop for a fresh move, never restart the old app.

### Step 4.2 First start and module readiness

- Who: Agent.
- Check: the server logs "modules ready" with Finance listed, and the features on the report line "Will turn on at first start" are installed (a log line "Moved modules not newly installed from the shipped copy" means one did not). Run 4 fixed build: 72 seconds,
  15 checks. **A log that repeats "waiting for owner setup or module installation" for more than
  five minutes is the run 4 failure (permission denied to set a role); stop and start over from the original (R4).**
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
- Failure response: R2 before writes, R3 after. Stop the moved server and keep the old
  writers fenced while a fresh move is planned; do not hand the port back to the old app.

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
- After reboot, check Sharing before returning to remote clients. If it is paused, use the
  authenticated Sharing screen to resume it, then confirm the second device reaches the server.
  F77 observed UFW's marked rule survive while its ordinary-user lookup required root: startup
  correctly stayed on loopback, authenticated resume restored sharing, and the native desktop
  journey then passed again. Do not edit `network.json` or assume an open OS rule proves exposure.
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
- Undo: none for the phone. See "Start over from the original".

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
- Decide: keep, or stop and start over from the untouched original. No rollback.
  The old install, its snapshot, images and volumes
  stay untouched until the support window ends (two supported Rust releases and 90 days after the
  Rust release, whichever is later) and an independent recovery copy is restored and verified.

## Start over from the original

Owner ruling, 2026-12-12: the move will never be rolled back. If it goes wrong,
**start over from the untouched original instead**. The former post-activation
old-app restart, reconcile-prepare/reconcile-accept, held-work resolution and
rollback fault/reboot proof obligations are **not needed: owner ruling 2026-12-12,
no rollback; start over from the untouched original instead**. Their code remains;
these commands are not instructions for this move.

Keep the original Docker data, export, receipt, images and volumes untouched.
Images need a tag in the keep list or `keep-from-prune=true` so cleanup does not
remove them. Never run old and new writers at once.

| Case | When                                        | Response                                                                                                                                                                          |
| ---- | ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| R1   | Export/import abandoned before activation   | Pre-acceptance abort only; see the fenced-source checks below.                                                                                                                    |
| R2   | Activated, no Rust writes observed          | Stop the moved server and its automatic restart; keep old writers fenced and plan a fresh move from the original.                                                                 |
| R3   | Rust accepted writes or outbound work       | Stop moved writers and automatic restart; retain moved data and private effect records for diagnosis, then plan a fresh move from the original. No merge back or old-app restart. |
| R4   | Moved server fails at start or after reboot | Stop and record a fixed failure word/code; diagnose before any fresh attempt. Apply R2/R3 safety according to observed writes/effects.                                            |

### R1: pre-acceptance abort only

- Who: Agent, with Ben's yes, only if activation never happened.
- A receipt that proves nothing was activated may use the existing abort command:

```bash
moss-docker-export start-old-app <RECEIPT> --nothing-imported
```

- The command needs the owner's confirmation. It starts the database alone,
  compares `originalDigest`, restores policies/networks and starts app/worker.
  `start_data_taken` refuses if activation marked the data taken. Keep this
  refusal and digest check; R1 never authorizes restarting an accepted move's old app.
- Check: original digest matches; no moved writer runs. Timing: `T-r1`.
- A partial `fencing` receipt is refused. Stop and diagnose the incomplete fence;
  do not bypass the refusal with a manual old-container restart.

### R2–R4: fresh attempt after activation

- Who: Agent stops the failed attempt; Ben approves the next plan and window.
- Stop all moved writers and their service/launcher restart paths. Verify the
  original app and worker remain stopped, with their supervisors disabled.
- Preserve the original digest and compare it before using a new disposable copy
  for export/import. An unexplained change refuses the next attempt. Never repair
  or merge moved data back into the original.
- Retain the failed moved data for diagnosis. Starting over does not promise to
  carry forward writes made only in the failed Rust attempt.
- Inventory completed and uncertain external sends privately. Prove completed work
  cannot send again, and hold or refuse uncertain work before fresh acceptance.
  If that cannot be established, stop; the ruling does not waive no-repeat safety.
- Use fresh destination data, repeat readiness, backup verification, source fencing,
  import reconciliation and G1–G3 approval. No fresh attempt is authorized by this
  runbook update. The start-over safety proof remains open in row 7; F20/F29/F46
  rollback-copy controls do not qualify this path.
- General startup/keyring behavior after reboot remains uncertain after F46's
  credential refusal. Diagnose it on disposable data if it affects a fresh move;
  no exhaustive rerun of the unused rollback matrix is required.

## Timings

Seconds, host wall time. "Run 4" is run 4's clean first pass unless marked. Downtime marks steps
that hold the window open. Run 5 values come from its merged report; prod values come from [F99](../reports/2026-12-14-phase8-prod-move-f99.md).
`T-r2`/`T-r3` below are historical rollback measurements, not steps in the current
start-over plan or estimates for a fresh attempt.

| Step                                |         Run 4 (first pass) | Run 5  | Prod   | Downtime |
| ----------------------------------- | -------------------------: | ------ | ------ | -------- |
| T-export (1.1)                      |                      277.6 | 304.7  | 407.9  | yes      |
| T-source-digest (1.3)               |                      276.8 | 218.8  | 252.1  | no       |
| T-screen-check (2.2)                |                       49.3 | 44.6   | 47.9   | included |
| T-screen-move (2.3)                 |                      929.8 | 791.7  | 1522.2 | included |
| T-activate (4.1)                    |                       17.9 | 15.9   | 23.6   | included |
| Import total                        |                     1002.1 | 856.4  | 1595.6 | yes      |
| Moved server start                  |                        1.6 | 1.5    | 4.2    | yes      |
| T-modules-ready (4.2)               | 72.0 (fixed build, pass 2) | 45.7   | 70     | yes      |
| T-moved-digest (4.3)                |                      176.8 | 133.8  | 185.7  | no       |
| T-verify: one read per module       |               8.1 (pass 2) | 6.5    |        | no       |
| T-verify: reboot                    |               8.5 (pass 2) | 8.3    |        | no       |
| T-verify: chat with a tool          |               2.1 (pass 2) | 1.8    |        | no       |
| T-r2: retire                        |                      100.9 | 93.0   |        | yes      |
| T-r2: old data against fence digest |                      241.9 | 200.0  |        | no       |
| T-r2: release                       |                      133.1 | 110.9  |        | yes      |
| T-r3: freeze and pin                |            1281.1 (pass 2) | 1103.8 |        | yes      |
| T-r3: verify pin                    |             620.2 (pass 2) | 569.7  |        | no       |
| T-backup (7.1)                      |                            |        |        | no       |

[Run 5](../reports/2026-12-11-phase8-part8-rehearsal-run5.md) measured essential downtime:
export 304.7 + import 856.4 + start 1.5 + modules ready 45.7 = about 1,208 seconds
(20 minutes). The export-to-ready span was 1,617 seconds (27 minutes), including
rehearsal-only checks and VM boots. Plan 25–30 minutes for the move, within a window of at
least 90 minutes including margin. Historical rollback timings do not establish the
duration or safety of starting over. Ben must approve a new window sized for a fresh
export/import and safety checks if an attempt fails. The final two verify samples
fell below 12 GiB available;
they were outside downtime and the report says no rerun needed.
Prod's data is the rehearsal's data, so sizes should match; if the live data has grown, scale the
export and import rows by size.

## Known gaps carried into the window

- Everyone signs in again after the move. Rust has no password reset or social sign-in.
- Plain-http drafts and an installed app tied to the http origin do not carry. Https starts fresh. Step 0.8 requires every user to send or copy unfinished chats before the fence; Ben accepted this limitation with a pre-move warning on 2026-12-12.
- Trail Marker, the Android delivery app and Meetings companions were read from code, not driven.
- The rehearsal chat used a local model fixture. No external agent sign-in was proven.
- Finance and Meals reads are proven on the real-data rehearsal; [F20](../reports/2026-12-12-phase8-part8-rehearsal-gaps-f20.md) adds writes with failing controls on synthetic data only.
- An instance adopted earlier and then updated is not repaired by a non-privileged startup audit.
- Start-over safety remains open: original integrity, no repeated sends, source fencing and
  refusal before fresh acceptance must be proven; unused rollback reconciliation and its
  held-job screen are not requirements under F50.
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
  failure case encountered and whether a fresh attempt was needed. No real-data file goes
  into the repo or under the shared link folder.
