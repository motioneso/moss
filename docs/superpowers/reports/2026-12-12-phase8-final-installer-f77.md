# F77: final-source Linux installer and corrected move fixture

JS-635, 2026-12-12. **Pass in sealed Linux fixture scope.** The installer ledger row can close;
row 7 stays Partly. This is not approval to move production or a full-gate qualification.

## Exact candidate and reusable inputs

- Selected local main: `b55775175152d6f710dbcb24ff1662336f03ea0a`, containing JS-631 and JS-632.
  All native binaries, updater and matching move tools were rebuilt from this source.
- Package: `moss-launcher_7.0.0_amd64.deb`, 53,783,990 bytes.
  SHA-256: `e926633fa2e2a01067cd938093ff3bc401fefed67aa6dac32e34f398c9c58d6f`.
  Both guests received this exact digest. All 2,068 staged payload files match the extracted
  package; all 2,068 installed server files match that package's seed and manifest digest.
- Reused F70/F75's 20 rebuilt module packages and F70's PostgreSQL 17.11. Every package version
  and every installed version matches the selected source, including `web` from `web-research`.
- Compared module and shared module-UI inputs against F70's recorded source
  `898348c9dd31b6c608e9e47cf3118aaef073ea5a`: 696 changed files, all Rust. Formatting both
  revisions with Rustfmt 1.95.0 makes every bundled runtime source identical. Four host-test files
  retain differences; these do not build into packages. The two changed SDK Rust files also
  normalize identically. This qualifies reuse of the built module outputs; source bytes are not
  identical across formatter commits.

## Corrected fixture and warning lookup

Fresh, byte-compared and image-checked copies of the F14 server/client disks were used; originals
were never booted. Cached Docker images ran offline inside the sealed server guest. Both guests'
clocks were synchronized, including after reboot, and outbound probes failed before and after.

The fixture adds the intended second-computer trusted origin **after its single port claim**,
before starting the source app and exporting. An initial double claim selected different ports
and was stopped before export; that failed fixture was removed. The synthetic passwordless RLS
probe is deactivated before export and explicitly recorded as held for recovery. The generated
password owner stays active. The unchanged all-account SQL finds 2 accounts: 1 password owner,
1 held probe and 0 stranded. Adding an active passwordless account to that same check reports
1 stranded, as required.

**The test driver was wrong; the app is unchanged.** WebKit exposes the warning's ARIA `note` as
an AT-SPI `comment`, with an empty accessible name and the whole sentence in its Text interface.
The old driver's Text-role whitelist omitted `comment`. The corrected scratch probe adds it and
keeps exact whole-sentence equality. On this exact final package, the original lookup fails, the
corrected lookup passes and a deliberately changed sentence fails. The visible warning was also
captured. This is a test correction, with no product or app-map change.

The first startup SQL probe raced database access readiness. It was resumed on the same activated
copy, using SQL only until the startup schedule was recorded. No moved HTTP sign-in or app-open
occurred before that observation. The repeatable fixture now waits through transient SQL startup
errors. Activation/import itself was not repeated or retried after acceptance.

## Checks on this package

| Check                                                                              | Result                                                                                                                          |
| ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Native app/server/database supervisor/updater and move-tool builds; Debian staging | Pass                                                                                                                            |
| Packaged warning: old exact lookup / corrected lookup / wrong exact sentence       | Fail as expected / pass / refused as expected                                                                                   |
| Export, persisted fence and one-writer checks                                      | Pass; old writers stopped with restart disabled                                                                                 |
| Damaged archive / changed approved reconciliation report                           | Both refused; restored inputs then pass                                                                                         |
| Import, reconciliation and activation                                              | Pass; 195 reconciled tables, 2 accounts, 1 carried file, 3 ended sessions                                                       |
| Independent source-column row and carried-file comparison                          | Pass: 194 source tables, 188 identical, 6 declared changes, 0 missing or unclassified differences; file matches                 |
| Real row mutation / carried-file byte mutation                                     | Both detected; transaction rolled back and file restored                                                                        |
| Every account carried or held / active passwordless account control                | Pass: 0 stranded / 1 stranded detected                                                                                          |
| Old carried session / old authenticated browser cookie / wrong password            | Session removed / HTTP 401 / HTTP 401                                                                                           |
| Old port takeover, HTTP redirect, HTTPS and replacement page worker                | Pass; retained port, HTTP 308, successful HTTPS sign-in, worker bytes match source                                              |
| Sharing enabled through authenticated settings and firewall                        | Pass; sharing true, firewall allowed                                                                                            |
| All 20 installed versions, optional installs and module reads                      | Pass: 20 source/version matches, 20 HTTP 200 reads, no optional-install errors                                                  |
| Task status, Finance and Meals result controls                                     | Each real result passes and altered result fails                                                                                |
| Second installed native desktop: wrong address, exact certificate code, sign-in    | Pass; captured refusal, matching code and loaded signed-in Today                                                                |
| Digest startup before moved sign-in/app-open                                       | Pass: enabled carried preference reconstructs one schedule, with no manually created source schedule                            |
| Digest after move and after computer restart                                       | Pass: same canonical daily 07:00 UTC schedule; scheduler creates a distinct job and installed worker completes it in each phase |
| Restart, automatic server return and source integrity                              | Pass; sign-in returns, old containers remain stopped, original volume hashes unchanged                                          |
| Local fixture chat and first backup                                                | Pass; real gateway/tool row and 2 receipts; backup create and verify pass                                                       |
| Required rehearsal unit suite                                                      | Pass: 78 tests                                                                                                                  |
| Linux package tests / first-party bundle contract                                  | Pass: 35 tests / 1 test                                                                                                         |

The independent comparison projects source columns, so new Rust columns are not mistaken for
lost data. Its six classified changes are ended/replaced auth sessions, module migration journal,
schema journal, two import-generated `moss.shared-install` notices, default heartbeat settings and
one completed degraded heartbeat with zero items. The latter three source tables were empty;
the probe additionally checks exact expected row counts, event kinds, owner status and heartbeat
state. It does not waive arbitrary differences in those tables. Import reconciliation and the
independent comparison have different table sets; 195 and 194 are not interchangeable counts.

Digest proof advances only the existing schedule's `next_at`; the scheduler enqueues each job.
The restart check requires the same UUIDv5 schedule and different job IDs. The real handler runs
without a mail connector and completes without delivery. **This proves scheduling and worker
continuity, not an email arriving.** No provider security restriction was disabled.

An extra second-desktop check after reboot initially failed to connect. Authenticated network
status reported `sharing=false`, `firewall=paused`; the server listened on loopback. The UFW rule
still carried Moss's marker, but `ufw show added` returned exit 1 for the ordinary user (root
required) and exit 0 as root. This matches the conservative startup path in
`rust-spike/network/src/firewall.rs`: an unreadable rule is not permission to expose the server.
Authenticated sharing settings restored `sharing=true`, `firewall=allowed`. Peer TCP then passed,
and the full native wrong-address/code/sign-in journey passed again after restart, this time
waiting until Today finished loading and rejecting its load-error state. **Unattended remote
sharing across reboot is not proven here.** The runbook now checks for paused sharing and resumes
it explicitly before returning to remote clients. No firewall read or account check was weakened.

## All 20 installed versions

| Module      | Source = bundled = installed |
| ----------- | ---------------------------- |
| backtrack   | 0.1.1                        |
| briefings   | 0.1.3                        |
| calendar    | 0.35.2                       |
| commitments | 0.1.2                        |
| connectors  | 0.7.4                        |
| email       | 0.5.3                        |
| finance     | 0.6.2                        |
| goals       | 0.1.5                        |
| meals       | 0.3.1                        |
| meetings    | 0.3.0                        |
| memory      | 0.1.2                        |
| news        | 0.1.3                        |
| notes       | 0.1.26                       |
| people      | 0.1.1                        |
| scratchpad  | 0.1.4                        |
| sports      | 0.1.1                        |
| tasks       | 0.1.10                       |
| weather     | 0.1.1                        |
| web         | 0.1.1                        |
| wellness    | 0.1.1                        |

## Evidence and cleanup

The F77 proof recipe contains actual command receipts, the exact-lookup before/after result,
negative controls and cropped native-window screenshots. Task scratch retains the Debian package,
source audit, build logs and sanitized results; generated accounts, raw private fixture data and
keys are not committed. Drivers are fixture-only and live outside `~/Jarv1s`.

Proof recipe: **`rust-phase-8-follow-up-f-ea4b`**, titled “Rust phase 8 follow-up F77: rebuild the Linux installer on final source and rerun the move checks with a corrected fixture · Proof”. Both task guests were stopped; their copied disks and guest key, task Cargo targets and port reservations were removed. The memory guard and task browser were stopped. The original F14/F70/F75 fixtures and build outputs were preserved.

## Not proven / recommended next

- No real accounts, real providers, mail delivery or production access were exercised.
- This is a small synthetic Linux move: no production-sized inventory or timing qualification,
  existing provider credential decryption (fixture count is zero), physical LAN/tailnet, phone,
  MacBook, independent off-box restore or real desktop-login keyring lifecycle.
- The package is unsigned. It does not qualify the separate full static/live gate row or every
  outbound handler. F77 changes only the complete-installer row and its counts.
- Recommended next: use this exact digest for the remaining separately tracked qualifications;
  obtain the runbook's human go decisions before any production window.
