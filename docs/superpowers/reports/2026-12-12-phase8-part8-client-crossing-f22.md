# Phase 8 part 8: unfinished client work across the move (F22)

Task JS-578, following [F20 priority 3](2026-12-12-phase8-part8-rehearsal-gaps-f20.md).
**Partial: no completed client-crossing pass. Runbook row 7 remains Partly.**

## Scope and setup

This is a synthetic rehearsal with generated accounts, not a production move or a real-data
copy. The server and client disks are independent copies of the F14 synthetic guests.
F14's second-computer and F20's VM drivers were copied into task-owned `js-f22/` scratch;
the originals were not edited. Existing published Docker images, installed Moss binaries,
Node, Playwright and Chromium were reused. No compile or new tool installation was needed.

The driver is designed to install the published old web app using Chrome's PWA installation command,
sets its window mode to standalone and launches that installed identity. It types an unsent
chat draft through the actual composer and checks the old app's saved browser record. A
file selected through the old composer's real file input starts a throttled upload. A TLS
front streams its bytes to the real old server; it does not replace API replies.

Only old-app installation and launch completed in the final attempt after preparation fixes.
The following describes the intended crossing setup, not a completed final-run observation.
The corrected fixture keeps that front's HTTPS origin unchanged and changes its upstream
from the old HTTP server to the moved HTTPS server. The importer retains its normal
exported native port and checks the live Docker fence. The front and native listener use
different synthetic hosts, as the network policy requires. Browser certificate exceptions
are limited to this disposable fixture; certificate trust distribution is not being proven.

## First attempt and preparation corrections

Session observations from the first attempt recorded an installed standalone old app, a
typed and saved draft, and `ERR_CONNECTION_RESET` after starting the move. Those earlier
browser observations were not retained in the final-run JSON and are not counted as
reproducible proof. The retained byte marker records 1,392,640 of 2,097,152 bytes forwarded
at the move trigger. None of this proves reconnection, draft survival or a usable retry.

The adapted driver had omitted F14's headless keyring preparation, reused a certificate
folder that the real certificate helper refuses to reuse, and inherited unconditional
source cleanup after an import error. The last behavior removed the live containers that
activation must check. These were fixture preparation/recovery errors, not evidence of a
product regression. The corrected driver uses a fresh private data directory for each
import UI, starts the guest keyring and permission fixture, and retains the fenced source
when import fails. Cleanup follows successful activation.

The host memory guard stopped both guests at the required 12 GB available-memory floor.
No completed crossing result came from that interrupted attempt. Subsequent attempts were
coordinator-authorized, with at most two task-owned guests and a 12 GB memory guard.

## Final bounded attempts

A later attempt failed before installation because a persisted front port collided with the
old source after reboot. After host testing that correction, the coordinator allowed two
more clean attempts, with instructions to stop if both failed. The first refused cleanup
safely because Docker quiet mode returned container IDs instead of project labels. The
second passed that corrected preparation: the old source and TLS front held different
ports, old sign-in returned 200, Chrome reported no installability errors, its worker was
activated, and PWA install and launch both completed.

That last attempt then stopped with `page.evaluate: Execution context was destroyed, most
likely because of a navigation`. The journey did not reach its saved-draft checkpoint or
trigger the move. This is a driver failure, not a measured app-crossing failure. The two
permitted attempts were exhausted; no further VM attempt was made. Earlier screenshots or
observations are not counted as evidence of completion of this last run.

The current Rust composer also declares its attachment action disabled with “Attachments
arrive with the chat port” (`rust-spike/shell/ui/src/chat.rs`). This source inspection is a
reason a successful attachment retry needs explicit investigation; it is not a measured
post-move retry result. No product fix was made under this rehearsal task.

Both guests were shut down and task-owned disk copies removed after evidence collection.
No build was run. The report closes none of the three F20 priority-3 crossing gaps.

## Host validation

- `pnpm test:rust-phase8-rehearsal-unit`: 18 tests pass.
- Task-owned driver checks: ten tests pass. They reject a fresh profile, a stale shell,
  an absent visible draft, an upload already complete at the move, a missing retry and
  mismatched stored bytes; they also exercise preparation and source retention.
- Reintroducing certificate-directory reuse and unconditional source cleanup makes two
  preparation tests fail. The corrected implementation passes the same tests.
- Two additional failing controls reintroduce a persisted port without reclaiming it and
  Docker quiet mode overriding project-label output. The meaningful reboot assertion fails with the saved-port shortcut; the Docker
  project-label test refuses quiet-mode output. The older port-control suite also contains
  an unrelated missing-file error, which is not counted as proof. The corrected helpers pass. Guest reboot clears temporary port reservations, so the front now claims
  its port afresh before the old stack claims another.
- The active browser drivers pass the repository's ESLint configuration.

Scripts, raw results and screenshots stay in task scratch, as the brief requires. They are
not committed as a reusable repository gate. No application behavior or app-map declaration
has changed.

## Not proven

- The old installed app reconnecting to Rust with its worker replaced.
- The typed draft appearing in the moved composer's UI at the identical origin.
- An interrupted upload resuming, or failing visibly with a successful retry and matching bytes.
- A typed plain-HTTP draft crossing: the old plain-HTTP shell did not reach an editable
  composer in this attempt. [Run 1](2026-12-10-phase8-part8-rehearsal-run1.md) records the
  scheme-change loss; F22 has not repeated that complete draft-loss observation.
- Companion/push crossing, other platforms, real data or approval to move production.
