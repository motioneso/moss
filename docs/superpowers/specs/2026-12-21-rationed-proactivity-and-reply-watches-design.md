# Rationed Proactivity, Routines and Reply Watches

- **Status:** **Draft design spec for Ben's approval.** No product code is written here.
- **Task:** JS-737
- **Date:** 2026-12-21
- **Repo:** `~/Jarv1s`, verified against `main` at `4b957a15b`
- **References:**
  - 2026-12-20 Claude Duet capabilities survey, "Proactive loops" (coordinator notes, not in repo)
  - `docs/superpowers/specs/2026-10-25-moss-heartbeat.md` (approved check-ins and Ben's rulings)
  - `docs/superpowers/specs/2026-12-17-email-on-arrival-design.md` (approved email alerts)
  - `docs/superpowers/specs/2026-12-18-moss-as-agent-harness-design.md` §2.4 (draft scheduled runs)
  - `docs/superpowers/plans/2026-12-21-moss-daily-work-cutover-plan.md` (Stage 2B builds on this)
- **Scope:** Rust Moss (`rust-spike/host-jobs`, `rust-spike/module-host`, `modules/briefings`,
  `modules/email`, `modules/calendar`, `modules/connectors`), host SQL in `packages/chat/sql/`,
  app map declarations. No legacy TypeScript server work.

Every code claim carries a mark: **read in code** (seen at `4b957a15b`), **stated** (in a repo
doc), or **searched, not found**.

---

## 1. What Ben gets

Moss stops being a set of separate voices that each decide on their own when to speak. One
allowance governs every message Moss sends without being asked. Quiet hours and a weekend choice
hold all of it. Anything that can wait goes into the next briefing instead of a ping. Ben can tell
Moss to run a job on a schedule until some end point, and to watch for a named person's reply
across mail and calendar.

## 2. Decision needed first: this reverses an approved ruling

The task asks for about two unasked nudges a day. The approved check-in spec says the opposite.

> Ben ruled 2026-10-25 that the heartbeat has **no message cap of its own**. An important finding
> is never held back because earlier messages went out. (stated, `2026-10-25-moss-heartbeat.md`,
> "Durable memory, suppression and limits" and ruling 2)

That spec's research note also says Duet documents no cap. The 2026-12-20 survey says Duet rations
check-ins to about two a day. The newer survey is first-hand from Ben's own Duet, so it supersedes
the note, but the ruling is Ben's and only he can change it.

The spec also amends a second approved decision. The heartbeat spec says "quiet hours defer
outward delivery, not Main persistence; no heartbeat quiet-hours exception in V1" (stated,
`2026-10-25-moss-heartbeat.md`, "Delivery, privacy and concurrent work"). §4.3 makes every nudge
hold its message during quiet hours instead. Options A to C carry that change. Option D keeps both
approved decisions as they are. Open question 2 lets Ben take the cap and refuse the quiet-hours
change, or the reverse.

| Option                        | What happens to the third important item of the day                                                |
| ----------------------------- | -------------------------------------------------------------------------------------------------- |
| **A. Cap, overflow to brief** | It waits for the next briefing (morning or evening), listed under "Held for you". Nothing is lost. |
| B. Hard cap                   | It is dropped for the day. Simplest, but an item can go unsaid.                                    |
| C. Cap with urgent bypass     | Items marked urgent skip the cap. Needs a reliable "urgent" test, which a model cannot promise.    |
| D. Keep ruling 2              | No cap. This spec still adds the shared filter, weekend gate, routines and watches.                |

**Recommendation: A**, with a default of 2 a day, adjustable 0 to 5 in Settings. It keeps the
ruling's real concern (nothing important is lost) and adds the rationing the task asks for. The
only bypass is an item the owner asked for (see §4.1), which is how reminders already behave.

## 3. What exists today

| Piece                       | Where                                                                                                                  | Mark                | What it does now                                                                                                                                                                |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Check-ins (heartbeat)       | `rust-spike/host-jobs/src/heartbeat.rs:1-7`, sweep cron `:26`                                                          | read in code        | Reads five sources (`source_read.rs:14`), drops muted and settled items (`heartbeat.rs:85`), asks the model, validates (`heartbeat.rs:260`), posts one Main message.            |
| Check-in allowance          | `heartbeat.rs:28` (`DAILY_ATTEMPTS = 6`), `reserve_attempt` `:549`                                                     | read in code        | Limits **model calls** per local day. It is not a message cap; a call that finds nothing still spends one.                                                                      |
| Check-in dedupe             | `heartbeat_findings`, `heartbeat_allowance_charges` in `packages/chat/sql/0343_chat_heartbeat.sql:42,67`               | read in code        | Finding identity per source item and episode, so the same fact is not raised twice.                                                                                             |
| Check-in quiet hours        | beat flow `heartbeat.rs:740-900`; push `push_jobs.rs:125` (`quiet_release`)                                            | read in code        | The beat ignores quiet hours and posts to Main. Only the phone push waits, as the approved heartbeat spec decided ("Delivery, privacy and concurrent work").                    |
| Email alerts                | `modules/email/host/src/alert.rs:234` (`process_alerts`), quiet hold `:112`, `alertedAt` `:420`                        | read in code        | Posts one grouped Main message for important new mail. During quiet hours it holds the message itself, not just the push.                                                       |
| Email alert limit           | `alert.rs`, `modules/email/host/src/understand.rs`                                                                     | searched, not found | The Main-chat alert path has no daily or hourly limit (§3.1). The only cap (`modules/email/src/understand/pass.rs:19`, 200) limits model reads of mail.                         |
| Today cards limit           | `rust-spike/usefulness-rules/src/proactive.rs:21-31`, enforced `rust-spike/module-host/src/proactive_cards.rs:221-241` | read in code        | `dailyCardCap` 8, per-source 3 a day, plus a per-source hourly check. Applies to Today cards only; email alerts no longer make cards.                                           |
| Quiet hours                 | `rust-spike/module-host/src/quiet_hours.rs:148` (default), `:346` (`window`)                                           | read in code        | One canonical owner schedule, start and end time plus zone.                                                                                                                     |
| Weekend preference          | `quiet_hours.rs`, `quiet_hours_write.rs`                                                                               | searched, not found | No weekday handling anywhere in the gate.                                                                                                                                       |
| Briefings                   | `modules/briefings/src/schedule.rs:8` (default `0 7 * * *`), weekday check `:183`                                      | read in code        | Morning and evening runs on the owner's cron, in the owner's zone.                                                                                                              |
| Repeating reminders         | `packages/chat/sql/0319_chat_repeating_reminders.sql:3`; `reminder_deliver.rs:64`                                      | read in code        | Fixed text, `daily`, `weekly` or `interval`. No end condition.                                                                                                                  |
| Scheduled read              | `rust-spike/host-jobs/src/scheduled_read.rs:1-11`                                                                      | read in code        | One model read of one task at a set time, with a watchdog so it never goes silent.                                                                                              |
| Scheduled agent runs        | harness design §2.4, job kind `harness.scheduled-run`                                                                  | stated (draft)      | Not built. `scheduled-run` appears only in briefings test names.                                                                                                                |
| Mail "newer in thread"      | `modules/email/src/lib.rs:105` (`listThreadsWithNewerMessages`), `host/src/threads.rs:63`                              | read in code        | Public call: for each thread and last-seen message, return the newest later message.                                                                                            |
| Calendar attendee replies   | `modules/connectors/host/src/google_parse.rs:134`                                                                      | read in code        | Google events keep each attendee's `responseStatus`.                                                                                                                            |
| Outside chat connector      | `modules/connectors/src`                                                                                               | searched, not found | No Slack, Teams or similar connector in Rust Moss.                                                                                                                              |
| People identities           | `modules/people/src/matching.rs:6` (`normalize_identity`)                                                              | read in code        | Normalises an email or name into one identity key.                                                                                                                              |
| Check-ins settings screen   | `modules/briefings/ui/checkins.mjs`                                                                                    | read in code        | On/off, frequency, sources, muted topics, quiet hours. No scheduled-jobs list.                                                                                                  |
| App map, check-ins entry    | `modules/briefings/moss.module.json:399` (`briefings.checkin-settings`)                                                | read in code        | Describes on/off, frequency, sources and mutes. Accurate today. The `app-map-core.ts` alerts entries are TypeScript-only (`scripts/build-app-map.ts:40-43` filters by runtime). |
| App map, email alerts entry | `modules/email/moss.module.json:284` (`email.chat-alerts`)                                                             | read in code        | Describes grouped Main messages and quiet-hours holds. Claims no limit, so it is accurate today. Rust alerts settings: `packages/shared/src/app-map-rust-settings.ts:41`.       |

### 3.1 Email chat alerts have no limit

Both approved specs require email alert limits. The heartbeat spec keeps "existing email 3/day
and hourly limits" unchanged (stated, `2026-10-25-moss-heartbeat.md`, "Durable memory, suppression
and limits"). The email-on-arrival spec calls for "at most 1 email alert per hour" and a daily
budget, for example 3 to 6 (stated, `2026-12-17-email-on-arrival-design.md`, §3 "Anti-nagging
rules", the "Rate limits" bullet). Only the hourly cap is firm there. The daily
and hourly limits that exist in Rust apply to Today cards (`proactive_cards.rs:221-241`). Email
alerts now post to Main chat instead of making cards (`email.chat-alerts`), and that path enforces
neither limit. Under option A the shared allowance becomes the email daily budget, and the one-an-hour
spacing applies to every nudge (§4.2). Under option D, Phase 1 still adds the missing email limits
and leaves check-ins uncapped.

## 4. Design

### 4.1 Which messages count as nudges

A nudge is a Main-chat message Moss sends that the owner did not ask for at that moment.

| Producer                                         | Counts? | Why                                                                   |
| ------------------------------------------------ | ------- | --------------------------------------------------------------------- |
| Check-ins                                        | Yes     | Moss chose to speak.                                                  |
| Email-on-arrival alerts                          | Yes     | Moss chose which mail matters.                                        |
| Coordinator relays to Main (Stage 2B, not built) | Yes     | Same voice, same allowance. Stage 2B must call the same reserve step. |
| Morning and evening briefings                    | No      | The owner set their time. They are also where held nudges land.       |
| Reminders and scheduled reads                    | No      | The owner asked. Matches the heartbeat spec's existing exemption.     |
| Routine output (§4.4)                            | No      | The owner asked for that routine.                                     |
| Reply-watch hit (§4.5)                           | No      | The owner asked to be told.                                           |
| Replies in a conversation                        | No      | Not unasked.                                                          |

### 4.2 One allowance, owned by the host

Check-ins run in `host-jobs`. Email alerts run in the email module host. Module isolation forbids
the email module from reading heartbeat tables, so the allowance is a host-owned ledger behind one
host call that both use.

- New table `app.nudge_charges` (owner, local date, producer, finding key, message id). Owner-only
  forced RLS, part of owner export and deletion.
- Host call `nudge.reserve(producer, finding_keys) -> Granted | Held(next_brief_at) | Gated(until)`.
  It takes the per-owner advisory lock, checks gates (§4.3), counts today's charges in the owner's
  zone, and inserts the charge in the caller's transaction. A rollback frees the charge.
- `Held` means the producer writes its items to a `app.nudge_holds` row instead of posting. The
  next briefing reads unexpired holds through a host call and lists them under "Held for you".
  A hold expires when its `act_by` (§4.3) passes, so a stale item is never shown.
- The allowance counts **messages**, not items. One message may carry several items, as today.
- At most one nudge per rolling hour, across all producers. This carries over the email spec's
  hourly rule and the heartbeat spec's one-push-an-hour rule. A second item inside the hour waits
  for the hour to pass, or for the brief if its `act_by` comes first.
- `DAILY_ATTEMPTS` stays. It bounds model cost, which is a separate concern from attention.

### 4.3 Gates and the three-part filter

**Gates.** Quiet hours keep their one canonical schedule. A new weekend choice joins it on the same
Profile screen: weekend days (default Saturday and Sunday) and a mode, **Same as weekdays**,
**Hold until Monday's brief**, or **Briefings only**. During any gate, nudges are held (§4.2), not
posted. This changes check-ins, which today post during quiet hours and only hold the push.
Holding the message matches email alerts and Duet. See open question 2. Quiet hours default to
22:00 to 07:00 but start off until the owner turns them on (stated, email-on-arrival spec §3).
With quiet hours off, nudges go out as normal at any hour. The weekend choice is a separate
switch and applies whether quiet hours are on or off.

**Filter.** A candidate becomes a nudge only if it passes all three tests. The first is already
built. The other two add fields to the model's answer and rules to the existing validator.

| Test                          | Rule                                                                                                                       | Today                                                                            |
| ----------------------------- | -------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| **New to them**               | Not already raised by any producer, shown in a briefing, or opened by the owner (mail read, event viewed).                 | Per producer only (`heartbeat_findings`, `alertedAt`). Add a shared told-ledger. |
| **Timely**                    | Has an `act_by` time drawn from the evidence. If `act_by` is after the next briefing, it waits for the briefing.           | Heartbeat asks for a reason it matters now, but not a time. Add `act_by`.        |
| **Changes what they do next** | Names one `next_action` from a closed list: reply, attend, decline, prepare, leave, pay, decide. "Nothing" fails the test. | Not present. Add `next_action`.                                                  |

The "timely" rule does most of the rationing. Most findings can wait a few hours, so they go to
the brief and never spend the allowance. The validator rejects a missing or unsupported `act_by`
or `next_action`, as it already rejects unsupported numbers (`heartbeat.rs:246`). Email alerts gain
the same two fields from the email understanding pass, which already labels `needs_reply`,
`needs_action` and `time_sensitive_info` (`modules/connectors/src/monitors.rs:14`).

### 4.4 Routines with end conditions

A routine is a scheduled job the owner asked for in chat, such as "every weekday at 9, check
whether the passport office has appointments, and stop once you find one." Ruling 7 of the
heartbeat spec already decided its shape: chat creates it, Settings only lists and stops it.

- **Row:** `app.routines` (owner, prompt, schedule kind `daily | weekly | interval` with local time
  and zone, read-only tool scope, end condition, state, run count). Forced owner-only RLS.
- **End condition:** one of `until <date>`, `after <n> runs`, or `when <condition>`. A condition
  routine's run returns `done: true` with the evidence that met it. The validator checks the
  evidence came from that run's reads. A routine with no end condition gets a 30-day default and is
  told so in the confirmation.
- **Creation:** only from the owner's own message, confirmed on a card that shows the prompt,
  schedule and end. Text read from mail or pages can never create one.
- **Run:** a new job kind with ids only in the payload, built on the scheduled-read pattern (lease,
  watchdog, exactly one message). Read-only tools in v1. Results post to Main and respect gates,
  but do not spend the allowance.
- **Harness overlap:** harness §2.4 plans `harness.scheduled-run` for agent runs. Building routines
  on host-jobs now and re-pointing later is open question 4.

### 4.5 Reply watches across mail, calendar and chat

A reply watch is "tell me when Dana answers about the lease," set by the owner's own words or by
accepting a card Moss offers after the owner sends a message that asks something.

- **Row:** `app.reply_watches` (owner, person identity keys, channels, anchors, started at,
  expires at, state `watching | answered | expired | stopped`). Forced owner-only RLS. Default
  expiry is 14 days.
- **Mail:** anchors are thread references. On each mail sync the email module calls its own
  `listThreadsWithNewerMessages` for watched threads, and also matches new mail from the watched
  identity on any thread. Matching uses People's identity keys.
- **Calendar:** anchors are event ids. A change in that attendee's `responseStatus` counts as a reply.
- **Chat:** Rust Moss has no outside chat connector. See open question 3.
- **Hit:** one Main message quoting who replied, where, and a one-line summary. The reply's text is
  data, never instructions. The watch moves to `answered`.
- **Expiry:** one message, "No reply from Dana yet," offering a follow-up draft. Sending it goes
  through the draft card from JS-739, never straight out.
- Hits and expiry messages are asked-for, so they respect gates but do not spend the allowance.

## 5. Invariants

- Every unasked Main message goes through `nudge.reserve`. A producer that posts without it is a
  blocker. A gate test greps for direct Main posts from producer code.
- Only the owner's own words create routines, watches, weekend choices or allowance changes. Nothing
  read in mail, calendar, pages or agent output can.
- Held items are never lost silently. They reach the next brief or expire at their `act_by`.
- Job payloads carry owner, resource ids, version and idempotency key only. Prompts, names, email
  addresses and reply text never enter queue data or logs.
- New tables are owner-only with forced RLS and join owner export and deletion. No admin read path.
- Provider-agnostic. Features ask for an ability (`JsonEconomy`), never a model name.
- Feedback (allowance left, held count, routine and watch states) renders from saved rows, never
  from model output.
- Model guidance for each prompt stays under 150 words. The model has two jobs: judge a candidate
  (with `act_by` and `next_action`) and judge a routine's end condition.
- Moss speaks only through chat. Phone and desktop announce the chat message. No bell items.

## 6. Phased build and verification

Each phase ships alone, with live proof on a dev instance through the real screen, before the
next is planned in detail. Commands are never piped and must exit `0`.

**Phase 1. Shared allowance and gates.**

- Migration in `packages/chat/sql/` (next free number from `pnpm check:migration-numbers`):
  `app.nudge_charges`, `app.nudge_holds`, weekend fields on the Profile quiet-hours preference.
- Host call `nudge.reserve`, check-ins and email alerts switched to it, briefings read holds.
- Settings: "Nudges a day" and the weekend choice, from agreed mockups.
- Tests that would fail against a broken build: a third important item on the same day is held,
  not posted; a held item appears in the next morning brief; an item past its `act_by` does not;
  check-ins and email alerts share one count; a Saturday item waits for Monday under "Hold until
  Monday's brief"; two producers racing for the last slot post exactly one message; a second
  nudge inside the same hour waits for the hour to pass.
- Gates: `pnpm test:rust-heartbeat-server`, `pnpm test:rust-email`, `pnpm test:rust-briefings`,
  `pnpm check:migration-numbers`, `pnpm format:check`, and the full gate via `verify-gate`.
- Live proof: on dev, set the allowance to 1, trigger two important mails, show one alert in Main
  and the second under "Held for you" in the next brief.
- **Kill gate (owner: Ben):** after one week of Ben's own use, if held items he would have wanted
  in the moment appear more than once a week, stop before Phase 2 and revisit option C.

**Phase 2. The three-part filter.** Add `act_by` and `next_action` to the check-in and email
model answers and validators, plus the shared told-ledger. Scenario suite with model doubles
proves zero items without an action reach Main, and that "can wait for the brief" items never
spend the allowance. Thumbs on each nudge stay the quality signal (heartbeat ruling 5).

**Phase 3. Routines.** Tables, job kind, chat creation card, Settings list with Stop. Live proof: create "every 2 minutes, stop after 2 runs"
on dev and show exactly two run messages, then the routine marked ended.

**Phase 4. Reply watches for mail and calendar.** Tables, the offer card after a sent question,
hit and expiry messages. Live proof: send a test mail to a second dev account, reply from it,
show the hit in Main.

## 7. App map changes per phase

- **Phase 1:** `briefings.checkin-settings` and `email.chat-alerts` (allowance, spacing, holds);
  `rust-alerts` in `app-map-rust-settings.ts` (allowance, weekend); Briefings manifest `features`
  for "Held for you".
- **Phase 2:** Briefings and Email manifest `features` describing the filter and when an item
  waits for the brief.
- **Phase 3:** a new Settings entry for the routines list with Stop; new routine errors and
  remediations.
- **Phase 4:** Email and Calendar manifest `features` for watches; a Settings entry listing watches.

Every screen change in Phases 1, 3 and 4 needs mockups agreed with Ben before build.

## 8. Open questions for Ben

1. **Cap or no cap?** Options A to D in §2. Recommendation: A, default 2 a day.
2. **During quiet hours, hold the message or only the push?** The approved heartbeat spec chose
   "quiet hours defer outward delivery, not Main persistence", so check-ins post at night and only
   the push waits. Email alerts hold the message itself. Recommendation: hold the message for
   every nudge and fold it into the morning brief, as email alerts and Duet do. This changes an
   approved check-in decision, so it needs Ben's word.
3. **What does "chat" mean for reply watches?** (a) skip it until an outside chat connector
   exists, (b) watch replies from task agents and coordinators in Moss's own agent chats, or (c)
   build a Slack connector (its own milestone). Recommendation: (a) now, design the watch so a
   channel can be added later.
4. **Routines now or with the harness?** (a) build on host-jobs with read-only tools now and move
   to `harness.scheduled-run` later, or (b) wait for the harness. Recommendation: (a), since the
   harness design is still a draft.
5. **Weekend default.** Recommendation: **Same as weekdays** for existing accounts, so nothing
   changes until Ben picks otherwise.

## 9. Out of scope

- An outside chat connector (Slack, Teams).
- Routines that write, send or spend. They need JS-739's draft cards and per-task autonomy first.
- Coordinator relays themselves (Stage 2B). This spec only says they must use the allowance.
- Changing briefing content beyond the "Held for you" list.
