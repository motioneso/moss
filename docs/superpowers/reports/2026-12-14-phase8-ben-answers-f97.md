# F97: Ben's phase 8 answers and the real public keys

JS-664, 2026-12-14. Records the answers Ben gave on 2026-12-14 at 20:53 and wires the two real
public signing keys from the [F93](2026-12-14-phase8-key-command-f93.md) key command into release
builds. This report claims no new runtime proof. It does not approve moving production.

## Ben's answers

| Question                              | Answer                                                                        | Effect                                                 |
| ------------------------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------ |
| E1 to E9                              | Earlier rulings stand.                                                        | None.                                                  |
| D1 signing                            | Ship unsigned (no Apple or Windows code signing) for the move.                | Runbook row 13 closes.                                 |
| D2 Wellness mobile and browser push   | Out of scope for the move.                                                    | Ledger row closes as not needed.                       |
| D3 five lost-history items            | Accepted as unrecoverable.                                                    | Five ledger rows close as not needed.                  |
| D4 physical Windows PC                | Virtual machine results are enough.                                           | Ledger row closes as not needed.                       |
| D5 real-data writes                   | Approved for Finance, Meals and Wellness. A separate task runs them.          | Three ledger rows stay open until that task runs.      |
| External agent interactive sign-in    | Waived for now.                                                               | Ledger row closes as not needed.                       |
| Production inventory                  | Ben confirms it is complete.                                                  | Runbook row 12 closes.                                 |
| Recovery words                        | Ben confirms they are saved.                                                  | Recorded; row 11 still needs a destination.            |
| Move window                           | Production can be down any time. The coordinator confirms the exact time.     | Runbook row 14 stays open until the time is confirmed. |
| Off-box backup destination            | Deferred ("don't worry for now").                                             | Runbook row 11 stays open.                             |
| Companion and push device             | Ben's phone, used during the move.                                    | Ledger rows stay open until run.                       |
| Real mail, push and feed services     | Test accounts approved.                                                       | Ledger row stays open until run.                       |
| Outside model for attachments         | Claude subscription (recommended). [F98][f98]                                 | Ledger row closed: the F98 run passed.                 |

## Ledger and runbook changes

Ledger: [F43](2026-12-12-phase8-row7-ledger-f43.md).

- Eight rows move from open to not needed: D2 Wellness push, the five D3 history rows, D4
  physical Windows, and external agent sign-in.
- Three Ben-prerequisite rows move from open to closed: update-feed key (row 9), inventory (row
  12) and signing (row 13).
- Totals: **178 tracked, 149 closed, 12 not needed, 17 open** (was 146 / 4 / 28). Row 7 alone:
  **134 tracked, 113 closed, 9 not needed, 12 open** (was 113 / 4 / 17). The summary table and the
  opening prose agree.
- Rows 6, 11 and 14 stay open with their new next step. D5, companion and push, real services and
  the attachment model stay open.

Runbook: [readiness checklist](../plans/2026-12-11-rust-phase8-prod-runbook.md#readiness-checklist).

- Rows 9, 12 and 13 now read Met. Row 8 and the E5 ruling line now say the E5 key is met.
- Rows 11 and 14 stay Not met with the new wording. Rows 5 and 7 carry the F97 additions and the
  new totals.

## Public keys wired into release builds

| Key                  | Key ID               | Public key                                     | Where it is pinned                                                                  |
| -------------------- | -------------------- | ---------------------------------------------- | ----------------------------------------------------------------------------------- |
| App update feed      | `moss-app-2026`      | `1uBvRhQOhD0JULsL6WkeMvaF5TXiUl4TnL1lXsTPCEY=` | `RELEASE_SIGNING_KEY_ID` and `RELEASE_SIGNING_PUBLIC_KEY` in `app-update/src/lib.rs` |
| First-party registry | `moss-registry-2026` | `m7/GNptTPDpD5TBbC3AIKWruIb6R8o84JM7WvG11xbM=` | `RELEASE_REGISTRY_*` in `module-host/src/trust.rs`                                  |

Both are public values. No private key was generated, read or stored.

- **App update.** `Client::release` builds a verifier pinned to the real key. The update program
  (`update-switch`), the desktop app's update check and the background upgrade job now treat
  `update.json` without `keyId` and `publicKey` as "use the pinned release key". Supplying only one
  of the two is refused. Supplying both still works, which keeps test and CI feeds on their own keys.
- **Module registry.** `TrustedRegistry::bundled_release`, `open_release` and
  `Catalog::fetch_release` pin the real root, first-party and index keys. The bundled-release
  default in the publisher build script and the desktop app's first-party key fallback now use the
  real key instead of an empty one. A real release build still takes its first-party key from
  the key that signed the bundle, and an administrator still supplies a registry's root key. The
  pinned key is a default and a publication check (below), not a gate every install passes through.
- **Key IDs.** A key ID is a label chosen when the key command runs, not a value derived from the
  public key. The command's defaults are `moss-app-2026` and `moss-registry-2026`, and the pinned
  IDs match those defaults. The secret values cannot be read, so this task could not compare them to
  the four stored ID secrets. If Ben passed a different ID to the command, a release client rejects
  the feed because the signing key name differs. The first configured-key release run settles this:
  the published feed's `signingKey` must read `moss-app-2026` and the registry index's must read
  `moss-registry-2026`.
- **Release workflows.** Both workflows already read the four secrets by name and echo no value.
  Each now has one added step before publication. It compares the public key and key ID of what
  was just signed with the pinned constants, and fails on a mismatch without printing a secret.
  A wrong stored secret therefore stops the release instead of shipping a feed no client accepts.
  The steps are not run in this task.
- **Installs that ran with an explicit key.** A test or virtual machine install that already saved
  the old key's fingerprint refuses updates once its `update.json` drops to feed-only
  ("App update trust changed"). Production installs start on the pinned key, so this does not
  touch them.

## Tests

Run from `rust-spike`, one crate at a time, with the target folder under the shared work area.

- `app-update/tests/release_trust.rs`: the release client pins the exact key, ID and fingerprints,
  differs from the registry key, checks the key shape and rejects a feed signed by
  a throwaway test key under a test ID and under the real ID.
- `module-host/tests/release_trust.rs`: the release registry pins the exact ID, key and
  fingerprint. A registry, catalog fetch, and bundled package signed by a throwaway key are all
  rejected, and a failed fetch leaves the seen-registry record unchanged.
- `update-switch` unit tests: a plan without a key uses the pinned values; a plan with one half is
  refused; a plan with both uses the supplied key.
- `host-jobs` and `shell/connect` unit tests: the same rules for `update.json`.

## Not proven

- The four stored key ID secrets equal the pinned IDs. No secret value was read.
- A real configured-key release run produces a feed the pinned client accepts, and the two new workflow checks pass. No such run was made. No test signs with the real private key.
- The registry's real install path routes through the pinned key. Only the fallback defaults and the publication check do.
- D5 real-data writes, companion and push on Ben's phone, and real mail, push and feed services have
  not run. A separate task runs them.
- The off-box backup and the exact move window remain open. The attachment model closed in [F98][f98].

[f98]: 2026-12-14-phase8-external-model-attachments-f98.md
