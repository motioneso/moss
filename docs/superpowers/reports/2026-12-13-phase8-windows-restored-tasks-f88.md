# Phase 8 F88: native Windows restored Tasks (JS-654)

**Restored Tasks passes on the new native Windows fixture installer.** Forty
saved Tasks return HTTP 200 immediately before backup and after a fresh-copy
restore, with identical response bytes. The restored native Tasks screen opens
and shows the saved rows. Damaged-backup and wrong-recovery-word controls refuse
without publishing a restored instance; the correct restore, original owner and
saved Scratchpad pass.

This is a bounded repeat of [F80](2026-12-12-phase8-windows-full-qualification-f80.md)'s
sequential backup/restore journey, not a repeat of its entire 118-row matrix.
Fresh full Windows qualification therefore stays open and ledger counts do not
change. [F87](2026-12-13-phase8-restored-tasks-f87.md)'s host fuel diagnosis does
not establish the cause of F80's historical Windows HTTP 400.

## Installer provenance

The originally named [run 49124533261](https://github.com/motioneso/moss/actions/runs/49124533261)
used product commit `d676cc26ff68fa7bd4557f07dba2c0c398f5c3d3`, was cancelled at
**2026-12-13T15:08:31Z**, and published zero artifacts. The coordinator requested
a replacement on this task's branch. [Run 49126014440](https://github.com/motioneso/moss/actions/runs/49126014440)
started at **15:10:42Z**, using `df020065b5cceab966ea10fdda1f0d6da5c05497`,
the local-main merge containing F87. Inputs match F80/F87:
`fixture_debug=true`, `fixture_archive=false`, empty `native_run_id`.
The unused duplicate run `49132591721` was cancelled as requested.

The selected package was **Moss-7.0.0-debug-setup.exe**, artifact
**16687527490**, SHA-256:

```text
79d9eb5e2a2ecef152fe0bdca6c0f8b733cbfa86c6c1a1058dfc56ebf8955221
```

Its downloaded `paired-build.json` identifies the same source commit and run
for both installers, target `x86_64-pc-windows-msvc`, profile `dev`, and feature
`fixture-web`. The paired release installer, artifact **16686598339**, has
SHA-256 `53c4742cf989eb1f54c3f27767b4bff798ac7742a7a638e4fe496208844200e4`;
the record's release-before and release-after hashes both match it. The selected
debug server hash is
`db50a5c0460302dc81b91b78f579a0757061cd610a17276e01092607a2ca5a00`.
Local downloaded hashes and both installed inventories match these records.
The release-profile installer was downloaded for provenance, not exercised.

## Sequential fresh-copy setup

Source and destination were separate disposable overlays of the unmodified
pre-Moss Windows snapshot. Only one task-owned Windows VM ran at a time. The
source's new baseline at **16:29:26Z** and destination's at **18:24:20Z** each
reported no Moss program folders, zero Defender exclusions, enabled antivirus,
real-time and behavior protection, and a resynchronized clock. The same selected
installer digest was checked before each installation. Both installations used
the actual Inno installer as a standard user, its default per-user destination,
and its normal Open Moss finish action.

Each installed inventory checked **2,341 manifest entries and 11 root runtime
copies, with zero mismatches**. The installed server hash matched the paired
record. Both source and restored Tasks manifests are **0.1.11**, declare
**200,000,000 fuel**, and have SHA-256
`18ef8ad66b05f50d6601df3b7466e0c47e122b42a6729a8c1e49d435cf1b514a`,
matching `modules/tasks/moss.module.json` in this checkout. No catalog-only
budget override or old backup fixture was used.

The source was shut down, confirmed off and undefined before the destination
booted. The shared 12 GB memory guard remained active during both running
phases; no local Rust compilation was needed.

## Pre-backup and restored Tasks reads

The signed-in source fixture created forty ordinary Tasks and one saved
Scratchpad note through the installed server's normal routes. The source Tasks
screen opened with all forty task controls before shutdown. Its first module
warmup required waiting for the catalog to become ready; that wait is not a
Tasks failure.

| Observation       | Immediately before backup                                          | After correct native restore                                       |
| ----------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------ |
| UTC request start | 2026-12-13T18:13:44.5565292Z                                       | 2026-12-13T18:55:09.2141863Z                                       |
| UTC request end   | 2026-12-13T18:13:45.0703944Z                                       | 2026-12-13T18:55:10.0023880Z                                       |
| Route             | `GET /api/m/tasks/tasks`                                           | `GET /api/m/tasks/tasks`                                           |
| HTTP status       | **200**                                                            | **200**                                                            |
| Tasks             | **40**                                                             | **40**                                                             |
| Response bytes    | **19,491**                                                         | **19,491**                                                         |
| SHA-256           | `02e8ffbccc7e9412d8141436da77e6fffe28b0ea2798259a3ef66b5bf9cada47` | `02e8ffbccc7e9412d8141436da77e6fffe28b0ea2798259a3ef66b5bf9cada47` |

The actual backup began at **18:13:45.1091673Z**, about **39 ms** after the
pre-backup read ended, with no intervening Tasks mutation. Backup creation and
verification passed. Its **135,620,182 bytes** have SHA-256
`f768ab37962744e45bebae120da156a31ad575db8a7733a2fed890c16dbc81a1`.
Source export, host transfer and destination staging verified that same digest.
A slow PowerShell HTTP transfer was replaced with streaming curl; the verified
archive bytes were unchanged.

## Native restore controls and restored screen

All controls used the installed app's actual **Restore a backup** window and
native file picker, not a fixture restore endpoint.

| Control                                                  | Actual result                                                                                  | Published restored directories |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ------------------------------ |
| Copy with its final byte changed                         | “This backup is damaged or incomplete. Choose another copy of the backup.” at 18:38:39Z        | **0**                          |
| Intact archive with two different recovery words swapped | “Those recovery words do not open this backup. Check all 24 words and try again.” at 18:50:01Z | **0**                          |
| Same intact selection with the correct recovery words    | “Your Moss is ready” at 18:51:22Z                                                              | **1**                          |

Recovery input was cleared after each refusal and no recovery-word display
nodes remained. Helpers handled recovery material privately in guest memory;
none is included in the report, screenshots or proof.

The automated native file-picker interaction stalled after the damaged-file
control. As in F80, only the restore window was restarted; the intact archive
digest and zero restored-directory count were checked. Physical selection of
the listed intact file then worked. That selection was reused for the wrong-word
and correct-word attempts. This does not prove an uninterrupted picker sequence.
A PowerShell 5.1 array-wrapper mistake in the helper was corrected before the
recorded controls; those earlier helper failures are not product refusals.

After “Your Moss is ready”, Sign in launched the restored instance. The original
owner identity matched the source; catalog readiness returned HTTP 200; the
Tasks read matched exactly as shown above; the Scratchpad read returned HTTP 200
and contained the saved fixture text. Native sign-in and Tasks navigation then
opened the real screen: **“Tasks are up to date”**, **“All lists (40)”**, and
forty named task controls. A further visible-screen capture shows **“No priority
(40)”** and the saved task rows. The proof artifact contains the actual source
and restored screen crops plus the restored rows.

## Protection observations

The final elevated audits on both guests found antivirus, real-time and behavior
protection enabled, IOAV and script scanning enabled, the sole helper exclusion
`C:\mossagent`, zero other exclusions, zero active threats and zero detection
resources matching the installed Moss paths or installer. The source audit had
**one inactive detection associated with an attempted inline diagnostic helper**;
the destination had **zero detection-history entries**. The blocked source inline
helper was replaced by file-based execution. Protection was not disabled. These
observations are bounded current-run audits, not closure of F80's separate
historical Defender discrepancies.

## Checks and ledger boundary

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed** in this work.
- Windows package host unit checks: **54 passed** in this work.
- Windows package guard-removal host controls: **24 passed** in this work.
- Current native receipts assert matched Tasks status, count, bytes and digest,
  both refusals, correct restore, original owner, saved Scratchpad, manifest
  budget and both installed inventories.
- Scoped Markdown formatting, link checks, diff checks and ledger disposition
  audit pass.

The ledger remains **177 tracked, 143 closed, 4 not needed, 30 open**; Windows
remains **38 tracked, 32 closed, 6 open**; row 7 remains **133 tracked, 111
closed, 4 not needed, 18 open**. Fresh full Windows qualification stays open
because the remaining F80 rows were not rerun on this selected installer.
F80's historical **115 pass / 1 fail / 2 accepted incomplete of 118** and the
historical cumulative **116 / 0 / 2 across builds** are not fresh F88 matrices.

## Session cleanup

Both task-owned Windows VMs were shut down and their definitions, disposable
disks and private fixture data removed. The helper server, input bridge and
memory guard were stopped and the claimed development port released. No local
Rust target folder was created. Public receipt files and cropped proof pictures
remain outside the repository; no generated fixture data is committed.

## Not proven

- The remaining F80 matrix rows on this exact installer; fresh full Windows
  qualification remains open.
- Release-profile Windows behavior, physical hardware, real providers, older
  backup module upgrades, or lists larger than forty Tasks.
- The cause of F80's particular historical empty HTTP 400. Tasks did not fail
  in this native repeat; F87's host fuel isolation remains separate evidence.
- An uninterrupted native picker sequence or closure of historical Defender
  event-history discrepancies.
- Full-suite, cross-platform or production-readiness qualification.
