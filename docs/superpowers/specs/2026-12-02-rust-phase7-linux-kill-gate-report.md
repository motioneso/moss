# Rust phase 7 Linux kill gate (JS-455)

Status: in progress. Neither Linux distribution has passed `phase7_kill_gate_linux`.
This report covers unsigned Linux packages only; macOS and Windows are separate runs.

## Inputs

- Checklist: [phase 7 plan, kill gate and D5/D7](../plans/2026-11-25-rust-phase7-plan.md).
- Targets: Ubuntu 24.04 Desktop and Fedora Workstation 45, x86-64, under QEMU/KVM.
- [Staged unsigned test release](https://github.com/motioneso/moss/releases/tag/rust-phase7-linux-kill-gate-js455-20261202), with package checksums.
- Packages: native Ubuntu and Fedora artifacts from [successful CI run 46795132937](https://github.com/motioneso/moss/actions/runs/46795132937), revision `45db9baa2b09b758ed90be495cebc76218d8ca8b`.
  Its entire source tree matches the task's merged base `204ee3b7a46f9f9fe2a3d91a197878d71740a8a0`
  (`git diff --name-only` returned no paths). Existing CI success is provenance, not a fresh graphical gate result.
- An intermediate [unsigned updater test release](https://github.com/motioneso/moss/releases/tag/rust-phase7-linux-updater-js455-20261202) uses native packages from [CI run 46853207298](https://github.com/motioneso/moss/actions/runs/46853207298), revision `7dd0e7374c8d739bb9f48c02338079ce903ed8cc`. Both native package jobs succeeded. These packages include the updater but precede the notifier-removal and restored-instance target repairs below.
- OS images: Ubuntu 24.04.4 Desktop and Fedora Workstation Live 45-1.4.
  Both downloaded ISOs match their official published SHA-256 checksums.

## Fresh-machine results

| Required proof                                                    | Ubuntu 24.04 | Fedora 45   |
| ----------------------------------------------------------------- | ------------ | ----------- |
| Clean installed desktop snapshot and reset before run             | Passed       | Passed      |
| Download from staged release; graphical software-tool install     | Passed       | Passed      |
| This computer; owner creation; sign-in; Today                     | Partial      | Partial     |
| Real disk-encryption status                                       | Passed: off  | Passed: off |
| Verified backup and first-run restore onto a second fresh machine | Pending      | Pending     |
| Failing N+1 migration; previous version and planted data survive  | Pending      | Pending     |
| Real graphical sharing authorization: approve and refuse          | Passed       | Passed      |
| Second-machine access while on; refusal and off deny access       | Passed       | Passed      |
| Off and uninstall remove own rule, retain foreign rules           | Pending      | Pending     |
| Install-time firewalld preload/reload; no runtime reload          | N/A          | Passed      |
| Reboot and graphical sign-in                                      | Pending      | Pending     |
| Screenshots and short recording                                   | Pending      | Pending     |

The Passed cells describe runs of the original staged native packages identified above.
They are not qualification of the repaired packages. Local app/helper replacements below
are explicitly labelled rehearsals; terminal firewall preparation supplies a fixture, while
the Sharing actions themselves use native graphical authorization.

## Six-fix native package repeat

Both native jobs in [run 46951257115](https://github.com/motioneso/moss/actions/runs/46951257115)
passed on `1dd83539167210600fbfce435703d34c611909d8`, including all six Linux repairs.
The revision-suffixed assets are in the existing fixed Linux test release. The DEB SHA-256 is
`97c3175696c4e1d2db0cca83eb6fa1169a96af2b1744cd04fe75870d6cd67d50`; the RPM SHA-256 is
`8045e3f1ab4f40b48115952e050f263c934b1c07230d30306bd315789553114c`.
The scripted lifecycle jobs remain queued. These packages do not include JS-457.

Both clean VMs installed those exact packages through their graphical software tools. Neither
had Moss user data before first launch. Both restored the verified Fedora archive through
first-run Restore: refusing graphical package-setup permission preserved the archive and offered
**Finish setup**; approving the retry reached **Your Moss is ready**. The existing owner signed
in and Tasks visibly retained both **JS455 Fedora planted proof** and **JS455 Ubuntu planted proof**.

Each unchanged native installation then accepted its own signed 7.1.0 failure candidate. Every
seed inventory digest was checked, all five native programs remained byte-identical to that OS's
CI payload, and only version metadata, inventory and the deliberate failing migration changed.
The production release CLI generated its throwaway signing key in memory. Both UIs reported
**Update failed. Your previous version is running.** Both reopened Tasks with both planted items
visible. Both journals ended in `rolled-back`, selected 7.0.0 and had no pending pointer.

On Ubuntu, real graphical Sharing refusal blocked the ordinary Fedora user's connection.
Approval returned HTTP 200; approved Off blocked it again. The active firewall retained the
foreign SSH rule and user data, with no Moss port or marker after Off. Closing to the tray and
reopening displayed only Sharing. Actual graphical removal after rollback completed using the
unchanged native helper: the package was absent, user data and the foreign rule remained, and
the Moss rule was absent. This qualifies the cleanup metadata repair in the native DEB.
Ubuntu's graphical reinstall reopened Tasks with both planted items intact.

Fedora's real graphical Sharing refusal also blocked the Ubuntu VM; approval returned HTTP 200,
and approved Off blocked it again. A monitored manual reload established a count of one before
these runtime checks. The count remained one after sharing and actual graphical removal.
Removal left no Moss service definition, runtime assignment, permanent assignment or selected
program; it retained both foreign SSH assignments and user data. This qualifies the native RPM
cleanup after a failed update without replacing its installed helper. Fedora's graphical
reinstall also reopened Tasks with both planted items intact. Its audit then reported one
preloaded service definition with no runtime or permanent assignment and a reload count of
two: exactly one new install-time reload, with both foreign SSH assignments still present.

Neither VM's post-JS-457-merge first Tasks load after reboot is qualified yet. Earlier local
combined-package first-load rehearsals below remain supporting evidence only.

## Current native package repeat

Both native package jobs in [CI run 46923527500](https://github.com/motioneso/moss/actions/runs/46923527500)
succeeded on `108ea0b92b2fcd64bbdc9a29cc78886bfccea6a4`, including all five JS-455 product repairs.
The existing fixed test release now also contains revision-suffixed assets; the older assets remain intact.
The current DEB SHA-256 is `8b4f73e3c6df5998ef83d90991b35fd66a4287e5cc9a3c79b1987febc94624e8`;
the current RPM SHA-256 is `cb9de5bd465da2bdb6fcde7abed11c0df06e0fdc9a4254a67adea960dd97e01f`.
Neither includes JS-457. Both scripted lifecycle jobs and that complete workflow succeeded;
they predate the sixth repair for removal of a retained update candidate.

Ubuntu was reset to its clean desktop snapshot. Firefox downloaded the exact current DEB from
the staged release, and App Center installed it after the unsigned-package confirmation and
real graphical authentication. No local program replacement supplied this repeat. First-run
Restore imported the verified Fedora archive. Refusing package-setup authorization preserved the
backup and offered **Finish setup**; retrying and approving reached **Your Moss is ready**.
The existing owner signed in, and Tasks visibly retained both **JS455 Fedora planted proof**
and **JS455 Ubuntu planted proof**.

Sharing approval reached the real graphical polkit prompt and gave HTTP 200 from the second VM.
Approved Off removed the Moss rule and made that same VM time out. Refusing the next On prompt
also left it blocked. Read-only audits found UFW active, the unrelated SSH rule and user data
present throughout, and the Moss port and marker present only while sharing was On.
Closing the native app to its tray and reopening through the application launcher displayed only
the selected Sharing screen; Desktop settings also rendered normally.
The same unchanged native DEB then accepted a signed 7.1.0 candidate containing byte-identical
native programs, new version metadata and a deliberately failing settings migration. The UI
reported **Update failed. Your previous version is running.** The exact journal ended in
`old-database-stopped`, `migrate-intent`, `rollback-intent`, `member-rolled-back`, `rolled-back`;
7.0.0 remained selected and no pending pointer remained. Reopening Tasks visibly retained both
planted items. The test-feed signing key was generated in memory; no production key was used.
The actual Ubuntu reboot, graphical owner login and reopened Tasks also retained both items.
Screenshots and short recordings are retained with the task proof. Final native removal/reinstall
qualification remains in progress. Fresh-owner
Tasks and Today qualification remains blocked on the separate JS-457 bootstrap work.

Fedora was independently reset and installed the exact current RPM through Firefox and Software.
Restore refusal preserved its imported Ubuntu backup; approving the retry finished setup, and
Tasks visibly retained **JS455 Ubuntu planted proof**. Sharing on its restored port returned HTTP
200 from Ubuntu after real graphical approval. Approved Off and a later refused On both refused
that same second-VM connection. Read-only firewall audits retained the unrelated SSH entry in
both runtime and permanent state. One control reload plus one setup reload remained the total;
Sharing performed no reload. Its signed failing update also reports the previous version running,
and the real journal confirms 7.0.0 selected, no pending pointer and `rolled-back`. However,
opening Tasks after that rollback shows **Tasks could not load**. The error also appeared after
an actual VM reboot, graphical login and app reopen. The screen's explicit **Try again** recovered,
and the original planted task was visible. A separate fresh authenticated diagnostic returned
HTTP 200 for all four Tasks read routes, both serially and in parallel, with the planted item
present. Thus data retention is proven, but an error-free first Tasks load after rollback is not.
The original failing read was not captured; no duplicate bridge change was added here while
JS-457 owns bounded shared GET retries. The keyboard reload attempt did not establish a real
WebView reload and is not counted as a retry.

The current Ubuntu package then failed actual graphical removal after administrator approval.
The package log reports **Manifest contains a path outside the install namespaces**. Its retained
7.1.0 rollback candidate inventories `build.json`; the uninstaller did not allow that file, although
update extraction requires it. The repair accepts exactly that metadata filename while retaining
all digest, path and running-process checks. A regression reproduces the preflight failure before
the repair and passes after it, including refusal of changed metadata before program removal.
All 16 staged-install tests, 29 native-package tests and 22 app-map tests pass. With only the
root-owned cleanup helper replaced locally, the same actual graphical removal
completed. The package query reported not installed; UFW, the foreign SSH rule and user data
remained, with no Moss port or marker. Graphical reinstall of the same DEB completed. This is a
local helper rehearsal; the repair is not in the current native artifacts. After Start, Tasks
visibly retained both planted items in the reinstalled Ubuntu app.

The same local cleanup-helper replacement also completed actual Fedora graphical removal.
A read-only audit reported the RPM absent, no own firewall definitions or assignments, both
foreign SSH assignments retained, and user data present. Graphical reinstall of the same exact
RPM and Start reopened the retained instance. Tasks again needed its explicit **Try again**,
then visibly retained the original Ubuntu planted item. This remains local helper rehearsal,
not qualification of a newly built native RPM.

The Fedora PR job in [run 46923708268](https://github.com/motioneso/moss/actions/runs/46923708268)
failed on an external ONNX runtime archive download/extraction timeout. Both that job and the
successful dispatched job used the same Fedora image digest and emitted the same nonfatal Rust
installer home-directory warning; Rust installation succeeded in both. No download retry or
home-directory workaround was added. The repair batch was held during the Actions outage, then
pushed once recovery was confirmed; its native jobs are queued in run 46951257115.

### Known issue and required post-bootstrap repeat

The first Tasks load after reboot can fail with rate-limit (429) responses from Moss's own
server; **Try again** recovers. The current Fedora run records that load failure, 429s in its
server log and successful recovery with the planted item. The exact original failing request
was not captured. The post-JS-457-merge repeat must open Tasks on both VMs immediately after
reboot and graphical login, with no **Try again**. If that repeat still needs the button, it is
a separate product bug, not a passed first-load check.

### Additional local first-load rehearsal

A separately built unsigned DEB combined the current Linux fixes with JS-457's optimized
`c6725aa87` server, using the approved scratch checkout. Its SHA-256 is
`e81ee6f6cd1afcf2fef7adcda0334c40db649e0c91e6e4a775ad0a509aec8986`.
Ubuntu was shut down and reset to the clean desktop snapshot; an audit confirmed no prior Moss
package or user data. Firefox downloaded the package and App Center installed it through actual
graphical approval. Setup reported disk encryption Off. A new owner was created through the UI,
Today rendered the real empty schedule, and the first Tasks navigation loaded without retry.
The UI saved **JS455 Ubuntu first-load planted proof**.

After an actual VM reboot and graphical login, the app initially offered **This computer** again.
Selecting it reopened the existing server. The first Tasks navigation succeeded without
**Try again**, and the newly planted task remained visible. Screenshots and a short recording
retain that sequence. This is local combined-package rehearsal, not final native-package or
post-JS-457-merge qualification. The latter remains required on both VMs.

A separate Fedora supporting check replaced only its owned 7.0.0 server file and matching
inventory with that same `c6725aa87` server; the earlier native RPM otherwise remained installed.
After actual reboot and graphical login, Today rendered the real empty schedule. The first Tasks
navigation loaded without **Try again** and visibly retained **JS455 Ubuntu planted proof**.
This is local server replacement evidence, not a final RPM or post-merge qualification.

Both scripted lifecycle jobs and the full workflow from the earlier native `108ea0b92` run also
completed successfully. Those jobs exclude the subsequent cleanup metadata fix.

## Fixed native package repeat

Both native package jobs in [CI run 46877469980](https://github.com/motioneso/moss/actions/runs/46877469980)
succeeded on `5b32b7daa1511a60bad90284aa3a4eba7e8a5129`. The package and repository contract jobs also passed;
the scripted lifecycle jobs were still queued when this repeat began. The exact unsigned packages
are in the [fixed Linux test release](https://github.com/motioneso/moss/releases/tag/rust-phase7-linux-fixed-js455-20261202).
The DEB SHA-256 is `feda37720d47f1b73d5fc216dd79ae2b37d1899327caff63044b43c6fca80bd5`;
the RPM SHA-256 is `69f5cc32859e28a80e3da51f198b5cb21ad2a7b5ebeee3c29dbe72524f54b2ad`.
Neither package includes JS-457.

Fedora was reset to its clean desktop snapshot. Firefox downloaded that exact RPM from the staged
release, and Software installed it after graphical authentication. Before first launch, a root
read-only audit found no Moss service definitions or data, both existing SSH assignments present,
and one monitored reload from the explicit positive control. First-run Restore accepted the
verified Ubuntu planted archive and reported **Your Moss is ready**. The existing owner signed in;
Tasks visibly retained **JS455 Ubuntu planted proof**. No replacement programs supplied this result.
Today still displayed sample data and a loading error, so its post-JS-457 qualification remains open.

The same unchanged native RPM then accepted a signed Fedora-native 7.1.0 candidate containing
only the exact native seed plus a deliberately failing settings migration. The UI reported
**Update failed. Your previous version is running.** The exact update journal ended in
`old-database-stopped`, `migrate-intent`, `rollback-intent`, `member-rolled-back`, `rolled-back`;
7.0.0 stayed selected and no pending pointer remained. Reopening Tasks visibly retained the
same restored Ubuntu item. This qualifies that rollback path on the native package at
`5b32b7daa`, independently of the later restore-setup repair and JS-457.

This repeat exposed another package integration defect: restored instances skipped Linux's
per-instance package preparation. The restored instance had no firewalld receipt or definition,
and Sharing reported **Reinstall Moss or restart the firewall** without reaching polkit. The
second VM was blocked; foreign SSH assignments remained and the reload count stayed at the control.
A read-only VM assertion reproduced the absent service. The repair shares the new-server package
setup hook with post-publication restore, using the restored destination's actual chosen port.
Refused or failed setup keeps the restored data and offers **Finish setup** without repeating restore.
The new regression failed before the repair and passes afterward.

A further clean Fedora reset installed the same native RPM, then replaced only `moss-app` with
the optimized repair at `1da6db942` before first launch and updated that seed manifest's hash.
The native server, database, updater and system helpers were unchanged; JS-457 was absent.
This is a local app-only rehearsal, not qualification of the repaired native RPM. First-run
restore reached the real package-setup polkit prompt. Refusal left **Your backup is restored**
with **Finish setup**; retry and approval reached **Your Moss is ready** without restoring again.
The original absent-service assertion now passed: receipt, definition, actual port and loaded
service were present, with neither assignment enabled. The second VM remained blocked.

Sharing reached its separate real graphical prompt. Refusal kept the second VM blocked;
approval and the settled On state gave HTTP 200 from that VM. Turning Off also requested
real graphical approval. An interrupted first Off prompt left the assignments behind and the
cleanup assertion failed; repeating On then explicitly approving Off removed both runtime and
permanent assignments and passed that same assertion. The second VM was blocked again.
Foreign SSH assignments remained throughout. The monitored reload count stayed at two:
one explicit positive control and exactly one package-setup reload, with no runtime reload.
The restored Ubuntu planted item was then visibly present in Tasks. Software removal using the
unchanged native system helpers completed: package, receipt, definition and both assignments
were absent, user data and foreign SSH remained, and the reload count stayed at two. Software
then reinstalled the exact staged RPM after graphical approval. Moss found the retained server
stopped; Start reopened Today, and Tasks visibly retained the same Ubuntu planted item.
These removal and reinstall results retain the app-only rehearsal limit above.

A clean Ubuntu reset also exercised the repair in a locally built combined DEB containing
this task's optimized app at `1da6db942` and JS-457's optimized server at `c6725aa87`.
The DEB SHA-256 was `1f2ced90d85e5a5e679191abd3fe28bd811faab65065f4bd318984a78809a88b`.
App Center installed it through the real graphical permission prompt. First-run restore of the
Fedora backup refused package setup, retained the restored data with **Finish setup**, and
completed after retry and approval. Sign-in opened Tasks with both planted items visible.
This is a local combined-package rehearsal, not qualification of a CI native package.

Ubuntu's actual restored port was 7420; an initially prepared probe for 7421 was corrected
before counting network results. With active UFW and an unrelated SSH rule, approved Sharing
added Moss's own rule and Fedora received HTTP 200. Explicit approval of Off removed that rule,
and Fedora timed out. Repeating On and refusing its real permission prompt also left Fedora
blocked. UFW remained active, the unrelated SSH rule and restored user data remained, and no
Moss rule remained after Off or refusal. These real second-VM checks qualify the local combined
rehearsal only.

The missing preparation is Linux-only: the package helper is a no-op on macOS and Windows.
All three platforms still start restored instances through `reach::local_or_start` and
`moss_launcher::service::start`, which register the platform's sign-in service; Sharing handles
its native firewall approval separately. This source inspection is not fresh macOS or Windows proof.

## Linux tray-reopen repair

The later Ubuntu combined-package rehearsal exposed a separate desktop layout defect.
After a full app launch opened Today, closing the window to the tray and reopening Moss
showed its stale **Connecting…** setup view above the server page. Full Quit app and relaunch
opened Today normally. The local sign-in endpoint remained HTTP 200 throughout.

The common reopen handler calls the platform window's show operation, then restores view
visibility. On Linux, Tao queues that window operation; its later GTK `show_all()` reveals
the inactive setup widget after the immediate hide call. The small Linux repair marks an
inactive view as excluded from parent `show_all()` and clears that flag when selecting it.
The real GTK regression reproduces the queued-parent reveal, failed before the repair, and
passes after it while switching both ways between setup and server views. It runs explicitly
under the project's existing Xvfb; the ordinary library run skips this display-dependent test.
The reopen handler is shared with macOS and Windows, but this GTK cause and repair are
Linux-only; those platforms retain their existing Wry visibility calls. Their native reopen
behavior has not been qualified here. Replacing only the app binary in the local combined
Ubuntu fixture and repeating that exact close/reopen sequence now leaves Today filling the
window with no stale setup view. Desktop settings also opens normally. This is local binary
replacement proof, not final native package qualification.
After a real Ubuntu reboot and graphical login, the restored sign-in service was enabled
and active with no restarts before opening the app. Opening Moss then Tasks visibly retained
both planted items. This reboot repeat uses the same local combined fixture and repaired app.

Display regression command (with the task-owned Cargo target):

```sh
xvfb-run -a cargo +1.95.0 test --manifest-path rust-spike/shell/connect/Cargo.toml --lib view_visibility::tests::parent_reveal_preserves_the_selected_view -j 1 -- --ignored --test-threads=1
```

## Combined bootstrap rehearsal (before JS-457 merge)

A separate scratch checkout combined this task at `5b32b7daa1511a60bad90284aa3a4eba7e8a5129`
with PR #4543 at `1dbd09e3838dee8eeb69ddd7f65ffa8e9b4ae215`.
No JS-457 source changes were added to this branch. The local DEB contained the optimized
JS-457 server, a debug app built from the combined source, current shell assets and the
intermediate native Ubuntu database/updater. Its SHA-256 was
`91cc17c6c4fd8db229dfc0fb0707e67f140e64af52f5126403e6473559fff26b`.
This is a local rehearsal, not final native package qualification.

Ubuntu was reset to its clean desktop snapshot, then the DEB was downloaded in Firefox and
installed through App Center with graphical authorization. A new owner completed setup;
disk encryption showed Off. Tasks loaded without the earlier catalog error. Through its real
screen, the run created a list and saved **JS455 Ubuntu planted proof** with a description.
An initial Save with no list did not submit; creating a list supplied the required selection.
After an actual VM reboot, graphical login and reopening Moss, the same planted task remained
visible in Tasks. Screenshots and a short recording are retained with the task evidence.

The same Ubuntu run created a backup and its Verify action showed Verified. A signed test
feed then offered 7.1.0 with the current bundled modules and a deliberately failing settings
migration (`SELECT 1 / 0`). Update now ended with **Update failed. Your previous version is
running.** The real journal reached `migrate-intent`, then `member-rolled-back` and `rolled-back`;
the selected version remained 7.0.0 without a pending update pointer. Reopening Tasks visibly
showed the planted item intact. This remains a local combined-package rollback rehearsal.

Fedora was then reset to its clean desktop snapshot and the intermediate native RPM was
installed through Software with graphical authorization. Before first launch, a clearly marked
local fixture replaced the seed app/server/web assets and package helper. It retained the native
Fedora database and updater. The app was optimized from the combined source through JS-457
`c6057424505863df732bd7512d58b549abce93cb`; the optimized product server was
`c6725aa8759135a25f48bde14be0a39ead7fd1f4`. First-run Restore a backup selected the verified
Ubuntu archive, accepted its recovery key privately and reported **Your Moss is ready**.
The existing owner signed in. Today rendered **Nothing on the schedule yet**, and Tasks visibly
listed **JS455 Ubuntu planted proof** in its original list. No database writes supplied the item.
This proves the local restore rehearsal and the later Today candidate, not a final native RPM
or fresh Fedora owner bootstrap. Screenshots and short recordings remain outside the repository.

On that restored Fedora instance, a signed Fedora-native 7.1.0 candidate used the same
combined programs and deliberately failing migration. Graphical Update now reported the previous
version was running. The exact update journal ended in `migrate-intent`, `rollback-intent`,
`member-rolled-back`, `rolled-back`; 7.0.0 remained selected with no pending pointer. Reopening
Tasks visibly retained the same planted item. This is a local combined rehearsal, with native
Fedora database and updater retained, rather than final RPM qualification.

Fedora then UI-created **JS455 Fedora planted proof** and made a new backup whose Verify
action showed Verified. The encrypted archive was copied without exposing its recovery key.
Ubuntu was reset again and graphically installed an optimized combined DEB with SHA-256
`58c2138ef6bb8862d76e7f14f7029acecb9abc37896840b210ea0165d20ac157`.
It uses the same combined source through `c60574245`, optimized app/server and native Ubuntu
database/updater. First-run Restore reported **Your Moss is ready**. After existing-owner sign-in,
Today rendered the empty schedule and Tasks visibly listed both the Fedora and Ubuntu planted
items. Both restore directions now pass as local combined rehearsals; final native packages
and the post-merge repeat remain unqualified.

## Observations from the installed apps

Both native packages were downloaded in the guest browser and installed with the distribution's
software tool. Each app completed This computer, recovery confirmation, owner creation, explicit
sign-out and sign-in. Disk encryption correctly showed Off on the unencrypted virtual disks.
Today opened, but showed SAMPLE DATA and a briefing section that could not load. This does not
prove a functioning personalized Today screen.

Opening Tasks on both installations showed `/api/modules/catalog-view answered 503`, preventing
creation of the real item needed for restore and rollback proof. The server's module application
requires an owner recorded by module installation; desktop provisioning does not perform that
bootstrap. No workaround through database writes is counted as click-only proof. The Coordinator assigned
the cross-platform bootstrap repair to JS-457, outside this PR. Tasks must be checked again on
both VMs after that repair merges.

Fedora created a backup with Back up now and its Verify action showed Verified. It has no planted
module item, so this does not satisfy the backup/restore row. Graphical sharing authorization was
refused, then approved, then approved for turning off. A real connection attempt from the Ubuntu
VM failed before sharing and after refusal, returned HTTP 200 from the sign-in page after approval
and settling, and failed again after off. The first immediate probe after approval was too early
and still failed; the settled probe and the screen agreed that sharing was on.

A further first-run restore rehearsal copied a verified Ubuntu backup to Fedora after resetting
Fedora to its clean desktop snapshot and graphically reinstalling the original native RPM.
Restore a backup opened the real file picker; the protected recovery key was entered privately.
The app reported Your Moss is ready. The restored owner then signed in with the existing account
and Today opened. The source was the locally rebuilt Ubuntu package, whose debug app reports
version 0.0.0; this is a cross-distribution rehearsal, not a final release qualification or
planted-item proof.

Ubuntu also created and verified a backup. Its first sharing cycle used the default inactive
UFW configuration. For the active-firewall check, test preparation enabled UFW and added an
unrelated marked TCP rule. Native Sharing was refused, approved, then turned off; an ordinary
user process in the Fedora VM observed denial, HTTP 200, then denial. After off, UFW remained
active with the unrelated rule and without the Moss port. The fixture preparation used a guest
terminal; every Sharing authorization used the real graphical prompt.

The original staged native payload lacks `moss-update` and update-feed configuration. Its real
Check for updates action incorrectly said Moss was up to date. A regression test reproduced
that result before the fix and now passes: absent, empty or invalid configuration reports
Could not check for updates and records a failed check without changing the selected version.
Linux package staging now builds, copies and inventories the updater; uninstall recognizes it.
A locally rebuilt Ubuntu package, using the repaired app and updater with the original native
payload, now shows Could not check for updates, Retry and a failed Version-row check. This is
an installed rehearsal, not qualification of a new CI release package.

The same Ubuntu rehearsal accepted a signed test feed offering version 7.1.0. Update now
downloaded and verified that candidate, made and restored its backup, then hit the deliberately
failing migration. The UI reported Update failed. Your previous version is running, with
`app_update_failed_rolled_back` in its details. The real journal ended in `rolled-back`, the
selector returned to 7.0.0, and opening the server loaded Today again. There is no planted Tasks
item, so this does not satisfy the full rollback row.

A second fresh Fedora install used the intermediate native RPM containing the updater. First-run
restore and the existing owner sign-in succeeded again. The signed test feed offered 7.1.0, but
Update now immediately reported `app_update_recovery_needed`, without creating a journal or
pending transaction. The selected version remained 7.0.0. Read-only probes confirmed that the
plan pointed to a nonexistent default instance, while the restored instance was registered and
its installed files and update-fence protocol matched. The app now anchors the update in an
existing local instance; the updater still prepares the entire shared-program cohort. A real
plan regression failed with the original default-instance selection and passes with the repair,
including refusal to invent a local target for a remote-only server list. Final native package
qualification of this repair remains pending. In a local rehearsal, replacing only the app
with the repair let the same signed candidate reach its deliberately failing migration. The UI
reported `app_update_failed_rolled_back`; the real journal ended in `rolled-back`, the selector
remained 7.0.0, no pending transaction remained, and the restored owner reopened Today. The
native server, database and updater were retained. All twelve desktop library tests passed.

A fresh Fedora repeat recorded firewalld D-Bus reload calls before setup: one explicit manual
reload served as a positive control, and Moss installation added exactly one more. The count
remained unchanged across refused Sharing, approved Sharing and Off. After Off, both runtime
and permanent own-service assignments were absent; the foreign SSH service remained in both.

Fedora graphical removal failed with RPM transaction code 5 after the window was closed.
Package logs and a process-role probe showed that the background notifier still ran from the
installed app executable. The remover stopped local services but then refused that notifier as
though it were a visible window. The repair stops only this installation's ordinary-owner
notifier using a pinned process handle before checking for remaining live windows. A real
process regression failed before the repair and passes after it; visible-window and foreign
notifier preservation also fail under their corresponding negative controls. Qualification in a
rebuilt native package is still pending. In a local rehearsal, replacing only the installed
root-owned bootstrap helper with this repair allowed the same graphical Software removal to
complete. The package query then reported not installed; its firewalld definition and own
runtime/permanent assignments were gone, foreign SSH remained, and the reload counter stayed
at two. This helper replacement is not presented as a fresh native package run.

The local Ubuntu rehearsal also completed Restart through the desktop menu, graphical OS
sign-in after reboot, and launching Moss again. Its existing server opened Today. This does not
qualify the final native release package's reboot row.

During test instrumentation, pasting recovery confirmation with a GTK clipboard helper caused
one Fedora WebKit crash. Ordinary keyboard entry completed confirmation on the fresh repeat run.
This is an observed clipboard-path limitation, not evidence of a crash during keyboard setup.
Recovery words and credentials are excluded from evidence and this repository.

## Checks executed for this task

From `~/Jarv1s`, both commands returned exit code 0:

```sh
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s rust-spike/shell/linux-packages -p test_packages.py -v
PYTHONDONTWRITEBYTECODE=1 python3 rust-spike/shell/linux-packages/negative-controls.py
```

After the updater and notifier repairs, the first passed 29 package contract tests. The second observed the corresponding assertions
fail with installer guards removed. These checks do not prove graphical installation,
authorization, backup, restore, update rollback or cross-machine access.

Additional focused checks passed: 15 install/uninstall contract tests, five desktop update unit
tests, 22 app-map integrity tests and 47 CI deadline tests. The changed Rust file and app-map
declaration passed formatting checks. The update regression was observed failing before the fix.

Their commands were:

```sh
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s rust-spike/shell/tools -p test_install.py -v
RUSTUP_HOME="$HOME/.rustup" CARGO_TARGET_DIR="/media/$USER/Downloads/unity-scratch/js-part18/cargo-target" cargo +1.95.0 test --locked --manifest-path rust-spike/shell/Cargo.toml -p moss-app updates::tests -- --test-threads=1
pnpm exec vitest run tests/unit/app-map-integrity.test.ts
pnpm exec vitest run tests/unit/ci-phase-deadlines.test.ts
```

The first read-only Claude review of `365797e` found no blocker or major issue. Its minor
notifier notes concern stopping background alerts before a visible-window refusal, surviving
notifiers when the owner's service manager is unavailable, and deleted executable paths.
Those edge cases remain outside the reproduced graphical removal repair. The report now
distinguishes package provenance and lists the focused check commands, as requested.

## Not proven

All pending rows above remain unproven. No Linux kill-gate pass is claimed.
No production instance or live development database is part of this run.
Real package signing, macOS, Windows and AppImage qualification are outside this Linux run.
The unsigned packages contain no production update-feed configuration or pinned production
public key. Update rehearsals use an explicitly installed throwaway test-feed configuration;
automatic discovery of production releases is not proven. Real feed signing belongs to part 17b.
