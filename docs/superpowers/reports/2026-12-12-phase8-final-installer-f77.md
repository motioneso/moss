# F77: final-source Linux installer and corrected move fixture

JS-635, 2026-12-12. **Qualification in progress. The installer ledger row remains open.**
This report replaces neither the production readiness check nor the separate full-gate row.

## Source and reusable inputs

- Selected local main: `b55775175152d6f710dbcb24ff1662336f03ea0a`, containing JS-631 and JS-632.
- All native binaries and matching move tools are being rebuilt from this source into F77 scratch.
  Debian SHA-256: pending build completion.
- Reuse F70/F75's 20 rebuilt module packages and F70's PostgreSQL 17.11. All 20 package versions
  match the selected source manifests, including `web` from the `web-research` folder.
- Compared module and shared module-UI inputs against F70's recorded source
  `898348c9dd31b6c608e9e47cf3118aaef073ea5a`: 696 changed files, all Rust. Formatting both
  revisions with Rustfmt 1.95.0 makes every bundled runtime source identical. Four host-test files
  retain differences; these do not build into packages. This qualifies reuse of the module
  outputs; it does not claim byte-identical source inputs across the formatter commits.

## Fixture and accessibility correction

The source fixture now exports the intended second-computer origin before fencing. Its synthetic
passwordless RLS probe is explicitly deactivated before export and recorded as held for recovery.
The generated password owner stays active. The all-account SQL remains unchanged; its deliberate
extra active passwordless account must still fail.

The **test driver was wrong; the app is unchanged**. On the installed F75 package, the warning's
ARIA `note` is exposed by WebKit as an AT-SPI `comment` with an empty accessible name and the exact
sentence in its Text interface. The driver's role whitelist included `note` but omitted `comment`,
so it never read that interface. The F77 probe adds `comment` to that whitelist and keeps exact
whole-sentence equality. Its final-package check must reproduce the old failure, pass after the
probe correction and refuse a deliberately changed sentence. No substring-only assertion is used.

Fixture drivers, private data and raw receipts stay in task scratch, outside this public repository.

## Checks

| Check | Result |
| --- | --- |
| Required rehearsal unit suite | Pass: 78 tests |
| All 20 bundled versions against source | Pass |
| Native build, stage and Debian package | Pending |
| Exact warning lookup before/after and negative text control | Pending on final package; old failure reproduced on F75 |
| Export, fence, import, reconciliation and activation | Pending |
| Every account carried or held, plus stranded-account control | Pending |
| Old session and wrong-password refusals | Pending |
| All 20 installed versions and module reads | Pending |
| Wrong address, certificate match and signed-in second desktop | Pending |
| Digest schedule and worker after move and restart | Pending |
| Original source integrity after move and restart | Pending |
| Local fixture chat and first backup verification | Pending |

## Not proven / recommended next

- Pending checks above remain unqualified until their recorded result replaces Pending.
- No production, real accounts or real providers are authorized or exercised.
- Full production-sized inventory, independent off-box restore, phone, MacBook, physical network,
  desktop-login keyring lifecycle, signing and the complete static/live gate inventory are separate
  qualifications. This report does not close those rows.
