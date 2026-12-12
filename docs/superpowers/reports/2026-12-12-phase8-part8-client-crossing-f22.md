# Phase 8 part 8: unfinished client work across the move (F22)

Task JS-578, following [F20 priority 3](2026-12-12-phase8-part8-rehearsal-gaps-f20.md).
**In progress: no completed client-crossing pass yet. Runbook row 7 remains Partly.**

## Scope and setup

This is a synthetic rehearsal with generated accounts, not a production move or a real-data
copy. The server and client disks are independent copies of the F14 synthetic guests.
F14's second-computer and F20's VM drivers were copied into task-owned `js-f22/` scratch;
the originals were not edited. Existing published Docker images, installed Moss binaries,
Node, Playwright and Chromium were reused. No compile or new tool installation was needed.

The browser installs the published old web app using Chrome's PWA installation command,
sets its window mode to standalone and launches that installed identity. It types an unsent
chat draft through the actual composer and checks the old app's saved browser record. A
file selected through the old composer's real file input starts a throttled upload. A TLS
front streams its bytes to the real old server; it does not replace API replies.

The corrected fixture keeps that front's HTTPS origin unchanged and changes its upstream
from the old HTTP server to the moved HTTPS server. The importer retains its normal
exported native port and checks the live Docker fence. The front and native listener use
different synthetic hosts, as the network policy requires. Browser certificate exceptions
are limited to this disposable fixture; certificate trust distribution is not being proven.

## First attempt and preparation corrections

The first attempt installed and launched the old app in standalone mode, typed and saved a
draft, and started the move after 1,392,640 bytes of a 2,097,152-byte upload had been
forwarded. The browser subsequently recorded `ERR_CONNECTION_RESET`. These observations
alone do not prove reconnection, draft survival or a usable upload retry.

The adapted driver had omitted F14's headless keyring preparation, reused a certificate
folder that the real certificate helper refuses to reuse, and inherited unconditional
source cleanup after an import error. The last behavior removed the live containers that
activation must check. These were fixture preparation/recovery errors, not evidence of a
product regression. The corrected driver uses a fresh private data directory for each
import UI, starts the guest keyring and permission fixture, and retains the fenced source
when import fails. Cleanup follows successful activation.

The host memory guard stopped both guests at the required 12 GB available-memory floor.
No completed crossing result came from that interrupted attempt. Further guest work waits
for explicit coordinator clearance.

## Host validation

- `pnpm test:rust-phase8-rehearsal-unit`: 18 tests pass.
- Task-owned driver checks: six tests pass. They reject a fresh profile, a stale shell,
  an absent visible draft, an upload already complete at the move, a missing retry and
  mismatched stored bytes; they also exercise preparation and source retention.
- Reintroducing certificate-directory reuse and unconditional source cleanup makes two
  preparation tests fail. The corrected implementation passes the same tests.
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
