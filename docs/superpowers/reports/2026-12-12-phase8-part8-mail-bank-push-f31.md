# F31: mail, bank and push jobs on the moved instance

JS-589, 2026-12-12. **All nine assigned kinds are proven**, each with a completed job, its saved effect, its own failing wrong-result control and a local test peer receipt. This closes these gaps from [F27 part A](2026-12-12-phase8-part8-more-jobs-f27-part-a.md) and [F27 part B](2026-12-12-phase8-part8-moved-jobs-f27b.md); runbook row 7 remains partly met.

## Same-commit build

| Item                             | Recorded value                                                     |
| -------------------------------- | ------------------------------------------------------------------ |
| Installed release source commit  | `f118be523be5ce38449b75a6f1b476f8dfdba25c`                         |
| Debug server source commit       | `f118be523be5ce38449b75a6f1b476f8dfdba25c`                         |
| F13/F14 release package SHA-256  | `b356f2b2e33ad64ab76bdd4c640b519206f1de5a72a24fb69676553bbd2f907b` |
| Installed release server SHA-256 | `c4d5eb3f517fe2d9945b31e4db9f6ea379be837b9cd40ee93d7afd97a2b2dc64` |
| Debug server SHA-256             | `40a042b5950585abcee525d8dd4a327275d1d92f16f4cfcfd7c948df37292db1` |

The F14 package is byte-identical to the F13 package whose build record names that source commit; the server read from the guest also hashes identically to the server inside that package. The debug server was built from an archive of that exact commit, with the release's compiled bundle and `fixture-web`, before adding any scratch diagnostic examples, a copied `app/tests/f31_push.rs` test, a `test:f31-push` package script, or changing the mail peer. Only the installed server executable was replaced on the disposable moved F14 instance; the installed launcher, modules and data were retained. This is debug evidence for that release commit, not a new release-package test or a test of current main.

The build used Rust 1.95.0, `nice -n 10 cargo ... -j 4`, an isolated scratch `CARGO_TARGET_DIR`, and locked offline dependencies. There were zero other cargo processes and at least 12 GB available before compilation. Ben's December 12 ruling permits same-commit debug push and Linux connector evidence. **The bank/Plaid stand-in is treated the same way:** these two Finance proofs count from the debug server, not the release build that refuses its local stand-in setting.

## Push diagnosis on the host

F27 part B redirected push to a private-CA HTTPS peer and installed its CA into the guest's OS trust store. The sender builds its reqwest rustls client without adding that fixture CA. On the host, using the same-commit dependency configuration, that client refused a local TLS peer even with `SSL_CERT_FILE` pointing to its certificate; explicitly adding that certificate to the client reached the same peer with HTTP 201. This diagnoses an incompatible fixture trust setup, not a product bug requiring a runtime change. The first host control attempt used an unsuitable CA-as-leaf certificate; it was corrected before the recorded passing trust experiment.

A separate host check also rejected an envelope hard-coded to key ID `v1` when the active keyring had a different ID, then delivered with a matching ID. This is a demonstrated fixture sensitivity, not a claim that F27's historical handler failure was specifically a key-ID error. That attempt's precise inner handler error was not recovered. F31 uses one newly generated disposable fixture key and its matching default ID, plus the debug loopback push redirect; the real sender performs encryption and reaches the peer. No product code was changed. The existing host job gate also passed, including `push_jobs_send_receipts_and_the_controls_fail`.

## Moved-instance evidence

Every row below passed the real saved-result read, then failed the **same judge on the same completed run** after changing or deleting that result on the disposable database. Completed history alone never counted. IDs below identify the final accepted runs; earlier setup failures are excluded.

| Kind                              | Saved effect / control                                                  | Run ID                                 | Own-window peer receipts |
| --------------------------------- | ----------------------------------------------------------------------- | -------------------------------------- | ------------------------ |
| `connectors:email-refresh-imap`   | Fresh unique message subject in Email; delete that message              | `7bed085c-7788-4676-96f8-3d231420b4b6` | 2                        |
| `connectors:imap-sync`            | Fresh unique message subject in Email; delete that message              | `bcd91743-16c7-4dc0-9380-287ed2be287a` | 2                        |
| `finance:finance.connect-poll`    | Freshly stored stand-in transaction name; change its marker             | `216d7264-74ff-4224-8fca-13848c47f7d5` | 10                       |
| `finance:finance.sync-run`        | New stand-in transaction name; change its marker                        | `2397d198-2bbd-4a4f-889f-5f957f1139bb` | 6                        |
| `host:chat.deliver-reminder`      | Device delivery key for the reminder notice; replace the key            | `cc291cd5-b9a9-48d8-a58a-79a2fd494b0c` | 1                        |
| `host:chat.heartbeat-notify`      | Device delivery key for the heartbeat notice; replace the key           | `7187352f-b6b8-426d-bc6d-d64b4f750860` | 1                        |
| `host:chat.notify-reminder`       | Device delivery key for the delivered reminder message; replace the key | `b6cb03ee-adc0-4e5f-9fce-ff66f3a6b6a8` | 1                        |
| `host:notifications.push.deliver` | Device delivery key for the specific notice; replace the key            | `a17492b0-6f53-4959-bdac-bbd8759b4668` | 1                        |
| `host:notifications.push.summary` | Device delivery key for the summary window; replace the key             | `5e49d9b5-255c-4dc6-978c-1d864bdb3bcc` | 1                        |

Mail receipts are completed bidirectional TLS sessions at the local IMAP peer proxy, with byte counts and traffic digests, collected after planting each message and settling account setup. Bank counts exclude the web request that creates the link (11 raw receipts minus that one setup request leaves 10 for connect-poll); the raw record and filtering script are retained. Bank receipts record actual local stand-in HTTP requests, including transaction synchronization; setup responses are not substituted for saved Finance results. Existing matching Finance rows were removed before each proof, and the changed name was restored after the control so the following sync could use the connected bank. Each push row has exactly one HTTP 201 receipt at its own unique endpoint and a matching saved delivery key.

The copied mail stand-in had another fixture defect: IMAP APPEND assigned a fixed March internal date, ignoring the supplied current date, so December sync excluded the planted message. The same host repro failed against the original peer and passed against a scratch-only peer whose APPEND date uses the current clock; its 12 IMAP tests passed. This peer correction does not change the debug server or its source commit. An initial SMTP security spelling error in F31's settings was also corrected before the final runs. All earlier failed setup/result attempts remain excluded.

## Isolation, checks and reproduction

The F27A/F27B runners were copied without editing their originals, and the committed `rust-spike/cutover/rehearsal` result controls were reused. Task adapters, logs, result JSON, peer metadata and binaries remain in the JS-589 scratch folder named in the brief, outside commits. The proof artifact contains the final outputs. Reproduction needs that folder, the F14 synthetic base, the F13 package/build records and compiled bundle; the committed helper files alone are not a self-contained reproduction kit. From `~/Jarv1s`, the task's `build.sh`, `vm_run.py` and `guest.py` record the build, staging and individual-kind commands; recreating the removed disposable resources requires coordinator clearance.

Only one 5 GB guest was used, with coordinator-approved slots, at least 17 GB available before boot and a 12 GB guard. The first boot lacked networking because the copied disk expected its original NIC MAC; the task-owned guest was stopped and corrected. The successful boot resynchronized the clock and started the app before fixture peers claimed ports. The moved instance used preloaded images and `PHASE7_DOCKER_OFFLINE=1`. External TCP/DNS probes failed both at boot and after all nine proofs: `reached: false`, all four attempts false. No production instance or live development database was used.

Checks from this work:

- `pnpm test:rust-phase8-rehearsal-unit`: **58 passed**, before and after the guest run.
- `scripts/run-gate.sh` gate `test:rust-host-jobs`: **exit 0, 55 tests passed across 11 suites**, on task base `314fe00f282d4ba261ba34ae389afdea418084aa`, with a gate-owned database and isolated target. This complements, rather than replaces, the exact-release-commit sender probe.
- Scratch mail peer `cargo +1.95.0 test ... --test imap`: **12 passed**.
- Host sender/key-ID, TLS trust and mail-date reproductions: expected refusal/failure followed by local receipt/pass.
- `git diff --check`: passed. No JavaScript, TypeScript, product behavior or app-map declaration changed.

The guest and its peers were stopped; the task-owned disk, copied guest key and all three target folders were deleted, and the host port was released. Reusable scripts, logs and proof metadata remain in scratch.

## Not proven

- No assigned kind remains unproven; no further Ben decision is needed for these nine debug stand-in proofs.
- Real provider accounts, public push services, physical devices and release-mode local stand-ins were not exercised.
- F27's exact historical inner push error was not recovered; the host diagnosis proves the fixture trust incompatibility and separately checks key-ID sensitivity.
- Other F27 gaps, installed-app/draft/upload crossings, and reconciliation after real outbound work are not closed by F31; row 7 stays partly met.
