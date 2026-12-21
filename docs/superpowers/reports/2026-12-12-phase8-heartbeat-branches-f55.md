# F55: heartbeat sources, mutes and allowance branches

JS-612, 2026-12-12. Closes only **Heartbeat all sources, mutes and allowance
branches** in the [F43 ledger](2026-12-12-phase8-row7-ledger-f43.md), following
[F27a](2026-12-12-phase8-part8-more-jobs-f27-part-a.md). Row 7 stays **Partly**.
This is synthetic Linux/host evidence, not permission to move production.

## Result and comparison with the old app

Compared the Rust beat in `rust-spike/host-jobs/src/heartbeat.rs` and reader in
`source_read.rs` with `packages/chat/src/heartbeat/{beat-job,collect,filter,precheck,allowance,store}.ts`
and `packages/shared/src/heartbeat-source-api.ts`. **No missing Rust branch was
found in the source, mute or allowance decisions below; no runtime code changed.**
The new durable test is `rust-spike/host-jobs/tests/heartbeat_branches.rs`.
These are the beat's host decisions; this does not claim every internal query
branch of each module's read tool was requalified.

### Source inventory and controls

Both implementations use these five sources, in this order, and request
`horizonHours: 24, limit: 20` as the owner. Disabled sources are omitted from
collection. Each new `source_*` host test checks no call when omitted, then the
exact tool, actor, input and returned item when included. Each mapping has its
own removal control: replacing that mapping with a missing tool fails that
source's test. The installed off/on pair additionally exercises saved source
selection through the real worker.

| Source   | Rust and old-app tool          | Own failing control |
| -------- | ------------------------------ | ------------------- |
| Calendar | `calendar.heartbeatWindow`     | `source-calendar`   |
| Tasks    | `tasks.heartbeatWindow`        | `source-tasks`      |
| Memory   | `commitments.heartbeatOpen`    | `source-memory`     |
| Sports   | `sports.heartbeatNextFixtures` | `source-sports`     |
| News     | `news.heartbeatHeadlines`      | `source-news`       |

Both readers classify a refused/failed tool or malformed reply as unavailable,
not evidence. The host matrix tries failure, malformed revision and malformed
item for **each** source. Independent `unavailable`, `malformed-revision` and
`malformed-item` controls fail assertions. `source-inventory` detects changing
the canonical five-source order.

Both beats then use the same checkpoint predicates:

| Decision                                  | Opposite input                   | Own failing control                       |
| ----------------------------------------- | -------------------------------- | ----------------------------------------- |
| No checkpoint: evaluate                   | Same revision, no boundary: skip | `checkpoint-absent`                       |
| Different revision: evaluate              | Same revision: skip              | `checkpoint-revision`                     |
| Saved boundary at or before now: evaluate | One second ahead: skip           | `checkpoint-boundary`, including equality |

### Mute and settled-finding inventory

Rust and the old app have the same rules. They filter before generation and
reload mutes after generation, so a mute saved during the model call can still
prevent publication. The installed paused-model case exercises this second read.

| Predicate                                       | Passing and opposite inputs                                                    | Own failing control                                   |
| ----------------------------------------------- | ------------------------------------------------------------------------------ | ----------------------------------------------------- |
| Item mute matches source **and** entity         | Same entity/different source; same source/different entity remain eligible     | `item-source`, `item-entity`                          |
| Topic is present                                | Null does not mute                                                             | `topic-null`                                          |
| Topic is nonblank after checking whitespace     | Empty and whitespace-only topics do not mute                                   | `topic-empty`, `topic-whitespace`                     |
| Lowercase title contains lowercase topic        | Mixed-case substring matches across all five sources; unrelated topic does not | `topic-case`                                          |
| Nonblank matching text itself is not trimmed    | `rent` does not match `Pay RENT`; ` rent` does                                 | `topic-trimming`                                      |
| Candidate filter applies the mute               | Removing the mute keeps the candidate                                          | `mute-filter`                                         |
| Settled key includes source, entity and episode | Changing each component independently makes a new candidate                    | `settled-source`, `settled-entity`, `settled-episode` |
| Candidate filter drops settled keys             | An unsettled candidate remains eligible                                        | `settled-filter`                                      |

Both database loaders select `published`, `resolved` and `suppressed` findings;
`selected` is not settled. Each of those three states has an installed quiet
case and its own `selected` control that publishes the same eligible task.

### Allowance inventory

Both implementations serialize reservations with the same owner advisory lock,
read charges from local today minus two days onward, and apply these identical
predicates. The tests below exercise the decisions; they do not claim a new
concurrent-transaction or cross-account guard-removal proof.

| Predicate                                         | Passing and opposite inputs                                                                        | Own failing control                                           |
| ------------------------------------------------- | -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| Count the owner's local date, separately from UTC | UTC and local dates differ by either one day; UTC charges do not become local charges              | `local-day`                                                   |
| Local count must be below six                     | Zero returns attempt one; five returns six; six and seven are refused                              | `daily-cap`, `attempt-number`                                 |
| UTC-adjacent count must be below twelve           | Eleven adjacent charges and zero local charges allow; twelve refuse independently of the local cap | `utc-cap`                                                     |
| UTC window includes yesterday, today and tomorrow | Both adjacent days count; dates two days away do not                                               | `utc-window-inner`, `utc-window-outer`, `utc-window-absolute` |

An empty/muted/settled candidate set skips generation without charging. A held
allowance skips generation and publication. A real model attempt consumes one
charge even if a newly saved mute subsequently prevents publication. The
installed occurrence IDs, model-request deltas and charge counts establish each
of these crossings.

## Fresh installed Linux proof

Copied both F14 disks with `cp --reflink=auto --sparse=always` and copied its
guest key into F55 scratch. Both `qemu-img compare` checks exited **0 before
boot**. Booted only the copied server, with its configured management MAC,
5 GiB memory and restricted user networking. The client copy was never booted.
The clock was synchronized after boot; initial and final TCP/DNS probes all
failed. The 12 GiB host reserve guard stayed active. No compilation ran inside
the guest; `PHASE7_DOCKER_OFFLINE=1` was set for the installed fixture.

Used the retained installed 7.0.0 package and a task-owned loopback synthetic
model peer. Created a unique due task through the real Tasks API, saved source
settings through the real settings API, and created/deleted item and topic mutes
through the real mute API. Queued metadata-only host jobs with fresh occurrence
IDs. Fixture SQL reset checkpoints/findings/charges and quieted schedules in this
disposable database; no production, dev database or real provider was used.
The live source crossing is Tasks; the other four mappings have host controls.

| Installed case                                | Outcome                      | Model calls / own occurrence charges |
| --------------------------------------------- | ---------------------------- | -----------------------------------: |
| Tasks disabled / enabled                      | `quiet` / `message`          |                            0/0 → 1/1 |
| Item mute saved / removed                     | `quiet` / `message`          |                            0/0 → 1/1 |
| Topic mute saved / removed                    | `quiet` / `message`          |                            0/0 → 1/1 |
| Topic mute added while model paused / removed | `quiet` / `message`          |                            1/1 → 1/1 |
| Published finding / selected control          | `quiet` / `message`          |                            0/0 → 1/1 |
| Resolved finding / selected control           | `quiet` / `message`          |                            0/0 → 1/1 |
| Suppressed finding / selected control         | `quiet` / `message`          |                            0/0 → 1/1 |
| Six local-day charges / one slot restored     | `held_allowance` / `message` |                            0/0 → 1/1 |
| Twelve UTC-window charges / one slot restored | `held_allowance` / `message` |                            0/0 → 1/1 |

For the independent UTC limit, saved owner timezone UTC and planted six charges
on each adjacent date, with zero on local today. Thus the local-day cap cannot
explain that refusal. Removed one adjacent charge for its available-slot control.

**All 18 jobs completed.** Each message contains the exact API-created task and
one item; silent cases have no message and zero items. Every occurrence has an
empty unavailable-source list. Each case's identical saved-effect query also
fails after a real saved body/outcome alteration, then passes after exact
restoration: **18 wrong-result failures and 18 restored passes**. Those are
checker controls, not modified installed-handler binaries. The source/mute/
allowance input pairs above separately demonstrate actual worker decisions.

Installed server SHA-256:
`c4d5eb3f517fe2d9945b31e4db9f6ea379be837b9cd40ee93d7afd97a2b2dc64`.
This is identification of the reused fixture, not a final-installer build claim.

## Checks, evidence and cleanup

- `nice -n 10 cargo +1.95.0 test --locked --offline --manifest-path rust-spike/host-jobs/Cargo.toml -j 4 --lib --test heartbeat_branches -- --test-threads=1`:
  **94 existing unit tests and 21 new branch tests passed**, including a fresh
  pass after restoring all mutations. `CARGO_TARGET_DIR` was under F55 scratch;
  every compile waited for zero other cargo processes and at least 12 GiB free.
- **31 independent source-rule removals failed at runtime test assertions**.
  Compile failures and harness setup errors were excluded; every mutated runtime
  file was restored to its original bytes.
- `pnpm test:rust-phase8-rehearsal-unit`: **71 passed**.
- Only the new Rust test file was formatted, with the full 1.95.0 toolchain.
- F55 scratch retains `installed-results.json` (exact job/occurrence IDs,
  outcomes, calls, charges, wrong-result detection and installed identity),
  `mutation-results.json`, each `control-*.log`, `host-tests.log`,
  `rehearsal-unit.log`, copy checks, seal checks and cleanup receipts. The named
  Herdr proof artifact contains bounded real outputs from this run.
- The model peer and installed service were stopped, guest and host task ports
  released, the guest shut down, and disposable disk copies/key removed. The
  task target directory is removed after the review checks finish.

## Ledger effect and not proven

Only the heartbeat additional-proof row closes. Row 7 becomes **133 tracked,
100 closed, 3 not needed, 30 open**; the full ledger becomes **176 tracked,
111 closed, 3 not needed, 62 open**. Additional proof limits become **17 tracked,
7 closed, 10 open**. Runtime job totals remain **65/68**.

Not proven here: live module reads for Calendar/Memory/Sports/News; every module
reader's internal data-query branch; concurrent allowance/account guard removal;
push delivery; real models or data; Windows/Mac; final package equivalence; full
static/database gates; production readiness. Scheduled reads and rollback were
outside this task. Existing F27a/F31 and other ledger boundaries remain intact.
