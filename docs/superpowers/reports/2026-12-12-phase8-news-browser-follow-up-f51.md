# F51: News catalog and browser screens on the moved app

JS-608, 2026-12-12. Closes the **News source/overview browser interaction**
row left open by [F47](2026-12-12-phase8-browser-follow-up-f47.md).
Runbook row 7 stays **Partly**. This is no approval to move production.

## Diagnosis and fixture fix

The News screen is already ported. `modules/news/moss.module.json` maps `/news`
to `ui/index.html` and `/settings/news` to `ui/settings.html`; the existing package
contains the overview, source preview/confirmation, and story-preference controls
and their styles. Its navigation, settings and feature declarations already
cover these screens. No product code, app-map declaration or signature rule changed. The passing
News run used the release’s existing publisher trust.

F47's screen fixture added and refreshed the synthetic Wellness registry **before**
trying to install News. `Installer::bundled_install_open` checks the persistent
installer catalog's observed registries, not just the currently configured
`registry.json`. After the first registry observation, bundled optional offers
are deliberately closed, including after registry removal. The uninstalled News
routes then fall through to the shell placeholder. This was fixture ordering,
not missing News screens or a missing release package.

This work reproduced that sequence on a disposable F14 copy: News 0.1.3 was
available initially, disappeared after the signed test registry was observed,
and stayed absent after the registry and temporary publisher pin were removed.
That guest was shut down. A second checked copy of the same base offered News
again without changing installer history or publisher trust.

The committed `news_browser_fixture.require_news_offer` preflight refuses an
unreadable catalog, a missing News offer, or an already-installed copy that
cannot prove a fresh catalog installation. The rehearsal instructions now put
News installation before any test registry. Four tests were written first,
failed with the missing helper, then passed. The real missing-offer control and
the fresh-copy pass use that same preflight. It is opt-in: this run’s scratch
adapters call it; no general committed rehearsal runner invokes it automatically.

Proof recipe: **rust-phase-8-follow-up-f-7454** in Herdr Artifacts.

## Browser evidence and saved-result controls

An initial debug-server sign-in probe timed out, and an early browser-state read
raced service restart; neither is counted as proof. The fresh catalog offer was
then verified on the release server.

The task browser drove the real moved Linux instance. Catalog review and
**Install News** ran on the retained F13 release server, ending at **News is
ready**. The installed package then supplied both browser screens. For the local
feed, only the server executable was switched to F34's retained same-release-
source debug server, using its existing debug-only local peer configuration.
The package, launcher, data and compiled browser assets remained those on F14.
This is the bounded [F34](2026-12-12-phase8-part8-news-debug-f34.md) stand-in
allowance, not fresh current-main installer or release-mode local-TLS proof.

The News package is version **0.1.3**, digest
`de08329db0d7eac4a0ec93ce106626d08fb93a9324360f0a1b2cc9d52a22dfe7`.
The source commit for the retained release/debug servers is F34's
`f118be523be5ce38449b75a6f1b476f8dfdba25c`.

The task's Herdr browser supplied catalog actions and screenshots. The nested
News frame's form actions and text assertions used the repository's existing
Playwright over that same task browser's CDP connection; the browser CLI's nested
frame snapshots did not expose the inner controls. No UI or response was mocked. The short-lived action scripts did not capture
all completed News HTTP requests; their logs are not a complete traffic trace.
The evidence is the real browser state, saved-result predicates and feed receipts.

| Browser action       | Real result                                                                                                          | Its failing control                                                                                                                                      |
| -------------------- | -------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Catalog installation | News offered, permission review accepted, News is ready                                                              | Observing the test registry removes News; removing that registry does not restore it; the preflight rejects that catalog. A fresh copy passes.           |
| Add a source         | Browser checks the F34 local RSS peer, confirms Local news, and shows the saved healthy source                       | An HTTP URL is visibly refused. Removing the exact saved source changes the same owner/domain predicate from one row to zero; restoring it passes again. |
| Overview             | Browser shows **F51 browser saved story** as the top story and in the source digest; the peer records real RSS reads | Removing the exact saved snapshot changes the same owner/marker predicate from one row to zero. It is restored before further browser actions.           |
| More like this       | Browser shows the saved preference receipt; the real feedback row exists                                             | Removing that exact row makes the same saved-result predicate fail; restoring it passes.                                                                 |
| Less like this       | An empty reason says **Tell us why before saving.**; a supplied reason saves and hides the story                     | The empty-reason refusal is visible; removing the saved feedback row makes its result check fail.                                                        |
| Edit reason          | News settings saves and reads back **F51 edited reason**                                                             | With that exact feedback row deleted, Save reason visibly says **Could not save that reason. Try again.** Restoring the row allows the same save.        |
| Remove preference    | Browser reports Preference removed; the saved feedback is absent and the story returns to overview                   | Restoring the exact removed row makes the absence predicate fail. Removing it again through the browser restores the pass.                               |

The saved-result controls query the disposable database, not the browser's cached
text. Snapshot deletion is a saved-result checker control; it does not claim an
empty browser after reload, since an overview read can rebuild a snapshot.
An attempted removal of an already-missing source produced no visible error;
it was not counted as a visible error control. The visible source refusal is the invalid HTTP input.
Remembered synthetic publisher-policy approval was seeded as in F34; no source,
snapshot or feedback result was planted for the positive browser actions.

All scripts, logs, result JSON, browser state and screenshots are in the brief's
F51 scratch directory, outside this public repository. The retained F14 synthetic
base/key and F13/F34 binaries are prerequisites; this report and the preflight
alone are not a standalone reproduction kit. `vm_ops.py`, `catalog_control.py`,
`fresh.py`, `swap.py`, `browser_host.py`, `action.mjs`, `effects.py` and `collect.py`
record this run's setup, actions, checks and shutdown.

## Checks and disposition

- `pnpm test:rust-phase8-rehearsal-unit`: **69 passed**, including four new
  News fixture checks.
- Existing News settings/view tests: **27 passed** with `node --test`.
- Scratch browser JavaScript checked with the repository's ESLint configuration.
- Scoped Markdown formatting and `git diff --check` passed. Shared ledger/runbook
  table padding is retained to avoid rewriting parallel work.
- No Rust source or Rust test changed; no Cargo build or Rust test was needed.
- Both disposable guests were sealed, clock-synchronized and run one at a time,
  with the prescribed memory clearance and a 12 GB guard. The independent disk
  copies were checked before boot. Both were shut down; no originals were booted.
  No production or live development database was used.

Only the assigned News row changes. Total remains **176 tracked**, now
**107 closed / 3 not needed / 66 open**. Row 7 remains **133 tracked**, now
**96 closed / 3 not needed / 34 open**. Runtime kinds remain **65/68**.

## Not proven

- Real News providers, NewsAPI, or the model-based publisher-policy approval path.
- Release-mode local-feed TLS, a fresh final installer, or current-main packaging.
- A new owner-isolation qualification; this fixture fix changes no product access
  control or module privacy behavior.
- Windows, macOS, phone-sized usability, production cutover or any other F43 row.
- Rollback, which the owner ruled out.
