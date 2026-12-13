# F75: final Linux installer and move checks

JS-633, 2026-12-12. **Partial qualification; the installer ledger row remains open and counts are unchanged.** A complete Linux installer now exists, with fresh native binaries, its SHA-256 and real fixture move evidence. Second-desktop qualification and an all-account pass were not established.

## Build and source

- Selected local main: `6ed0e2c742fbad800525c84f03e2cf509d767ffb`.
- At pipeline completion, local main was `f67e8bc27d3f523b2755e3ed7dfe8021da0fe30a` (JS-632 merged); JS-631 was not merged. `origin/main` remained `c868911247cc3257a78cfcf7878c74680f2aa3ba`. The brief permits keeping the completed candidate in this case. The final local-main check was unchanged. This installer excludes both fixes; it is not a build of F74.
- Reused F70's rebuilt 20 module packages and PostgreSQL 17.11. Their source inputs are unchanged between F70's `898348c9dd31b6c608e9e47cf3118aaef073ea5a` and the selected commit; the intervening native change is a supervisor test handshake. Manifest IDs, including `web` from the `web-search` folder, were audited against source.
- Rebuilt the shell server/app/launcher, runner, tool gateway, confinement helper, database helper, updater, `import-dev`, `moss-docker-export` and `docker-import-fixture`. No older native binary was substituted.
- The project `shell/build.sh`, `stage-install.py` and Linux `build.py` completed. Cargo used Rust 1.95.0, `nice -n 10`, four jobs and an F75-owned target folder under scratch. The retained Rustup home has both Wasm targets; PostgreSQL was reused, so no new Bison invocation was needed.
- Retained artifact: `/mnt/unity-nvme2/work/moss/js-f75/out/moss-launcher_7.0.0_amd64.deb` (unsigned Linux x86-64).
- SHA-256: `af925a50d25a45af7c19b25333962c0f7a80b80a296f72a7b14c9b192f2d712f`.

## Checks on this package

Both disks were fresh sparse/reflink copies of F14, checked and byte-compared before boot. The original disks were never booted. The server copy's old native user data was cleared; its package-manager record already existed, so this is not a bare-OS installation. Only generated fixture data and preloaded Docker images were used with `PHASE7_DOCKER_OFFLINE=1`. Guest clocks were synchronized after boot/reboot. Both final outbound probes failed as intended. No real account, provider, production service or live development database was used.

| Check                                             | Result and boundary                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Build, stage and Debian construction              | Pass; all native build/tool exit receipts are zero                                                                                                                                                                                                                                                            |
| Package payload and installed seed integrity      | Pass; all 2,068 manifest entries match the stage and installed seed                                                                                                                                                                                                                                           |
| Native F69 unsent-chat warning                    | Visual pass in the installed `/usr/bin/moss` Move from Docker screen; exact-text accessibility assertion failed twice despite the visible sentence                                                                                                                                                            |
| Export, source fence and one writer               | Pass; fresh exporter ran, source containers stopped with restart disabled, both live fence checks passed                                                                                                                                                                                                      |
| Source volume digests                             | Pass; unchanged after activation and after reboot                                                                                                                                                                                                                                                             |
| Damaged archive control                           | Pass; mutation refused with `app_import_damaged`, original bytes restored before successful import                                                                                                                                                                                                            |
| Changed reconciliation report control             | Pass; mutation refused with `app_restore_failed`, original report restored before successful activation                                                                                                                                                                                                       |
| Check export, move, reconciliation and activation | Pass through fresh `import-dev`; reconciliation reports 195 tables, two accounts, one file, three ended sessions, zero opened credentials and no workers started while staged                                                                                                                                 |
| Initial module readiness                          | Pass; moved Notes, Tasks and Finance installed at expected source versions                                                                                                                                                                                                                                    |
| Optional module installation                      | Pass; no installation errors; all 20 installed versions match source                                                                                                                                                                                                                                          |
| Module reads                                      | Pass after harness correction: 19 GET reads and Meals POST return 200. Initial Meals URL omitted its module route prefix and returned 400; `/api/m/meals/meals/screen/tool` with `meals.kitchen.get` returns 200                                                                                              |
| Every account carried or held                     | **Fail on fixture data:** two accounts, one password, zero held, one stranded. The exporter fixture inserts an active passwordless probe user directly into `app.users`; the generated password owner signs in. This does not establish an all-account pass or a password-loss defect                         |
| Old sessions and incorrect password               | Pass; planted old session row absent, old authenticated cookie returns 401, wrong password returns 401                                                                                                                                                                                                        |
| Result-derived controls                           | Pass; Tasks deferred-status, Finance and Meals each pass the positive assertion and fail its deliberately wrong-result counterpart                                                                                                                                                                            |
| Old address and worker                            | Pass; original port retained, HTTP 308 to HTTPS, HTTPS owner sign-in succeeds, replacement worker bytes match source                                                                                                                                                                                          |
| Sharing and second installed desktop              | **Not proven:** authenticated sharing switch enabled; second copy installed this exact package and booted sealed, but its journey stopped before connection because the fixture export omitted the private-link address from trusted origins. No certificate-match, firewall or signed-in second-desktop pass |
| Real moved web page                               | Pass for rendering only; Herdr browser opens the moved server's actual sign-in page through an SSH SOCKS fixture tunnel. Browser certificate bypass is not certificate-pin proof                                                                                                                              |
| Reboot                                            | Pass; moved server returns automatically and owner signs in; source volumes unchanged and old containers remain stopped. Generated headless-login keyring fixture is enabled; this does not qualify a person's desktop login/keyring lifecycle                                                                |
| Local model and tool chat                         | Pass; local fixture model produced two receipts and real gateway/tool execution with its recorded row. No real provider used                                                                                                                                                                                  |
| First backup                                      | Pass for app backup creation and built-in verification; independent off-box restore on a second instance not run                                                                                                                                                                                              |

The first runtime runner stopped at the account assertion. Independent remaining checks then ran separately without claiming that assertion passed. Second-desktop setup failed before any accessibility interaction; it was not retried. Browser attempts at unlisted origins were refused, and a tunnel interrupted by reboot failed; the final correct-origin tunnel rendered the actual sign-in page. Failed or blank screenshots are not presented as successful proof.

## Bundled and installed module versions

| Module        | Source   | Package  | Installed |
| ------------- | -------- | -------- | --------- |
| `backtrack`   | `0.1.1`  | `0.1.1`  | `0.1.1`   |
| `briefings`   | `0.1.3`  | `0.1.3`  | `0.1.3`   |
| `calendar`    | `0.35.2` | `0.35.2` | `0.35.2`  |
| `commitments` | `0.1.2`  | `0.1.2`  | `0.1.2`   |
| `connectors`  | `0.7.4`  | `0.7.4`  | `0.7.4`   |
| `email`       | `0.5.3`  | `0.5.3`  | `0.5.3`   |
| `finance`     | `0.6.2`  | `0.6.2`  | `0.6.2`   |
| `goals`       | `0.1.5`  | `0.1.5`  | `0.1.5`   |
| `meals`       | `0.3.1`  | `0.3.1`  | `0.3.1`   |
| `meetings`    | `0.3.0`  | `0.3.0`  | `0.3.0`   |
| `memory`      | `0.1.2`  | `0.1.2`  | `0.1.2`   |
| `news`        | `0.1.3`  | `0.1.3`  | `0.1.3`   |
| `notes`       | `0.1.26` | `0.1.26` | `0.1.26`  |
| `people`      | `0.1.1`  | `0.1.1`  | `0.1.1`   |
| `scratchpad`  | `0.1.4`  | `0.1.4`  | `0.1.4`   |
| `sports`      | `0.1.1`  | `0.1.1`  | `0.1.1`   |
| `tasks`       | `0.1.10` | `0.1.10` | `0.1.10`  |
| `weather`     | `0.1.1`  | `0.1.1`  | `0.1.1`   |
| `web`         | `0.1.1`  | `0.1.1`  | `0.1.1`   |
| `wellness`    | `0.1.1`  | `0.1.1`  | `0.1.1`   |

## Local checks

- `pnpm test:rust-phase8-rehearsal-unit`: 78 passed.
- `python3 rust-spike/shell/linux-packages/test_packages.py`: 35 passed.
- `python3 rust-spike/shell/tools/test_first_party_bundle.py`: one passed.
- `pnpm test:rust-phase8-first-start-ui`: one passed against compiled assets and controlled HTTP responses; separate from the real moved-server screenshot.
- Repository scripts and product code were not changed. Fixture drivers and raw receipts stay outside commits.

## Proof and retained outputs

Herdr recipe `rust-phase-8-follow-up-f-9b72`, titled “Rust phase 8 follow-up F75: finish the final Linux installer and run the move checks on it · Proof”, contains real command output, installed-version receipts and cropped native-warning and moved-sign-in screenshots. The candidate package, fresh move tools, build logs and sanitized result receipts remain in F75 scratch. Both task VMs are shut down; copied disks, guest key and F75 target folders are removed. F70's retained outputs are untouched.

## Not proven / recommended next

- Repeat with a fixture whose source includes the intended second-computer origin and whose passwordless probe user is explicitly held or listed for recovery. Obtain the all-account, wrong-address, certificate-match and signed-in second-desktop results on the exact package.
- Build and repeat the remaining qualification on a commit containing both JS-631 and JS-632; this candidate predates both. Imported digest restart behavior is not qualified here.
- Full prod-sized inventory, row/file digest comparison after destination writes, credential re-entry, imported jobs/schedules and baseline UI parity were not exercised by this small fixture. Source immutability and import reconciliation are separate observations.
- No full Run 5-style uninterrupted timed rehearsal, production downtime measurement, real-account/provider checks, phone, MacBook, off-box backup/restore, signing, physical-device/firewall proof or complete static/live gate rerun.
- The unsent-chat warning is visibly rendered; exact accessibility lookup remains a failed assertion. Preserving a real person's browser draft was not tested.

The next action is a corrected-fixture rerun on the selected final source, followed by the remaining independent qualification rows. Do not select this partial candidate for production from this report alone.
