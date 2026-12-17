# F16 Linux follow-up — 2026-12-12

PASS F13 recount: 118 unique rows per OS; ten same-product-commit debug connector rows accepted; failed debug rows remain failed.

| OS     | F13 recounted pass/fail/incomplete | Latest evidenced pass/fail/incomplete | Fresh F16 connector rows pass/fail | Fresh F16 News rows pass/fail |
| ------ | ---------------------------------- | ------------------------------------- | ---------------------------------- | ----------------------------- |
| Ubuntu | 113/3/2                            | 116/0/2                               | 9/0                                | 2/0                           |
| Fedora | 114/2/2                            | 116/0/2                               | 0/0                                | 2/0                           |

PASS carry-forward: 107 Ubuntu rows and 116 Fedora rows retained from F13; 2/2 incomplete rows retained per OS.

PASS F16 Ubuntu continuation accepted by coordinator: 25/25 planted messages saved through the shared continuation handler.

| Row                                            | Ubuntu                | Fedora                          |
| ---------------------------------------------- | --------------------- | ------------------------------- |
| `job:host:connectors.google-sync-continuation` | PASS F16 debug, 25/25 | PASS F13 debug, carried forward |
| `job:news:news-refresh`                        | PASS F16 release      | PASS F16 release                |
| `job:news:news-revalidate`                     | PASS F16 release      | PASS F16 release                |

PASS Ubuntu saved-ID comparison: jobs 1–6 sampled after completion; jobs 7–8 from final readback; history position 4823 throughout sampled chunks.

| Completed job | Trigger  | Phase     | Cursor | Begun | Planted IDs saved |
| ------------- | -------- | --------- | -----: | ----- | ----------------: |
| 1             | schedule | calendar  |      0 | false |                 0 |
| 2             | manual   | calendar  |      0 | false |                 0 |
| 3             | schedule | calendar  |      0 | true  |                 0 |
| 4             | schedule | email-day |      0 | true  |                10 |
| 5             | schedule | email-day |     10 | true  |                20 |
| 6             | schedule | email-day |     20 | true  |                25 |
| 7             | schedule | email     |      0 | true  |                25 |
| 8             | schedule | email     |     10 | true  |                25 |

PASS scheduled chain: 10/20/25 saved; manual start was busy; original checker passed.

FAIL NOT PROVEN: F13's partial-save cause; original guest databases and per-job ID/cursor receipts were not retained.

FAIL NOT PROVEN: isolated manual continuation; completed Gmail history checkpoint. The fixture stops after the checker sees all 25 messages; the collected final account status is partial/email-message-error.

PASS F16 release News: 4/4 selected rows; 4/4 isolation checks; 4/4 old local-feed previews rejected as unreachable; 0 product guard changes.

FAIL initial Ubuntu release refresh: 0/1 fixture story; feed publication UTC 09:34:32; later saved refresh success UTC 08:55:14.386; compiler future tolerance 900 seconds.

PASS Ubuntu reboot retry: host UTC 09:45:37.632769; guest UTC 09:45:37.782231; 1/1 fixture story.

PASS shutdown: 0 F16 guests running; 0 new row verdicts from the memory-interrupted broader diagnostic replay.

PASS public HTTPS fixture host `httpbingo.org`: 207 synthetic RSS bytes returned byte-for-byte; dated synthetic RSS for all four release rows; 0 local redirects or extra trust roots.

PASS harness regression: old source helper fails 1/1 new public-URL check; updated helper passes 5/5 tests; missing-story and unhealthy-source controls return fail.

PASS host parity suite: 284/284; read-only Claude checkpoint review: 0 blocker, 0 major, 2 minor.

PASS product-source comparison: 0 changed files under `modules/connectors`, `modules/news`, and `rust-spike/module-host/src/public_web.rs` from product commit `f118be523be5ce38449b75a6f1b476f8dfdba25c`.

| SHA-256 object                                              | Digest                                                             |
| ----------------------------------------------------------- | ------------------------------------------------------------------ |
| Running release server, all four F16 News rows (F13 binary) | `c4d5eb3f517fe2d9945b31e4db9f6ea379be837b9cd40ee93d7afd97a2b2dc64` |
| Running Ubuntu debug server (F16)                           | `4e57a1651e7cb4c0209c99c5ed292c06e2e79a22976ad1f73fa17e454a310e22` |
| Ubuntu F13 recount                                          | `56b60ee7a31bc98b0d81d0b66176b44f56f0b51aa7fbf1d6e1f05215616446df` |
| Fedora F13 recount                                          | `e71912e4751f0fb4688e243bac32fc526e67793cf8c3a0332714fd1dd408b8e3` |
| F16 Ubuntu connector receipt                                | `4c1b1a55223c3fcbacc9e7e05cc584c7010a14384fdc445af2e5d95b6b31c33d` |
| F16 Ubuntu ID/cursor trace                                  | `0bdda4a2dd6a1189e35cf5c47a645ceb7a493cf82ce7212bd132e8c86eba20cb` |
| F16 Ubuntu final metadata                                   | `32f06dbeb61872272bea7f7b8c8c8e24637a25e70874f8bbc9373feb453ad90f` |
| Sorted planted-ID set, 10 saved                             | `6c65e8a19c12575ce3f2ddbdd3bfc99ce920946a5db84a4b13cdd746afed81e1` |
| Sorted planted-ID set, 20 saved                             | `8a6578cbeeb34a92885f994a5936483514eaebeac3efb01aef3a3bfb9f756595` |
| Sorted planted-ID set, 25 saved                             | `96a4e361724f76e9186878ab5ebde3eef5e2d7311d2ef0b84e98cfa7a0622e5d` |
| Public synthetic RSS response                               | `f4352129d03671351e59b31fa82743c8caeadcd7a72614113a02d54be470b960` |
| F16 Ubuntu news-refresh receipt                             | `9683a186d263dcdb25eeaffe1301506834d56627f9be3ddb1e6689f0dedd919e` |
| F16 Ubuntu news-refresh feed configuration                  | `5f5eb53d21c743b4a29cda08bba7d7a43b150908d3587ed888893bb87bb7487b` |
| F16 Ubuntu news-revalidate receipt                          | `8dbf1a2e16b34bfd3ee7b1e42eb24427ac154b6856636d027abbb851a31ddb26` |
| F16 Ubuntu news-revalidate feed configuration               | `afa8a3011a655a7e41ff1ec074b832ab2075c58f79aabe092f96236127237335` |
| F16 Fedora news-refresh receipt                             | `07023cd393f89493be4db1530090c9e55b750ff4f74cc29ed0e852208b72ff16` |
| F16 Fedora news-refresh feed configuration                  | `c6a67fdbf5cd408c079f45aefffcfa111a0112a478133a4d435cb0b3a45564d5` |
| F16 Fedora news-revalidate receipt                          | `b70bf4ebfa650ac5dcfe6fe14dc2ee64f13fbe6a310140f1453f1d7d54de916e` |
| F16 Fedora news-revalidate feed configuration               | `885b9acd71f0cb728b6b3041f16cadc0ed4caf242193ddefe5f7570abd64e2c1` |
| Initial Ubuntu refresh failure receipt                      | `ec327497b200fc1288c7d727c685571251ebe21c36524cb14e4e14006db54ccf` |
| Ubuntu refresh clock metadata                               | `3e0297017094ce016901754ba0818c2082c1d21fec9e6dc76b4d5e319e16e116` |
