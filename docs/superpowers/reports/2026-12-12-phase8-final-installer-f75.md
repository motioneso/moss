# F75: final Linux installer and move checks (in progress)

JS-633, 2026-12-12. The final-package qualification row remains open. This report will record the completed build and every move check, including failures and checks not reached.

## Source and retained inputs

- Selected local main: `6ed0e2c742fbad800525c84f03e2cf509d767ffb`.
- Current `origin/main` is behind local main. JS-632 merged into local main as `f67e8bc27` while this build ran; JS-631 is still unmerged. The selected source excludes both fixes. Both will be checked again when the pipeline completes.
- F70’s 20 module packages and pinned PostgreSQL 17.11 bundle are retained build inputs. A source diff against F70’s `898348c9d` shows only a supervisor test handshake change; product inputs are unchanged. All 20 retained package manifests were re-audited against current source.
- The native shell, updater and move tools build in F75-owned scratch, using the project pipeline, Rust 1.95.0, `nice -n 10` and four cargo jobs. No older native binary is substituted.
- Unsigned Linux x86-64 Debian package: `moss-launcher_7.0.0_amd64.deb`, SHA-256 `af925a50d25a45af7c19b25333962c0f7a80b80a296f72a7b14c9b192f2d712f`.

## Checks recorded so far

| Check                               | Result      | Boundary                                                                           |
| ----------------------------------- | ----------- | ---------------------------------------------------------------------------------- |
| Rehearsal unit tests                | Pass: 78    | Host tests, no live database                                                       |
| Linux packaging contracts           | Pass: 35    | Construction contracts                                                             |
| First-party bundle contract         | Pass: 1     | Construction contract                                                              |
| Compiled first-start UI             | Pass: 1     | Compiled assets with controlled HTTP responses; no real server                     |
| Both copied disks                   | Pass        | Sparse/reflink copies checked and compared with originals before boot              |
| Server fixture preparation          | Pass        | Synthetic account, cached images and failed outbound probes; server then shut down |
| Complete Debian package and SHA-256 | Pass        | Shell, updater, stage-install and Linux package build completed                    |
| Install and required move checks    | Not run yet | Fresh tools building; package installed                                            |

## Module versions

| Module        | Source   | Package  | Installed |
| ------------- | -------- | -------- | --------- |
| `backtrack`   | `0.1.1`  | `0.1.1`  | Not run   |
| `briefings`   | `0.1.3`  | `0.1.3`  | Not run   |
| `calendar`    | `0.35.2` | `0.35.2` | Not run   |
| `commitments` | `0.1.2`  | `0.1.2`  | Not run   |
| `connectors`  | `0.7.4`  | `0.7.4`  | Not run   |
| `email`       | `0.5.3`  | `0.5.3`  | Not run   |
| `finance`     | `0.6.2`  | `0.6.2`  | Not run   |
| `goals`       | `0.1.5`  | `0.1.5`  | Not run   |
| `meals`       | `0.3.1`  | `0.3.1`  | Not run   |
| `meetings`    | `0.3.0`  | `0.3.0`  | Not run   |
| `memory`      | `0.1.2`  | `0.1.2`  | Not run   |
| `news`        | `0.1.3`  | `0.1.3`  | Not run   |
| `notes`       | `0.1.26` | `0.1.26` | Not run   |
| `people`      | `0.1.1`  | `0.1.1`  | Not run   |
| `scratchpad`  | `0.1.4`  | `0.1.4`  | Not run   |
| `sports`      | `0.1.1`  | `0.1.1`  | Not run   |
| `tasks`       | `0.1.10` | `0.1.10` | Not run   |
| `weather`     | `0.1.1`  | `0.1.1`  | Not run   |
| `web`         | `0.1.1`  | `0.1.1`  | Not run   |
| `wellness`    | `0.1.1`  | `0.1.1`  | Not run   |

## Not done / Not proven

- Installed module versions and required move checks; the complete package and SHA-256 now exist.
- Fixture export and fence, archive/report refusal controls, reconciliation, activation, carried-account checks, source integrity, address takeover, second desktop connection and reboot.
- Local model/tool chat and backup verification.
- Production, real accounts/providers, physical devices, off-box backup, signing and full final gates.

No production service, its data or the live development database was used. Scratch paths and generated fixture credentials remain outside the repository.

## Installed package and native warning

The package installed into the fresh synthetic server copy. All 2,068 manifest entries in its extracted payload match the staged build. The native desktop app was launched from `/usr/bin/moss` in the guest and its real Move from Docker screen visibly shows F69’s unsent-chat warning. The proof includes that screenshot. Both exact-text accessibility assertions failed despite the visible sentence; the screenshot proves rendering, not an accessibility assertion pass. No third assertion attempt was made. This is a fresh disk copy with cleared native user data and an existing package-manager record, not a bare operating-system installation.
