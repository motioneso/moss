# Phase 8 rehearsal copy (part 7)

An isolated copy of the Docker install, built from prod's stopped data, for the phase 8 rehearsal.
Prod is only read. Nothing here starts, stops, updates or writes prod's containers, volumes or files.

| File                       | Job                                                                                   |
| -------------------------- | ------------------------------------------------------------------------------------- |
| `capture.py`               | Read-only capture of prod into a private scratch folder, plus the reference inventory |
| `phase8_rehearsal_copy.py` | Builds the copy in an isolated VM and proves it against the reference                 |
| `inventory.py`             | One collector for both sides, and the comparison                                      |
| `guest_probe.py`           | The outbound probe, run inside a VM                                                   |
| `vm.py`                    | qemu helpers (`restrict=on` gives the isolated network)                               |
| `test_inventory.py`        | Comparison tests, one planted difference per check                                    |

## Capture

Prod's containers must be stopped (they were stopped on purpose before this part). The capture
mounts prod's volumes read-only in a helper container with no network, using the image prod's
database already runs. Each captured root gets a tar and a digest over file contents, types, owners
and modes. The one live folder (the external notes) is copied first and the copy is the snapshot;
drift since then is counted, not failed. Reference database counts come from a throwaway database
on a byte-identical copy of prod's data folder.

```
python3 -I rust-spike/cutover/rehearsal/capture.py --data DIR
```

`DIR` is private (mode 700): backups, prod's container environment as env files (never printed),
image exports and `reference.json`. None of it goes in the repo, a PR, logs or chat.

## Prove

```
python3 -I rust-spike/cutover/rehearsal/phase8_rehearsal_copy.py --vm-folder VMDIR --data DIR --model-port N --push-port N
```

1. A synthetic VM with a normal network: the probe reaches a public address.
2. The rehearsal VM (`restrict=on`, no way out): the probe reaches nothing, before and after prod data
   is loaded, with the stack created, with the database running and while the test peers answer.
3. Prod's exact image IDs load into the VM, the backup restores, restored roots match the reference.
4. The copy's inventory matches the reference on image ID, mounts, roles, row counts, job counts and
   per-root file counts, bytes and digests.
5. Controls on the real copy: a missing role fails, a populated vault replaced by an empty folder fails.
6. The model fixture and push peer (part 6h), reached over a tunnel, record receipts.

The app container is created, not started. Part 8 starts it on the isolated network. Output holds
counts and digests only. The VM disk keeps the restored stack for part 8.

## Not covered

- The backup is a cold copy of stopped volumes, not the live backup script, because prod is stopped.
- The model-cache, sockets and control folder are rebuilt empty, as the Docker exporter does.
- The second-computer VM is part 8.

# The move on the copy (part 8)

`phase8_rehearsal.py` runs the whole move on a fresh copy of the part 7 disk. Each stage resumes
from the disk the stage before it left, so a failure reruns one stage, not the run.

```
python3 -I rust-spike/cutover/rehearsal/phase8_rehearsal.py --scratch DIR --part7 CAPTURE --run N --app-port N --import-port N --stage STAGE
```

| Stage           | Job                                                                                      |
| --------------- | ---------------------------------------------------------------------------------------- |
| `source`        | Fresh copy, probe, old app started, real export, source digest at the fence              |
| `import`        | Install staged, import through the real screen, reconciliation, activation               |
| `import-checks` | Moved digests, every account, moved server start, sessions, phone browser, one read each |
| `controls`      | An unmatched digest and a stranded account must each fail                                |
| `after`         | Reboot, server back, chat with tools through the model fixture (`--model-port`)          |
| `rollback`      | Before-writes rollback on the activated copy                                             |
| `after-writes`  | After-writes rollback: retire refuses, branch frozen and verified, old app stays fenced  |

`phase8_rehearsal_guest.py` runs inside the VM. `phase8-rehearsal-import.mjs` drives the import
screen and `phase8-rehearsal-client.mjs` plays the phone-sized browser. Output is counts, digests,
pass/fail and timings. A gap with the old app prints `FINDING (key)` and is kept in the run's
results, so a stage never reads as a bare pass while one stands. Every step's time lands in
`runN/results.json`, marked by whether it counts as downtime.

Stand-ins, each logged and timed, until the build makes them unnecessary:

- `--no-rename` off: refused file names are renamed on the copy before export.
- `--no-aside` off: carried JSON files over 16 MiB are set aside before export.
- The https front origin the moved server refuses at start is dropped from its network settings.

## Targeted synthetic moved-instance checks (F20)

`guest_rehearsal_gaps.py` reuses the parity result judges on a moved synthetic instance. Ship
the sibling `parity/` directory with it. Run inside an isolated disposable guest, never on
production or a real-data copy:

```sh
python3 guest_rehearsal_gaps.py --instance INSTANCE --account GENERATED_ACCOUNT_JSON \
  --check tasks-deferred-status --out RESULT_JSON
```

Checks are `tasks-deferred-status`, `finance` and `meals`. Finance and Meals install from the
bundled catalog through the normal review/execute routes. Repeat each with `--negative`:
the job reads a different real task, and module checks withhold the write while retaining
the real read-back. Positive runs exit 0; these controls must exit 1. Output contains only
the check name, status and control flag. This does not establish every job kind or any
real-data write. Host checks: `pnpm test:rust-phase8-rehearsal-unit`.

The Docker fixture helper normally pulls its two published images. For a sealed rehearsal,
load the images into the disposable guest before sealing it, then set
`PHASE7_DOCKER_OFFLINE=1` when invoking the rollback/reconcile guest driver. It verifies that
both images are cached and refuses a missing image without trying the network. This option
does not provision images or weaken the guest's outbound isolation.

## Installed-client crossing (F24)

`client-install.mjs` installs the published old PWA. `client-crossing.mjs` launches that
installed identity, types a real draft and selects a real file, then waits for the move.
Run only in disposable synthetic guests with the existing Playwright/Chromium fixture.
Set `CROSSING_WORK` to a private directory containing `chrome/chrome`; installation reads
`{origin, account, browserArgs}` on stdin and saves it as private `config.json` for the journey.
Browser arguments supply the fixture's resolver and certificate settings. No trust-distribution
claim follows from a fixture certificate exception.

The server-side transport records a byte count strictly between zero and the file size before
the host triggers the real export/import. Signal `after-ready` only after activation and sharing.
The journey writes incremental `observations.json`, viewport screenshots and `client-finished`.
A missing final marker is a failed run; retained early observations are partial evidence only.
The transport and VM orchestration stay in the task's private scratch folder.

`client-navigation.mjs` waits for the installed window's expected origin and fully loaded
app document before evaluating it. The initial window can still be on `about:blank` when a
bare `DOMContentLoaded` wait resolves. Its dependency-free tests run in the named Python gate.

`client_crossing.py` preserves the preparation safeguards and judges actual results: a stale
shell or fresh profile fails app continuity, missing visible text fails the draft check, and an
upload needs a successful retry with matching stored bytes. A disabled attachment button or a
failed retry route remains a gap, even when the interrupted upload displayed an error. Plain
HTTP observations are recorded separately and do not establish draft continuity across schemes.

Host checks: `pnpm test:rust-phase8-rehearsal-unit` and repository ESLint on `client-*.mjs`.

The installation generates a profile nonce; the journey reads it back before and after the move.
It launches the installed identity again after the update and measures standalone mode. Browser
TLS exceptions come only from the fixture's pinned key argument, with `ignoreHTTPSErrors` disabled.
For a supported upload retry, the journey selects the full original file through the real input,
requires a visible attachment and writes `retry-uploaded.json`. The host verifies that attachment's
stored blob and supplies `{digest}` as `stored-upload.json`. Without that read-back, retry cannot pass.
The host also supplies `upload-bytes.json` before signalling `after-ready`.

Judge the final observations with `python3 client_crossing.py --observations observations.json`.
It exits 1 if any crossing or its live failing control is missing. Never use `client-finished`
alone as a passing verdict: it means observations completed, including measured product gaps.

F26 diagnosed F24's disappearing composer: the generated account had no configured chat
model. The old shell replaces its empty textarea with provider setup after its route recheck.
Installation now creates a synthetic provider/model through the real API when needed; no
chat turn is sent to that provider. Draft entry requires an available real chat route before
filling, so winning the no-model race cannot count as correct fixture preparation.

Worker digests bypass the worker's fetch cache. Worker replacement also requires a changed
activated version identifier from Chromium, so a new origin script alone cannot pass.
These reusable drivers are partial rehearsal tooling; a passing host gate proves no client
crossing. See the F26 report beside F24 for the live outcome and remaining gaps.

F28 records the failed attachment by its exact file name and visible failed chip state;
the tooltip sentence is not visible text. Its host browser regression is
`node --test rust-spike/cutover/rehearsal/client-attachments.test.mjs`, using the existing
project Playwright dependency and cached Chromium. Set `CLIENT_TEST_CHROMIUM` to an
existing executable when the default Playwright cache is unavailable; do not install
a browser for this check. The named Python unit gate remains browser-independent.

Return now requests an update through Chromium, waits at most 15 seconds for a changed
activated worker version, closes the old installed window and relaunches its installed
identity. It avoids navigating the window while the replacement worker navigates its
clients. The sign-in screen is a valid relaunch destination; authenticated Rust DOM is
measured after real sign-in. The host unit suite covers activation identity and status,
an unresponsive update request, and closing/relaunching before requiring authentication.
The F28 report separates the kept diagnostic pair from the one clean crossing.

## Moved job result controls (F25 part 2)

`moved_job_controls.py` exposes `export_check` and `recording_check`;
`moved_model_controls.py` exposes `model_check`. Supply the existing authenticated
client, parity SQL context, and a callback returning the local peer’s cumulative
receipt list. Ship the sibling `parity/` directory on the import path. The caller
owns isolated guest setup, module installation, model routing, speech pairing, and
server shutdown. No credentials or instance provisioning belong in these adapters.

Run each kind separately with `negative=False` and `negative=True`. A negative
must fail the real result judge after completed work; setup and worker failures
do not count. Model coverage requires `pairMemberProven`, and every negative
requires `controlDetected`. A raw `status` alone is insufficient. Peer history
resets are refused and old receipts are excluded. Recording import ignores the
parity import cache so every pair member uploads and runs fresh work. Export
cleanup redirects only the final read to another real export.

The optional `checks` mapping lets guest adapters provide other owned model rows;
they must use the parity result judge and the same saved-effect control contract.
Host checks: `pnpm test:rust-phase8-rehearsal-unit`. See the
[F25 part 2 report](../../../docs/superpowers/reports/2026-12-12-phase8-part8-moved-jobs-f25-part2.md)
for the bounded live coverage and remaining gaps.

The task-specific live runners are intentionally outside the repository: obtain
them from JS-582’s scratch folder named in its brief (`run_models.py`,
`run_models_extra.py`, `run_schedules.py`, `run_exports.py`, `run_local.py`,
`run_speech.py`, and their guest/setup adapters). The committed helpers are
reusable result controls, not a self-contained VM rehearsal runner; reproducing
this exact live run requires those scratch adapters and the synthetic base image.

## News browser fixture (F51)

Use a fresh disposable moved copy for the News catalog-install proof. Before adding
any test registry, pass the real `GET /api/modules/catalog-view` response to
`news_browser_fixture.require_news_offer`, then install News through the catalog.
Only then configure another module's synthetic registry. The F47 screen fixture
added the Wellness registry first: observing a registry permanently closes the
cached bundled-offer window, even after that registry is removed. Do not erase
installer history or change publisher trust to reopen it; start with a fresh copy.
News already ships `/news` and `/settings/news` as package screens. An uninstalled
module's placeholder route does not establish an unported screen.

Use the F34 local feed peer and its recorded same-commit debug-server allowance
for source/overview browser proof. Remembered synthetic publisher approval is a
stand-in; this does not prove the model's approval path or release-mode local TLS.
Remove the exact saved source, snapshot or story preference to check that each
browser result judge fails, and exercise a refused browser action too. Keep all
scripts, private fixture state and screenshots in the task's scratch folder.

## Finance, Meals and Wellness writes on the moved real-data copy (F96)

`f96_run_writes.py` runs after the `import-checks` stage left `live.qcow2`. It waits for 12 GiB of free
memory, boots a throwaway layer over the moved copy, runs the isolation probe, runs
`f96_real_writes_guest.py` inside the VM, probes again and deletes the layer. The guest writes through the
installed product's routes as the rehearsal test account, reads each write back, and runs a withheld-write
control per module. It prints counts, statuses and booleans only; error detail stays in the guest's
private log. Other owners' rows are digested before and after.

```
python3 -I f96_run_writes.py --scratch SCRATCH --part7 PART7 --run 1 --app-port PORT --import-port PORT
```

Wellness is not installed after the move. The driver makes the test account an instance admin by SQL on the
copy and installs Wellness through the product's install route. See
`docs/superpowers/reports/2026-12-14-phase8-real-data-writes-f96.md`.
