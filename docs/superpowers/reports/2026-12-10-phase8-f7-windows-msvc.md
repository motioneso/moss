# Phase 8 F7: Windows MSVC parity (JS-557)

## Verdict

Partial. The shipped Microsoft build passes Today, backup, the Goals job and 13 of the 15 model-fixture job rows on a clean Windows 11 VM. Three rows are not proven: restore on a second VM, phone sharing (both need Windows drivers that do not exist yet, a separate task is planned) and the voice-request job (failed before JS-560's fix, not re-run).

## Build tested

| Item          | Value                                                                                           |
| ------------- | ----------------------------------------------------------------------------------------------- |
| Build         | MSVC (Microsoft) release, GitHub run 48678114428                                                |
| Commit        | fdb7891650c41581ed15e91df7ec80cffca48307                                                        |
| Installer     | Moss-7.0.0-setup.exe, sha256 5749aad54617a206fb3f59c1e24e5a9846b06f764d5201edddc6676085412aa3   |
| Admin control | Moss-admin-control.exe, sha256 e2ae069ead11002335650a883c113b18e6555f155c1d31077b1bb8acf07d569d |
| Guest         | Windows 11 from the `clean-pre-moss` snapshot, standard user, one throwaway overlay             |

The first MSVC run (48645535913) hit the 150-minute job cap in the build step and was cancelled before it uploaded anything. The workflow now allows 240 minutes and uploads the installers before the offline activation test, so a slow or failing later step no longer loses the installers.

## Results

Baseline run (no model stage): 63 pass, 0 fail, 57 incomplete across the 120 core and job rows. Model stage: 15 rows.

| Row or group                 | Result                        | Note                                                                                                   |
| ---------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------ |
| today-real                   | pass                          | Edge ran the real Today page from the installed app (greeting, briefing text and navigation came back) |
| backup-create, backup-verify | pass                          | JS-549's `os_error=2` did not reproduce on the MSVC build                                              |
| job:goals:goals-memory-sync  | pass                          | Goals 0.1.5 (the version in the repo manifest at this commit)                                          |
| module:goals read and write  | pass                          |                                                                                                        |
| 15 model-fixture job rows    | 13 pass, 1 fail, 1 incomplete | see below                                                                                              |
| restore-second-vm            | not done                      | see Not proven                                                                                         |
| phone-sharing                | not done                      | see Not proven                                                                                         |

### Model-fixture rows

- 13 pass. Each one passed with the effect in place and failed with the effect removed (control run: 13 expected failures, each containing "effect removed;"). The Linux result was 14 pass with 14 control failures.
- `commitments-extraction` is incomplete by the standing ruling (the old providers are stubs and no effect exists to remove).
- `chat.voice-request` fails on Windows and passed on Linux. The job completes after one try, the request stays `queued` and no reply is written. The same failure appears in the control run before any effect is removed, so it is not a control artefact. The host defers a voice request unless the drawer shows Main (`begin_voice_turn`), which is silent in the log. JS-560 found the same cause on Linux: earlier rows leave a newer chat in the drawer, and its harness fix (`show_main` in `job_rows_model.py`, on main at 585f79b2e) is now merged into this branch. The VM run predates that fix, so this is the likely cause but is unconfirmed. The VM was already deleted, so the row was not re-run. Re-run it on the next Windows pass.

## Defender

Windows Defender blocked the downloaded test-agent script ("Threat blocked", three times). With the coordinator's approval, one path exclusion was added for the single test-agent folder `C:\mossagent` on the running overlay only. The base image was not changed and real-time protection stayed on. Defender raised nothing against the Moss installer or Moss itself.

## Third-party pieces used on the guest

- Node.js v22.22.2 Windows zip (checksum verified), used only to run the Today browser check.
- playwright-core 1.60.0, driving the Edge already installed on Windows (`MOSS_BROWSER_CHANNEL=msedge`). No browser was downloaded.

## Helpers not in the MSVC package

`seal-ai-credential.exe` and `restore-dev.exe` are not shipped in the MSVC zip. They were cross-built for Windows (GNU) on the Linux host from a scratch source copy with the ONNX runtime set to load-dynamic, because it has no prebuilt GNU Windows binary. `instance-fixture.exe` is the older GNU build from JS-549 (source b8911cae3); the Rust changes since then touch only module-host. The seal helper only writes a test credential, so it does not affect what is under test.

## Changes in this PR

- Parity harness: comma-list `--only`, Windows model-fixture stage (`--model-jobs`, `--model-owner`, `--seal`), a fixed-port relay option, a Los Angeles clock helper (the embeddable Python has no tz data), and a staged Node and playwright-core step for Today.
- Workflow `rust-phase7-windows-package.yml`: `windows_build` timeout 150 to 240 minutes, and the "Keep the unsigned installers for the gate" step moved above the offline activation test.

## Not proven

- restore-second-vm: needs a second Windows VM, the Windows restore helper driven through the restore screen, and the backup carried between machines. The Windows driver for this does not exist yet; the Linux one is `phase8_restore_share_linux.py`.
- phone-sharing: needs the Windows permission prompt (UAC) driven during sharing setup.
- chat.voice-request on Windows: failed on this run. Likely fixed by JS-560's `show_main`, not re-run.
- Rows left incomplete in the baseline for reasons outside this task: fixture-dependent rows, push rows (debug build only), the People row, three module write rows with no safe write, and rows with no job row yet.
- Baseline rows that need `--fixtures` (for example chat.embed-turn, chat.extract-facts, chat.heartbeat-beat, chat.scheduled-read, chat.summarize-conversation) were not re-run in this pass.

## Cleanup

The VM, its overlay, the NVRAM copy, the cross-build output and the source copy were deleted. Result files stay in the scratch folder.
