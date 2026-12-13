# F70: final-source Linux installer rehearsal

JS-628, 2026-12-12. **In progress; the final-installer ledger row remains open.**
This report records this task's own work. Earlier swapped-package rehearsals do
not qualify the candidate below. No production instance, private production copy,
live development database, real account or provider service is used.

## Selected source and build

- Source: local `main` commit `898348c9dd31b6c608e9e47cf3118aaef073ea5a`.
- Selected format: unsigned Linux x86-64 Debian package, version `7.0.0`.
- Build: the project's `build-native-bundle.py`, `build_first_party.py`, shell
  `build.sh`, `stage-install.py` and Linux `build.py`; fresh bundled PostgreSQL
  uses `build-pg-bundle.py`. All outputs and cargo targets stay in task scratch.
- Package digest: pending completion; no candidate is qualified yet.
- Both Wasm targets are required: `wasm32-wasip2` for guests and
  `wasm32-unknown-unknown` for screens. An existing build-only Rust 1.95.0 home
  supplies both; no tool was installed. Native cargo uses nice 10 and four jobs.
- A coordinator exception permits at most one other cargo process while at least
  12 GiB is available. The earlier zero-cargo wait was replaced by this clearance.

## Bundled module versions

The source versions below are inputs, not installed-version proof. Fresh package
and installed versions will be recorded only after those checks actually run.

| Module        | Source   | Fresh package | Installed |
| ------------- | -------- | ------------- | --------- |
| `backtrack`   | `0.1.1`  | Pending       | Pending   |
| `briefings`   | `0.1.3`  | Pending       | Pending   |
| `calendar`    | `0.35.2` | Pending       | Pending   |
| `commitments` | `0.1.2`  | Pending       | Pending   |
| `connectors`  | `0.7.4`  | Pending       | Pending   |
| `email`       | `0.5.3`  | Pending       | Pending   |
| `finance`     | `0.6.2`  | Pending       | Pending   |
| `goals`       | `0.1.5`  | Pending       | Pending   |
| `meals`       | `0.3.1`  | Pending       | Pending   |
| `meetings`    | `0.3.0`  | Pending       | Pending   |
| `memory`      | `0.1.2`  | Pending       | Pending   |
| `news`        | `0.1.3`  | Pending       | Pending   |
| `notes`       | `0.1.26` | Pending       | Pending   |
| `people`      | `0.1.1`  | Pending       | Pending   |
| `scratchpad`  | `0.1.4`  | Pending       | Pending   |
| `sports`      | `0.1.1`  | Pending       | Pending   |
| `tasks`       | `0.1.10` | Pending       | Pending   |
| `weather`     | `0.1.1`  | Pending       | Pending   |
| `web`         | `0.1.1`  | Pending       | Pending   |
| `wellness`    | `0.1.1`  | Pending       | Pending   |

## Checks from this work

| Check                                                            | Result         | Scope                                              |
| ---------------------------------------------------------------- | -------------- | -------------------------------------------------- |
| `pnpm test:rust-phase8-rehearsal-unit`                           | Pass: 78 tests | Current rehearsal host tests; no live database     |
| `python3 rust-spike/shell/linux-packages/test_packages.py`       | Pass: 35 tests | Package construction contracts                     |
| `python3 rust-spike/shell/tools/test_first_party_bundle.py`      | Pass: 1 test   | First-party bundle construction contract           |
| Both copied disks: `qemu-img check` and `qemu-img compare -q`    | Pass           | Completed before boot; originals never booted      |
| Copied server outbound seal                                      | Pass           | All external connection and DNS probes false       |
| Final package build, digest and payload inventory                | Pending        | No reused installer counts as this check           |
| Fresh fixture export, source fencing and unchanged-source digest | Pending        | Cached Docker images only; offline fixture mode    |
| Import check, move, reconciliation and activation                | Pending        | Fresh selected package required                    |
| Damaged archive and changed report refusal controls              | Pending        | Must refuse before acceptance                      |
| Account/password coverage and old-session rejection              | Pending        | Generated fixture accounts only                    |
| First readiness, Finance, all 20 installed versions and reads    | Pending        | Packaged module/runtime paths                      |
| Address takeover, HTTP redirect and replacement worker           | Pending        | Private fixture link only                          |
| Second Linux desktop connection and certificate check            | Pending        | Fresh copied client                                |
| Reboot, native automatic restart and old writers stopped         | Pending        | Headless test keyring login is a fixture limit     |
| Local model chat with recorded tool and saved row                | Pending        | No real model/provider service                     |
| Backup creation and restore verification                         | Pending        | App verification restores into a throwaway cluster |

## Fixture boundary and evidence

Two synthetic F14 disk copies were made with reflink/sparse copy, checked against
the originals before boot, and retain their configured management MACs. Scratch
is traversable by the guest runner. The copied server's old user program/data
folders were removed. The new package will replace the package-manager record in
this provisioned copy; this is not a bare operating-system install. Cached fixture
Docker images were confirmed without contacting a provider. The server was stopped
while the fresh build proceeds.

The proof recipe records real command output and will be updated with completed
checks and visible screenshots. Task-specific orchestration, private generated
fixture credentials and raw logs remain outside the public repository. Public
reports contain no machine addresses, hostnames, keys or personal data.

## Not proven

- The final package, its digest and its equivalence to all rebuilt source inputs
  are not yet established.
- None of the pending runtime checks above is a pass.
- Real-data migration, production readiness, real provider sign-ins, physical
  phone/MacBook/companion crossing and an independent off-box production backup.
- A signed release or a real desktop login/keyring lifecycle.
- Every legacy job/scenario on this one package; prior reports retain their own
  narrower builds, controls and owner dispositions.
