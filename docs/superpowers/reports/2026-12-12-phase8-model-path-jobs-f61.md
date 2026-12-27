# F61: chat worker attribution and model-based News approval

JS-618, 2026-12-12. **Both assigned F43 rows are Closed in the scopes below.**
Runbook row 7 remains **Partly**. No product behavior, Rust source or app-map
declaration changed; this is evidence and checker work, not production approval.

## Fixture, identity and isolation

Copied both F14 synthetic guest disks and its guest key into this task's private
scratch using reflink/sparse copying. Both copies passed qemu-img check before
boot; only the server copy booted. The distinct-address chat repeat used a fresh,
checked copy of those same bases, with the earlier guest already stopped. The configured management MAC was retained.
The 5 GiB guest met the three-total-VM limit and 17 GiB boot floor. Its clock was
synchronized and a 12 GiB reserve guard remained active without interruption.
Preloaded Docker images and PHASE7_DOCKER_OFFLINE=1 were used. External TCP/DNS
probes failed at boot and again after all model/feed proofs. No production
instance, original guest, live dev database or real provider account was used.

The five chat rows ran the moved F14 **release** installation. News then used
[F34's retained same-source debug server](2026-12-12-phase8-part8-news-debug-f34.md)
on that installation to permit the sealed TLS feed peer. Both sources are
f118be523be5ce38449b75a6f1b476f8dfdba25c. This run hashed the guest's retained
release server and installed debug server; they match F34's identities:

| Artifact       | SHA-256                                                          |
| -------------- | ---------------------------------------------------------------- |
| Release server | c4d5eb3f517fe2d9945b31e4db9f6ea379be837b9cd40ee93d7afd97a2b2dc64 |
| Debug server   | 0294634921ff80338ccc6c188e50b3b0527fb8784b125f1fcde4c355e5f2bbef |

F34 ties the installation to F13/F14 package SHA-256
b356f2b2e33ad64ab76bdd4c640b519206f1de5a72a24fb69676553bbd2f907b.
No binary was rebuilt. News retains F34's debug stand-in scope; it does not
qualify the final release installer.

## Chat receipt-to-worker-run attribution

**Closed.** Reused all five moved_model_jobs.py adapters and the existing
OpenAI-compatible stand-in. Each row got a fresh peer/server lifetime, separately
claimed endpoint and UUID. All five port reservations were held together; the
credited repeat uses five distinct endpoint addresses. Its receipt retains the peer identity, sequence,
request-body SHA-256 and a SQL observation made **while serving that request,
before returning the response**. Setup/discovery traffic is excluded.

The peer queried actual moss_queue.jobs rows for running state, exact owner,
queue and fixture thread or reminder/version parameters. Every model receipt
had exactly one matching running job; its persisted ID subsequently completed
and is retained with the original parameters and idempotency key. The trigger
INSERT returned its actual job ID, and the adapter waited for that ID. This is a
resource binding and request-time database observation, not a timestamp/order match.

| Row                             | Trigger run ID                       | Model worker run ID                  | Dedicated endpoint identity          |
| ------------------------------- | ------------------------------------ | ------------------------------------ | ------------------------------------ |
| chat.embed-turn                 | 226c30e5-5521-4054-aca7-3213db351410 | 226c30e5-5521-4054-aca7-3213db351410 | 7d9be0f0-1edf-41aa-84a2-f0ea15dc4697 |
| chat.extract-facts              | 6217cf73-e16a-472e-bca3-559a86dc39e3 | 6217cf73-e16a-472e-bca3-559a86dc39e3 | 526a5238-4f64-4c03-a947-80054eff5792 |
| chat.scheduled-read             | 59ab8435-c660-4677-960c-db8e62488b5f | 59ab8435-c660-4677-960c-db8e62488b5f | c705594f-1056-47ec-a10c-3c59f9cf4a77 |
| chat.scheduled-read-bookkeeping | 296e1b1e-a795-47a5-a355-c2bb1e33e028 | 3ea5745e-e12d-4364-8f0a-ee9c867460e6 | d398dbc6-951d-4fe5-9179-68fb11d72f57 |
| chat.summarize-conversation     | 2d19246f-4c3a-4ec0-af27-054cfc2f5ce6 | 2d19246f-4c3a-4ec0-af27-054cfc2f5ce6 | 5792a3a1-9600-42f6-a1d7-a2c87d43bf91 |

Each row has **one** job receipt, sequence 1, with its own retained request digest.
Its original saved-effect predicate passed, then failed after changing or
removing that exact saved effect. Separately,
[F59's effect_controls](2026-12-12-phase8-connector-scenario-gaps-f59.md#execution-and-control-scope)
changed the model worker's **real saved resource parameters** to an empty object:
the identical completed-run/resource-link judge failed, then passed after the
original payload was restored. All five also rejected a wrong expected worker
ID and a wrong endpoint ID with the same attribution judge. Those last two are
checker-input controls; the saved-effect and saved-resource controls mutate the
disposable database. None removes an installed handler or security guard.

Bookkeeping is explicitly a dispatch chain. Its trigger completed, but its
receipt belongs to the separate chat.scheduled-read recovery worker shown above.
Their persisted payloads identify the same reminder and reserved message; the
recovery worker has the deterministic recovery idempotency key. The scheduled
read reached **attempt 2 / terminal**. No direct model call is attributed to
bookkeeping. A first batch reused released port numbers and is retained only as
an initial observation; the distinct-address repeat above supplies this closure.

Saved effects remain F25's bounded predicates: one embedding chunk/model,
the expected sourced active fact, the ordinary task report, the expired-lease
task report, and summary text/revision/covered-message ID. Broader recovery and
other chat semantics are outside this attribution row.

## Model-based News publisher-policy approval

**Closed in the F34 same-source debug scope.** Two distinct synthetic publisher
domains used the local TLS RSS peer and dedicated model endpoints. Each source
was initially created through real model-backed preview and confirmation.
Before measured calls, the fixture deleted that domain's policy cache and
verified it was empty. No remembered approval or successful worker output was
planted.

Each publisher first received an uncached preview through the real policy model
path. The accepted publisher returned ok; the rejected publisher returned
rejected with reason policy. For worker proof, its cache was cleared again and
its existing source fingerprint marked stale. The real revalidation route
queued the worker, which fetched the feed, called the configured model, and
saved the policy verdict plus matching source validation. The rejected source
had been created under an earlier model approval; this proves a later model
refusal as well as uncached preview refusal.

| Branch             | Completed revalidation run           | Saved decision | Uncached preview status | Own worker receipts         |
| ------------------ | ------------------------------------ | -------------- | ----------------------- | --------------------------- |
| Accepted publisher | b209f1e5-27df-4d00-9900-152aee4a394b | approved       | ok                      | 1 model POST and an RSS GET |
| Rejected publisher | 77c027e6-8a2c-4cb6-8499-88e2007f9afd | rejected       | rejected                | 1 model POST and an RSS GET |

Both worker receipts retain the single running revalidation job observed before
the peer answered, and match the completed run above. Preview/setup receipts are
retained separately. The saved-result predicate joins exact owner, domain and
source ID; it requires the expected policy verdict, host-ai-v1, valid decided/
expiry timestamps, and matching source validation/fingerprint.

For **each publisher**, two independent effect_controls mutations passed,
failed and restored: flip only the saved policy decision to the opposite value;
then flip only that source's validation decision. All **four controls** failed
the same judge and passed after restoration. Model responses contained exactly
allowed and category, using news_publisher; the real installed policy parser
and persistence handled them. These are saved-result checker controls, not
claims about a real model's policy quality or removal of the installed model call.

The first News setup attempt used the wrong fixture table name; the next tried
the API before the restarted server listened. Inspection confirmed the real
table and a healthy service/HTTP 200, then a bounded readiness check fixed the
driver. Those attempts are excluded from proof and caused no product changes.

## Reuse, checks and cleanup

Extended moved_job_controls.py in ~/Jarv1s with receipt_attribution, a judge
for dedicated-peer identity and exactly one observed worker ID per request.
Its host regression rejects missing, stale, ambiguous, mismatched and duplicate
receipts, failed/missing worker IDs, discovery traffic and missing body digests.
Existing effect_pair, F59's independent/restoring effect_controls,
moved_model_jobs, moved authentication/SQL adapters, F-series VM/guard helpers
and model/feed peers were reused.

Private orchestration and real result files remain in F61's task scratch:
chat_guest.py, news_guest.py, remote.py, finish_vm.py, per-row result JSON
and request-time SQL/receipt metadata. From ~/Jarv1s, boot.py, stage.py,
the two guest drivers, finish_vm.py and finish_chat_repeat.py record this run's path.
They require the retained F14 bases/key and F34 debug binary; committed helpers
alone are not a standalone fixture kit. The named proof artifact includes
sanitized output from these current executions.

- pnpm test:rust-phase8-rehearsal-unit: **78 passed**, including the added
  host/module attribution regressions and F59's saved-result controls.
- Evidence audit: five unique chat peers, five single-worker receipts, five
  saved-effect failures, five failed/restored resource-link controls, ten
  wrong-worker/endpoint rejections, and both News branches with four independent
  failed/restored controls.
- Scoped Markdown formatting, ledger counts/scope/link checks and
  git diff --check: passed.
- No Rust, JavaScript or TypeScript files were changed; no Rust tests or build
  were required.

The service, model/feed peers and owned server guest were stopped. The client
copy never booted. Copied disks/key were deleted, task target folders are absent,
and every claimed host/guest port was released.

## Not proven

- Real providers, public publishers, model-policy quality, a final release
  installer, other operating systems or browser interaction.
- Production data or readiness, general chat recovery coverage, natural timers,
  or the other F43 open rows.
- News release-mode access to the local TLS fixture; it retains F34's debug
  boundary. Host checker tests and saved-result mutations are not runtime guard
  removal tests.

Neither assigned row remains open; no further decision is needed for these
bounded closures. Runtime-kind counts remain **65/68**: these two evidence-limit
closures add no previously unproven runtime kind.
