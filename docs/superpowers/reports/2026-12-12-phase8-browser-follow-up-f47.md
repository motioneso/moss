# F47: Wellness, News and installed document browser follow-up

JS-604, 2026-12-12. **Partial proof: all three assigned ledger rows remain open.**
Row 7 stays **Partly**. This is not approval to move production.

## Disposition

| Ledger item                                                 | Fresh observation                                                                                                                                                                                                                                         | Still needed                                                                                                                                                                            |
| ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Wellness notification and medication-form browser rendering | The signed F33 package opens its medication form and saves a synthetic medication with reminders enabled. Empty-name Save is disabled. A real due-reminder job saves its generic owner notification; deleting a result makes the existing job judge fail. | The browser notification route shows the Rust placeholder, so generic notice rendering and its missing-notice browser control are not proven.                                           |
| News source/overview browser interaction                    | The copied instance's catalog does not offer News. The overview and attempted settings routes show the Rust placeholder.                                                                                                                                  | Install the intended News package, exercise the actual source and overview screens, and delete their saved results to make each browser assertion fail. No News UI control was reached. |
| PDF/DOCX installed-client crossing                          | A fresh clean move retains the installed profile and origin, replaces worker 0 with worker 1, retries both files, and stores both exact byte sequences. Each file's offline retry control fails.                                                          | Installed initial reads and saved-turn replay never complete; the retained chat shows interrupted replies.                                                                              |

No complete row closes: **0 of 3**. Recounted totals remain **176 tracked,
105 closed, 71 open**, including **133 row-7 items, 94 closed, 39 open**.
The runtime subtotal stays **65/68**. Recovery, Windows, Mac and Ben-only rows
are unchanged; JS-603 owns the separate recovery follow-up.

## Fixture and evidence boundary

All scripts, logs, screenshots and results live in the task-owned F47 scratch
folder named in the brief. The public checkout contains only this report and the
scoped ledger/runbook updates. Screenshots were captured with
`herdr-browser`; the recipe proof carries the pictures and selected real output.
No production instance, container, volume or live development database was used.

The server/client disks and guest key were copied from F14 with reflink/sparse
copying. Each disk copy passed `qemu-img check` before boot. The configured
management MACs were preserved. Guests used preloaded Docker images with
`PHASE7_DOCKER_OFFLINE=1`, clock resynchronization, outbound seal checks and a
12 GB memory guard. The document move reused copied F45/F41 runners and F45's
retained server/web output. It does not qualify a freshly rebuilt installer.

Screen checks used a second fresh F14 server copy, F34's retained
same-release-source debug server (`f118be523be5ce38449b75a6f1b476f8dfdba25c`)
and F33's signed Wellness registry package, installed through review/execute.
A claimed-port transport connected the local browser to that sealed guest.
An initial blank module screen was a proxy-origin CSP mismatch; configuring a
trusted front in the disposable guest allowed the unchanged module assets to
load. Sharing stayed off. No CSP or response body was rewritten.

## Wellness form and notification limit

The browser displayed the real form, including schedule choices and the reminder
switch. Empty medication name disabled **Add medication**. A synthetic medication
and dose were entered, reminders enabled, and the medication saved. The saved
row appeared in the dialog. Authenticated readback returned HTTP 200 and
`remindersEnabled: true`. The successful save used a 1440 × 1800 viewport; this
does not establish smaller-screen usability.

The existing `job_wellness_medication_reminder` fixture then ran twice against
this disposable moved instance. That fixture created separate due medications;
the notification was not attributed to the medication saved through the form.
The positive case passed. Its own
`wellness-reminder-result` control deleted the saved notification and returned
`fail` because the completed run's result was missing. This confirms the API/job
assertion, not a browser notification reader.

After that worker run, `/notifications` still displayed **Not built in the Rust
app yet**. The account unread count alone cannot establish title/body rendering.
The combined ledger row therefore remains open. Relevant receipts:
`medication-form-result.json`, `wellness-notice-result.json`,
`proof/medication-empty-control.png`, `proof/medication-form-result.png` and
`proof/notification-after-job.png`.

## News package limit

The moved catalog returned HTTP 200 but contained no News offer.
`install_optional(..., ['news'])` returned `the catalog does not offer it`.
Removing the temporary Wellness registry and its test publisher pin did not
restore a News offer. `/news` and the attempted `/settings/news` route showed
the Rust placeholder. This is evidence of the fixture's limit, not proof of
News screen behavior or a diagnosed product regression.

The F34 local feed peer and remembered synthetic publisher-policy approval were
prepared, but source confirmation, overview results and saved-result browser
controls were not reached. Earlier F34 API/job evidence is unchanged. Relevant
receipts: `catalog-probe.py.log`, `restore-news-catalog.py.log`,
`proof/news-overview-unavailable.png` and `proof/news-settings-unavailable.png`.

## Document crossing and failing controls

Host parser preflight rejected the inherited F45 padded PDF (exit 1, expected
text absent). Padding the repository's valid PDF fixture before its final
`startxref` preserved the existing object offsets. The resulting 2 MiB PDF
parsed successfully (exit 0, expected text present). Word preflight also passed.
This repaired scratch fixture bytes; no parser implementation changed.

The clean move interrupted the PDF upload after **81,920 of 2,097,152 bytes**,
with a visible failure and connection reset. Offline retries failed for both
PDF and Word. Online retries returned **201** and the actual vault bytes matched:

| File | Expected and stored SHA-256                                        |
| ---- | ------------------------------------------------------------------ |
| PDF  | `d5e73245bb551457fcaa6008d2df3c7c752a95a03a03193eefc72a067472f3db` |
| DOCX | `c84c34f1ce7bbce2e7bace318fff1512f600a5281b730aedce22128e0e6a7c5b` |

The initial chat attempt reported that the agent could not connect. The copied
synthetic account had an active API-key provider rather than the configured
fixture runner. Revoking that synthetic provider allowed sends to return 202,
but replies still ended as interrupted. A continuation in the same installed
profile uploaded both files again with HTTP 201 and also failed to finish.
The remaining runner failure was not diagnosed. There is no completed initial
read, saved replay or end-to-end crossing pass.

Relevant receipts: `pdf-fixture-control.json`, `parser-preflight.json`,
`observations.json`, `document-stored-bytes.json`, `crossing.log`,
`continuation-uploads.json` and `proof/document-interrupted.png`.

## Checks and cleanup

- `pnpm test:rust-phase8-rehearsal-unit`: **65 tests passed**.
- Existing ESLint checked the scratch browser scripts; no repository JS/TS or
  Rust implementation changed. No Rust test target was touched.
- The document pair shut down before the separate screen fixture started.
  All task-owned guests, browser transports and browsers are stopped at handoff;
  task-owned ports are released and target folders removed.

## Not proven

- Generic owner notification rendering and a missing-notice browser control.
- News source/overview interactions and their saved-result browser controls.
- PDF/DOCX installed initial reads, saved replay and complete crossing.
- Smaller-screen medication-form usability, one final installer, real providers,
  real-user data, rollback reconciliation, Windows or Mac behavior.

Recommended next: make the intended News package available in the disposable
screen fixture, locate or build the Rust notification reader, and diagnose the
installed document runner before repeating those assertions. No open item is
silently counted as a pass.
