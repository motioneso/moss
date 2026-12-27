# F34: both News jobs on the moved instance with a same-commit debug server

JS-593, 2026-12-12. **Both assigned News job kinds are proven**, each with a completed run, its saved effect, its own failing wrong-result control and a local feed receipt. This closes the two News gaps in [F32](2026-12-12-phase8-part8-news-calendar-f32.md); runbook row 7 remains **Partly**, and this report does not authorize a production move.

## Same-commit build and ruling

| Item                             | Recorded value                                                     |
| -------------------------------- | ------------------------------------------------------------------ |
| Installed release source commit  | `f118be523be5ce38449b75a6f1b476f8dfdba25c`                         |
| Debug server source commit       | `f118be523be5ce38449b75a6f1b476f8dfdba25c`                         |
| F13/F14 release package SHA-256  | `b356f2b2e33ad64ab76bdd4c640b519206f1de5a72a24fb69676553bbd2f907b` |
| Installed release server SHA-256 | `c4d5eb3f517fe2d9945b31e4db9f6ea379be837b9cd40ee93d7afd97a2b2dc64` |
| Debug server SHA-256             | `0294634921ff80338ccc6c188e50b3b0527fb8784b125f1fcde4c355e5f2bbef` |

The F13 build record names that source commit. F34 independently hashed both retained release packages and the guest's installed release server; they match the F31 provenance. The debug server was built from a fresh archive of that exact commit, with F13's compiled bundle and `fixture-web`, before adding the scratch diagnostic example. Only the server executable was replaced on the disposable moved F14 installation; its installed launcher, modules and data were retained. This is debug evidence for that release commit, not a fresh release-package qualification or proof of current main.

Ben's December 12 ruling permits same-commit debug Linux connector and push evidence, and [F31](2026-12-12-phase8-part8-mail-bank-push-f31.md) applies it to the bank stand-in. **F34 treats the News feed stand-in the same way:** these two News proofs count from the same-commit debug server, while the installed release build still refuses the local fixture certificate. No product code, certificate-verification rule or app-map declaration was changed.

## Host-first trust comparison

Before any VM boot, a scratch example linked against that exact commit's module host compared its production trust construction with the fixture-enabled `PublicWeb::default()`. Both dialed the same local TLS feed. The production construction retained bundled roots and no extra trust; only its resolver was supplied so it could reach the host peer without changing OS networking. It returned `ok: false, reason: network`, and the peer recorded `TLSV1_ALERT_UNKNOWN_CA`. The fixture-enabled default used its existing one-site address and certificate settings, read the feed with HTTP 200 and matched the story marker. The peer independently recorded the robots and RSS requests. `SSL_CERT_FILE` was set for both paths and did not make the production construction trust the certificate.

This is a host diagnostic of the real client code, not a full release-server API run on the host. The actual installed release and debug binaries were then compared through the same source-preview API on the guest: release returned HTTP 200 with `status: rejected, reason: unreachable` and only a TLS failure receipt; debug returned HTTP 200 with `status: ok` and an RSS HTTP 200 receipt. Both guest attempts used the same feed peer and certificate.

Two early host attempts stopped at an incorrect diagnostic assertion before reaching the debug read. The exact archived commit propagates TLS failure as `network`; current main's handling differs, and News translates the failure to `unreachable`. The recorded passing check uses the archived behavior. The scratch peer uses a certificate marked as a server leaf. These setup attempts are excluded from proof. The debug server build met the zero-other-cargo and memory prechecks, used Rust 1.95.0, `nice -n 10 cargo ... -j 4`, locked offline dependencies and a scratch target, and passed in 3m14s. One early two-second diagnostic-example build inadvertently continued after its shell precheck failed; subsequent example builds used a process-renamed wrapper that waits for zero cargo and at least 12 GB available.

## Moved-instance job evidence

The source was previewed and saved through the authenticated app API: `POST /api/m/news/sources` returned HTTP 201. A remembered synthetic publisher-policy approval was planted, as in the existing parity driver; no model-based publisher approval is claimed. No source row, article snapshot, healthy result or completed job was planted as a successful output.

| Kind                   | Completed run                          | Saved effect                                                                                                                                         | Own wrong-result control                                                                                                                                              | Own-window feed receipts                                        |
| ---------------------- | -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| `news:news-refresh`    | `dca5c171-8104-43fd-80ae-002a7ae525a9` | Saving the source queued the job; its unique story was stored in the owner's compilation snapshot and returned by the overview API.                  | Delete that owner's snapshot after accepting the result; the identical query and judge on the same completed run change from pass to fail.                            | 1 RSS GET, HTTP 200, matching the refresh marker.               |
| `news:news-revalidate` | `d5c64a1e-75d2-43d6-bc03-9a2d0f411e97` | Mark the saved source temporarily unavailable, then trigger the app's revalidation route; the job reads the feed and restores the source to healthy. | Change that same source back to temporarily unavailable after accepting the result; the identical query and judge on the same completed run change from pass to fail. | 1 RSS GET, HTTP 200, matching its separate revalidation marker. |

Preview traffic is outside the refresh window: confirmation consumes the saved preview, then queues refresh. Earlier work was settled and the News schedules were removed before the revalidation window; no overview read was made in that window. Each receipt records its observation time, request path, response marker, status and response SHA-256. The predicates identify the owner and unique story or exact source ID; completed history alone never counts. The refresh control left zero matching snapshots; the revalidation control left zero healthy matches. These are saved-result checker controls, not modified-worker tests.

## Isolation, checks and cleanup

F31 and F32 runners were copied into `<F34_SCRATCH>/copied`, without editing their originals. F34 adapters reused their moved-instance authentication, synthetic SQL and copied parity code, plus the committed rehearsal `effect_pair` helper. Scripts, build logs, binary hashes, JSON results, peer observations and the retained debug binary remain in the task's scratch folder, outside commits. Reproduction requires that folder, the retained F14 synthetic base and key, and F13's build records and compiled bundle; the report and committed helpers alone are not a standalone reproduction kit. From `~/Jarv1s`, the task's `build.sh`, `build_host.py`, `boot.py`, `vm_run.py` and `stop.py` record the build, host check, staging, job and cleanup commands; recreating the removed guest requires the normal coordinator clearance.

One task-owned 5 GB guest used a full reflink-capable sparse copy of F14's disk and a copied guest key, after coordinator clearance. The boot helper checked at most two other VMs and at least 17 GB available immediately before boot; a 12 GB guard remained active. The guest clock was synchronized, the app port was claimed before peer startup, and preloaded images with `PHASE7_DOCKER_OFFLINE=1` were used. The guest compiled nothing. No production instance, live development database or other task's scratch pair was used.

Boot and final real-internet probes both reported `reached: false`, with all four TCP/DNS attempts false. The final probe ran after both job proofs and local feed routing setup.

Checks from this work:

- `pnpm test:rust-phase8-rehearsal-unit`: **58 passed**.
- Exact-commit fixture-enabled server and scratch host diagnostic example: built successfully with Rust 1.95.0.
- Host client trust comparison and guest release/debug preview comparison: expected refusal followed by feed read and local receipts.
- Both moved News jobs: saved-result pass, own wrong-result fail and own RSS receipt.
- No Rust tests, JavaScript or TypeScript were added or changed.

The feed peer and installed service were stopped, the guest was shut down, and its disk, copied guest key, target folder and claimed host/guest ports were removed or released. The proof artifact contains the real command results and cleanup record.

## Not proven

- Neither assigned kind remains unproven; no further Ben decision is needed for these two debug stand-in proofs.
- Release-mode success against this local certificate, real public publishers and model-based publisher approval were not proven.
- The source and overview were exercised through authenticated app APIs; browser interaction was not tested.
- Other row 7 gaps, including installed-client crossings and reconciliation after real outbound work, remain open.
