# F70: final-source Linux installer rehearsal (partial)

JS-628, 2026-12-12. **No final installer was produced or qualified. The assigned
ledger row stays open and its counts are unchanged.** This is the brief's permitted
one-session partial result. Twenty module packages and the PostgreSQL bundle were
rebuilt; the native installer build and required move checks remain Not done.

No production instance, private production copy, live development database, real
account or provider service was used. Earlier swapped-package rehearsals are not
credited as qualification of this candidate.

## Recorded source and build

- Selected source: local `main` commit
  `898348c9dd31b6c608e9e47cf3118aaef073ea5a`.
- Selected format: unsigned Linux x86-64 Debian package, version `7.0.0`.
- **Installer digest: unavailable; no `.deb` was produced.** Module package hashes
  are recorded separately in the proof; they are not an installer digest.
- The project's `rust-spike/shell/tools/build-native-bundle.py` invokes
  `rust-spike/module-publisher/tools/build_first_party.py`, then the publisher's
  `release --dry-run`. All 20 packages and the compiled offline bundle completed.
  This includes Calendar 0.35.2 from F65. No older installer or replacement server
  was substituted.
- `rust-spike/bundled-db/tools/build-pg-bundle.py` rebuilt pinned PostgreSQL 17.11,
  pgvector 0.8.7 and the dump guard from hash-checked source archives. Its manifest
  records seven executable digests. `postgres --version` returns 17.11.
- The shell's own `build.sh` started next, using the fresh compiled bundle. It did
  not finish, so `stage-install.py` and Linux `build.py` were never reached. The
  separate fresh move tools were not built either.
- All outputs and cargo targets were isolated under the task's scratch folder.
  Cargo used `nice -n 10` and four jobs. Both Wasm targets were supplied by an
  already retained Rust 1.95.0 build home; no tool was installed. The retained
  Bison needed explicit `M4` and `BISON_PKGDATADIR`; a small grammar smoke check
  passed before the PostgreSQL build was retried successfully.
- The coordinator allowed compilation beside at most one other cargo process
  with at least 12 GiB available. Repeated checks found two other cargo runs while the
  next native/UI compile remained queued. This task did not exceed that
  clearance. Its queued compile was cancelled for this partial finish.
- Documentation was committed during the build. A diff against the recorded main
  commit confirmed no product or packaging input changed.

Retained evidence uses `<F70_SCRATCH>` for the task's assigned scratch folder.
Fresh module outputs are under `bundle/packages`, the compiled bundle under
`bundle/release`, the database bundle under `pg`, and the per-module manifest and
SHA-256 audit in `package-versions.json`. These remain outside the repository.

## Rebuilt module versions

Every rebuilt `.mosspkg` was decompressed and its `moss.module.json` compared with
source: all 20 match. This is package proof, not installed-version proof.

| Module        | Source   | Rebuilt package | Installed |
| ------------- | -------- | --------------- | --------- |
| `backtrack`   | `0.1.1`  | `0.1.1`         | Not run   |
| `briefings`   | `0.1.3`  | `0.1.3`         | Not run   |
| `calendar`    | `0.35.2` | `0.35.2`        | Not run   |
| `commitments` | `0.1.2`  | `0.1.2`         | Not run   |
| `connectors`  | `0.7.4`  | `0.7.4`         | Not run   |
| `email`       | `0.5.3`  | `0.5.3`         | Not run   |
| `finance`     | `0.6.2`  | `0.6.2`         | Not run   |
| `goals`       | `0.1.5`  | `0.1.5`         | Not run   |
| `meals`       | `0.3.1`  | `0.3.1`         | Not run   |
| `meetings`    | `0.3.0`  | `0.3.0`         | Not run   |
| `memory`      | `0.1.2`  | `0.1.2`         | Not run   |
| `news`        | `0.1.3`  | `0.1.3`         | Not run   |
| `notes`       | `0.1.26` | `0.1.26`        | Not run   |
| `people`      | `0.1.1`  | `0.1.1`         | Not run   |
| `scratchpad`  | `0.1.4`  | `0.1.4`         | Not run   |
| `sports`      | `0.1.1`  | `0.1.1`         | Not run   |
| `tasks`       | `0.1.10` | `0.1.10`        | Not run   |
| `weather`     | `0.1.1`  | `0.1.1`         | Not run   |
| `web`         | `0.1.1`  | `0.1.1`         | Not run   |
| `wellness`    | `0.1.1`  | `0.1.1`         | Not run   |

## Checks and required move checks

| Check                                                           | Result                    | Evidence or limit                                                                                     |
| --------------------------------------------------------------- | ------------------------- | ----------------------------------------------------------------------------------------------------- |
| `pnpm test:rust-phase8-rehearsal-unit`                          | Pass: 78 tests            | Current rehearsal host tests; no live database                                                        |
| `python3 rust-spike/shell/linux-packages/test_packages.py`      | Pass: 35 tests            | Package construction contracts, not an actual final package                                           |
| `python3 rust-spike/shell/tools/test_first_party_bundle.py`     | Pass: 1 test              | Bundle construction contract                                                                          |
| Rebuild all 20 first-party packages and compiled offline bundle | Pass                      | Project publisher completed; all package versions match source                                        |
| Fresh database bundle build                                     | Pass                      | Pinned sources; PostgreSQL 17.11 executable ran                                                       |
| Copy and verify both synthetic disks before boot                | Pass                      | Reflink/sparse copy; both `qemu-img check` and `qemu-img compare -q` passed                           |
| Copied server seal and fixture preparation                      | Pass                      | All outbound probes false; cached Docker images confirmed; clock command had no retained receipt      |
| Complete Debian package, digest and payload inventory           | Not done                  | Native shell build did not finish; no package exists                                                  |
| Install final package on the fresh VM copy                      | Not run                   | Requires the complete package                                                                         |
| Fixture export, writer fence and unchanged-source digest        | Not run                   | Prepared runner was not executed                                                                      |
| Import check, move, row/file reconciliation and activation      | Not run                   | No fresh-package move occurred                                                                        |
| Damaged archive and changed report refusal controls             | Not run                   | No product refusal is claimed                                                                         |
| Account/password coverage, old-cookie replay and fresh sign-in  | Not run                   | No carried account was checked on this build                                                          |
| First readiness, Finance, all 20 installed versions and reads   | Not run                   | The table above proves package versions only                                                          |
| Address takeover, HTTP redirect and replacement worker          | Not run                   | No server page is qualified here                                                                      |
| Second Linux desktop connection and certificate check           | Not run                   | Copied client was not booted                                                                          |
| Reboot, native automatic restart and old writers stopped        | Not run                   | No final-package instance exists                                                                      |
| Local model chat, recorded tool and saved row                   | Not run                   | No provider or model service used                                                                     |
| Backup creation and scratch restore verification                | Not run                   | Source inspection shows app verification restores a throwaway cluster; no run here                    |
| Compiled first-start UI test                                    | Not run with final assets | Two initial launches failed setup: dependencies, then required port/web inputs; no UI behavior result |

No project script was changed, and no JavaScript or TypeScript was added. The
required rehearsal tests and existing packaging contracts are the local checks;
there is no claim of a full Rust gate or an installer runtime pass.

## Fixture boundary, cleanup and proof

Both synthetic F14 disks were copied with `cp --reflink=auto --sparse=always`,
checked against the originals before boot, and retained their configured management
MACs. Originals were never booted. Scratch was traversable by the guest runner.
Only the server copy was booted. Its clock-sync command was run, but no separate
receipt was retained; external TCP/DNS probes all failed, and its old native user
program/data folders were removed. A future
package install into this provisioned copy would replace its existing package-manager
record; it would not be a bare operating-system install. No new fixture stack or
move was started. Preloaded images were checked without pulling images.

The server was shut down before the build wait and the client was never started.
Task-owned build/check queues and the memory guard were stopped, task ports were
released, and copied disks, the guest key, extraction scratch and cargo target
folders were removed. Rebuilt packages, database bundle, scripts and logs remain
in task scratch as evidence; no generated fixture credential is published.

The single proof recipe `rust-phase-8-follow-up-f-59d1` contains real test output,
the module manifest/digest audit, the successful database build output and the
uncompleted native build boundary. Proof files are outside commits. There is no
visible app change or browser-page success to show.

## Not done / Not proven

- A complete installer and its SHA-256 digest, installed payload equivalence and
  installed versions for all bundled modules.
- Every Not run move check above, including F69's draft warning in the final
  packaged app. The warning is present in the selected source, but was not shown
  from a rebuilt native app here.
- Production readiness, real-data migration, real provider sign-ins, physical
  phone/MacBook/companion crossing and an independent off-box production backup.
- A signed release, a real desktop login/keyring lifecycle, and every legacy
  job/scenario on one final package.

Recommended next: finish the native build from the recorded source using this
fresh bundle, construct and hash the complete Debian package with the project
scripts, then run every listed move check on new verified synthetic disk copies.
Do not substitute the old F14 installer or count this report as that rehearsal.
