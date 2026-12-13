# Rust phase 8 F6: Linux parity rerun at local main

The full 118-row checklist was attempted on fresh Ubuntu and Fedora using one release/debug package set from the same product commit. Eight distinct rows still fail; their observed errors and candidate code locations are listed below.

| Distro | Pass | Fail | Incomplete | Total |
| ------ | ---: | ---: | ---------: | ----: |
| Ubuntu |  107 |    8 |          3 |   118 |
| Fedora |  110 |    6 |          2 |   118 |

All 40 module read/write rows passed on each distro. The non-pass table below accounts for every remaining row. Stand-in and targeted repeat results are reported separately from checklist totals.

## Baseline and counting

The product commit is `103ba5091892f56a77af15092b0a2eb2b4251aac`, local main when JS-555 began. These packages include F3–F5, JS-551 and JS-548. Main advanced during the run: JS-554's Goals failure-envelope fix (`02cbbdb1c`, Goals 0.1.5 published by `3dcf09b9a`) and JS-556's adopted-table runtime grants/policy repair (`58dfff022`) are **not** in these packages. The Goals failure is already addressed on later main but not requalified here. JS-556 concerns adopted module tables; it is not evidence that this run's chat failures are fixed.

The checklist contains **118 rows: 7 core, 40 module, 71 job**. F4's six accepted E8 drops explain the reduction from 6q's 124. Each distro's release and debug receipts form one checklist result. A driver exit is not a row verdict. A positive-run failure stays failed even when another profile or fresh instance passes, unless an explicit harness-only resolution has a successful replacement receipt. Negative controls and diagnostic backup calls do not increase the pass count.

`job:people:sync-person-memory` stays incomplete: neither handler writes a result and no source provider ships (Ben's 2026-12-10 ruling). `job:commitments:commitments-extraction` stays incomplete: the old Notes/Chat providers return `[]` (JS-553). Neither is a pass or removed from the denominator.

## Build and guests

One release payload and one debug-assertions payload were assembled from that product commit, then each wrapped once as DEB and RPM. Each stage has **2,067 files**; the only differing file between modes is `moss-server`. All four captured seed inventories match the corresponding stage manifest. The corrected Fedora debug check also hashes the active user server; Ubuntu debug has the expected seed hash and its real debug-only rows pass. Unchanged native/UI bytes and signed module packages were reused after source-diff checks; the signed module bundle and release/debug servers were rebuilt. This is not a clean compile of every dependency. `input-source-proof.json`, `payload-mode-proof.json`, package hashes and installed inventories are retained in the task scratch folder.

Fresh Ubuntu 24.04.5 LTS and Fedora 45 Cloud guests were used. The release package supports the normal mail fixture; debug assertions enable Google, Outlook, Plaid, model-backed recording notice and push peers under Ben's 2026-12-10 ruling. Debug passes qualify the permitted stand-ins, not real provider accounts or release peer redirects. Calendar day-plan apply uses the real briefing path: automatic planning writes the stand-in event; planning-off and another-account controls must not.

Two build attempts and three VM attempts were interrupted by the host memory guard. Another Fedora setup stopped because SELinux refused SSH reverse forwarding; one premature debug setup was stopped before any named row receipt. These are retained as infrastructure attempts, not product failures. The separate wrong-mode Fedora debug attempt is excluded after the package-install error was proven; its original receipts remain archived. New Moss instances were prepared after interrupted setup. The coordinator later permitted an 8 GB available-memory floor for VM-only work with no cargo; the floor remained 12 GB whenever cargo existed. Debug compilation used the approved `-j 2` window.

Fedora's fixture accommodation is explicit: SELinux logged `sshd_session_t` `name_bind` denials. A task-guest-only CIL policy labels the fixture ports (5391–5399, 1025 and 1143) and permits SSH-session binding to that type. SELinux remained Enforcing. The same four-port forwarding probe failed before and stayed alive after. No Moss domain permissions were changed. This does not qualify those fixture tunnels on an unmodified Fedora policy.

## The two unknown 6q failures

| Target             | Ubuntu baseline + repeats | Fedora baseline + repeats |
| ------------------ | ------------------------- | ------------------------- |
| `email-monitor`    | pass, pass, pass, pass    | pass, pass, pass, pass    |
| `calendar-monitor` | pass, pass, pass, pass    | pass, pass, pass, pass    |

Email-monitor was repeated three times after the release baseline on each distro. Calendar-monitor was repeated three times on separate fresh debug instances after each distro's debug baseline. The table above is generated from those named receipts; supplementary runs do not add checklist rows.

Both targets passed their baseline and all three targeted repeats on each distro: **8/8 observations per target**. Calendar repeats each used a fresh instance; email repeats reused the release instance. The present classification is **not reproduced on this build**. No failure reproduced in these fixture repetitions; they do not establish the cause of the historical 6q failures. The old raw 6q receipts are unavailable, so calling either historical failure a proven flake would overstate the evidence. That historical flake-versus-fixed-bug distinction remains not proven.

## Harness changes and controls

- Added four debug push rows using the existing push peer. Every positive row requires its own endpoint receipt and the subscription's exact saved delivery key. The no-subscription control uses the same judge. Three positive/negative pairs prove delivery, summary and heartbeat notification. Reminder delivery has a **harness timing fault**: `_plant_reminder` uses a 60-second relative delay, the database trigger resets `due_at` to now plus that delay, and this fixture immediately queues the job. The real handler refuses a reminder that is not due. Its observed row remains failed, but the product result and no-subscription control are **unproven**.
- The reminder fixture supplies owner context when changing Main chat, as the real trigger requires. This removes the owner-context rejection; the separate timing fault above still prevents a valid delivery verdict. A due-aware fixture and fresh per-distro push reruns are not done in this session.
- Recording notice used an undefined `_owner`. It now calls the existing `_owner_id`. The same model-enabled host repro failed with `NameError` before and passed after; the real Ubuntu fresh-debug rerun passed. That notice error is explicitly resolved by its successful replacement receipt; the separate restore resolution is documented below.
- The queue isolation probe compares the administrator count with its pre-plant baseline, rather than assuming all existing jobs belong to the current owner. Its owner-route and other-actor checks remain. The host repro failed before and three regression checks passed after; removed-guard and exposed-actor controls still fail. Fedora's three live email-monitor isolation probes passed after the correction. Ubuntu's baseline and all three email-monitor receipts used the old probe and still record isolation failures; Ubuntu isolation is unproven after the correction. The new strict administrator-count delta can also fail conservatively if a scheduler adds a job between snapshots; it cannot establish a false pass. Isolation is ancillary evidence, not another checklist row.
- Fedora package setup now reinstalls an existing RPM. The previous `dnf install` kept the same-version release payload during debug setup. Expected-stage hashes and a startup diagnostic identified the wrong mode; host regression failed before and passed after. That entire attempt, including downstream push HTTP 503 errors, is archived as unqualified setup evidence. Inventory checks now compare the requested stage and active user server, rather than only trusting the installed manifest.
- The first Ubuntu-to-Fedora restore reached archive/data checks, key saving and activation, then the package helper failed with `firewall-cmd` exit 252. The same missing service preload caused the Fedora-owner setup failure. Original receipts and the filtered restore trace are retained. The separate corrected Ubuntu-to-Fedora pairing passed real Restore and sharing, so only that proven setup failure is explicitly resolved in the aggregate. Fedora-to-Ubuntu Restore and sharing also passed.
- Fedora sharing setup now uses firewalld; Ubuntu keeps ufw. Fresh Fedora Cloud omits firewalld, so the guest prerequisites now include it, matching the project's existing `Fedora-ci.Dockerfile`. The service is started before the package helper, matching CI’s preload order. Dependency and startup-order regressions failed before and passed after; the initial restore setup failed before any row and is retained. The host reproduction failed before and passed after. The live restore/sharing results below determine qualification.

## Follow-ups for the coordinator

These are observed row failures and one possible package-setup gap, with code-location guesses rather than confirmed root causes unless stated. No product fixes were made by JS-555.

| Row                                                         | Error / evidence                                                                                         | Candidate and qualification                                                                                                                                                                                                                                                    |
| ----------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `backup-create` (Ubuntu)                                    | HTTP 422 `app_backup_failed`; verification then has no archive                                           | `rust-spike/shell/app/src/backups.rs` capture boundary and `rust-spike/backup/src/capture.rs`. A later fresh-debug diagnostic created an archive (HTTP 200), and Fedora release backup passed. State/profile-dependent; original cause line was not retained.                  |
| `job:goals:goals-memory-sync` (both)                        | Completed sync, but failed-sync error classes remained `[]`                                              | `modules/goals/src/sync.rs` failure-envelope parsing. Fixed on later main by JS-554; this baseline remains failed.                                                                                                                                                             |
| `job:notes:notes.sync` (both)                               | Expected no-model error; observed errors=0 (Ubuntu ingested=0/skipped=1; Fedora ingested=1/skipped=0)    | `job_rows_fixtures.py:job_notes_sync` assumes no configured embedding model although earlier model rows configure one. Likely harness ordering/precondition; isolate before treating it as a product bug.                                                                      |
| `job:host:chat.heartbeat-beat` (both)                       | 2 owner check-ins and 2 notification jobs, expected 1 each; other-account leak counters both 0           | `job_rows_fixtures.py:job_chat_heartbeat_beat` global counts and `rust-spike/host-jobs/src/heartbeat.rs` scheduling. An earlier/scheduled effect may contribute; isolate the extra occurrence.                                                                                 |
| `job:host:chat.voice-request` (both)                        | Job completed, but reserved reply plus replied-state predicate was 0, expected 1                         | `rust-spike/host-jobs/src/voice_request.rs` and the voice-agent fixture/runner. Request-state cause not established.                                                                                                                                                           |
| `job:host:proactive-scan-source` (Ubuntu)                   | No completed `connectors:imap-sync` within 180 seconds                                                   | `job_rows_proactive.py` mail setup/wait and connectors IMAP worker. Fedora passed; this is distinct from the old email-monitor timeout.                                                                                                                                        |
| `job:connectors:email-refresh-imap` (both release runs)     | Refresh counted 0 messages and its planted marker was absent through Email                               | `job_rows_standins.py:_refresh` and connectors refresh/IMAP flow. Fresh-debug passes do not erase these release failures.                                                                                                                                                      |
| Restore/setup with installed but stopped firewalld (Fedora) | Root package helper calls `firewall-cmd --get-default-zone`, which exits 252 while the daemon is stopped | `rust-spike/shell/linux-packages/firewalld_install.py:382`. Preloading the daemon matches CI and qualifies the test setup, but a real user can have the tool installed with the daemon stopped. Triage as a possible product setup/recovery gap; no product repair is claimed. |

Fresh diagnostic backup calls returned HTTP 200 on Ubuntu debug (one archive) and Fedora release (two archives). Bounded, filtered server and PostgreSQL logs showed no matching permission-denied entries. These diagnostics do not explain the earlier failure or replace its checklist verdict.

## Checks and evidence

- `pnpm test:rust-phase8-parity`: 109 shared tests and 20 Mac-adapter tests passed.
- Expanded host suite: **204 tests passed** across shared/core, Linux, Mac, Windows, model, push and queue-isolation adapters.
- Scoped disposition checks: **21 passed**. `git diff --check` passed.
- All commands that could build used a task-owned `CARGO_TARGET_DIR`; no live dev database or production service was used.

All scripts, logs, package hashes and named receipts are under `$F6_SCRATCH`, the scratch folder assigned in the JS-555 brief. `ubuntu/runs/combined.json` and `fedora/runs/combined.json` include every checklist row, each source receipt's SHA-256, and the explicit recording-notice and restore resolutions. The proof recipe presents real output and failing/passing controls. No raw credential files, private addresses, machine names or personal data are committed.

## Not proven

- The exact historical cause of the two 6q failures, or a proven flake classification.
- A rerun of later-main Goals, adopted-table repair or other changes merged after the package baseline.
- Real Google/Outlook/Plaid/push accounts, release peer redirects, native application windows or manual OS permission dialogs. Restore uses the existing real browser flow through `restore-dev`; sharing uses explicit guest test prompt approval.
- Reminder push's product result and negative control: the fixture queues a 60-second relative reminder before it is due. Waiting until due and rerunning on both debug guests is not done.
- Ubuntu's isolation check after the baseline correction. The strict count delta can still give a conservative failure during concurrent scheduling.
- Push driver self-verification of its caller-provided commit/build label. This run independently checked installed-stage hashes; the generic driver does not embed those hashes in each receipt.
- GitHub CI, Windows/macOS parity, production rollout or a clean rebuild of every cached dependency.

## Every non-pass row

| Distro | Row                                      | Result     | Cause                                                                                                                                                   |
| ------ | ---------------------------------------- | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Ubuntu | `backup-create`                          | fail       | HTTP 422 `app_backup_failed`; original capture cause not retained. Fresh debug diagnostic passed; release failure remains.                              |
| Ubuntu | `backup-verify`                          | incomplete | No archive from the failed core backup-create row.                                                                                                      |
| Ubuntu | `job:commitments:commitments-extraction` | incomplete | Accepted: old Notes/Chat providers return `[]` (JS-553).                                                                                                |
| Ubuntu | `job:connectors:email-refresh-imap`      | fail       | Release refresh counted 0 and marker was absent through Email; fresh debug pass does not override.                                                      |
| Ubuntu | `job:goals:goals-memory-sync`            | fail       | Failed-sync error class remained `[]`; later-main Goals fix not in this package.                                                                        |
| Ubuntu | `job:notes:notes.sync`                   | fail       | Expected no-model error but status reports errors=0; likely model fixture ordering/precondition. See follow-up list.                                    |
| Ubuntu | `job:people:sync-person-memory`          | incomplete | Accepted: neither handler writes a result and no source provider ships (Ben 2026-12-10).                                                                |
| Ubuntu | `job:host:chat.deliver-reminder`         | fail       | Harness timing fault: job queued before the 60-second relative reminder is due; handler refusal is expected. Actual product delivery result is unknown. |
| Ubuntu | `job:host:chat.heartbeat-beat`           | fail       | Two owner check-ins and notifications instead of one; other-account checks showed no leak.                                                              |
| Ubuntu | `job:host:chat.voice-request`            | fail       | Completed job but reserved reply/replied-state predicate was 0 instead of 1.                                                                            |
| Ubuntu | `job:host:proactive-scan-source`         | fail       | No completed IMAP sync within 180 seconds in the Ubuntu full release run.                                                                               |
| Fedora | `job:commitments:commitments-extraction` | incomplete | Accepted: old Notes/Chat providers return `[]` (JS-553).                                                                                                |
| Fedora | `job:connectors:email-refresh-imap`      | fail       | Release refresh counted 0 and marker was absent through Email; fresh debug pass does not override.                                                      |
| Fedora | `job:goals:goals-memory-sync`            | fail       | Failed-sync error class remained `[]`; later-main Goals fix not in this package.                                                                        |
| Fedora | `job:notes:notes.sync`                   | fail       | Expected no-model error but status reports errors=0; likely model fixture ordering/precondition. See follow-up list.                                    |
| Fedora | `job:people:sync-person-memory`          | incomplete | Accepted: neither handler writes a result and no source provider ships (Ben 2026-12-10).                                                                |
| Fedora | `job:host:chat.deliver-reminder`         | fail       | Harness timing fault: job queued before the 60-second relative reminder is due; handler refusal is expected. Actual product delivery result is unknown. |
| Fedora | `job:host:chat.heartbeat-beat`           | fail       | Two owner check-ins and notifications instead of one; other-account checks showed no leak.                                                              |
| Fedora | `job:host:chat.voice-request`            | fail       | Completed job but reserved reply/replied-state predicate was 0 instead of 1.                                                                            |

## Restore and sharing pair receipts

| Owner → second guest | Restore | Sharing | Driver exit |
| -------------------- | ------- | ------- | ----------: |
| Ubuntu → Fedora      | pass    | pass    |           0 |
| Fedora → Ubuntu      | pass    | pass    |           0 |

## Package SHA-256

| Mode / format | SHA-256                                                            |
| ------------- | ------------------------------------------------------------------ |
| release / RPM | `d16a98e7d7a0563a8276686f2bc76b60b30043a38f08dd9e1e7c8b3683210542` |
| release / DEB | `63294a1d562c13636eadb27f36141fb5e1cc12f58804fb7bb21f5cb972fdd6d9` |
| debug / RPM   | `e9bfcba0c222da4d3aae6f13439a8234f0b2fc8fd98ef79e9d833b3c18acc988` |
| debug / DEB   | `b5a6d160c0b93d9b4f4f5c768ddf380a705f1492dd6c06a511e78abaff9bc8de` |

## Named receipt index

Paths below are relative to `$F6_SCRATCH`. Combined receipts retain each source file hash.

| Purpose                                                    | Receipt                                                                                                                                         |
| ---------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Baseline/core, Today, module rows                          | `<distro>/runs/core/results.json`                                                                                                               |
| Model/plain job rows and email-monitor baseline            | `<distro>/runs/jobs/jobs.json`                                                                                                                  |
| Email-monitor repeats                                      | `<distro>/runs/email-monitor-{1,2,3}/jobs.json`                                                                                                 |
| Release mail rows                                          | `<distro>/runs/mail-standins/results.json`                                                                                                      |
| Debug stand-ins, recording notice, calendar day-plan apply | `<distro>/runs/debug-standins/results.json`                                                                                                     |
| Fresh calendar-monitor repeats                             | `<distro>/runs/calendar-monitor-{1,2,3}/results.json`                                                                                           |
| Corrected Ubuntu recording-notice rerun                    | `ubuntu/runs/debug-recording-notice/results.json`, `resolutions.json`                                                                           |
| Push and no-subscription control                           | `ubuntu/runs/push-fixed{,-no-subscription}/`, `fedora/runs/push{,-no-subscription}/`                                                            |
| Restore/sharing                                            | `fedora/runs/restore-share/results.json`, `ubuntu/runs/restore-share-fixed/results.json` (original Ubuntu failure retained in `restore-share/`) |
| Setup writes and upgrade rows                              | `<distro>/runs/{setup-writes,upgrade}/results.json`                                                                                             |
| Full per-row accounting                                    | `<distro>/runs/combined.json`                                                                                                                   |
| Wrong-mode Fedora setup, excluded from qualification       | `fedora/attempts/debug-wrong-mode/`                                                                                                             |
