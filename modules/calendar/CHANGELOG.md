# Calendar package

## 0.35.5

- The Calendar screen, event details and settings share the app's page layout. The week fits a phone without scrolling sideways, and an empty calendar offers a way to connect one.
- The day plan on Today lines up times, titles and open time, and marks events, tasks and suggestions by shape.
- All-day events lead the day plan on every date they cover. They used to appear as timed rows, a day early in US time zones.

## 0.35.4

- The screens follow the theme and the light or dark mode chosen in Settings.

## 0.35.3

- Add the `countCachedEvents` public API so Connectors can tell a person how many saved events go with a connection they remove, without reading Calendar's tables.

## 0.35.2

- Give Calendar an explicit, bounded execution budget so repeated morning briefings can reserve time blocks as the day's plan grows, instead of failing before the briefing is saved.

## 0.35.1

- The `getBriefingSettings` call answers `readFailed` when the saved choices cannot be read, so Briefings can fail its run and retry instead of treating Calendar as not installed.

## 0.35.0

- Add the public `getBriefingSettings` call. It returns the caller's own saved look-ahead days, prep task mode and time block mode (or the defaults), so a briefing run attaches the automatic actions the person chose.
- When Briefings is installed, check a plan's source briefing run through Briefings' public API, so a run's day plan can be reserved in a real install.

## 0.34.1

- Required modules are installed automatically after owner setup on a fresh native installation.

## 0.34.0

- Keep saved placements when refreshing after an interrupted review write; Calendar calls use the host-supported thirty-second call budget so multi-block reviews can finish.

- Review and save task block times and placements from Today. Accept all time blocks schedules existing task additions; moves and removals show the exact changes for confirmation. Saved outcomes include a retry action for failed or unknown items.

## 0.33.0

- Make the day-plan apply, retry, recover and confirm routes execute. Apply reserves the reviewed selection and writes the events through the public Connectors calls: each addition carries the operation's identity so a retried insert collides instead of duplicating, and is confirmed by reading the event back before anything is recorded.
- Moves and removals answer 202 with the bound change set and a stored approval (actor, plan, operation, revision, ordered changes) until the person confirms; confirm matches that binding exactly, executes once, and a replay is refused. Retry reruns failed or unknown items and recover resumes every unfinished one, reusing a confirmed approval without asking again.
- Without a Connectors package the routes answer that apply is unavailable and write nothing. The time-block mode, the Use for planning switch and the stored writeback tier gate every write and record an access denial on the batch; the settings screen already promotes the writeback tier with the time-block mode.

## 0.32.1

- Offer validated chat tools and code-built approval fields. Normal writes show their returned result; deleting asks first. Event guest counts are whole numbers or unknown; moves require a verified zero count.

## 0.32.0

- Replace Today's sample timeline with Calendar's saved plan and visible calendar events, including Proposed, Flexible and unavailable task labels.
- Open the existing day-plan review layout with a phone schedule disclosure. Time, placement and save controls remain disabled until review writes are implemented.
- Require Tasks 0.1.6 so the existing task-reference API supplies the title and summary fields the saved-plan reader expects.

## 0.31.0

- Add a public `setSourceSwitches` call so Briefings can change the Include in briefings and Use for planning switches. It shares its write with the settings screen, accepts only those two boolean switches, and touches only the caller's own preference.

## 0.29.0

- Add a read-only `getSourceSwitches` call so Briefings can honor the Include in briefings and Use for planning switches. It returns both values, true unless turned off, and writes nothing.

## 0.26.0

- Day plans now check task references against the real Tasks package, under the signed-in account. A task that does not exist, or belongs to another account, is refused the same way (404). Calendar now requires Tasks to be installed.

## 0.22.0

- Add the day-plan apply route. It checks the request shape and answers "day plan apply is unavailable" (503) until a Connectors package can run the change; nothing is written.
- Add the apply-batch reservation logic (frozen selection, exact replay, conflict on a changed request, repair of missing item rows), covered by guest tests.
- Provider execution, retry, recovery and confirmation remain open.

## 0.21.0

- Preserve the original settings API's scalar and singleton-array coercion and removal of extra fields.
- Return the original field-specific validation messages for invalid settings, without changing saved preferences or writeback policy.
- Compare normalization with the production schema and installed writes with the original handler for owner, other user and administrator.
- Full cutover, provider execution and physical second-device acceptance remain open.

## 0.20.0

- Retain keyboard focus on the selected toolbar control after its view save finishes.
- Restore the authored grouped Day, Week and Month choices and Work week / Full week controls.
- Use compact arrow buttons and the existing small Today button in the toolbar.
- Compare rendered controls with the production screen and check installed navigation, keyboard use, saved choices and phone layout.
- Full cutover, provider execution and physical second-device acceptance remain open.

## 0.19.0

- Recenter Day and Week when a refresh receives a changed saved account timezone.
- Retain deliberate scrolling through later refreshes in the same timezone.
- Exercise real saved timezone and cache changes in the installed signed-in screen at desktop and phone widths.
- Full cutover, provider execution and physical second-device acceptance remain open.

## 0.18.0

- Open Day and Week with the current time centered in the measured visible grid, matching the existing screen.
- Keep the user's vertical scroll position, including midnight, through changed-data refreshes.
- Compare the actual production grid's scroll effect across heights and exercise the installed screen at desktop and phone widths.
- Keep Month overflow controls inside the event list at shorter viewport heights.
- Full cutover, provider execution and physical second-device acceptance remain open.

## 0.17.0

- Restore Month date highlights, first-of-month labels and equal row sizing with the existing minimum height.
- Omit empty time labels on all-day and continuation entries.
- Compare rendered Month dates and chips with the existing screen and check installed date, overflow and detail navigation at desktop and phone widths.
- Full cutover, provider execution and physical second-device acceptance remain open.

## 0.16.0

- Match timed-event label density: compact events keep their title, taller events show the time, and Day view shows locations when there is room.
- Restore held-event markers and the held all-day colour using the published Rust UI kit.
- Compare rendered labels with the production React grid and exercise the installed screen at desktop and phone widths.
- Full screen cutover, provider execution and physical second-device acceptance remain open.

## 0.15.0

- Restore the authored event details layout, markers and held-block note on the Rust screen.
- Keep long event titles and locations inside the panel at phone width.
- Exercise the installed dialog at desktop and phone widths, including Escape, Close and focus return.

## 0.14.0

- Read stored day-plan apply progress through the installed API and original URL,
  preserving item order, pending/completed status, results and denial guidance.
- Compare real installed responses with production and exercise the retained
  owner-only rules with a failing-first installed privacy witness.
- Provider execution, full screen cutover and physical second-device proof remain open.

## 0.13.0

- Return the original saved day-plan response with live task and source-run summaries beside the unchanged plan.
- Report unavailable references without losing the saved draft; reference lookups use the existing scoped public interface.
- Concrete production adapters, the day-plan editor, provider execution, full shell and physical second-device HTTPS remain open.

## 0.12.0

- Add a background job that removes one cached event for the account that queued it. An event the account cannot see is left untouched and reported as not removed.
- Nothing queues this job yet, and retry and retention settings use host defaults.
- Real worker-role dispatch is not proven here.

## 0.11.0

- Accept the original day-plan date field for draft creation and saves.
- Use the account timezone, or the product default, when creating without a timezone.
- Compare draft writes with production and exercise both URL prefixes after real browser sign-in.
- Source-linked creation, enriched plan reads and full Calendar acceptance remain open.

## 0.10.0

- Preview selected day-plan changes before applying: before and after times, task eligibility, deadline risk and overlaps between selected changes.
- Task facts arrive through the public task-reference link; a missing or foreign task reads as unavailable and is never distinguished.
- No provider source context exists in this host yet, so calendar availability reports unavailable instead of claiming time is free.
- The original day-plan read, create, draft and preview URLs dispatch through the installed package.
- Provider tools and jobs, execution, full shell and physical second-device trusted HTTPS remain open.

## 0.9.0

- Show a loading message before Calendar and settings start.
- Explain failed screen downloads and offer a parent-page reload that keeps event links.
- Check real installed startup faults and recovery at desktop and phone width.
- Full Calendar parity and physical second-device trusted HTTPS remain open.

## 0.8.0

- Keep midnight-ending events on the last covered day in their details.
- Match default English event-date and toolbar-range wording to the existing screen.
- Restore event swatches and today’s held-block count in the Day legend.
- Compare date labels with the production UI model and check the installed HTTPS screen.
- Full parity, regional formatting, provider execution and second-device trust remain open.

## 0.7.0

- Calendar labels, held-event details and settings follow the account's assistant name.
- Narrow week screens explain scrolling and bring today into view when opening or resizing.
- Ordinary refreshes keep the position chosen by the reader.

## 0.6.0

- Save account lookahead, prep-task and time-block choices from Calendar settings.
- Save the matching time-block permission atomically with settings.
- Keep confirmed values after failed saves and allow retry.
- Compare writes, stored preferences and policy against production routes; extend privacy controls.
- Provider actions, source-behavior controls, full shell and second-device acceptance remain open.

## 0.5.0

- Open linked events through the signed-in Calendar page and keep their details current.
- Show event duration, attendee grammar and status labels; show refresh progress.
- Dispatch original event and briefing-settings read URLs through the installed package.
- Compare real TypeScript read routes with installed Wasm and signed-in HTTPS responses.
- Full parity, provider execution, settings edits and second-device trust remain open.

## Unreleased

- Add packaged Rust Day, Week and Month screens, event details and view-only settings.
- Save display choices privately for each account; refresh through the module bridge.
- Compare screen date and overlap calculations with the production Calendar model.

- Add owned-cache heartbeat reads and untimed chat draft edits as package tools.
- Compare installed Wasm tools with production TypeScript on a disposable database.
- Add the Rust data package for cached events and private day-plan drafts.
- Reuse all five existing tables and all fifteen original migration files and ledgers.
- Full authenticated shell composition, settings writes, four remaining tools, jobs and execution remain open.

## 0.4.0 — signed-in Calendar page composition

- Connect installed Calendar screens and their data requests to Rust sign-in and HTTPS.
- Keep static package assets usable by opaque frames while private requests stay behind sign-in.
- Add sign-out, Calendar settings navigation, bounded host calls and a disposable live-browser check.
- Full shell/chat, provider execution, writable automation settings and second-device acceptance remain open.
