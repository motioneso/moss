# Email Read on Arrival & Daytime Alerts — Design Proposal (F141)

**Date:** 2026-12-17
**Status:** Approved (2026-12-17) — building in Part A (F145) and Part B (F146)
**Scope:** Rust Moss (`modules/email/`, `modules/connectors/`, `rust-spike/`)

> Goal: *"Moss should really be reading the emails as they come in and bring up the important ones throughout the day, not just twice."*

---

## Decisions (2026-12-17)

Ben approved two decisions governing the build, split into Part A (F145) and Part B (F146):

1. **Alerts via Main chat only (Part A — F145):** Moss talks to the user only through chat. An important new email becomes one short message from Moss in the user's Main chat (grouped if several arrive together, respecting quiet hours and the Email alerts setting). Phone and desktop notify the user that a chat message arrived. **No bell items, no Today cards.**
   - *Option taken:* Shared on-arrival `email-understand` foundation (§3, triggered on `email_upserted > 0` for both Google and IMAP syncs, 24-hour window, daily cap, `alertedAt` watermark) paired with direct Main-chat alerting and normal chat phone/desktop notifications (rather than Option A's email bell item, Option B's 30–60 min Heartbeat cadence, or Option C's Today cards).
2. **Gmail via app password + IMAP IDLE (Part B — F146):** Gmail connects with an app password over IMAP, with IMAP IDLE for push (Path A from `2026-12-17-gmail-connect-and-push-options.md`). The existing Google OAuth sign-in stays for Calendar and anything else that needs it.
   - *Option taken:* Host-side IMAP `IDLE` watcher (§5) plus Gmail app-password IMAP preset, keeping the 15-minute sync poll as a backstop. Its IMAP sync triggers Part A's `email-understand` pass automatically when new mail is saved.

---

## 1. Why email understanding only runs at ~07:00 and ~19:00 today

The short answer: **nothing schedules or triggers the email understanding pass when new mail arrives.** The ~07:00 and ~19:00 runs come directly from the morning and evening briefings, not from an email schedule.

### Providers and fetch schedule today

`modules/email` never contacts a mail service (`modules/email/moss.module.json:5`); it only stores cached messages in `app.email_messages` populated by `modules/connectors`. Today `modules/connectors` supports **five mail providers** (plus a read-only Outlook browser calendar reader — Outlook mail and JMAP are not yet built):

| Provider | Module / File | Transport & Auth today | Schedule / Trigger | Calls understanding? |
| --- | --- | --- | --- | --- |
| **Google / Gmail** (`google`) | `modules/connectors/src/google_sync.rs`, `modules/connectors/host/src/google.rs` | Gmail REST API (`gmail.googleapis.com/gmail/v1`), Desktop OAuth (`gmail.modify` + `calendar`), incremental via `gmail.history.list` | Every 15 min (`CRON = "*/15 * * * *"`, UTC); `google-sync-sweep` (`*/30 * * * *`) only restarts failed accounts | **No** (`finish()` saves sync state and stops) |
| **Yahoo Mail** (`imap-yahoo`) | `modules/connectors/src/mail_sync.rs`, `modules/connectors/host/src/imap.rs` | IMAP TLS (`imap.mail.yahoo.com:993`), app password | Every 15 min (`CRON = "*/15 * * * *"`, UTC) | **No** (`finish()` stops) |
| **Proton Mail Bridge** (`imap-proton`) | `modules/connectors/src/mail_sync.rs`, `modules/connectors/host/src/imap.rs` | Local loopback IMAP (`127.0.0.1:1143`, no TLS), Bridge password | Every 15 min (`CRON = "*/15 * * * *"`, UTC) | **No** |
| **iCloud Mail** (`imap-icloud`) | `modules/connectors/src/mail_sync.rs`, `modules/connectors/host/src/imap.rs` | IMAP TLS (`imap.mail.me.com:993`), app-specific password | Every 15 min (`CRON = "*/15 * * * *"`, UTC) | **No** |
| **Fastmail** (`imap-fastmail`) | `modules/connectors/src/mail_sync.rs`, `modules/connectors/host/src/imap.rs` | IMAP TLS (`imap.fastmail.com:993`), app password *(JMAP not wired yet)* | Every 15 min (`CRON = "*/15 * * * *"`, UTC) | **No** |
| **Manual "Refresh email"** | `modules/connectors/src/refresh.rs`, `rust-spike/shell/ui/src/email_refresh.rs` | Same Google/IMAP sync on refresh queues (`email-refresh-sweep` every 1 min while active) | Button click on Today | **No** |
| **Email monitor** (`email-monitor`) | `modules/connectors/src/monitors.rs` | Cached rows only (`email_context::list_saved`), no live read, no model call | Every 15 min (`EMAIL_CRON = "*/15 * * * *"`, UTC) | **No** — only counts saved actionable triage and writes a health row with `created: 0` |

*(Microsoft 365 / Outlook: `modules/connectors/src/outlook.rs` only scrapes Outlook web calendar read-only (`outlook-browser-calendar`); `modules/connectors/moss.module.json` notes Outlook mail and sign-in are not part of the package yet.)*

### What actually invokes `modules/email/host/src/understand.rs`

1. **Batch understanding has zero callers.** `modules/email/src/lib.rs` exposes both the public API `understandMessages` (line 95) and the HTTP route `POST /understand` (line 123), which call `understand::pass::run()` against `email.understand` (`modules/email/host/src/understand.rs`) and persist `summary` and `signals` into `app.email_messages`. However:
   - `modules/email/moss.module.json` declares `"jobs": {}`, and `modules/email/src/lib.rs` has no `"job"` handler.
   - Nothing in `modules/` or `rust-spike/` calls `understandMessages` or `POST /understand` outside tests.
   - Synced messages therefore sit in `app.email_messages` with `summary = NULL` and `signals = {}` indefinitely.

2. **The ~07:00 and ~19:00 runs come from morning and evening briefings.**
   - `modules/briefings/src/schedule.rs:60-66` defaults scheduled briefings to **`07:00`** (morning) and **`19:00`** (evening) in the owner's timezone (`briefings-run`).
   - Both briefings call `modules/briefings/src/gather.rs:365-374` → `connectors.listEmailContext` (`modules/connectors/src/email_context.rs:155-280`).
   - For **Gmail**, `email_context::list` fetches live inbox mail (`in:inbox newer_than:7d`, up to 30 messages), sees no saved decision on the cached rows, and falls back to live triage: it calls `email.emailTriageContext` (which invokes `kv(host, "get", "email.understand", json!({"contextOnly": true}))` in `modules/email/src/understand/pass.rs:217-220`, hitting `modules/email/host/src/understand.rs`) and then `email.triageMessage` (`modules/email/src/understand/pass.rs:197-214`).
   - Two major side effects of this live path:
     - It is capped at **at most 2 messages (`TRIAGE_CAP = 2`) and 1.5 seconds (`TRIAGE_BUDGET_MS = 1500`)** per read (`modules/connectors/src/email_context.rs:16-18`), leaving almost all mail untriaged.
     - `triageMessage` **never writes its result back to `app.email_messages`**, so the triage work is discarded after the briefing.
   - For **IMAP**, `email_context::list` reads only from the cache (`from_cache`) and makes **zero** model calls — IMAP mail is never triaged at all.

3. **The rare runs at other times** come from:
   - Chat invoking the `email.listVisibleMessages` tool (`modules/connectors/src/lib.rs:118` → `email_context::list`, hitting the same 2-message / 1.5 s unpersisted live path).
   - Manually re-running a briefing (`POST /definitions/:id/run` or the `briefings.rerun` chat tool).
   - `commitments:commitments-email-judgement` (`modules/commitments/src/judge.rs:309`) also calls `email.emailTriageContext` (which executes the same `contextOnly: true` read in `modules/email/src/understand/pass.rs:217-220`), though nothing in Rust Moss calls `commitments.requestThreadJudgement` on mail arrival yet.

---

## 2. What exists today for raising something during the day

Rust Moss already has four daytime surfaces, with clear differences in what `modules/email` can reach today:

| Surface | Where it lives | Reaches phone / desktop / app? | What `modules/email` can use today | Key gaps today |
| --- | --- | --- | --- | --- |
| **Module notifications (`notify` port)** | `rust-spike/module-host/src/notifications.rs`, `rust-spike/shell/app/src/notifications.rs`, `rust-spike/shell/app/src/desktop_notices.rs` | In-app bell, desktop alerts, and notification email digest. **Not** Web/phone push yet. | Not yet declared in `modules/email/moss.module.json`, but `briefings`, `wellness`, and `news` already use it. Built-in per-module mute (`notifications:<module>`), quiet-hours deferral (`deferred_until`), and `eventKey` upsert. | (1) `module-host/src/notifications.rs::post` does **not** enqueue `notifications.push.deliver`, so module posts never reach phones/browsers via Web Push. (2) Re-posting an existing `eventKey` clears `notification_reads`, so callers must guard against re-posting already-alerted messages. |
| **Web / phone push** | `rust-spike/push/src/lib.rs`, `rust-spike/host-jobs/src/push_jobs.rs`, `rust-spike/host-jobs/src/chat_jobs.rs` | Phone & browser Web Push (`app.push_subscriptions`), respecting `notifications:sensitivity` (`quiet`/`balanced`/`proactive`), per-module toggles, and quiet-hours summary batching (`notifications.push.summary`). | Only host jobs calling `chat_jobs::notify()` enqueue push today (reminders, heartbeat check-ins, long chat turns, upgrade notices). | Needs either a small post-commit push enqueue hook in `module-host`'s `notify` path, or routing alerts through a host job / Heartbeat. |
| **Proactive chat messages (Moss check-ins / Heartbeat)** | `rust-spike/host-jobs/src/heartbeat.rs`, `rust-spike/host-jobs/src/source_read.rs` | Posts a short message to **Main chat** + triggers bell, desktop, and **phone Web Push** (`chat.heartbeat-notify`), with per-item/topic mute and a daily cap of 6 generation attempts (`DAILY_ATTEMPTS = 6` in `heartbeat.rs:28`). | Not wired: `source_read::SOURCES` only covers `calendar`, `tasks`, `memory` (commitments), `sports`, and `news`. `email` has no `heartbeatWindow` tool. | Runs on a 30- or 60-minute cadence (not immediately on arrival) and spends an extra heartbeat LLM call per active beat. |
| **Today screen (`/today`)** | `rust-spike/shell/ui/src/today.rs`, `modules/briefings/src/today.rs`, `rust-spike/host-jobs/src/proactive_scan.rs`, `rust-spike/module-host/src/proactive_cards.rs`, `rust-spike/usefulness-rules/src/proactive.rs` | In-app Today page only (passive; no push or desktop alert). | `proactive.scan-source` already runs every 30 min (`*/30 * * * *`) for `email` (`automaticEmailAlerts` defaults to **on** in `rust-spike/module-host/src/proactive_settings.rs:86`), calls `email.collectMonitorSignals`, and enforces quiet hours plus caps (`1/hr` per source, `3/day` per source, `8/day` total in `rust-spike/usefulness-rules/src/proactive.rs:22-27,322-335`). | Three blockers keep email cards from ever appearing: (1) `modules/email/src/providers.rs` uses raw English keyword matching instead of AI triage; (2) `rust-spike/shell/app/src/proactive_sources.rs:376` passes empty `Hints::default()`, so `rust-spike/usefulness-rules/src/priority.rs:202-274` caps email signals at score **20** (max **40** with anchors), which can **never** reach the `high` band threshold (**65**) required by `rust-spike/host-jobs/src/proactive_scan.rs:396`; (3) `rust-spike/shell/ui/src/today.rs` does not render `/api/me/proactive-cards` yet. Meanwhile, Today's Briefings Catch-up section only reflects the 07:00 morning briefing snapshot. |

Two additional module constraints in `modules/email`:
- **No Email inbox screen yet:** `modules/email/moss.module.json:278-280` only serves `/settings/email`. Clicking a daytime email notification needs a useful destination (e.g. `/chat`, where Moss can read the message via `email.listVisibleMessages` and draft a reply, or `/today` once a live "Important mail" block is added).
- **Call timeout:** `modules/email/moss.module.json` currently omits `callLimitMs` and inherits the 5-second default (`rust-spike/module-host/src/runtime.rs:32`). A background understanding job making model calls needs `callLimitMs: 45000` (within `MAX_CALL_LIMIT_REQUEST_MS = 120_000` in `manifest.rs:328`), matching `briefings` and `commitments` (`30000`).

---

## 3. Shared foundation (needed by all options): read new mail on arrival

Before choosing how to deliver daytime alerts or how fast mail is pushed from providers, **every option needs the same small core fix** so newly cached mail is actually understood and persisted:

1. **Add an `email-understand` job to `modules/email`**
   - Declare `jobs` capability (`enqueue-options`), an `email-understand` job, and `callLimitMs: 45000` in `modules/email/moss.module.json`.
   - Handle `"job"` in `modules/email/src/lib.rs` by running `understand::pass::run(host, limit = 10)` on pending messages received within the last **24 hours** (so turning this on does not burn model calls on old historical mail).
   - If pending recent messages remain after a batch of 10 (and under a daily safety cap, e.g. 200 messages/day), self-enqueue a continuation job — the same chunked pattern `google-sync` and `imap-sync` already use.
2. **Trigger it from Connectors when new mail lands**
   - Expose a small `enqueueUnderstand` public API on `email` (idempotent per owner per 1-minute window so multi-chunk or multi-account syncs coalesce into one pass).
   - Call `email.enqueueUnderstand` at the end of `google_sync::finish` (`modules/connectors/src/google_sync.rs`) and `mail_sync::finish` (`modules/connectors/src/mail_sync.rs`) **whenever `email_upserted > 0`** (covering scheduled syncs, manual "Refresh email", and any future push-triggered sync alike).
3. **Immediate side benefits**
   - Both **Gmail and IMAP** mail get persisted `summary` and `signals` in `app.email_messages`.
   - Morning and evening briefings immediately receive full pre-computed triage across all 30 messages instead of burning live budget on 2 unsaved Gmail messages.

### How soon after arrival?
- With today's 15-minute sync crons (`*/15 * * * *`), new mail lands in cache **0–15 minutes** (average **~7.5 min**) after hitting the mailbox.
- Chaining `email-understand` right after `email_upserted > 0` adds roughly **several seconds for a single new message** up to **~1–2 minutes for a full 10-message batch**, depending on the configured model's latency.
- **Total latency today: ~1–17 minutes (average ~8–9 min).** Adding the provider push or faster incremental sync mechanisms in **Section 5** drops this to **under a minute** (for IMAP `IDLE` / JMAP SSE / Gmail Pub/Sub pull) or **~1–3 minutes** (for 2-minute Gmail/M365 incremental polling).

### Model call cost per day for a busy inbox

`modules/email/src/understand/pass.rs` already uses a three-stage cost funnel:
- **0 calls:** own sent messages (`own_sent`) and regex-matched sign-in codes (`SignInCode::HandsOver`).
- **1 small structured call** (`SORTING_TOKENS = 200` output tokens, six 0–1 probabilities via `sorting.rs`): settles clear marketing/noise, receipts/confirmations, FYI, and clear actionable categories.
- **+1 chat call** (`EXTRACT_TOKENS = 1500` output tokens): only when `sorting::decide` lands in the unsure band (`0.35..=0.65`) or fails to parse.

Estimated daily model calls (assuming ~10% own-sent/OTP, ~70% settled by the small sorting call, ~20% needing the chat fallback):

| Daily inbox volume | Small structured calls (≤200 tok) | Chat extract calls (≤1500 tok) | Typical total calls/day | Worst-case ceiling (if sorting always unsure) |
| --- | --- | --- | --- | --- |
| 30 emails / day | ~27 | ~6 | **~33 calls / day** | 60 |
| 100 emails / day (busy) | ~90 | ~20 | **~110 calls / day** | 200 |
| 200 emails / day (very busy) | ~180 | ~40 | **~220 calls / day** | 400 |

Note from `modules/email/src/understand/sorting.rs:196-204`: when the fast sorting model settles `needs_reply`, `needs_action`, or `time_sensitive_info`, it stores `summary: None` and `pendingJudgement: true`. Raising a daytime alert on those few important emails (~5–15/day) either uses the sanitized sender + subject with **0 extra calls**, or runs one concise summary call only for alerted messages (+5–15 calls/day). A hard daily understanding cap (e.g. 200 messages/day) plus the 24-hour recency filter prevents runaway spend during imports or mailing-list bursts.

### Anti-nagging rules (shared across all options)

- **Strict importance bar:** Alert only when a message is classified as `needs_reply`, `needs_action`, or `time_sensitive_info` — matching either `signals.actionability.category` in those three values **or** `signals.pendingJudgement == true` (because `modules/email/src/understand/sorting.rs:196-200` sets `pendingJudgement: true` and omits `signals.actionability` when the fast sorting model settles `time_sensitive_info`; alternatively, store `actionability.category = "time_sensitive_info"` explicitly when alerting is added). Require high confidence (e.g. `>= 0.70`), not bulk/marketing, not OTP, not own-sent, not already answered by the owner (`threadLastSender` is not an own address), and not suppressed via the `email.suppression` KV resource (backed by Connectors' `app.email_action_suppression` table in `modules/email/host/src/understand.rs:162`). Never alert on `fyi`, `receipt_or_notice`, `noise`, `waiting_on_someone`, or `unknown`.
- **One alert per message (and per thread burst):** Record an explicit `alertedAt` marker in `signals` (or an owner-scoped watermark) before/with posting, and only alert messages received within the last **2–4 hours** (never backlog). Because `module-host/src/notifications.rs:94-102` clears `notification_reads` on `eventKey` conflict, the watermark ensures an already-alerted message is never re-posted or marked unread again. If multiple messages land on the same thread in one sync, alert once for the thread.
- **Quiet hours:** Reuse the owner's canonical Profile quiet hours (`rust-spike/module-host/src/quiet_hours.rs:148-155`, whose default template is `22:00`–`07:00`, initially off until enabled by the user; legacy `proactive.monitoring.v1` defaults to `22:00`–`08:00` in `rust-spike/usefulness-rules/src/proactive.rs:28`). Understanding still runs overnight so morning briefings are ready at 07:00, while daytime alerts defer (`deferred_until`) until quiet hours end and roll into one "while you were away" push summary (`notifications.push.summary`).
- **Rate limits:** Coalesce multiple important emails from the same sync into one notification, cap at most 1 email alert per hour, and keep a daily budget (e.g. 3–6/day, matching `usefulness-rules/src/proactive.rs:22-27` or Heartbeat's `DAILY_ATTEMPTS = 6`).
- **Lock-screen / push-relay privacy:** Web Push payloads cross third-party push relays (Apple/Google/Mozilla). Keep push payloads metadata-light (e.g. sender display name + short reason, or generic *"Important email needs a reply"*, never email body excerpts), showing full details only inside Moss.

---

## 4. Three options for raising important emails during the day

### Option A (Recommended): On-arrival understanding + direct notification with Web/phone push

**What changes:**
1. Add the shared `email-understand` job + sync trigger on `email_upserted > 0`.
2. Add the `notify` capability to `modules/email/moss.module.json`. When `email-understand` finds newly arrived important messages not yet alerted, post **one** coalesced notification via `notify.post` (`eventKey = "email-important:<message_id>"`, guarded by the `alertedAt` watermark so it never repeats or un-reads).
3. Add a small post-commit push enqueue hook to `rust-spike/module-host/src/notifications.rs` (wired through `HostJobs` / `Queue`) so module notifications also enqueue `notifications.push.deliver` (or `notifications.push.summary` during quiet hours), respecting `notifications:sensitivity` and `notifications:email`.
4. **Where it opens:** Until `modules/email` has an inbox screen, tapping the notification opens `/chat` (where Moss can summarize or draft a reply) or `/today`.

- **How soon after arrival:** ~1–17 min with 15-min sync; under a minute once provider push (Section 5) is wired, or ~1–3 min with 2-min Gmail incremental polling.
- **Where the user is told:** Phone push, browser/desktop notification, and in-app bell.
- **Extra model calls beyond understanding:** **0.**
- **Settings:** One toggle on **Settings → Email** (`/settings/email`, `modules/email/moss.module.json:279-289`): *"Notify me during the day for important email"* (wired to `notifications:email`, default on), alongside existing **Quiet hours** and **Alerts** sensitivity (`/settings/alerts`, `rust-spike/shell/ui/src/you_assistant.rs`).
- **Pros:** Smallest code footprint; fastest arrival-to-alert latency; immediately reaches phone, desktop, and bell; unlocks Web Push for other notifying modules (`briefings`, `wellness`) too.
- **Cons:** Notification click lands on `/chat` or `/today` rather than an email detail screen; no inline "draft a reply" button inside the alert itself unless opened in chat.

### Option B: On-arrival understanding + add Email to Moss Check-ins (Heartbeat in Main chat)

**What changes:**
1. Add the shared `email-understand` job + sync trigger on `email_upserted > 0`.
2. Add an `email.heartbeatWindow` read tool on `modules/email` returning recently triaged important messages (last 24h, capped, with stable `entityKey` = thread/message id and `episodeKey` = latest message id).
3. Add `"email"` to `source_read::SOURCES` (`rust-spike/host-jobs/src/source_read.rs`) and add an **Email** switch under **Settings → Briefings → Check-in sources** (`/settings/briefings`, `modules/briefings/moss.module.json:394`).
4. Heartbeat (`rust-spike/host-jobs/src/heartbeat.rs`) handles deduplication (`app.heartbeat_findings`), per-sender/topic mutes, quiet hours, Main-chat delivery, and **phone + browser Web Push** (`chat.heartbeat-notify` is already wired).

- **How soon after arrival:** Sync latency + 30- or 60-minute check-in frequency (~25–45 min typical with current sync; ~15–30 min typical with provider push).
- **Where the user is told:** Short message from Moss in **Main chat**, plus phone push, desktop alert, and in-app bell. Tapping opens the chat message so the user can immediately reply *"draft an answer"* or mute that topic.
- **Extra model calls beyond understanding:** Up to 6 heartbeat generation attempts/day (`DAILY_ATTEMPTS = 6`, shared with Calendar/Tasks/etc., only on beats with new items).
- **Settings:** Existing **Settings → Briefings → Moss check-ins** (on/off, 30m/60m frequency, new **Email** switch, muted topics) + existing **Quiet hours**.
- **Pros:** Best action loop — Moss literally *"brings it up"* in Main chat where you can reply right away; reuses 100% of existing push, mute, quiet-hours, and budget code with no changes to `module-host`'s notification pipeline.
- **Cons:** Slower than immediate arrival (30–60 min heartbeat cadence); requires Moss check-ins to be turned on; shares the 6 daily check-in attempts with other sources; adds heartbeat LLM calls.

### Option C: On-arrival understanding + fix and render Proactive Alert Cards on Today

**What changes:**
1. Add the shared `email-understand` job + sync trigger on `email_upserted > 0`.
2. Update `modules/email/src/providers.rs` (`collectMonitorSignals`) to read persisted AI `signals.actionability` / `signals.pendingJudgement` instead of English keyword matching, and pass priority hints in `rust-spike/shell/app/src/proactive_sources.rs` so high-confidence important emails score `>= 65` (`high` band in `usefulness-rules/src/priority.rs`).
3. Enqueue `proactive.scan-source` (`reason: "source-sync"`) after understanding finishes.
4. Build the missing Today UI component in `rust-spike/shell/ui/src/today.rs` to render `GET /api/me/proactive-cards` (with Dismiss / Reply actions).

- **How soon after arrival:** Sync latency + understanding time (if triggered on `source-sync`), or up to 45 min on the 30-min scan cron.
- **Where the user is told:** Cards on the **Today** screen only (passive — no phone push, desktop alert, or chat message unless paired with Option A).
- **Extra model calls beyond understanding:** **0.**
- **Settings:** Reuses **Settings → Briefings → Alert cards** (`/settings/briefings`, `modules/briefings/moss.module.json:394`: `Automatic email alerts`, `Cards a day`, `Quiet hours`).
- **Pros:** Fixes the currently broken email proactive-card pipeline and gives Today live daytime visibility between briefings.
- **Cons:** Largest change (new Today UI + priority-scorer calibration) and still does not alert the user away from the Today page.

---

## 5. Getting push updates of new email (provider research)

Waiting up to 15 minutes for a poll cron works as a baseline, but true near-real-time arrival requires matching each provider's push or delta model to **a self-hosted Moss server with no public web address**.

> **Rust Moss architecture note:** WASM module jobs are short-lived and stateless (`callLimitMs` ≤ 120 s), and `modules/connectors/host/` currently only runs short request-scoped `Ports::invoke` calls (it spawns no long-lived background tasks today). Supporting any persistent outbound push listener (**Gmail Pub/Sub StreamingPull**, **IMAP `IDLE`**, or **JMAP `EventSource` SSE**) is therefore a **new host-managed background service** in the Rust server (e.g. a supervised Tokio task started alongside `Worker` and `HostJobs` in `rust-spike/shell/app/` that reads sealed credentials through Connectors' host store). When a push event arrives, that watcher simply enqueues the existing `connectors:google-sync` (mail-only) or `connectors:imap-sync` job, which writes to `app.email_messages` and triggers `email-understand`.

### Comparison across providers

| Provider / Protocol | Works with no public web address? | Scopes / Setup needed | Typical arrival speed | Limits & Quotas | Cost |
| --- | --- | --- | --- | --- | --- |
| **Gmail — `users.watch` + Cloud Pub/Sub Pull / StreamingPull** *(supported in Moss today via REST)* | **Yes** (outbound gRPC `StreamingPull` or HTTPS `Pull` to `pubsub.googleapis.com`; *Push* subscription would need a public HTTPS webhook) | Gmail: existing `gmail.modify` (or `gmail.readonly`) already works — no new Gmail scope. GCP: user creates a Cloud Pub/Sub topic + pull subscription in their Google Cloud project (alongside their Desktop OAuth client) and configures the subscription name in Moss, enables the Cloud Pub/Sub API, links a **Cloud Billing account**, grants `gmail-api-push@system.gserviceaccount.com` `roles/pubsub.publisher`, and provides subscriber auth (`https://www.googleapis.com/auth/pubsub` scope or a service-account key with `roles/pubsub.subscriber`). Re-call `users.watch()` every **≤7 days** (daily recommended). | **~1–5 seconds** typically (payload carries only `{emailAddress, historyId}`; Moss follows up with `users.history.list`). Google's push guide explicitly warns notifications can be delayed or dropped and recommends polling for apps running on a user's own device. | Watch max lifetime **7 days**. Max **1 notification/sec/user** (excess dropped). Gmail API: **1,200,000 units/min/project**, **6,000 units/min/user** (`users.watch` = 100, `history.list` = 2, `messages.list` = 5, `messages.get` = 20 metadata / 60 full). Pub/Sub: 1 KiB min billing unit/request; 24 h free retention. | Gmail API **$0**. Pub/Sub Always Free tier: **10 GiB/month** throughput (publish + deliver), then $40/TiB (~$0.039/GiB). A 200-msg/day inbox uses **<15 MiB/mo → $0/mo**, *but requires a Cloud Billing account on file*. |
| **Gmail — Fast mail-only `users.history.list` poll** *(reuses existing `google_sync.rs` mail phase)* | **Yes** (outbound HTTPS only) | **None beyond today's Google Desktop OAuth** (`gmail.modify` or `gmail.readonly`). Zero Pub/Sub, zero billing card. Runs mail-only (`calendar_on = false`, leaving calendar on its 15-min schedule). | **~1 min average** (on a 2-minute poll) | `history.list` costs **2 quota units** — 720 checks/day = **1,440 units/day** (~0.017% of a single user's 6,000/min quota). `404` on expired `historyId` falls back to full sync. | **$0** (no billing account required) |
| **Microsoft 365 — Graph Change Notifications (Webhook)** *(Outlook mail not yet in Moss)* | **No** (requires public `https://` URL with CA-trusted cert answering `validationToken` handshake within 10 s) | Entra app registration, delegated `Mail.Read` (or `Mail.ReadBasic` for headers only) + `offline_access` (work tenants may need admin consent). `POST /subscriptions` + `PATCH` renewal before expiry. | **Under 1 minute on average, up to 3 minutes maximum** per Microsoft's official subscription latency table (Microsoft also recommends hybrid delta sync for missed events). | Max expiry: **10,080 min (~7 days)** for basic notifications (`includeResourceData: false`), **1,440 min (24 h)** for rich notifications. Per-mailbox subscription limits apply (see Microsoft Graph limits). Webhook must reply within **10 s**. Outlook throttling: **10,000 req / 10 min** & **4 concurrent req** per app+mailbox. | **$0** from Microsoft Graph for standard Outlook mail notifications (requires public HTTPS hosting/tunnel). |
| **Microsoft 365 — Graph → Azure Event Hubs** | **Yes** (Moss pulls outbound from Event Hubs; no public webhook) | Azure subscription + Event Hubs namespace + Azure Key Vault (or Entra RBAC). **Caveat:** Microsoft's Event Hubs delivery guide targets high-throughput app ingestion and does **not** explicitly document Outlook mail with delegated `Mail.Read` (treat delegated-mail Event Hubs support as unverified). | **Under 1 minute on average, up to 3 minutes maximum** (same Graph subscription delivery pipeline) | Same Graph subscription lifetimes (≤7 days) and Outlook throttling caps. | Graph **$0**, but **paid Azure infrastructure**: Event Hubs Basic starts at **$0.015/hr (~$11/month per throughput unit)** + Key Vault/storage fees (Standard tier costs more). |
| **Microsoft 365 — Graph Delta Query polling (`/messages/delta`)** | **Yes** (outbound HTTPS only) | Same `Mail.Read` (or `Mail.ReadBasic`) + `offline_access`. Zero webhook, zero Azure resources. | **~1–1.5 min average** (on a 2–3 min poll) | Same **10,000 req / 10 min** & **4 concurrent req** per app+mailbox. Polling every 2 min uses 5 req / 10 min (<0.05% of limit). Tracks incremental adds/edits/deletes via `@odata.deltaLink`. | **$0** |
| **Plain IMAP — `IDLE` (RFC 2177)** *(Yahoo, Proton Bridge, iCloud, Fastmail in Moss today)* | **Yes** (outbound persistent TLS/TCP port 993, or `127.0.0.1:1143` for Proton Bridge) | **Existing app passwords / Bridge credentials** (`modules/connectors/host/src/imap.rs`). New host watcher checks `CAPABILITY` for `IDLE`, holds 1 socket per `INBOX`, wakes on `* <n> EXISTS`. | **~1–5 seconds** typically (when server pushes `EXISTS` on delivery) | Must send `DONE` and re-issue `IDLE` at least every **29 minutes** (RFC 2177 / 30-min inactivity logout; refresh every **20 min** in practice for NAT). Monitors **1 folder per connection**. Provider operational notes (from client experience, as exact caps are largely unpublished): **Proton Bridge** (local loopback, reliable); **Fastmail** (reliable); **iCloud** (works on port 993, can throttle multiple concurrent clients); **Yahoo** (strict concurrent-connection limits and frequent `LIMIT`/disconnect errors). | **$0** |
| **JMAP Push — `EventSource` SSE (RFC 8620 §7.3)** *(not yet in Moss; Fastmail uses IMAP today)* | **Yes** (outbound HTTPS `GET` to `eventSourceUrl?types=Email&closeafter=no&ping=60` — no public address; *`PushSubscription` §7.2 would need a public webhook*) | Fastmail **Bearer API token** (Settings → Privacy & Security → Manage API tokens, scoped to `urn:ietf:params:jmap:mail`) or OAuth 2.0. Discover `apiUrl`/`eventSourceUrl` via `GET /jmap/session`; sync deltas via `Email/changes`. | **~1–3 seconds** typically (one stream watches **all folders**, with server-side burst coalescing) | Server advertises exact limits in Session capabilities (`maxSizeRequest`, `maxConcurrentRequests`, `maxObjectsInGet`, etc.). `ping` keeps NAT alive. Fastmail notes API tokens are **not available on Basic plans**. | **$0 API fee** (included in eligible non-Basic Fastmail plans; open IETF standard). |

### Official documentation cited

- **Gmail Push & Pub/Sub:**
  - Gmail API Push Notifications: https://developers.google.com/workspace/gmail/api/guides/push
  - Gmail API Usage Limits & Quotas: https://developers.google.com/workspace/gmail/api/reference/quota
  - Google Cloud Pub/Sub Pull & StreamingPull: https://cloud.google.com/pubsub/docs/pull
  - Google Cloud Pub/Sub Pricing (10 GiB/mo Always Free): https://cloud.google.com/pubsub/pricing
- **Microsoft 365 / Graph:**
  - Microsoft Graph Change Notifications Overview: https://learn.microsoft.com/en-us/graph/change-notifications-overview
  - Subscription resource & maximum expiration times / latency: https://learn.microsoft.com/en-us/graph/api/resources/subscription
  - Change notifications through Azure Event Hubs: https://learn.microsoft.com/en-us/graph/change-notifications-delivery-event-hubs
  - Delta query for Outlook messages: https://learn.microsoft.com/en-us/graph/delta-query-messages
  - Outlook service throttling limits: https://learn.microsoft.com/en-us/graph/throttling-limits
  - Azure Event Hubs pricing: https://azure.microsoft.com/en-us/pricing/details/event-hubs/
- **IMAP `IDLE`:**
  - IETF RFC 2177 (IMAP4 `IDLE` command — 29-minute keepalive rule): https://datatracker.ietf.org/doc/html/rfc2177
  - IETF RFC 9051 (IMAP4rev2 — 30-minute inactivity timeout): https://datatracker.ietf.org/doc/html/rfc9051
  - Apple iCloud Mail server settings: https://support.apple.com/en-us/102525
  - Fastmail IMAP setup: https://www.fastmail.com/help/articles/1500000278342
  - Proton Mail Bridge: https://proton.me/mail/bridge
- **JMAP Push:**
  - IETF RFC 8620 Section 7 (JMAP Push, §7.2 `PushSubscription`, §7.3 `EventSource`): https://datatracker.ietf.org/doc/html/rfc8620#section-7
  - IETF RFC 8621 (JMAP for Mail): https://datatracker.ietf.org/doc/html/rfc8621
  - Fastmail Developer API (JMAP): https://www.fastmail.com/dev/
  - Fastmail API Tokens & Plan Eligibility: https://www.fastmail.com/help/articles/5254602856719

### Recommended approach per provider + fallback poll interval

| Provider | Recommended primary mechanism (self-hosted, no public URL) | Fallback poll interval | Why |
| --- | --- | --- | --- |
| **Gmail** *(in Moss today)* | **Step 1 (default for everyone):** Mail-only incremental `users.history.list` poll every **2 minutes** (`calendar_on = false`, leaving calendar on its 15-min schedule). **Step 2 (optional near-instant upgrade):** `users.watch` + Cloud Pub/Sub **StreamingPull** (with daily watch renewal) via the new host watcher. | **15 minutes** (when Pub/Sub StreamingPull is active; 2-min poll is already self-healing when Pub/Sub is off) | Matches Google's own recommendation for single-device/installed apps: every Moss user gets ~1-min average latency with **$0 cost, zero GCP billing card, and zero extra setup** right away; power users who want near-instant push can opt into Pub/Sub pull without exposing a public URL. |
| **IMAP — Proton Bridge, iCloud, Fastmail (today)** *(in Moss today)* | Persistent host-side **IMAP `IDLE`** watcher on `INBOX` (`DONE` + re-`IDLE` every **20 minutes**, exponential backoff on drop) | **15 minutes** (existing `imap-sync` cron catches silent NAT drops and missed `EXISTS`) | Near-instant, $0, works with existing credentials and no public address once the host watcher service exists. |
| **IMAP — Yahoo Mail** *(in Moss today)* | Persistent host-side **IMAP `IDLE`** watcher on `INBOX` (strict single connection per account) with **automatic degrade to polling** if Yahoo throws repeated `LIMIT` / socket drops | **15 minutes** while `IDLE` is healthy; **5 minutes** if degraded to polling | Protects against Yahoo's strict concurrent-connection caps while keeping arrival timely. |
| **Fastmail (future native JMAP)** *(not yet in Moss)* | **JMAP `EventSource` SSE** (`types=Email&closeafter=no&ping=60`) + `Email/changes` delta sync via the host watcher | **15 minutes** (`Email/changes` reconciliation on reconnect / missed stream frames) | Cleaner than IMAP `IDLE` (watches all folders on one HTTPS stream, no 29-min socket dance, true delta state strings), $0 API fee on eligible plans, no public URL. |
| **Microsoft 365 / Outlook Mail** *(not yet in Moss)* | **Microsoft Graph Delta Query** (`/me/mailFolders('Inbox')/messages/delta`) every **2–3 minutes** | **15 minutes** full/delta reconciliation if optional public-URL webhooks are later enabled | Works without a public HTTPS endpoint or ~$11+/mo Azure Event Hubs (and avoids unverified delegated-mail Event Hubs setup), matches Graph's <1–3 min webhook latency closely, stays at <0.05% of Outlook's 10,000 req/10 min cap, and costs $0. |

---

## 6. Overall recommendation

1. **First (small, high-value v1 — Option A + 2-minute mail-only Gmail poll):**
   - Ship the shared **`email-understand` on-arrival job** triggered whenever `google-sync` or `imap-sync` inserts new mail (`email_upserted > 0`), with the 24-hour recency filter, daily cap, and `alertedAt` watermark.
   - Ship **Option A** (direct `notify.post` from `modules/email` + wiring `module-host`'s `notify` path to enqueue Web/phone push, respecting quiet hours and `notifications:email`).
   - Add a **2-minute mail-only `history.list` sync** for Gmail (`calendar_on = false`, leaving Google Calendar on its 15-minute schedule) — zero new background-watcher infrastructure, ~1-min average latency, <0.02% of Gmail per-user quota.
   - *Or pick **Option B** instead of Option A* if the owner prefers Moss to bring up important emails conversationally in **Main chat** (so they can immediately ask Moss to draft a reply or mute a topic) and is fine with a 30-minute check-in rhythm.
2. **Second (new host-side push watcher for IMAP & optional Gmail/JMAP):**
   - Add the supervised host-side watcher service in `rust-spike/shell/app/` starting with **IMAP `IDLE`** (20-min re-`IDLE`, 15-min fallback poll) for Proton Bridge / iCloud / Fastmail / Yahoo.
   - Add optional **Gmail `users.watch` + Pub/Sub StreamingPull** (daily renewal, 15-min fallback poll) for users willing to configure a Pub/Sub topic and billing in their GCP project.
   - When native **Fastmail JMAP** and **Microsoft 365 Mail** connectors are built, use **JMAP `EventSource` SSE** (15-min fallback) and **Graph Delta Query every 2–3 minutes** respectively.

Whichever option is chosen, its implementation PR will update `modules/email/moss.module.json` (and any touched app-map declarations) in the same PR.
