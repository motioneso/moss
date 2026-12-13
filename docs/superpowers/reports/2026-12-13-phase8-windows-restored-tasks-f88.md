# Phase 8 F88: native Windows restored Tasks (JS-654)

**Partial delivery; the native journey was not run and restored Tasks remains
unproven.** The replacement installer was still building at the session cutoff.
This follow-up prepares F80's sequential clean-copy backup and native restore
journey with the Tasks 0.1.11 fuel declaration from F87; it supplies no new
Windows installation, backup, restore or Tasks qualification.

## Installer provenance

The originally named [Windows package run 49124533261](https://github.com/motioneso/moss/actions/runs/49124533261)
used product commit `d676cc26ff68fa7bd4557f07dba2c0c398f5c3d3`. It was cancelled
at **2026-12-13T15:08:31Z**, before installer packaging, and its artifacts API
returned **zero artifacts**. Its cancellation supplies no Windows result.

The coordinator explicitly requested a replacement dispatch on this task's own
branch. [Windows package run 49126014440](https://github.com/motioneso/moss/actions/runs/49126014440)
started at **2026-12-13T15:10:42Z**, using
`df020065b5cceab966ea10fdda1f0d6da5c05497`, the local-main merge of F87.
Inputs match F80/F87: `fixture_debug=true`, `fixture_archive=false`, and an empty
`native_run_id`. The selected fixture-enabled installer must come from this
replacement run. The background watcher checked the exact source commit. At
**2026-12-13T16:09:25Z**, the run was still `in_progress`, the
programs/bundles/installers step was active, and its artifacts API still returned
**zero artifacts**. No installer was downloaded or tested in this session. The
workflow remains running; the task-owned watcher is stopped at cleanup.

## Fresh Windows preflight

A disposable source overlay was exported from the unmodified
`clean-browser-pre-moss` snapshot. At **2026-12-13T15:21:13Z**, the guest
reported no Moss program folders, zero Defender exclusions, antivirus, real-time
and behavior protection enabled, and a resynchronized clock. No installer was
available at this observation; the installer hash is deliberately null.

The setup script then requested F80's approved helper-folder exclusion for
`C:\mossagent`. No post-setup elevated exclusion audit was captured, so the
zero-exclusion receipt above proves only the earlier baseline. The task's command
runner was checked as a standard user, and ten prepared PowerShell fixture
scripts parsed with zero syntax errors. The
source VM was gracefully shut down after preflight; these observations do not
qualify installation, backup, restore or Tasks.

## Required native journey (not run)

- Install the new package on a fresh copy of the unmodified pre-Moss snapshot.
- Save at least forty ordinary Tasks through the signed-in native server route.
- Read Tasks immediately before the actual backup; preserve the response for an
  exact comparison with the restored response.
- Shut down the source guest before starting a separate fresh destination copy.
- Install the identical package and use its actual native restore window.
- Require the damaged-archive and wrong-recovery-key controls to refuse without
  publishing a restored instance, then complete a correct restore.
- Sign in as the original owner, compare the restored Tasks response, read the
  saved Scratchpad fixture and open the real restored Tasks screen.

No earlier installer, fixture archive, catalog-only budget override or host
backup-engine test substitutes for these observations.

## Checks and ledger boundary

- `pnpm test:rust-phase8-rehearsal-unit`: **78 passed** in this work.
- Windows package host unit checks: **54 passed** in this work.
- Windows package guard-removal host controls: **24 passed** in this work.

The ledger remains **177 tracked, 143 closed, 4 not needed, 30 open**; Windows
remains **38 tracked, 32 closed, 6 open**. Fresh full Windows qualification stays
open. F80's historical **115 pass / 1 fail / 2 accepted incomplete of 118** is
not a fresh result on this installer. Even a passing restore repeat cannot close
that row unless its remaining required rows hold on this same selected package.

## Session cleanup

The source VM was shut down after preflight. Task-owned VM definitions, disks,
input bridge, helper server and artifact watcher were removed or stopped, and
the claimed development port was released. No local Rust compilation or target
folder was created. The replacement GitHub build was left running.

## Not done / Not proven

- A downloaded installer and its SHA-256 from the replacement run.
- Immediate pre-backup and post-restore Windows Tasks reads and a restored screen.
- Native damaged-archive, wrong-key and successful restore controls on this build.
- F80's particular empty HTTP 400 being caused by fuel exhaustion. F87 reproduces
  that cause on a host fixture, but does not establish F80's historical cause.
- Fresh full qualification of either the release or fixture-enabled Windows
  installer, older-backup module upgrades, real providers or physical hardware.
