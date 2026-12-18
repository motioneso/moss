# Email Read on Arrival & Daytime Alerts — Design Proposal (F141)

**Date:** 2026-12-17
**Status:** Proposed — awaiting option choice before building
**Scope:** Rust Moss (`modules/email/`, `modules/connectors/`, `rust-spike/`)

> Goal: *"Moss should really be reading the emails as they come in and bring up the important ones throughout the day, not just twice."*

---

## 1. Why email understanding only runs at ~07:00 and ~19:00 today

The short answer: **nothing schedules or triggers the email understanding pass when new mail arrives.** The ~07:00 and ~19:00 runs come directly from the morning and evening briefings, not from an email schedule.

### How mail is fetched today

Mail sync already runs every 15 minutes for every connected account, but stops after writing raw cached rows into `app.email_messages` (with `summary = NULL` and `signals = {}`):

| Path | File | Schedule / Trigger | Calls understanding? |
| --- | --- | --- | --- |
| Gmail sync | `modules/connectors/src/google_sync.rs` (`CRON = "*/15 * * * *"`) | Every 15 minutes (UTC) per account; `google-sync-sweep` every 30 min only restarts failed accounts | **No** (`finish()` saves sync state and stops) |
| IMAP sync | `modules/connectors/src/mail_sync.rs` (`CRON = "*/15 * * * *"`) | Every 15 minutes (UTC) per account | **No** (`finish()` saves sync state and stops) |
| Manual "Refresh email" | `modules/connectors/src/refresh.rs`, `rust-spike/shell/ui/src/email_refresh.rs` | On button click on Today | **No** |
| Email monitor | `modules/connectors/src/monitors.rs` (`EMAIL_CRON = "*/15 * * * *"`) | Every 15 minutes (UTC) per account | **No** — reads cached rows only (`list_saved`), counts saved actionable triage, and writes a health row with `created: 0` |

### What actually invokes `modules/email/host/src/understand.rs`

1. **Batch understanding has zero callers.** `modules/email/src/lib.rs` exposes both the public API `understandMessages` and the HTTP route `POST /understand`, which run `understand::pass::run()` against `email.understand` (`modules/email/host/src/understand.rs`) and save `summary` and `signals` back to `app.email_messages`. However:
   - `modules/email/moss.module.json` declares `"jobs": {}`, and `modules/email/src/lib.rs` has no `"job"` handler.
   - Nothing in `modules/` or `rust-spike/` calls `understandMessages` or `POST /understand` outside tests.
   - As a result, synced mail sits in `app.email_messages` unanalysed indefinitely.

2. **The ~07:00 and ~19:00 runs come from morning and evening briefings.**
   - `modules/briefings/src/schedule.rs` defaults scheduled briefings to **`07:00`** (morning) and **`19:00`** (evening) in the owner's timezone (`briefings-run`).
   - Both briefings call `modules/briefings/src/gather.rs` → `connectors.listEmailContext` (`modules/connectors/src/email_context.rs`).
   - For **Gmail**, `email_context::list` fetches live inbox mail (`in:inbox newer_than:7d`, up to 30 messages), sees no saved triage decision on the cached rows, and falls back to live triage: it calls `email.emailTriageContext` (which hits `modules/email/host/src/understand.rs` with `contextOnly: true` for today's date and own addresses) and then `email.triageMessage` (`modules/email/src/understand/pass.rs`).
   - Two major side effects of this path:
     - It is capped at **at most 2 messages (`TRIAGE_CAP = 2`) and 1.5 seconds (`TRIAGE_BUDGET_MS = 1500`)** per read (`modules/connectors/src/email_context.rs`), so almost all mail goes untriaged.
     - `triageMessage` **never writes its result back to `app.email_messages`**, so the work is discarded after the briefing.
   - For **IMAP**, `email_context::list` reads only the cache (`from_cache`) and makes **zero** model calls — IMAP mail is never triaged at all.

3. **The rare runs at other times** come from:
   - Chat invoking the `email.listVisibleMessages` tool (`modules/connectors/src/lib.rs` → `email_context::list`, hitting the same 2-message / 1.5 s unpersisted live path).
   - Manually re-running a briefing (`POST /definitions/:id/run` or the `briefings.rerun` chat tool).
   - `commitments:commitments-email-judgement` (`modules/commitments/src/judge.rs`) also calls `email.emailTriageContext`, though nothing in Rust Moss calls `commitments.requestThreadJudgement` on mail arrival yet.

---

## 2. What exists today for raising something during the day

Rust Moss already has four daytime surfaces, with clear differences in what `modules/email` can reach today:

| Surface | Where it lives | Reaches phone / desktop / app? | What `modules/email` can use today | Key gaps today |
| --- | --- | --- | --- | --- |
| **Module notifications (`notify` port)** | `rust-spike/module-host/src/notifications.rs`, `rust-spike/shell/app/src/notifications.rs`, `rust-spike/shell/app/src/desktop_notices.rs` | In-app bell, desktop alerts, and notification email digest. **Not** Web/phone push yet. | Not yet declared in `modules/email/moss.module.json`, but `briefings`, `wellness`, and `news` already use it. Built-in per-module mute (`notifications:<module>`), quiet-hours deferral (`deferred_until`), and `eventKey` upsert. | (1) `module-host/src/notifications.rs::post` does **not** enqueue `notifications.push.deliver`, so module posts never reach phones/browsers via Web Push. (2) Re-posting an existing `eventKey` clears `notification_reads`, so callers must guard against re-posting already-alerted messages. |
| **Web / phone push** | `rust-spike/push/src/lib.rs`, `rust-spike/host-jobs/src/push_jobs.rs`, `rust-spike/host-jobs/src/chat_jobs.rs` | Phone & browser Web Push (`app.push_subscriptions`), respecting `notifications:sensitivity` (`quiet`/`balanced`/`proactive`), per-module toggles, and quiet-hours summary batching (`notifications.push.summary`). | Only host jobs calling `chat_jobs::notify()` enqueue push today (`reminders`, `heartbeat`, long chat turns, upgrade notices). | Needs either a small post-commit push enqueue hook in `module-host`'s `notify` path, or routing alerts through a host job / Heartbeat. |
| **Proactive chat messages (Moss check-ins / Heartbeat)** | `rust-spike/host-jobs/src/heartbeat.rs`, `rust-spike/host-jobs/src/source_read.rs` | Posts a short message to **Main chat** + triggers bell, desktop, and **phone Web Push** (`chat.heartbeat-notify`), with per-item/topic mute and a 6/day beat cap. | Not wired: `source_read::SOURCES` only covers `calendar`, `tasks`, `memory` (commitments), `sports`, and `news`. `email` has no `heartbeatWindow` tool. | Runs on a 30- or 60-minute cadence (not immediately on arrival) and spends an extra heartbeat LLM call per active beat. |
| **Today screen (`/today`)** | `rust-spike/shell/ui/src/today.rs`, `modules/briefings/src/today.rs`, `rust-spike/host-jobs/src/proactive_scan.rs`, `rust-spike/module-host/src/proactive_cards.rs` | In-app Today page only (passive; no push or desktop alert). | `proactive.scan-source` already runs every 30 min for `email` (`automaticEmailAlerts` defaults to **on**) and calls `email.collectMonitorSignals`, with quiet hours and caps (1/hr, 3/day email, 8/day total). | Three blockers keep email cards from ever appearing: (1) `modules/email/src/providers.rs` uses raw English keyword matching instead of AI triage; (2) `proactive_sources.rs` passes empty `Hints::default()`, so `usefulness-rules/src/priority.rs` caps email signals at score **20** (max **40** with anchors), which can **never** reach the `high` band threshold (**65**) required by `proactive_scan.rs`; (3) `rust-spike/shell/ui/src/today.rs` does not render `/api/me/proactive-cards` yet. Meanwhile, Today's Briefings Catch-up section only reflects the 07:00 morning briefing snapshot. |

Also note two practical constraints in `modules/email`:
- **No Email inbox screen yet:** `modules/email/moss.module.json` only serves `/settings/email`. Clicking a daytime email notification needs a useful destination (e.g., Main chat where Moss can summarize or draft a reply, or a small "Important mail" section on `/today`).
- **Call timeout:** `modules/email/moss.module.json` currently omits `callLimitMs` and inherits the 5-second default (`rust-spike/module-host/src/runtime.rs`). Any background understanding job making model calls needs `callLimitMs: 30000`–`60000` (within `MAX_CALL_LIMIT_REQUEST_MS = 120_000`), matching `briefings` and `commitments`.

---

## 3. Shared foundation (needed by all options): read new mail on arrival

Before choosing where to raise alerts, **every option needs the same small core fix** so cached mail is actually understood soon after it arrives:

1. **Add an `email-understand` job to `modules/email`**
   - Declare `jobs` capability (`enqueue-options`), an `email-understand` job, and `callLimitMs: 45000` in `modules/email/moss.module.json`.
   - Handle `"job"` in `modules/email/src/lib.rs` by running `understand::pass::run(host, limit = 10)` on pending messages received within the last **24 hours** (so enabling this does not burn model calls on old historical mail).
   - If pending recent messages remain after a batch of 10 (and under a daily safety cap, e.g. 200 messages/day), self-enqueue a continuation job — the same chunked pattern `google-sync` and `imap-sync` already use.
2. **Trigger it from Connectors when new mail lands**
   - Expose a small `enqueueUnderstand` public API on `email` (idempotent per owner per 1-minute window so multi-chunk or multi-account syncs coalesce into one pass).
   - Call `email.enqueueUnderstand` at the end of `google_sync::finish` (`modules/connectors/src/google_sync.rs`) and `mail_sync::finish` (`modules/connectors/src/mail_sync.rs`) **whenever `email_upserted > 0`** (covering scheduled syncs and manual "Refresh email" alike).
3. **Immediate side benefits (even before alerts)**
   - Both **Gmail and IMAP** mail get persisted `summary` and `signals` in `app.email_messages`.
   - Morning and evening briefings immediately get full pre-computed triage across all 30 messages instead of burning live budget on 2 unsaved Gmail messages.

### How soon after arrival?
- Sync already runs every **15 minutes** (`*/15 * * * *`), so new mail lands in cache **0–15 minutes** (average **~7.5 min**) after reaching the mailbox.
- Chaining `email-understand` right after `email_upserted > 0` adds **~5–30 seconds**.
- **End-to-end latency: ~1–16 minutes (average ~8 minutes)** without changing sync cadence. (If faster is wanted later, tightening sync cron to `*/5 * * * *` brings the average to ~3 minutes as a separate small tweak.)

### Model call cost per day for a busy inbox

`modules/email/src/understand/pass.rs` already uses a three-stage funnel:
- **0 calls:** own sent messages (`own_sent`) and regex-matched sign-in codes (`SignInCode::HandsOver`).
- **1 small structured call** (`SORTING_TOKENS = 200` output tokens, six 0–1 probabilities via `sorting.rs`): settles clear marketing/noise, receipts/confirmations, FYI, and clear actionable categories.
- **+1 chat call** (`EXTRACT_TOKENS = 1500` output tokens): only when `sorting::decide` lands in the unsure band (`0.35..=0.65`) or fails to parse.

Estimated daily model calls (assuming ~10% own-sent/OTP, ~70% settled by the small sorting call, ~20% needing the chat fallback):

| Daily inbox volume | Small structured calls (≤200 tok) | Chat extract calls (≤1500 tok) | Typical total calls/day | Worst-case ceiling (if sorting always unsure) |
| --- | --- | --- | --- | --- |
| 30 emails / day | ~27 | ~6 | **~33 calls / day** | 60 |
| 100 emails / day (busy) | ~90 | ~20 | **~110 calls / day** | 200 |
| 200 emails / day (very busy) | ~180 | ~40 | **~220 calls / day** | 400 |

Note one detail in `modules/email/src/understand/sorting.rs`: when the fast sorting model settles `needs_reply`, `needs_action`, or `time_sensitive_info`, it stores `summary: None` and `pendingJudgement: true`. Raising a daytime alert on those few important emails (~5–15/day) either uses the sanitized sender + subject with **0 extra calls**, or runs one concise summary call only for alerted messages (+5–15 calls/day). A hard daily understanding cap (e.g. 200 messages/day) plus the 24-hour recency filter prevents runaway spend during imports or mailing-list bursts.

### Anti-nagging rules (shared across all options)

- **Strict importance bar:** Alert only when `actionability.category` is `needs_reply`, `needs_action`, or `time_sensitive_info`, with high confidence (e.g. `>= 0.70`), not bulk/marketing, not OTP, not own-sent, not already answered by the owner (`threadLastSender` is not an own address), and not suppressed in `app.email_action_suppression`. Never alert on `fyi`, `receipt_or_notice`, `noise`, `waiting_on_someone`, or `unknown`.
- **One alert per message (and per thread burst):** Record an explicit `alertedAt` marker in `signals` (or an owner-scoped watermark) before/with posting, and only alert messages received within the last **2–4 hours** (never backlog). Because `module-host/src/notifications.rs` resets `notification_reads` on `eventKey` conflict, the watermark ensures an already-alerted message is never re-posted. If multiple messages arrive in the same thread within one sync, alert once for the thread.
- **Quiet hours:** Reuse the owner's canonical Profile quiet hours (`quiet_hours::window`, default `22:00`–`07:00` in owner timezone). Understanding still runs overnight so morning briefings are ready at 07:00, while daytime alerts defer (`deferred_until`) until quiet hours end and roll into one "while you were away" push summary (`notifications.push.summary`).
- **Rate limits:** At most 1 email alert per hour (coalescing multiple important emails from the same sync into one notification) and a daily budget (e.g. 3–6/day, reusing the existing `proactive.monitoring.v1` email cap or heartbeat's 6/day allowance).
- **Lock-screen / push-relay privacy:** Web Push payloads travel through third-party push relays (Apple/Google/Mozilla). Keep push payloads metadata-light (e.g. sender display name + short reason, or generic *"Important email needs a reply"*, never email body excerpts), with full context shown only inside Moss.

---

## 4. Three options for raising important emails during the day

### Option A (Recommended): On-arrival understanding + direct notification with Web/phone push

**What changes:**
1. Add the shared `email-understand` job + sync trigger on `email_upserted > 0`.
2. Add the `notify` capability to `modules/email/moss.module.json`. When `email-understand` finishes a batch and finds newly arrived important messages not yet alerted, post **one** coalesced notification via `notify.post` (`eventKey = "email-important:<message_id>"` for a single email or batch key, guarded by the `alertedAt` watermark so it never repeats or un-reads).
3. Add a small post-commit push enqueue hook to `rust-spike/module-host/src/notifications.rs` (wired through `HostJobs` / `Queue`) so module notifications also enqueue `notifications.push.deliver` (or `notifications.push.summary` during quiet hours), respecting `notifications:sensitivity` and `notifications:email`.
4. **Where it opens:** Because `modules/email` has no inbox screen yet, clicking the notification opens `/chat` (or `/today` once a live "Important mail today" block is added).

- **How soon after arrival:** ~1–16 minutes (average ~8 min).
- **Where the user is told:** Phone push, browser/desktop notification, and in-app notification bell.
- **Extra model calls beyond understanding:** **0.**
- **Settings:** One simple toggle on **Settings → Email**: *"Notify me during the day for important email"* (wired to `notifications:email` / the existing `automaticEmailAlerts` flag, default on), plus the existing **Quiet hours** and **Alert sensitivity** in Settings → Alerts.
- **Pros:** Smallest code footprint; fastest arrival-to-alert latency; immediately reaches phone, desktop, and bell; fixes Web Push for other notifying modules (`briefings`, `wellness`) as a side benefit.
- **Cons:** Notification click lands on `/today` or `/chat` rather than a dedicated email detail view; no conversational "draft a reply" button inside the alert itself unless opened in chat.

---

### Option B: On-arrival understanding + add Email to Moss Check-ins (Heartbeat in Main chat)

**What changes:**
1. Add the shared `email-understand` job + sync trigger on `email_upserted > 0`.
2. Add an `email.heartbeatWindow` read tool on `modules/email` returning recently triaged important messages (last 24h, capped, with stable `entityKey` = thread/message id and `episodeKey` = latest message id).
3. Add `"email"` to `source_read::SOURCES` (`rust-spike/host-jobs/src/source_read.rs`) and add an **Email** switch under Settings → Briefings → Check-in sources.
4. Heartbeat (`rust-spike/host-jobs/src/heartbeat.rs`) automatically handles deduplication (`app.heartbeat_findings`), per-sender/topic mutes, quiet hours, Main-chat delivery, and **phone + browser Web Push** (`chat.heartbeat-notify` is already wired!).

- **How soon after arrival:** Up to 15 min sync + 30 or 60 min check-in frequency = **~25–45 min typical (up to 75 min worst case)**.
- **Where the user is told:** As a short message from Moss in **Main chat**, plus phone push, desktop alert, and in-app bell. Tapping the alert opens the exact chat message so the user can immediately reply *"draft an answer"* or mute that topic.
- **Extra model calls beyond understanding:** Up to 6 heartbeat model calls/day (shared with Calendar/Tasks/etc., only on beats where new items arrived).
- **Settings:** Existing **Moss check-ins** (on/off, 30m/60m frequency, new **Email** source toggle, muted topics) + existing **Quiet hours**.
- **Pros:** Best action loop — Moss literally *"brings it up"* in Main chat where you can act on it right away; reuses 100% of existing push, mute, quiet-hours, and budget machinery with zero changes to `module-host`'s notification pipeline.
- **Cons:** Slower than immediate arrival (30–60 min heartbeat cadence); requires Moss check-ins to be turned on; shares the 6/day check-in budget with other sources; adds heartbeat LLM calls.

---

### Option C: On-arrival understanding + fix and render Proactive Alert Cards on Today

**What changes:**
1. Add the shared `email-understand` job + sync trigger on `email_upserted > 0`.
2. Update `modules/email/src/providers.rs` (`collectMonitorSignals`) to read persisted AI `signals.actionability` instead of English keyword matching, and pass priority hints in `rust-spike/shell/app/src/proactive_sources.rs` so high-confidence important emails score `>= 65` (`high` band in `usefulness-rules/src/priority.rs`).
3. Enqueue `proactive.scan-source` (`reason: "source-sync"`) after understanding finishes.
4. Build the missing Today UI component in `rust-spike/shell/ui/src/today.rs` to render `GET /api/me/proactive-cards` (with Dismiss / Reply actions).

- **How soon after arrival:** ~1–16 minutes (if triggered on `source-sync`), or up to 45 min on the 30-min scan cron.
- **Where the user is told:** Cards on the **Today** screen only (passive — no phone push, no desktop alert, no chat message unless also paired with Option A).
- **Extra model calls beyond understanding:** **0.**
- **Settings:** Reuses the existing **Settings → Briefings → Alert cards** panel (`Automatic email alerts`, `Cards a day`, `Quiet hours`).
- **Pros:** Fixes the currently broken email proactive-card pipeline and gives Today live daytime visibility between briefings.
- **Cons:** Largest change (requires new Today UI work + priority-scorer calibration) and still does not interrupt or notify the user when they aren't looking at Today.

---

## 5. Recommendation

**Start with Option A** if the priority is the **smallest, fastest change** that reads mail on arrival (~8 min average) and pings phone, desktop, and the bell with zero extra model calls.

**Pick Option B instead** if the user prefers Moss to **bring up important emails conversationally in Main chat** (so they can immediately say *"draft a reply"* or mute a sender/topic) and is happy with a 30-minute check-in rhythm.

Either way, **Phase 1 (the shared `email-understand` on-arrival job)** is identical and unlocks persisted triage for both Gmail and IMAP, fixes briefings, and lets us layer Option B or Option C on top cleanly later without throwing away any work. When the chosen option is built, its implementation PR will update `modules/email/moss.module.json` (and any touched app-map metadata) in the same PR.
