# F48: Rust notifications reader parity

JS-605, 2026-12-12. Closes the notification reader gap found by
[F47](2026-12-12-phase8-browser-follow-up-f47.md). Row 7 stays **Partly**;
this is no approval to move production.

## What changed

The Rust app now serves `/notifications` and the notification list, single-read and
all-read endpoints. The page carries over the old page's All/Unread filters and
counts, title/body, saved locale dates, read states, source links, loading/empty
states, retry behavior and separate item/bulk errors. The account badge uses the
owner's real unread count and clears after a successful read. Shared RowIndex
components and the existing notifications stylesheet supply the old design.
The Rust app map includes the screen, error states and remediation.

All queries use the signed-in DataContext and existing recipient-only row security;
another account, including an instance administrator, cannot list or mark these
notices. Anonymous requests are refused. Missing and foreign identifiers both
return 404; malformed identifiers return 400. Hidden deferred notices do not enter
the list/count or the bulk-read operation. Responses prohibit caching.

## Evidence from this work

All databases, HTTPS servers, credentials and content were disposable task fixtures.
No production or live development database was used. The source checkout was
`~/Jarv1s`'s JS-605 task worktree; every build target, script, log and screenshot
was held in the task's prescribed scratch folder. No VM was started.

- Tests first: notification contract tests failed because the contract module did
  not exist; the app-map test failed because the Rust screen was absent. The same
  real-server list assertion failed with 404 against the retained pre-port server,
  then passed against this task's server with 200 and the correct owner-only list.
- Contract tests: **4 passed**. App-map integrity: **23 passed**.
- `pnpm test:rust-phase8-rehearsal-unit`: **65 passed**.
- `pnpm test:rust-notifications-server`, through `scripts/run-gate.sh`: passed
  real HTTPS authentication, owner-only list/read, two administrator accounts,
  saved locale, count/badge, repeated single reads, bulk reads, anonymous/missing
  refusals and deferred-notice behavior. Both owner-isolation assertions were
  observed failing after row security was disabled, then passed with it restored.
- Native server and browser WebAssembly builds passed. The server was a local
  debug build using the retained F13 compiled bundle; this is not fresh final
  installer qualification. The browser UI was built from the changed source.
- Full lint and typecheck passed. The file-size guard passed. Scoped formatting
  passed; repository-wide formatting found pre-existing drift in 26 other files
  after formatting the changed app-map test. The ledger/runbook keep their existing
  table padding to avoid changing parallel work.

## Browser proof and controls

The task's `herdr-browser` drove the local Rust instance. A signed retained F33
Wellness package was installed by the canonical module installer, with its real
worker and queue. The fixture saved a synthetic opted-in medication through the
real Wellness API. As in F33, only that synthetic reminder's pending slot and
queue clock were made due; the real worker wrote the generic owner notification.
The resulting notice had the real title **Medication reminder**, body
**It's time for your scheduled medication.** and source `/wellness`.

Recipe proof: **rust-phase-8-follow-up-f-380e** (Herdr Artifacts).
Screenshots in that proof show:

1. The reminder on the All list alongside read notices, and on the Unread filter.
2. Missing-notice control: after the actual loaded reminder row was removed from
   the disposable database, marking it read failed with 404 and a visible item
   error. The account badge remained at one. No response was mocked.
3. Restoring that same row and marking it read succeeded. The badge disappeared,
   Unread became zero, the Unread list was empty, and All retained the read notice.

The source View link also opened the installed Wellness screen and showed the
same synthetic medication. The recipe includes real test output for the endpoint before/after and the
protection-removed controls. The synthetic fixture names do not describe a person.

## Ledger disposition

The F43 row **Wellness notification and medication-form browser rendering** is
closed in this bounded scope: F47 already supplies the medication form save,
enabled-reminder readback and empty-name control; F48 supplies the missing
notification rendering/read/badge and deleted-notice control. No runtime job kind
was added: the subtotal remains **65/68**. Total tracked items remain **176**,
now **106 closed / 70 open**; row 7 remains **133** items, now **95 closed /
38 open**. Only that row and its counts changed; the recovery work in JS-603
is not claimed here.

## Not proven

- Push delivery, notification device settings, Windows or macOS.
- News, installed document crossing, recovery or any other F43 row.
- A single newly packaged final installer, production cutover or real personal data.
- Pixel-by-pixel comparison with a running old web application.

## Review follow-up

Claude review found one major: upgrade notices used the old settings destination.
They now open the Rust `/settings/updates` route, checked in the real-server gate.
Smaller fixes retain the old colon rejection and assistant-name word boundaries,
disable per-item reads during a refresh, and expose Notifications in the account
menu as well as navigation. The claim that the old URL helper rejects `%5C` paths
was checked by executing that helper: it accepts them as same-origin paths, so
that suggested behavior change was not adopted. Contract tests cover the existing
encoded-path behavior. The shared tables retain their original padding; only the
assigned row and counts change.
