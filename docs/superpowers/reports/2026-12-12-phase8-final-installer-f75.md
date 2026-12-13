# F75: final Linux installer and move checks (in progress)

JS-633, 2026-12-12. The final-package qualification row remains open. This report will record the completed build and every move check, including failures and checks not reached.

## Source and retained inputs

- Selected local main: `6ed0e2c742fbad800525c84f03e2cf509d767ffb`.
- Current `origin/main` is behind local main. Neither JS-631 nor JS-632 is merged into the selected source yet; both will be checked again before the candidate is selected.
- F70’s 20 module packages and pinned PostgreSQL 17.11 bundle are retained build inputs. A source diff against F70’s `898348c9d` shows only a supervisor test handshake change; product inputs are unchanged. All 20 retained package manifests were re-audited against current source.
- The native shell, updater and move tools build in F75-owned scratch, using the project pipeline, Rust 1.95.0, `nice -n 10` and four cargo jobs. No older native binary is substituted.
- Installer digest: pending; no complete package is claimed in this progress commit.

## Checks recorded so far

| Check                               | Result       | Boundary                                                                           |
| ----------------------------------- | ------------ | ---------------------------------------------------------------------------------- |
| Rehearsal unit tests                | Pass: 78     | Host tests, no live database                                                       |
| Linux packaging contracts           | Pass: 35     | Construction contracts                                                             |
| First-party bundle contract         | Pass: 1      | Construction contract                                                              |
| Compiled first-start UI             | Pass: 1      | Compiled assets with controlled HTTP responses; no real server                     |
| Both copied disks                   | Pass         | Sparse/reflink copies checked and compared with originals before boot              |
| Server fixture preparation          | Pass         | Synthetic account, cached images and failed outbound probes; server then shut down |
| Complete Debian package and SHA-256 | Not done yet | Native build running                                                               |
| Install and required move checks    | Not run yet  | Awaiting complete package and fresh tools                                          |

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

- Complete installer, SHA-256, installed payload identity and installed module versions.
- Fixture export and fence, archive/report refusal controls, reconciliation, activation, carried-account checks, source integrity, address takeover, second desktop connection and reboot.
- F69 warning visibly rendered by the packaged native app, local model/tool chat and backup verification.
- Production, real accounts/providers, physical devices, off-box backup, signing and full final gates.

No production service, its data or the live development database was used. Scratch paths and generated fixture credentials remain outside the repository.
