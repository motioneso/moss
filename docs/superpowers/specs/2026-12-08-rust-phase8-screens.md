# Rust Phase 8 screens: chat setup, real Today, check-ins, digest

- Task: JS-520
- Plan: `docs/superpowers/plans/2026-12-03-rust-phase8-plan.md`, rows 6g, 6l, 6u24, 6u28, 6u28b, 6v
- Mockups: `docs/superpowers/mockups/rust-phase8-screens/index.html`
- Status: agreed. Ben ruled on 2026-12-08 that these drafts are agreed without a look-check stop;
  changes come after.

## Rules the screens follow

- Park Press tokens and `@moss/ui` primitives only. `mockups.css` is draft layout.
- Today is the basis. Sections are hairline-ruled, not boxed.
- No coloured left border on cards. No explanatory or reassurance lines under rows.
- Module settings open from the module header cog. Core settings live in Settings.
- Loading states are one short status line, except Today, which uses skeleton bars.
- Provider and model names are never fixed choices. Every agent row and model option comes from
  server data; names in the drafts are examples of that data.
- Desktop and phone for every screen. Phone stacks the columns; nothing scrolls sideways.

## P1 Chat setup (row 6g)

Where: first-run step 2 of 3, then Settings / AI. The same blocks serve both.

### Blocks

| Block                       | Reads                                                        | Old route                                                                     | Rust route |
| --------------------------- | ------------------------------------------------------------ | ----------------------------------------------------------------------------- | ---------- |
| Sign in with a subscription | Agent list: name, install state, sign-in state               | `/api/onboarding/status` (list), `/api/onboarding/provider-check` (one agent) | Missing    |
| Agent row action            | Install, Sign in, or Connected badge per agent state         | `/api/onboarding/provider-install`, `provider-login/*`                        | Missing    |
| Use an API key              | Name, address, key; saved as a provider                      | `/api/ai/providers`                                                           | Missing    |
| Chat model                  | Models of the connected providers; Refresh models            | `/api/ai/models`, `/api/ai/chat-model-override`                               | Missing    |
| Check chat                  | One test turn through the chosen model; time taken           | `/api/ai/providers/{id}/test`                                                 | Missing    |
| Continue / Skip for now     | Continue enabled once a check passes; Skip leaves chat unset | None                                                                          | Missing    |

Agent states follow the old list. `not_installed` shows Install; `installing` shows a badge;
`installed` and `needs_login` show Sign in; `ready` shows Connected; `error` shows the server's
message and Retry. An agent this computer cannot install shows a "Not available here" badge, as
the old screen did. Signing in is a dialog, not a stored state. Row 6j builds the Rust routes for
the agent list, install, sign-in and the test turn.

### Agent sign-in dialog

- Progress list, "Open sign-in page", "Paste the code here" field, "Finish sign-in".
- Success: "Connected. Chat is ready." with Done.
- Begin, poll, submit and cancel map to the old `provider-login/*` routes.

### First chat

- Empty chat drawer with no model: "Connect an AI to start chatting" and a Connect button that
  opens Settings / AI.
- With a model: the normal drawer. The draft shows a reply that adds a task.

### How the choice reaches the runner

- The runner reads each account's program and model from its per-account configuration file.
- Saving a model (P1 Continue, or Settings / AI) writes the provider and model tables through the
  owner's own access, then rewrites that account's runner configuration (row 6j).
- A signed-in agent's credentials stay with the agent program. They never reach the browser.

### Chat check criterion

- Fresh installs run the chat check on the cheapest model of the signed-in CLI subscription.
- The rehearsal network has no outside access, so it runs the same check through the local model
  fixture on the same provider path.
- Proof (row 6i): the fixture records the selected model, or the run records the signed-in agent;
  the tool's unique row is read back.

### States

| State           | Shows                                                    |
| --------------- | -------------------------------------------------------- |
| No agents found | Empty state with the API key form open                   |
| Loading         | "Looking for AI agents…"; Continue disabled              |
| Error           | Server message on the failing row, Retry                 |
| Check failed    | Server message under Check chat, Try again               |
| Windows         | "Chat isn't available on Windows yet"; Skip for now only |

## P2 Today with real data (row 6l)

The calendar ("Your day, laid out"), commitments, briefings and goals sections stay as they are.
The sample hero, quick actions and quiet line are replaced.

### Blocks

| Block         | Reads                                                                                                                                             | Old route                                                      | Rust route             |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- | ---------------------- |
| Hero eyebrow  | Greeting and first name; "Morning briefing" or "Evening wind-down" when that briefing is on                                                       | Account, `/api/briefings/definitions`                          | Exists                 |
| Hero headline | "N NEED YOU" (do-first and at-risk tasks, deduped), else "N ON THE BOOKS", else "ALL CLEAR TODAY"; evening "N THINGS DONE" or "THE DAY, REVIEWED" | `/api/m/tasks/tasks`, `/api/calendar/events`                   | Exists (sample today)  |
| Hero lede     | Priorities, at-risk and event counts, same wording as the old lede                                                                                | Same as headline                                               | Exists (sample today)  |
| Hero weather  | Current conditions for the saved location                                                                                                         | `/api/weather/today`                                           | `/api/m/weather/today` |
| Briefing link | "Read your briefing" and Prepared time, or the not-ready reason                                                                                   | `/api/briefings/definitions/{def}/runs`                        | Exists                 |
| Quick actions | Wellness medications count and mood check-in; only when Wellness is installed                                                                     | `/api/wellness/medications/schedule`, `/api/wellness/checkins` | Exists in the module   |
| Quiet line    | Fixed text, only when every personal section is empty                                                                                             | None                                                           | None needed            |

`/api/today` returns sample data today. Row 6m swaps it for these reads.

Briefing not-ready reasons: switched off, failed to run, blocked, runs at a time.

### Quick actions kept

| Action          | Click                                | Saved effect                   |
| --------------- | ------------------------------------ | ------------------------------ |
| Medications "+" | Opens today's medication dialog      | A medication log row for today |
| Mood "Check in" | Opens the check-in dialog, then Save | A wellness check-in row        |

A module with nothing installed in the quick-actions slot adds nothing. The rail shows only when
Wellness is installed. Wellness ships in the bundle and is installed on every fresh install of
this build, so a fresh owner sees the rail. The rail is hidden only when Wellness is removed.
The medication dialog has a Manage button that opens the Wellness screen.

### Rewritten `today-real` check

- Plant a task due today and a calendar event; the headline and lede change from "ALL CLEAR TODAY"
  to counts that include them.
- On an empty account the quiet line shows; it disappears once the task is planted.
- With Wellness installed, click Medications "+" and log a dose, then click Check in and save;
  each saved row is read back.
- Fails if any block shows sample text or a button saves nothing.

### States

| State         | Shows                                                        |
| ------------- | ------------------------------------------------------------ |
| Loading       | Hero skeleton; sections load on their own                    |
| Error         | Hero error line and Retry; kept sections unaffected          |
| Fresh account | "ALL CLEAR TODAY", "Nothing pressing right now.", quiet line |
| Evening       | "THREE THINGS DONE" style headline and the evening lede      |

## P3 Proactive settings (rows 6u28, 6u28b)

### Placement

- Check-ins and alert cards: Briefings header cog.
- Follow-through: Calendar header cog.
- This is a move. The old app keeps check-ins, alert cards and quiet hours on the core Settings
  page "Alerts & quiet hours". In Rust that page goes away and its contents move to the Briefings
  cog. Account's "Edit quiet hours" and the Notifications links to it open the Briefings cog
  instead. Row 6v builds the check-in routes, the cog page and the app-map move.
- This placement can change once Ben has used it.

### Briefings cog blocks

| Block            | Reads and writes                                                                                       | Old route                               | Rust route |
| ---------------- | ------------------------------------------------------------------------------------------------------ | --------------------------------------- | ---------- |
| Moss check-ins   | Switch, frequency (every 30 minutes or every hour), time zone                                          | `/api/me/heartbeat/settings`            | Missing    |
| Check-in sources | Calendar, tasks, memory switches; Save and Discard changes                                             | `/api/me/heartbeat/settings`            | Missing    |
| Check-in status  | Last check; muted topics with Unmute                                                                   | `/api/me/heartbeat/status`, `/mutes`    | Missing    |
| Alert cards      | Automatic email alerts; tasks, calendar, notes switches; cards a day (1 to 20, default 8); quiet hours | `/api/me/proactive-monitoring-settings` | Exists     |

Sports and news check-in sources appear only when those modules are installed.

### Calendar cog blocks

| Block           | Reads and writes                                   | Old route                         | Rust route                          |
| --------------- | -------------------------------------------------- | --------------------------------- | ----------------------------------- |
| Follow-through  | Prep tasks and Time blocks: Off, Suggest or Auto   | `/api/me/source-behaviors`        | `/api/m/calendar/source-behaviors`  |
| Briefing signal | Include calendar in briefings; look ahead two days | `/api/calendar/briefing-settings` | `/api/m/calendar/briefing-settings` |

### States

| State         | Shows                                                                        |
| ------------- | ---------------------------------------------------------------------------- |
| On hold       | Check-ins paused with no AI connected; "Connect your AI" opens Settings / AI |
| Loading       | A loading line                                                               |
| Conflict      | "Alert settings changed while saving. Reload and try again." with Reload     |
| Not connected | Calendar follow-through disabled until a calendar is connected               |

## P4 Daily digest (row 6u24)

The digest is core, not a module, so it lives in Settings / Notifications with no cog.

### Settings blocks

| Block                     | Reads and writes                                                           | Old route                                | Rust route                                        |
| ------------------------- | -------------------------------------------------------------------------- | ---------------------------------------- | ------------------------------------------------- |
| Email digest              | Switch, daily or weekly, send time (default 07:00), send day (weekly only) | `/api/me/notification-digest-preference` | Exists                                            |
| Delivery: sending account | First active Google account, else first mail account                       | None                                     | Missing; row 6u24 adds it to the preference reply |
| Delivery: last digest     | Time and item count of the last digest, or why it failed                   | None                                     | Missing; row 6u24 adds it to the preference reply |
| Delivery: in-app          | Fixed "Enabled" badge                                                      | None                                     | None needed                                       |

### The digest mail

- Plain text only. The old app also sent an HTML copy; Rust drops it on purpose, so the Rust mail
  does not match the old one byte for byte.
- Subject: "Moss notification digest".
- Body: the subject, a blank line, then one "- title" line per unread notification with its body
  indented under it, then "Manage digest settings: {base}/settings?section=notifications".
- Nothing unread since the last digest means no mail.
- Composing makes no model call. Row 6u24's "model" fixture mark is stale; the job needs a mail
  peer only.

### States

| State          | Shows                                                                                                                                 |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| Can't send yet | "Enable at least one notification module first." or "Connect an email account first." (the Rust server's reasons) with the switch off |
| Loading        | A loading line                                                                                                                        |
| Error          | Server message and Retry                                                                                                              |

## App map

- Row 6j adds the AI model settings and agent sign-in entries.
- Row 6m adds the Today entries.
- Row 6v moves the "Alerts & quiet hours" entry into the Briefings settings entry and repoints
  the Account and Notifications links.
- Row 6u24 adds the digest's sending account and last-digest lines to the Notifications entry.
- The Calendar cog page is already declared and does not change.

## Review record

### Code review, round 1

Fresh Claude reviewer: 2 blockers, 3 majors, 7 minors. All fixed: the mockup folder joined the
format ignore list; Check chat cites the real test route; the digest's delivery lines and the
check-in settings got owning rows (6u24, new 6v); the move off the Alerts & quiet hours page is
stated; the 6u24 fixture mark, wording, HTML drop, agent states and Rust calendar paths were
corrected.

### Code review, round 2

No blockers, 1 major, 4 minors. All fixed: row 6v now depends on 6u10; the digest moved to a
mail-peer fixture line in the plan; the hero weather and agent list cite the real old and Rust
routes; the row lists name 6u28b and 6v.

### Gemini design review

13 findings (1 blocker, 8 major, 4 minor). All fixed in the mockups:

- Hero briefing link used an invented class and failed contrast in Sage; now the real hero's
  link-style button.
- Group headings now use the display face, larger than row labels.
- Save and Reload sit 16px below the last row; the conflict state gained its Reload button.
- Settings columns start level; the right column no longer drops.
- Time field and selects size to their content; selects carry the shared chevron wrapper.
- Chat drawers fill two columns and carry the close button and composer.
- Fresh Today drops the empty section index and the empty rail column.
- Failure text uses the danger text colour.
- One hairline above the API key disclosure; the digest body wraps long words on phone.
- Today's loading state is a skeleton instead of a note.

Declined: none. The drawer stays a draft drawing; row 6j builds it from the shared chat drawer.

### Impeccable audit

Score 19/20. No invented shared classes. The detector's nine hits trace to shared Park Press
styles (Today's gold rule, uppercase eyebrow tracking, the shared dialog shadow, the bone
ground), so they are kept. One open item for row 6m: the desktop Medications "+" is 13px wide,
as in the shipped Today; the phone target is already 44px.
