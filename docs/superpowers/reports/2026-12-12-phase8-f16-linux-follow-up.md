# F16 Linux follow-up — 2026-12-12

PASS F13 recount: 118 unique rows per OS; ten same-product-commit debug connector rows accepted; failed debug rows remain failed.

| OS | F13 recounted pass/fail/incomplete | Latest evidenced pass/fail/incomplete | Fresh F16 connector rows pass/fail |
| --- | --- | --- | --- |
| Ubuntu | 113/3/2 | 114/2/2 | 9/0 |
| Fedora | 114/2/2 | 114/2/2 | 0/0 |

PASS F16 Ubuntu continuation accepted by coordinator: 25/25 planted messages saved through the shared continuation handler.

| Row | Ubuntu | Fedora |
| --- | --- | --- |
| `job:host:connectors.google-sync-continuation` | PASS F16 debug, 25/25 | PASS F13 debug, carried forward |
| `job:news:news-refresh` | FAIL F13 release; F16 not run | FAIL F13 release; F16 not run |
| `job:news:news-revalidate` | FAIL F13 release; F16 not run | FAIL F13 release; F16 not run |

PASS Ubuntu saved-ID comparison: jobs 1–6 sampled after completion; jobs 7–8 from final readback; history position 4823 throughout sampled chunks.

| Completed job | Trigger | Phase | Cursor | Begun | Planted IDs saved |
| --- | --- | --- | ---: | --- | ---: |
| 1 | schedule | calendar | 0 | false | 0 |
| 2 | manual | calendar | 0 | false | 0 |
| 3 | schedule | calendar | 0 | true | 0 |
| 4 | schedule | email-day | 0 | true | 10 |
| 5 | schedule | email-day | 10 | true | 20 |
| 6 | schedule | email-day | 20 | true | 25 |
| 7 | schedule | email | 0 | true | 25 |
| 8 | schedule | email | 10 | true | 25 |

PASS scheduled chain: 10/20/25 saved; manual start was busy; original checker passed.

FAIL NOT PROVEN: F13's partial-save cause; original guest databases and per-job ID/cursor receipts were not retained.

FAIL NOT PROVEN: isolated manual continuation; completed Gmail history checkpoint. The fixture stops after the checker sees all 25 messages; the collected final account status is partial/email-message-error.

FAIL NOT DONE: four F16 release News checks. Two memory saves interrupted the broader diagnostic replay; guests remain off for the priority real-data run. Interrupted replay supplies no new row verdicts.

PASS public HTTPS fixture host `httpbingo.org`: 207 synthetic RSS bytes returned byte-for-byte; current publication date; no local redirect or extra trust root.

PASS harness regression: old source helper fails 1/1 new public-URL check; updated helper passes 5/5 tests; missing-story and unhealthy-source controls return fail.

PASS host parity suite: 284/284; read-only Claude checkpoint review: 0 blocker, 0 major, 2 minor.

PASS product-source comparison: 0 changed files under `modules/connectors`, `modules/news`, and `rust-spike/module-host/src/public_web.rs` from product commit `f118be523be5ce38449b75a6f1b476f8dfdba25c`.

| SHA-256 object | Digest |
| --- | --- |
| Reused release server (F13) | `c4d5eb3f517fe2d9945b31e4db9f6ea379be837b9cd40ee93d7afd97a2b2dc64` |
| Running Ubuntu debug server (F16) | `4e57a1651e7cb4c0209c99c5ed292c06e2e79a22976ad1f73fa17e454a310e22` |
| Ubuntu F13 recount | `56b60ee7a31bc98b0d81d0b66176b44f56f0b51aa7fbf1d6e1f05215616446df` |
| Fedora F13 recount | `e71912e4751f0fb4688e243bac32fc526e67793cf8c3a0332714fd1dd408b8e3` |
| F16 Ubuntu connector receipt | `4c1b1a55223c3fcbacc9e7e05cc584c7010a14384fdc445af2e5d95b6b31c33d` |
| F16 Ubuntu ID/cursor trace | `0bdda4a2dd6a1189e35cf5c47a645ceb7a493cf82ce7212bd132e8c86eba20cb` |
| F16 Ubuntu final metadata | `32f06dbeb61872272bea7f7b8c8c8e24637a25e70874f8bbc9373feb453ad90f` |
| Sorted planted-ID set, 10 saved | `6c65e8a19c12575ce3f2ddbdd3bfc99ce920946a5db84a4b13cdd746afed81e1` |
| Sorted planted-ID set, 20 saved | `8a6578cbeeb34a92885f994a5936483514eaebeac3efb01aef3a3bfb9f756595` |
| Sorted planted-ID set, 25 saved | `96a4e361724f76e9186878ab5ebde3eef5e2d7311d2ef0b84e98cfa7a0622e5d` |
| Public synthetic RSS response | `f4352129d03671351e59b31fa82743c8caeadcd7a72614113a02d54be470b960` |
