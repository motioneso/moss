# F95: Mac qualification on Ben's MacBook

JS-663, 2026-12-14 to 2026-12-15. **Mac packaged attachment and parser workers pass. The Mac parity matrix rises from
41 pass, 0 fail, 83 incomplete to 113 pass, 1 fail, 4 incomplete.** One real Mac package bug was found and fixed
(the package shipped without the update helper). The Mac ledger rows move from **Still open** to **Partly**: what
ran is closed, and what needs Ben stays named. Row 7 stays **Partly**; this is not approval to move production.

Build under test: the unsigned ad-hoc package path of
[6c](2026-12-10-phase8-6c-mac-parity-run.md), built on the Mac from commit `43b59ad33` (main `3611296e1` plus the
`moss-confine` fix). One run of the paired builder produced the release disk image and the fixture-enabled debug
disk image. Apple silicon, 8 GB, macOS 26.5.2, on mains power for the full run after Ben plugged it in.

## Packages

| Image                  | Size (bytes) | SHA-256                                                            |
| ---------------------- | -----------: | ------------------------------------------------------------------ |
| `Moss-7.0.0.dmg`       |   70,249,376 | `b1ccf54df519662ba8563b2790377f6f11679894f182d90ffdda3a49f6c86cb3` |
| `Moss-7.0.0-debug.dmg` |  111,587,362 | `6af7e8bc68931ae4431c1b1f9d26180d398b6d72ce4d3618ec992e86ae306eda` |

The paired receipt records `releaseUnchanged: true` and `mossConfinePresent: false`. The release package carries
the same programs as the debug one except `moss-server`, which differs by the fixture feature. Debug program digests:

| Program                                                                | SHA-256                                                            |
| ---------------------------------------------------------------------- | ------------------------------------------------------------------ |
| `moss-server`                                                          | `ee56508db526ad0648ec249c8938d2fdb9b10a4c2a6b772c90db7cd6dbb59936` |
| `moss-runner`                                                          | `6dc91d8054c3f04a4dc52d30c456c54980d17090b4ffa259f6b56b59d9457722` |
| `moss-tool-gateway`                                                    | `fe7e4fb351ca937e4917415d0b1636c3ef82e531f5bf93118e9cf9b537eb489a` |
| `moss-launcher`                                                        | `7eb857d44faad60d9f76c5723d084ae5f2bb1ec3ab92fe46784cce604794475b` |
| `moss-db`                                                              | `ec9f8576d4093e94b59f07868802f5ba7934ea7cc09cc5b2b82cdfb7af3c4423` |
| `moss-app`                                                             | `6b9282528f7a849e07f0aca187cfab7f5c11b8cead0b245dd4af586ba85b33f1` |
| `moss-update` (see bug below, built on the Mac, not part of the image) | `ce79b7fabaeb6d782b6e3e6e74bc6bc95b83b635023b266e627b6b103948a7d0` |

The debug image is the one installed at `/Applications/Moss.app`. The test instance used its own data folder and
Keychain entry and nothing under production.

## Packaged attachment and parser workers: pass

Mirrors [F94](2026-12-14-phase8-windows-attachment-workers-f94.md) and
[F81](2026-12-12-phase8-linux-attachment-workers-f81.md). Result line `MAC_ATTACHMENT_PROOF_PASS`.

- **Install integrity.** 2,059 manifest files, 2,059 matched the built signed app before and after the run, 0
  mismatches (1,973 non-Mach-O files matched; 86 Mach-O files all carry a valid signature).
- **Live identities.** The running `moss-server`, `moss-runner` and tool gateway digests equal the installed ones.
  The parser children are `moss-server --attachment-parser sniff-docx|pdf|docx`; their digests equal the installed
  server.
- **Direct preflight.** PDF exit 0 with the expected text, DOCX exit 0 with the expected text, a DOCX declaring
  64 MiB exit 1.
- **Admission.** A valid DOCX is accepted (HTTP 201, 0.27 s, sniff worker seen). The 64 MiB-declared DOCX is
  refused (HTTP 415, 0.26 s).
- **Parent deadline.** With the parser child stopped (`SIGSTOP`), the upload fails HTTP 415 after 5.09 s and the
  child is killed and reaped. With the parent and child both stopped, the call completes in 6.81 s, the child still
  exists while the parent is suspended and is reaped after, and the answer is still 415. A valid DOCX then succeeds
  again (HTTP 201).
- **Reads.** PDF, DOCX, text and image uploads all return 201. Text and image start no parser worker. The first chat
  turn reads all four (all four flags true, replay false). The gateway receipt digest equals the installed gateway.
- **Saved bytes.** Vault files are byte-exact (sizes 595, 1,874, 22 and 68; SHA-256 equal) and the sent marker and
  two saved user rows are present.
- **Fresh-session replay.** After a service restart a new agent and server process read all four files again with
  replay true.
- **Failing controls, each observed.** Removing the saved metadata turns every flag false and restoring it turns
  every flag true. The oracle checker fails (exit 1) when fed the acceptance, deadline (`expected completion before
6.0s, got 6.806s`) and replay (`all five flags False`) negatives, and passes (exit 0) on the positives.

## Parity matrix

Merged from separate runs on the same installed instance (baseline, setup writes, local jobs and reruns,
stand-in peers, upgrade, restore attempt). The current checklist has 118 rows; 6c reported 124. I did not
reconcile the six-row difference one by one.

| Run                     | Result                                                                                                                                                                             |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Baseline                | 44 pass, 18 fail, 56 incomplete. The 18 failures are job rows that need a job context the baseline run does not supply (`'sql'` and `'up'` key errors); later runs cover every one |
| Setup writes            | 3 pass (notes, connectors, web). Controls fail as required: no notes folder, wrong mail password, private address                                                                  |
| Local jobs              | 71 rows: 39 pass, 11 fail, 21 incomplete. Rerun of nine rows: 8 pass. News rows pass on a synthetic public feed (see deviations). Changed-marker control fails as required         |
| Stand-in peers and push | 17 pass. Controls fail as required: wrong mail password, wrong Google secret, wrong bank secret, and no push subscription (0 endpoint receipts) on all four push rows              |
| Update check and notice | Both pass with the update helper placed (see bug below). Older-release and feed-error controls fail as required; recovery passes                                                   |
| Merged                  | **113 pass, 1 fail, 4 incomplete of 118**                                                                                                                                          |

Rows that became pass from 6c include the model-backed chat turn, Today, the Google, Outlook, mail, bank and push
rows, the calendar monitor, the notice, export, log purge and the chat reminder and summary jobs.

### The one failure and the four incomplete rows

| Row                                      | State      | Reason                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Who can close it           |
| ---------------------------------------- | ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------- |
| `job:calendar:calendar-day-plan-apply`   | **Fail**   | The manual briefing run reserved no automatic day plan (planning on, automatic choices on, no plan stored, briefing job failing). The Mac model peer is not the cause: a separate run with the Mac-local model fixture failed the same way. [F32](2026-12-12-phase8-part8-news-calendar-f32.md) and [F39](2026-12-12-phase8-f39-windows-debug-adapters.md) said their planted-reservation proofs did not cover the briefing's own reservation, and [F54](2026-12-12-phase8-calendar-agent-jobs-f54.md) later closed it on a Linux guest. Windows passed only through a private adapter that plants a reserved batch. The cause on the Mac is not isolated; it may be a Mac difference or the Calendar fuel-budget issue F65 fixed, and neither was checked | Needs a diagnosis, not Ben |
| `job:commitments:commitments-extraction` | Incomplete | Accepted on every platform: the legacy Notes and Chat providers are stubs that return nothing                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Accepted                   |
| `job:people:sync-person-memory`          | Incomplete | Accepted on every platform: no source provider ships, and the Rust handler writes nothing, as the old one did                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Accepted                   |
| `phone-sharing`                          | Incomplete | Sharing needs the operating system's permission prompt                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | **Ben**                    |
| `restore-second-vm`                      | Incomplete | The new-computer restore runs only in the desktop restore screen. The Windows run drove it with a restore helper program plus the Playwright browser library; neither is on the Mac, and installing a browser library is a third-party install that needs Ben's approval                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | **Ben**                    |

## Package bug found and fixed: no update helper in the Mac package

The update check and notice rows first failed because the installed Mac package contains no `moss-update`
program, which the server's scheduled update check runs. Linux and Windows packages ship it; the Mac builder did
not require it and the Mac CI script never built it. The check job retried forever and never saved a release.

- **Fix.** `rust-spike/shell/macos-packages/build.py` now requires `moss-update` in the staged release, and
  `ci-build.sh` builds it and passes it to the staging step.
- **Host test.** `test_stage_without_the_updater_is_refused` fails on the old builder (the fake stage no longer
  holds the program) and passes with the fix. The full file passes (10 tests).
- **Live evidence on the Mac.** I built `moss-update` on the Mac from the same commit (16 minutes), signed it
  ad hoc and placed it in the installed version folder. Check and notice then pass, the older-release and
  feed-error controls fail as required, and recovery passes. **The image on the Mac was not rebuilt**, because a
  rebuilt ad-hoc binary asks for a Keychain click that only Ben can give. So the packaged result with the
  fixed builder is not proven; only the behaviour with the helper present is.

## Observed, not fixed

- **The installed app fails a strict deep signature check after first use.** `codesign --verify --strict --deep`
  passes on the build output and fails on the installed app with four "file added" entries: `update.lock`,
  `instances.lock`, `instances/<hash>.json` (all written by the program at run time inside the bundle) and the
  `moss-update` I added. No signed file changed. The README says the strict check must pass; that holds for a
  fresh build only. A follow-up should move those run-time files out of the bundle.
- **The harness restore step names a launcher command that does not exist.** `moss-launcher` has no `restore`
  action ("Unexpected service arguments"). The refusal checks I first saw pass for a damaged archive and wrong
  recovery words were this argument error, not product refusals, so I counted none of them.

## Deviations from the plan

- **Keychain.** Over a plain SSH session the key store is locked (`app_keystore_locked`). Every Mac run ran as a
  one-shot launchd agent in Ben's signed-in session. Ben clicked "Always Allow" once; no other popup appeared and
  none was clicked or scripted.
- **Battery.** The Mac ran on battery for part of the early work, before Ben plugged it in. It stayed on mains power for the
  matrix and was at 100% for the final runs.
- **Mac-local harness patches** (not in the repo): backup create and verify timeouts raised from 600 and 900
  seconds to 2,400 and 3,600, because on this 8 GB Mac a 675 MB backup took about 16 minutes to create and 18 to
  verify. The repo still has the shorter limits.
- **Baseline sign-in.** The owner already existed from setup, so the sign-up step returns 403. A Mac-runner-only
  variant checks sign-out, a wrong password and a good sign-in instead. Backup rows reuse the first run's passing
  create and verify (backup of 675,793,096 bytes, verified).
- **Stand-in peers.** Stand-in services ran on the Linux machine and reached the Mac through reverse SSH
  tunnels. One shared context serves all stand-in rows, as on Linux and Windows, because the fake Google accepts
  each authorization code once. A second tunnel carries the harness control port.
- **News rows.** The local fixture feed produced no story on the Mac, so the news refresh and revalidate rows ran
  against a synthetic public feed, as Windows [F80](2026-12-12-phase8-windows-full-qualification-f80.md) did. The
  changed-marker control fails as required.
- **Update-check client.** The Mac's Python rejected the test certificate authority in strict mode, so the runner
  relaxes strict verification for its own control channel only. The app still verifies the authority itself.

## Checks

- `python3 rust-spike/shell/macos-packages/test_macos_packages.py`: 10 passed; the new test fails without the fix.
- Leak grep for private addresses, the Mac account name and private-key headers across the changed files: clean.
- Mac left clean: see the cleanup check recorded with the proof.

## Ben's morning items

1. **One Keychain click on the MacBook.** Rebuilding the Mac image with the fixed builder makes macOS ask once for
   permission to use the saved key. An agent cannot press that button. With the click, the fixed image can be proven
   as it ships.
2. **Approve installing the restore helper on the Mac.** The new-computer restore row needs the restore helper plus
   the Playwright browser library. Both are third-party installs, so nothing was installed.
3. **Phone sharing (optional).** The row needs Ben to answer the operating system permission prompt on the Mac.

## Not proven

- The packaged image rebuilt with the fixed builder (needs a rebuild and Ben's one Keychain click).
- The release-profile image at runtime. It was verified only for unchanged paired provenance; runtime checks ran on
  the debug image.
- Phone sharing and the new-computer restore through the desktop screen (Ben, above).
- The briefing's own automatic day plan reservation on the Mac (it passes on the Linux guest in F54; the cause of the Mac failure is not isolated).
- Notarised or Developer ID signing, Gatekeeper first-launch behaviour, and physical-device behaviour beyond this
  one Mac.
- Real external AI providers, real accounts or personal data.
- Production cutover readiness or approval to move production.
