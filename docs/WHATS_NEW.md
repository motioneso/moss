# What's New in Moss

## 2026-08-21

### Added

- **A more useful Food day view.** See calories and macros at a glance, browse meals by time of day, and expand a meal to see the foods behind its estimate. Meals logged in Chat now appear here without a manual refresh. [PR #1744](https://github.com/motioneso/moss/pull/1744)
- **Food estimates you can control.** Nutrition estimates now run automatically, with a simple switch in Settings and no extra consent question in Chat. [PR #1751](https://github.com/motioneso/moss/pull/1751)
- **Daily targets and richer module settings.** Food can show daily targets, while module settings can include whole-number values as well as on/off switches. [PR #1767](https://github.com/motioneso/moss/pull/1767)
- **Settings for installed modules.** Your installed modules now appear in your personal settings, where you can manage your own sign-ins and jump straight to a module's settings when available. [PR #1764](https://github.com/motioneso/moss/pull/1764) · [PR #1765](https://github.com/motioneso/moss/pull/1765)

### Fixed

- **Food looks at home in Moss.** The Food day view now uses the same cards, totals, and visual building blocks as the rest of the app. [PR #1733](https://github.com/motioneso/moss/pull/1733)
- **No more phantom nutrition estimates.** When AI estimates are turned off, logging a meal no longer says an estimate is on the way. [PR #1771](https://github.com/motioneso/moss/pull/1771)
- **Private chat respects your latest choice.** A stale response can no longer undo the privacy setting you just selected. [PR #1781](https://github.com/motioneso/moss/pull/1781)
- **Chat actions are harder to double-submit.** Approve and reject cards now handle quick repeated clicks safely, and expired actions explain what happened more clearly. [PR #1649](https://github.com/motioneso/moss/pull/1649)
- **Clearer module error messages.** When a module input is rejected, the error now says which action needs attention so the problem is easier to understand. [PR #1645](https://github.com/motioneso/moss/pull/1645)
- **More resilient note memory.** Moss can now remember notes containing unusual characters that used to stop the process. [PR #1636](https://github.com/motioneso/moss/pull/1636)
- **Downloaded modules restart properly.** The Settings prompt now gives a command that actually applies a downloaded module update. [PR #1658](https://github.com/motioneso/moss/pull/1658)

### Changed

- **Settings are closer to where you need them.** Finance, Job Search, and News pages now link to their own settings, so changing a connection or preference takes fewer clicks. [PR #1772](https://github.com/motioneso/moss/pull/1772)

## Edge channel

Edge builds include the stable history below plus the user-facing changes already available in
the current edge image. This section is intentionally build-bundled so it never advertises a
feature that is not present in the image you are running.

### 2026-12-31

#### Changed

- **Agents follow your chosen model.** Chat agents now use the model and effort level picked for them, keep private work on local routes, and count what they spend against your budget. [PR #4896](https://github.com/motioneso/moss/pull/4896)

### 2026-12-26

#### Fixed

- **OpenCode chats no longer stall.** Chats that use OpenCode no longer get stuck for minutes while the agent downloads packages. [PR #4872](https://github.com/motioneso/moss/pull/4872)

#### Changed

- **A new look for Moss.** Moss has a bolder look that carries through every screen, from first setup to settings, with matching margins, titles, buttons and messages on desktop and phone. [PR #4857](https://github.com/motioneso/moss/pull/4857)

### 2026-12-05

#### Fixed

- **Adding a person works on a new install.** You can now add a person right after setup, before choosing a notes folder. [PR #4554](https://github.com/motioneso/moss/pull/4554)

### 2026-12-03

#### Fixed

- **More reliable Windows setup, backups, updates and sharing.** Windows installs include the required modules and updater, allow more time for first setup, finish saving module files, handle backup and restored-server paths correctly, finish update progress, and prepare secure addresses for sharing. [PR #4545](https://github.com/motioneso/moss/pull/4545)
- **More reliable Linux desktop setup and updates.** Restored servers can finish setup, update checks report missing settings, reopened windows show the right page, and removal keeps your data. [PR #4542](https://github.com/motioneso/moss/pull/4542)

### 2026-12-02

#### Added

- **Admins are told about new module install requests.** Admins now get a notification when someone asks to install a module, and the phone install screen no longer wrongly says a package could not be checked. [PR #4538](https://github.com/motioneso/moss/pull/4538)

#### Fixed

- **Fresh desktop setup.** New installations now prepare the included apps automatically so Tasks, Today and People work after account setup. [PR #4543](https://github.com/motioneso/moss/pull/4543)

### 2026-11-30

#### Added

- **Backups and recovery.** Administrators can make, check and restore backups from Settings, and use the desktop app to save their recovery words. [PR #4522](https://github.com/motioneso/moss/pull/4522)
- **Move from Docker in the desktop app.** The desktop app can now move a Docker Moss to this computer, with a checked report before anything starts. [PR #4526](https://github.com/motioneso/moss/pull/4526)

### 2026-11-27

#### Fixed

- **Sharing settings no longer dead-end on old or paused firewall rules.** The Sharing page can now clear an old firewall record after you remove the rule by hand, explains how to fix a paused state it cannot resume, and offers a button that opens your firewall settings when a change fails. [PR #4511](https://github.com/motioneso/moss/pull/4511)

### 2026-11-24

#### Added

- **Trusted modules and install requests.** Check module sources, add private packages, and ask an administrator to install a module. [PR #4494](https://github.com/motioneso/moss/pull/4494)
- **Module updates and recovery.** Review new permissions before updating modules, remove them while keeping data, and restore deleted data from a saved snapshot. [PR #4492](https://github.com/motioneso/moss/pull/4492)
- **Review and follow module installs.** Review a module’s permissions before installing, follow its progress after reloading, and retry when an install fails. [PR #4490](https://github.com/motioneso/moss/pull/4490)
- **Browse your modules.** See installed modules, choose which ones are on for you, and browse module details and screenshots. [PR #4487](https://github.com/motioneso/moss/pull/4487)
- **Independent module controls.** Each account keeps its module choices while administrators control availability and safe updates for the installation. [PR #4482](https://github.com/motioneso/moss/pull/4482)

### 2026-11-23

#### Added

- **Module sources and portable lists.** Administrators can add trusted module sources and bring in module lists without deleting what is already installed. [PR #4480](https://github.com/motioneso/moss/pull/4480)
- **Keep or recover removed module data.** Module removal can keep data for reinstalling or save a snapshot before deletion, with recovery after an interruption. [PR #4478](https://github.com/motioneso/moss/pull/4478)

### 2026-11-22

#### Fixed

- **Approve complete batches in chat.** Large batches show every item in one scrolling card, so you can approve or reject the whole batch together. [PR #4441](https://github.com/motioneso/moss/pull/4441)
- **Sports briefing failures on busy nights.** The daily sports briefing no longer fails on nights with a lot of live games. [PR #4449](https://github.com/motioneso/moss/pull/4449)

#### Added

- **Review and save your day plan.** You can adjust proposed task blocks, add them to your calendar, and confirm moves or removals. [PR #4454](https://github.com/motioneso/moss/pull/4454)

### 2026-11-21

#### Fixed

- **Moss knows when you approved an action.** When you approve an action card in chat, Moss now knows you approved it instead of saying no approval was needed. [PR #4442](https://github.com/motioneso/moss/pull/4442)

### 2026-11-19

#### Added

- **Email and calendar switches in Briefings settings.** Briefings settings now let you turn the email and calendar signals on or off, and the change shows on the Email and Calendar settings too. [PR #4428](https://github.com/motioneso/moss/pull/4428)
- **Catch-up on Today.** Today now lists emails from your morning briefing that still need a look, so you can add a follow-up task or dismiss each one, and undo either. [PR #4426](https://github.com/motioneso/moss/pull/4426)
- **Needs you on Today.** Today now lists the things your morning briefing flagged for you, so you can accept or dismiss each suggested task right there. [PR #4421](https://github.com/motioneso/moss/pull/4421)
- **Manage linked devices in Meetings.** You can now see, rename and unlink the Macs and phones linked to Meetings, and approve a new device from a simple question on screen. [PR #4387](https://github.com/motioneso/moss/pull/4387)
- **Review commitments on Today.** Review things you said you would do on Today, then accept, reject or snooze each suggestion. [PR #4378](https://github.com/motioneso/moss/pull/4378)
- **A scratchpad beside chat.** Keep notes beside chat or in a full phone screen, with automatic saving, a personal shortcut, and a choice to reload when another tab changes your note. [PR #4379](https://github.com/motioneso/moss/pull/4379)

#### Changed

- **Your saved plan on Today.** Today shows your saved schedule and lets you read the task-block review on a computer or phone. [PR #4425](https://github.com/motioneso/moss/pull/4425)
- **Today shows your morning briefing status.** The Today screen now tells you whether your morning briefing is switched off, running, failed, or still due, instead of showing placeholder text. [PR #4410](https://github.com/motioneso/moss/pull/4410)

### 2026-11-18

#### Added

- **Long-term goals on Today.** Today shows your active long-term goals, priorities and desired outcomes. [PR #4376](https://github.com/motioneso/moss/pull/4376)
- **Household, Log and settings in Meals.** Meals now has a Household list, a daily Log, a settings page, and tools to swap, move or rewrite a planned meal. [PR #4368](https://github.com/motioneso/moss/pull/4368)
- **Finance start, reports, upcoming bills and settings.** Finance now has a start page that works without a bank connection, a reports page for net worth and spending, an upcoming bills page, and a settings page. [PR #4369](https://github.com/motioneso/moss/pull/4369)
- **Finance screens in the new app.** You can now see your budget, transactions and accounts, assign money and sort transactions, and a bank that needs you to sign in again shows a Reconnect button. [PR #4362](https://github.com/motioneso/moss/pull/4362)
- **Meals screen.** The Meals page now shows your meal plan, shopping list, pantry and staples, and works on your phone. [PR #4360](https://github.com/motioneso/moss/pull/4360)
- **News settings in the new app.** The News settings page now opens in the new app, with your sources, topics, excluded publishers and story preferences. [PR #4355](https://github.com/motioneso/moss/pull/4355)
- **Briefings screens in the new app.** You can read your morning and evening briefings and change when they are prepared from the new Moss app, including on your phone. [PR #4349](https://github.com/motioneso/moss/pull/4349)
- **Sports settings.** You can now choose the teams and leagues you follow, your news sources, and your standings leagues from the Sports settings page. [PR #4348](https://github.com/motioneso/moss/pull/4348)
- **Sports screen.** The Sports page now shows live scores, your followed teams, standings and team news. [PR #4345](https://github.com/motioneso/moss/pull/4345)

#### Fixed

- **Forget removed device links.** Removing Meetings with its data forgets linked devices so they must be linked again after reinstalling. [PR #4375](https://github.com/motioneso/moss/pull/4375)
- **Keep bank transactions when a sync restarts.** Bank sync now finishes reading the next page after the bank changes data during a read, so transactions are not left out of the completed sync. [PR #4364](https://github.com/motioneso/moss/pull/4364)

### 2026-11-17

#### Added

- **Wellness screen.** The Wellness screen now shows your medicines, mood check-ins and trends on desktop and phone. [PR #4339](https://github.com/motioneso/moss/pull/4339)
- **Wellness settings screen.** You can now choose in Wellness settings whether your assistant may read your wellness data. [PR #4340](https://github.com/motioneso/moss/pull/4340)
- **Weather settings and forecast screens.** You can now choose Fahrenheit or Celsius, set your place by location or search, see the hourly forecast, and see the current weather at the top of Today. [PR #4341](https://github.com/motioneso/moss/pull/4341)

### 2026-11-07

#### Added

- **Summaries can guess who is speaking.** Meeting summaries can now refer to speakers by a guessed name, marked as a guess, and fall back to "Speaker 2" when Moss is not sure. [PR #4029](https://github.com/motioneso/moss/pull/4029)
- **Summaries use your meeting background.** Meeting summaries now use your name, the matching calendar event and your notes about the people involved to get names and context right. [PR #4026](https://github.com/motioneso/moss/pull/4026)

### 2026-11-06

#### Fixed

- **Stopped summaries now alert the owner.** When Moss stops a meeting summary to keep your meeting private, the owner now gets a notification even when the summary was made automatically. [PR #4015](https://github.com/motioneso/moss/pull/4015)
- **Clearer meeting summary failures.** When a meeting summary cannot be written, Moss now says whether the AI helper is offline, not signed in or refused to start, and flags recording lines that look like orders to the AI. [PR #4011](https://github.com/motioneso/moss/pull/4011)
- **Keep working when a page cannot load.** If a page fails to load, Moss now shows a reload option for that page while keeping the menu and other pages available. [PR #4005](https://github.com/motioneso/moss/pull/4005)
- **Chat can no longer schedule its own turns.** Moss's chat can no longer set itself wake-ups or timed jobs, so it only replies when you write to it or a reminder you set goes off. [PR #4007](https://github.com/motioneso/moss/pull/4007)
- **Medication schedule preview follows your time setting.** The medication schedule preview now uses your saved 12-hour or 24-hour time format, the same as the rest of the app. [PR #4004](https://github.com/motioneso/moss/pull/4004)
- **Meeting summaries survive Claude updates.** Updating Claude no longer stops Meeting summaries from working, and each summary now checks that Claude's tools are switched off before your notes are sent. [PR #4006](https://github.com/motioneso/moss/pull/4006)

### 2026-11-05

#### Fixed

- **Chat can no longer read its own sign-in.** Moss now stops its chat assistant from reading, or repeating back, the sign-in it uses to talk to the AI provider. [PR #3999](https://github.com/motioneso/moss/pull/3999)
- **Dismiss reminders without waiting.** Dismissing a reminder responds promptly even while its phone or browser alert is still sending. [PR #3998](https://github.com/motioneso/moss/pull/3998)
- **Email digest can be switched on again.** Saving the email digest setting no longer fails with a server error, so the digest can be switched on and off as expected. [PR #3996](https://github.com/motioneso/moss/pull/3996)
- **Keep Moss responsive during setup checks.** A slow connection check during setup no longer prevents other pages from loading. [PR #3995](https://github.com/motioneso/moss/pull/3995)

### 2026-11-03

#### Changed

- **Moss knows more of the app.** Moss now knows where more of the app lives. [PR #3970](https://github.com/motioneso/moss/pull/3970)
- **Clearer Finance reports and lists.** Finance charts are easier to read, long activity lists fold away, and phones and the Transactions screen are easier to use. [PR #3964](https://github.com/motioneso/moss/pull/3964)

#### Fixed

- **Outlook calendar sync recovers after the browser restarts.** Outlook calendar sync no longer pauses with "Needs repair" when the sync browser has no calendar page open. [PR #3974](https://github.com/motioneso/moss/pull/3974)

### 2026-11-02

#### Added

- **Meals.** Plan your household's meals for the week, get a shopping list built from the plan, keep track of what's in your kitchen, and log what you eat. Meals replaces Food for new installs, and Food keeps working where it is installed. [PR #3949](https://github.com/motioneso/moss/pull/3949)

#### Fixed

- **Meal plans no longer fail on gluten-free ingredients.** Meal plans now finish for people with a gluten-free or similar Never serve list, and a day that has a problem still shows the meals that worked, with a Retry on the ones that did not. [PR #3956](https://github.com/motioneso/moss/pull/3956)
- **Transactions opens on last month early in the month.** In the first week of a month, Transactions now opens on the month that just ended, and the Budget screen shows a placeholder amount instead of dots while it loads. [PR #3954](https://github.com/motioneso/moss/pull/3954)

### 2026-11-01

#### Added

- **Lock, regenerate and swap meals.** In the Meals Plan tab you can lock a meal you like, regenerate the rest of the plan, and swap any meal for one of three Safety-checked replacements that never include a dish someone rated one star. [PR #3941](https://github.com/motioneso/moss/pull/3941)
- **Cook, rate and favourite meals.** On a recipe you can change the servings, mark the meal cooked so the Pantry updates (with Undo), rate it for each person, and mark it as a favourite. [PR #3942](https://github.com/motioneso/moss/pull/3942)

### 2026-10-31

#### Added

- **Meals plan view.** The Meals Plan tab now shows the meals Moss has planned, day by day, and each meal opens as a recipe. [PR #3917](https://github.com/motioneso/moss/pull/3917)
- **Finance budgeting, bills and reports.** Finance now lets you give every dollar a job from the keyboard, move money between categories, set savings targets, track upcoming bills, split and bulk-categorize transactions, reconcile against statements, import and export CSV files, see upcoming bills on a calendar with suggestions drawn from repeating charges, and see net worth, cash flow and spending in charts. [PR #3874](https://github.com/motioneso/moss/pull/3874)

#### Fixed

- **Outlook calendar sync with hidden Settings.** Outlook calendar sync now works when Outlook keeps its Settings button inside the three-dot menu, and says clearly when it cannot find Settings. [PR #3934](https://github.com/motioneso/moss/pull/3934)
- **Buttons under empty messages.** Buttons under an empty or error message no longer sit tight against the text above them. [PR #3908](https://github.com/motioneso/moss/pull/3908)
- **Confirming changes on module pages works with a fast clock.** Confirming a removal on a module's page now works even when your device's clock runs fast. [PR #3911](https://github.com/motioneso/moss/pull/3911)

#### Changed

- **Moss tells you when it makes a merchant rule.** When you ask Moss to always put a merchant in one category, it now does it right away and tells you what it did and where to undo it. [PR #3933](https://github.com/motioneso/moss/pull/3933)
- **Finance category changes always ask first.** Moss now always asks before changing the category of your Finance transactions, even when YOLO mode is on. [PR #3928](https://github.com/motioneso/moss/pull/3928)
- **Faster category changes in Finance.** Confirming or changing a transaction's category now takes one click with an Undo, the transactions list is tidier, and the first-run screens lead straight to adding an account. [PR #3920](https://github.com/motioneso/moss/pull/3920)
- **Settings header stays on one row.** The Personal and Admin switch now sits to the left of the settings search box on one row, and only stacks on narrow windows. [PR #3915](https://github.com/motioneso/moss/pull/3915)

### 2026-10-30

#### Changed

- **A clearer Meetings list.** Your meetings now appear in a simple table that shows when each recording was made and how long it is, and you can still find one by words from its transcript. [PR #3851](https://github.com/motioneso/moss/pull/3851)

### 2026-10-29

#### Fixed

- **Long recordings now get summaries.** Recordings of any length can now be summarised. Long transcripts are summarised piece by piece into the same single summary, instead of failing because the recording was too long. [PR #3841](https://github.com/motioneso/moss/pull/3841)
- **Meeting summaries keep working after the AI tool updates.** Meeting summaries now use the same route as chat, so an update to the AI tool no longer stops summaries from being written. [PR #3837](https://github.com/motioneso/moss/pull/3837)
- **Clearer times in Heartbeat messages.** Check-in messages now show times in your own timezone in a readable form instead of a raw timestamp. [PR #3830](https://github.com/motioneso/moss/pull/3830)

#### Changed

- **Disabling a module asks first.** Turning an add-on module off now asks you to confirm, and explains that background jobs waiting to run are cancelled, running ones can finish, and turning it back on does not bring cancelled jobs back. [PR #3831](https://github.com/motioneso/moss/pull/3831)

#### Added

- **Rate and stop Moss check-ins.** Moss check-ins now have thumbs up and down, you can tell Moss to stop mentioning a topic and undo it. [PR #3828](https://github.com/motioneso/moss/pull/3828)

### 2026-10-28

#### Added

- **Moss check-ins in Main.** Moss can now post a short check-in in your Main chat when something in your tasks, calendar, memory, sports or news needs attention, and stays quiet when nothing changed. [PR #3824](https://github.com/motioneso/moss/pull/3824)
- **Recording review messages in chat.** Moss now tells you in Main chat when it is unsure whether a recording is personal or work, with a link to review it. [PR #3815](https://github.com/motioneso/moss/pull/3815)
- **Moss check-in settings.** You can now choose in Settings how often Moss checks in on your day and which of Calendar, Tasks, Memory, Sports and News it may look at. [PR #3820](https://github.com/motioneso/moss/pull/3820)

### 2026-10-27

#### Added

- **Recording memory history.** Account exports now include recording memory labels, source history and reviewed changes. [PR #3810](https://github.com/motioneso/moss/pull/3810)
- **Recording note history in exports.** Account exports now include saved recording-source status, note labels and contribution change history. [PR #3802](https://github.com/motioneso/moss/pull/3802)
- **Edit recording types in chat.** Ask Moss to add, rename or retire recording types and choose how each type is summarized, while keeping older recordings easy to find. [PR #3790](https://github.com/motioneso/moss/pull/3790)
- **More kinds of recordings.** Paste a transcript into Meetings and let Moss name it, choose its type and label it personal or work, then change or filter the type yourself. [PR #3785](https://github.com/motioneso/moss/pull/3785)

#### Changed

- **Recording cleanup before deletion.** Deleting a recording or account now cleans its linked notes and memories first, keeping changed notes for review before you try again. [PR #3812](https://github.com/motioneso/moss/pull/3812)
- **Simpler connection settings.** Outlook calendar uses a compact account row, and Connections and Notes settings have less repeated text. [PR #3773](https://github.com/motioneso/moss/pull/3773)

#### Fixed

- **Tool results show plain text in chat.** When Moss uses a tool with a Claude account, the result shown under its thinking steps now reads as plain text instead of showing stray symbols. [PR #3535](https://github.com/motioneso/moss/pull/3535)
- **Long ring recordings now upload.** Recordings longer than about 45 minutes from your ring now reach Moss instead of failing. [PR #3797](https://github.com/motioneso/moss/pull/3797)
- **Preserve concurrent note edits.** Moss preserves separate note changes when two updates save together and reports conflicts when it detects an outside edit during a save. [PR #3796](https://github.com/motioneso/moss/pull/3796)
- **Attached files stay visible while Moss replies.** A file you attach to a chat message now stays visible on your message while Moss writes the reply, instead of disappearing until the reply is done. [PR #3799](https://github.com/motioneso/moss/pull/3799)

### 2026-10-26

#### Added

- **Moss for Android.** Moss now has an Android app that opens Moss full screen, with ring settings under Settings, Connections, Hardware. [PR #3764](https://github.com/motioneso/moss/pull/3764)

#### Fixed

- **Chat stays at the latest message while Moss replies.** The chat now keeps following Moss's reply as it is written, instead of leaving you scrolled up. [PR #3779](https://github.com/motioneso/moss/pull/3779)

### 2026-10-25

#### Fixed

- **More complete recording transcripts.** Noisy recordings no longer lose stretches of speech in their transcripts. [PR #3748](https://github.com/motioneso/moss/pull/3748)
- **Clear replies when a task check cannot be scheduled.** When a one-time task check cannot be set, Moss now explains the problem without continuing into an unrelated chat response. [PR #3532](https://github.com/motioneso/moss/pull/3532)
- **Ring recordings no longer get stuck without a transcript.** Recordings from your ring are now transcribed and summarized even when the ring's clock drifts from the audio. [PR #3740](https://github.com/motioneso/moss/pull/3740)
- **Ring hold commands stay out of Meetings.** Short voice commands you hold the ring button for now go only to chat and no longer also show up as meetings. [PR #3717](https://github.com/motioneso/moss/pull/3717)
- **Faster ring hold-to-talk.** Holding the ring button to talk now gets a response in about 15 seconds instead of around 50, and those recordings no longer show up as meetings. [PR #3704](https://github.com/motioneso/moss/pull/3704)

#### Changed

- **Simpler ring app.** The ring app now shows the action you need on Home and keeps other controls together in Settings. [PR #3760](https://github.com/motioneso/moss/pull/3760)
- **Ring recording reminder is harder to miss.** The reminder for a ring recording that has run over an hour now pops up with sound and vibration and repeats every 30 minutes until you dismiss it. [PR #3756](https://github.com/motioneso/moss/pull/3756)
- **Tidier AI providers settings.** You now choose the decision model in a simple dialog, and you can lock your own assistant to one model from your personal settings. [PR #3701](https://github.com/motioneso/moss/pull/3701)
- **Better weather cards in chat.** Weather forecasts in chat now show a clear temperature curve, weather icons and easy-to-read hourly details. [PR #3739](https://github.com/motioneso/moss/pull/3739)
- **Faster queued voice commands.** Voice commands waiting for Chat now continue as soon as the current answer or startup finishes. [PR #3709](https://github.com/motioneso/moss/pull/3709)
- **Faster voice request pickup.** Moss starts processing uploaded recordings and recognized voice requests sooner. [PR #3707](https://github.com/motioneso/moss/pull/3707)

#### Added

- **Reminder summaries in chat.** Ask chat what reminders you have and it now shows them in a clear card with their times, repeats and status, without changing anything. [PR #3700](https://github.com/motioneso/moss/pull/3700)

### 2026-10-24

#### Fixed

- **Stray dot in Main chat.** A lone dot from a near-silent ring press no longer sticks to the bottom of Main chat, and the "interrupted" notice clears once you send another message. [PR #3693](https://github.com/motioneso/moss/pull/3693)
- **Meeting summaries work after a Claude update.** Meeting summaries and Rewrite work again after the Claude connection was updated to a newer version. [PR #3690](https://github.com/motioneso/moss/pull/3690)
- **Ring setup matches Hardware settings.** Ring setup now shows a simpler connection summary and returns to Hardware settings when you finish. [PR #3635](https://github.com/motioneso/moss/pull/3635)

#### Added

- **Task summaries in chat.** Ask about your tasks to see a summary of due dates, progress and priorities alongside Moss’s answer. [PR #3661](https://github.com/motioneso/moss/pull/3661)
- **Evening weather cards in chat.** Moss can show hourly temperature, rain and wind forecasts for your local evening, with clear sources and missing-data labels. [PR #3648](https://github.com/motioneso/moss/pull/3648)
- **Meeting transcript vocabulary.** Save spellings for names and terms to guide future meeting transcripts, with best-effort results from your audio service. [PR #3653](https://github.com/motioneso/moss/pull/3653)
- **Sourced Sports results in chat.** Moss can show the latest available completed match with team logos, the score, its source and coverage when a visual helps your Sports question. [PR #3633](https://github.com/motioneso/moss/pull/3633)

#### Changed

- **Simpler way to add AI providers.** Adding an AI provider now happens in one pop-up window, and the less-used settings on the page fold away until you need them. [PR #3683](https://github.com/motioneso/moss/pull/3683)
- **The Classifier's chat gate turns on straight away.** You can now switch the Classifier's chat gate to On in Settings straight away, with no Shadow trial or review first. [PR #3673](https://github.com/motioneso/moss/pull/3673)
- **OpenCode no longer has its own card in AI provider settings.** The separate OpenCode card and its built-in chat model choice are gone, and OpenCode now works like any other provider, using the model you pick from its own list. [PR #3676](https://github.com/motioneso/moss/pull/3676)
- **Ring messages flow straight into chat.** New ring messages send automatically and appear alongside normal chat messages while preserving your unsent drafts. [PR #3656](https://github.com/motioneso/moss/pull/3656)

### 2026-10-23

#### Added

- **Visual summaries of your chat data.** Moss can show facts you share as a labeled visual summary, with readable text preserved when you copy or reopen the conversation. [PR #3603](https://github.com/motioneso/moss/pull/3603)
- **Choose your transcription provider.** Admins can choose one configured provider and model for everyone's voice input and Meeting transcripts. [PR #3602](https://github.com/motioneso/moss/pull/3602)
- **Choose meeting transcript language.** You can choose the spoken language for new meeting transcription or let the transcription service detect it automatically. [PR #3594](https://github.com/motioneso/moss/pull/3594)
- **Guided setup for existing Vocci rings.** Connect an existing Vocci ring to Moss on Android, then choose when recording delivery and hold-to-talk are enabled. [PR #3566](https://github.com/motioneso/moss/pull/3566)

#### Fixed

- **Respect excluded ring recordings.** Excluded recordings no longer offer or start transcription retries. [PR #3622](https://github.com/motioneso/moss/pull/3622)
- **More reliable recording transcription.** Recordings now finish transcribing when the speech service places a segment slightly beyond the end of its audio. [PR #3610](https://github.com/motioneso/moss/pull/3610)
- **Meeting summaries after a chat tool update.** Meeting summaries work with the verified newer chat tool while keeping your chosen default model. [PR #3608](https://github.com/motioneso/moss/pull/3608)
- **Meeting summaries use your default model.** Meeting summaries now support your configured Codex model alongside existing supported providers, without switching to another model. [PR #3576](https://github.com/motioneso/moss/pull/3576)

#### Changed

- **Shorter meeting settings.** Meeting and transcription settings now show shorter explanations and relevant setup help. [PR #3613](https://github.com/motioneso/moss/pull/3613)

### 2026-10-22

#### Fixed

- **Calendar focuses today and fits month view.** Week and Month open on today, and Month fits the screen without sideways scrolling. [PR #3573](https://github.com/motioneso/moss/pull/3573)

### 2026-10-21

#### Fixed

- **First reminder on a new account saves.** A reminder asked for in a new account's very first chat message is now saved and appears when it fires, without reloading chat. [PR #3544](https://github.com/motioneso/moss/pull/3544)
- **Reminder alerts open their chat message.** Tapping a reminder's alert or its notification now opens that reminder in its chat instead of the Today page. [PR #3542](https://github.com/motioneso/moss/pull/3542)

#### Added

- **Read-only Outlook calendar connection.** Connect a dedicated Outlook browser to see upcoming meetings in Moss, with automatic refreshes and clear warnings when updates need attention. [PR #3568](https://github.com/motioneso/moss/pull/3568)
- **Process ring recordings in Moss.** Ring recordings can generate meeting summaries and follow-ups, while opted-in voice requests can receive text replies in the main chat. [PR #3554](https://github.com/motioneso/moss/pull/3554)
- **Chat can now use an API-key provider.** Admins can pick an Anthropic or OpenAI-compatible (Chat Completions) provider that uses an API key, including one at its own web address, and chat works with it the same way, tools and confirmation cards included. [PR #3540](https://github.com/motioneso/moss/pull/3540)

#### Changed

- **Job Search archived.** Job Search is archived and is no longer available to download. [PR #3561](https://github.com/motioneso/moss/pull/3561)

### 2026-10-20

#### Added

- **Android recording delivery preview.** A developer-installed Android client can send completed ring recordings to Meetings for transcription after a manual handoff from the ring app. [PR #3551](https://github.com/motioneso/moss/pull/3551)
- **Import completed recordings.** Developer-imported recordings can now be transcribed and reviewed in meeting history while preserving their source metadata. [PR #3548](https://github.com/motioneso/moss/pull/3548)

### 2026-10-15

#### Added

- **Unread chat badge.** The chat button now shows when Moss has sent new messages or reminders, with unread counts for each conversation. [PR #3521](https://github.com/motioneso/moss/pull/3521)

#### Fixed

- **Clearer text and consistent typography.** Moss now uses more consistent text styles and clearer setup, connection and review messages. [PR #3526](https://github.com/motioneso/moss/pull/3526)
- **Reliable quiet-hours Undo and native file reads.** Undo restores your previous quiet-hours schedule, and supported Linux installations can safely let chat read your own files through native commands. [PR #3523](https://github.com/motioneso/moss/pull/3523)

### 2026-10-14

#### Added

- **Scheduled reminders and task checks.** Create and manage reminders, ask Moss to report meaningful task changes, and inspect saved approvals that remain inactive. [PR #3154](https://github.com/motioneso/moss/pull/3154)

#### Fixed

- **Reminder requests with an introduction.** Moss can save a reminder after a short introductory sentence and asks for the reminder message when only a delay is given. [PR #3518](https://github.com/motioneso/moss/pull/3518)

### 2026-10-12

#### Added

- **Judge screenshots with your decision model.** If your focus judge can read pictures, Trail Marker can show it the window directly instead of describing it first. [PR #3491](https://github.com/motioneso/moss/pull/3491)

### 2026-10-11

#### Fixed

- **Reliable task days and planning feedback.** Tasks preserve scheduled days, calendar navigation advances one month, and planning saves show clearer recovery. [PR #3409](https://github.com/motioneso/moss/pull/3409)
- **Clearer meeting search and Mac startup feedback.** Meeting search explains which transcript lines it checks, and Mac startup settings show confirmed state with clear recovery. [PR #3406](https://github.com/motioneso/moss/pull/3406)
- **Clearer setup and account recovery.** Setup and account access offer clearer recovery, and settings search keeps keyboard selection visible. [PR #3407](https://github.com/motioneso/moss/pull/3407)
- **Recover Wellness history, doses and exports.** Older check-ins stay reachable, summaries include all selected entries, and interrupted dose logs and exports offer clearer recovery. [PR #3405](https://github.com/motioneso/moss/pull/3405)
- **Reliable source and export recovery.** Source links and exports show saved state clearly, offer recovery, and explain which private notes are included. [PR #3404](https://github.com/motioneso/moss/pull/3404)
- **Clear News feedback and Sports pause controls.** News preferences show saved and failed changes clearly, and Sports carousels can stay paused while scores refresh. [PR #3403](https://github.com/motioneso/moss/pull/3403)
- **Chat reconnects after closing during startup.** Closing or reloading chat while it starts no longer leaves Moss stuck thinking. [PR #3445](https://github.com/motioneso/moss/pull/3445)
- **Reliable dialog focus.** Dialogs keep keyboard focus usable when a focused control becomes unavailable. [PR #3401](https://github.com/motioneso/moss/pull/3401)
- **Chat and approvals use your time zone and clock.** Times in chat answers, approval cards and approval messages now follow the time zone, region and 12- or 24-hour clock you chose in Settings. [PR #3437](https://github.com/motioneso/moss/pull/3437)
- **Today shows times in your own time zone and clock style.** The Today page and chat suggestions now show every time in your saved time zone and use your 12-hour or 24-hour choice, and the greeting follows your own time of day. [PR #3425](https://github.com/motioneso/moss/pull/3425)
- **Settings times follow your time zone.** Times and dates in Settings, such as last sync, last checked and saved stories, now show in your own time zone and 12 or 24-hour clock instead of your browser's. [PR #3434](https://github.com/motioneso/moss/pull/3434)
- **Times follow your saved time zone everywhere in the background.** Reminders, quiet hours, medications, your day plan and what Moss tells the assistant now use the time zone you saved in Settings, or Pacific time if you have not picked one, and weather no longer guesses your city when no time zone or location is saved. [PR #3424](https://github.com/motioneso/moss/pull/3424)
- **Calendar follows your timezone and time format.** The calendar now shows events, hours and today in the timezone and 12- or 24-hour format you chose in Settings, instead of your browser's clock; if you never chose a format, times now show in 24-hour style. [PR #3422](https://github.com/motioneso/moss/pull/3422)
- **Approval cards no longer blame outside content by mistake.** The note saying Moss read something from outside your account now appears only when that is actually why Moss is asking for your approval. [PR #3366](https://github.com/motioneso/moss/pull/3366)
- **Catch visual contract drift earlier.** Design checks catch unsupported or undefined class references in the audited screen modules before they reach users. [PR #3350](https://github.com/motioneso/moss/pull/3350)
- **Forgetting a memory from chat clears its conflict.** When you ask Moss in chat to forget one of two conflicting memories, the other memory now becomes active again, just like forgetting it from the Memory screen. [PR #3416](https://github.com/motioneso/moss/pull/3416)
- **More reliable meeting and companion controls.** Meeting confirmations use consistent keyboard behavior, companion requests stay readable on phones, and Finance settings make loading and retry states clearer. [PR #3349](https://github.com/motioneso/moss/pull/3349)
- **Briefings show times in your own time zone.** Your briefings now show event times in the time zone and 12- or 24-hour clock you chose in Settings, and arrive at the time you set in that time zone. [PR #3412](https://github.com/motioneso/moss/pull/3412)

#### Changed

- **Auto-approve actions no longer asks in chats that read outside content.** With Auto-approve actions on, Moss no longer stops for approval in chats that have read web pages or other outside content; deleting things in Moss and running commands still ask. [PR #3419](https://github.com/motioneso/moss/pull/3419)

### 2026-10-10

#### Fixed

- **Forgetting a memory fact works.** Choosing Forget on a saved memory now removes it instead of showing an error. [PR #3084](https://github.com/motioneso/moss/pull/3084)
- **Long attachments read in full.** Moss now reads all of a long PDF or text attachment and can search it for a figure or word. [PR #3373](https://github.com/motioneso/moss/pull/3373)
- **Clearer everyday screens and recovery.** Everyday screens keep useful information when requests fail, and phone controls, settings and dialogs are easier to read and use with a keyboard. [PR #3348](https://github.com/motioneso/moss/pull/3348)
- **Readable planning screens on phones.** Tasks and Calendar keep useful context when a request fails, and planning dialogs and Workshop conversations fit narrow screens more reliably. [PR #3347](https://github.com/motioneso/moss/pull/3347)
- **Clearer settings and keyboard navigation.** Settings keep useful information when a load fails, phone navigation and dialogs behave more reliably, and theme previews show clearer readability warnings. [PR #3346](https://github.com/motioneso/moss/pull/3346)
- **More reliable keyboard controls.** Dialogs, menus and settings controls are easier to read and use with a keyboard, and narrow pages fit better when a scrollbar is present. [PR #3344](https://github.com/motioneso/moss/pull/3344)
- **Medication times follow your clock format.** Medication times on Today now follow your 12-hour or 24-hour time setting. [PR #3337](https://github.com/motioneso/moss/pull/3337)
- **Chat no longer flashes a connect prompt.** The chat drawer no longer briefly shows the connect-a-provider message when you open it after a model has been added. [PR #3329](https://github.com/motioneso/moss/pull/3329)

#### Added

- **Finance first budget, money moves in chat and Finance settings.** Finance drafts your first budget for you, Moss can move money between categories and sort transactions when you ask, and Finance has a settings page where you choose how much it does on its own. [PR #3312](https://github.com/motioneso/moss/pull/3312)

#### Changed

- **Chat makes small trusted changes without asking.** When you chat through Claude, Codex or another outside assistant, changes you have already allowed, such as a budget move under your Finance limit, now happen without an approval card, while anything larger or riskier still asks first. [PR #3386](https://github.com/motioneso/moss/pull/3386)

### 2026-10-09

#### Fixed

- **Data download includes all your records.** Your data download now includes your full memory, goals, notifications, followed sports teams and activity history, which were missing before. [PR #3292](https://github.com/motioneso/moss/pull/3292)
- **Update check and restart after update.** The daily check for new versions now saves its result, and restarting after an update now works on the standard production setup. [PR #3294](https://github.com/motioneso/moss/pull/3294)
- **Snoozed commitments come back.** Commitments you snooze now return to your review list when the snooze ends, and the assistant now respects which kind of commitments you ask it to list. [PR #3297](https://github.com/motioneso/moss/pull/3297)
- **Small fixes to goals, people, chat and Food.** Clearing a goal's target date now works, name lookups ignore capital letters, the chat box keeps your text if a message is refused, and the Food day view updates after Moss logs something for you. [PR #3304](https://github.com/motioneso/moss/pull/3304)
- **Job Search buttons and warnings.** Roles that have not been scored no longer show Save and Pass buttons that did nothing, turning a job source on or off now confirms the real result, and the resume warning says exactly which roles will be scored again. [PR #3302](https://github.com/motioneso/moss/pull/3302)
- **Briefings show the right all-day events and tools.** Evening briefings now list tomorrow's all-day events correctly, and briefings can use tools from added modules. [PR #3295](https://github.com/motioneso/moss/pull/3295)
- **Reply works for family members.** The Reply button on Today now works for family members whenever chat is available, instead of staying greyed out. The member setup no longer shows a personal key box that did nothing. [PR #3293](https://github.com/motioneso/moss/pull/3293)
- **Notification sensitivity is now saved.** The Quiet, Balanced and Proactive setting now stays where you put it and changes how often Moss sends you push notifications. Balanced, the default, no longer sends low-urgency pushes straight away, even for people who never changed the setting. [PR #3289](https://github.com/motioneso/moss/pull/3289)
- **Expired alerts and digest gaps.** Alert cards that have expired now disappear and cannot be restored, and the notification digest no longer skips notifications when more than 50 are waiting. [PR #3301](https://github.com/motioneso/moss/pull/3301)
- **News refresh, topic filters and dismissed stories.** News sources that had a temporary outage now come back on their own, topic filters show the matching headlines again, and stories you dismissed no longer reappear in your briefings. [PR #3298](https://github.com/motioneso/moss/pull/3298)
- **Sports briefing and ticker fixes.** The morning briefing now shows a followed team's current game instead of yesterday's result, and the sports ticker no longer breaks when you follow your first team. [PR #3300](https://github.com/motioneso/moss/pull/3300)
- **Medication times and failed saves.** Medication doses now appear at the right time and day for your time zone, every-few-hours schedules count correctly, and a wellness note you type is kept with an error message if saving fails. [PR #3283](https://github.com/motioneso/moss/pull/3283)
- **Workshop replies no longer get stuck.** Workshop no longer shows an endless "Thinking" after a failed reply, and it now shows new replies in long projects. [PR #3296](https://github.com/motioneso/moss/pull/3296)
- **Deleted household members no longer appear in assistant answers.** When someone is removed from your household, the assistant no longer reports their shared accounts, transactions or spending. [PR #3269](https://github.com/motioneso/moss/pull/3269)
- **Memory and note search accuracy.** Corrected memories can now be forgotten, deleted notes no longer show up in search, facts about other people are no longer saved as facts about you, and chat now recalls relevant memories automatically. [PR #3271](https://github.com/motioneso/moss/pull/3271)
- **Multi-day events show on every day.** Calendar events that last several days, or run past midnight, now appear on each day they cover instead of only the first. [PR #3287](https://github.com/motioneso/moss/pull/3287)
- **Sending email from chat.** Replying to an email from chat now works for regular mail accounts, and a mail-folder problem no longer makes Moss say a sent email was not sent. [PR #3270](https://github.com/motioneso/moss/pull/3270)
- **Chat no longer sees hidden page text.** Moss no longer picks up text from parts of a page that are hidden or marked private when it looks at what you are viewing. [PR #3254](https://github.com/motioneso/moss/pull/3254)
- **Task edits no longer lose data.** Editing a repeating task, moving a task with subtasks to another list, searching in plain words, and saving a task while it is still loading now all keep your changes instead of dropping or overwriting them. [PR #3272](https://github.com/motioneso/moss/pull/3272)
- **Automatic day planning no longer books unapproved drafts.** When Moss plans your day automatically, it now adds only the time blocks it created itself. A draft you have not approved can no longer end up on your calendar. [PR #3205](https://github.com/motioneso/moss/pull/3205)
- **Upgrades with saved News and Sports sources.** Updating Moss no longer fails to start when you already have custom News or Sports sources saved. [PR #3207](https://github.com/motioneso/moss/pull/3207)
- **Creating goals works again.** Adding a new goal, or adding progress notes to a goal, no longer fails. [PR #3206](https://github.com/motioneso/moss/pull/3206)
- **Finance screens refresh after actions.** Finance pages no longer get stuck on Loading after you sync, change a category, or set a budget. [PR #3203](https://github.com/motioneso/moss/pull/3203)
- **Bank transactions now sync.** Transactions from your connected banks now arrive even when the bank's live balance check fails, and a first sync runs as soon as you connect. [PR #3166](https://github.com/motioneso/moss/pull/3166)

#### Changed

- **Redesigned Finance budget, transactions and accounts.** Finance has a new budget you can edit in place, a transactions list where Moss sorts new spending for you to check, and a clearer accounts page. [PR #3188](https://github.com/motioneso/moss/pull/3188)

### 2026-10-08

#### Fixed

- **Recover meeting audio after call changes.** A meeting recording now keeps going when you join a browser call such as Teams or Google Meet. It reconnects the audio by itself, and a few seconds may be missed while it does. [PR #3153](https://github.com/motioneso/moss/pull/3153)
- **Reduce speaker echo in meeting recordings.** Meeting recordings use the Mac’s voice processing to reduce speaker audio picked up by the microphone. [PR #3120](https://github.com/motioneso/moss/pull/3120)
- **Starting meeting recordings.** Meeting recording on Mac can recover from brief microphone startup hiccups without needing Resume. [PR #3119](https://github.com/motioneso/moss/pull/3119)
- **Cleaner meeting transcripts during silence.** Silent and near-silent recording chunks no longer create repeated transcript lines. [PR #3104](https://github.com/motioneso/moss/pull/3104)
- **Meeting recording on Mac.** Meeting recording on the mac no longer stops itself a moment after starting. [PR #3099](https://github.com/motioneso/moss/pull/3099)

### 2026-10-07

#### Fixed

- **Meeting summaries use your default model.** Meeting summaries use your default model, explain unavailable setups and timeouts clearly, and never switch to another model. [PR #3093](https://github.com/motioneso/moss/pull/3093)
- **Clearer action outcomes.** Unattended writes now show a quiet result line, expired requests stay in their original chat, and saved questions stay before replies in history and exports. [PR #3091](https://github.com/motioneso/moss/pull/3091)

#### Changed

- **Simpler meetings with your Mac.** Link your Mac once and start recording from a small pill on your screen; the meeting page now shows just the transcript and your notes, and a summary is written when you stop. [PR #3056](https://github.com/motioneso/moss/pull/3056)
- **Clearer action approvals.** Deleting a note now always asks first, even when note changes are trusted, and approval cards explain corrections, show clearer keyboard focus, and keep completed choices quiet. [PR #3094](https://github.com/motioneso/moss/pull/3094)

### 2026-10-06

#### Changed

- **Moss can do much more of the app from chat.** Moss can now find and use many more of the app's own actions from chat, such as reviewing memory suggestions, and it shows you a card to approve before deleting anything. Existing chats ask before every change, even in YOLO, until you start a new chat. New chats still ask before every change when they use an outside agent or tools someone else installed, and ask after reading outside content; tools from integrations and add-ons you connected yourself no longer make them ask. Memory suggestions now have clear labels instead of raw labels. [PR #3071](https://github.com/motioneso/moss/pull/3071)

### 2026-10-05

#### Added

- **Choose your decision model.** You can now use Cloudflare's Clef, or any service compatible with Jev, to sort mail and judge focus. [PR #3059](https://github.com/motioneso/moss/pull/3059)
- **Meeting drafts, notes and data export.** Create meeting drafts, keep personal notes, find meetings in History and include retained meeting data in your account export; recording is not available yet. [PR #2982](https://github.com/motioneso/moss/pull/2982)

#### Changed

- **Loading screen matches your colours.** The loading screen now follows your light or dark setting and shows a gently animated Moss logo instead of a spinning circle. [PR #3052](https://github.com/motioneso/moss/pull/3052)

#### Fixed

- **Timed-out quick checks now appear in Activity.** When a quick check runs past its time limit, the activity log now says so instead of showing nothing. [PR #3064](https://github.com/motioneso/moss/pull/3064)
- **Connection classifier counts only tools that can answer.** The classifier panel on a connection page no longer counts look-up tools that it can never offer. [PR #3062](https://github.com/motioneso/moss/pull/3062)
- **Repeated notices keep their own cards.** When two notices arrive with the same title, each one now keeps its own card with its own details. [PR #3063](https://github.com/motioneso/moss/pull/3063)
- **Small settings screen fixes.** Admin menu labels now meet the minimum text size, and the Activity filter row wraps instead of running off the edge on narrow phones. [PR #3060](https://github.com/motioneso/moss/pull/3060)

### 2026-10-04

#### Fixed

- **Classifier trial counts connected tools correctly.** The classifier trial report now counts a correct pick of a connected tool as a match instead of a miss. [PR #3050](https://github.com/motioneso/moss/pull/3050)
- **Model filter list on Activity looks right again.** The list of models you can filter by on the Activity page now shows tidy single-line rows with normal-size checkboxes. [PR #3048](https://github.com/motioneso/moss/pull/3048)
- **Kept-out tools left out of trial comparisons.** Trial comparisons no longer identify kept-out tools as the tool chat used; the original message text is still saved. [PR #3037](https://github.com/motioneso/moss/pull/3037)
- **Moss no longer stalls for minutes on some requests.** Moss stays responsive while it indexes your notes and memory in the background, and checking your email no longer hangs for minutes. [PR #3030](https://github.com/motioneso/moss/pull/3030)
- **Top bar readable in custom themes.** The top bar stays readable when you make a custom theme while dark mode is on. [PR #3018](https://github.com/motioneso/moss/pull/3018)
- **Task window close button back in the corner.** The close button on the task details window now sits in the top-right corner, and the title lines up with the rest of the form. [PR #3007](https://github.com/motioneso/moss/pull/3007)
- **Clearer notice about what is shared when preparing tools.** The notice shown before preparing a connection's tools now says plainly that text from the service, such as tool descriptions, is sent as written and is not checked for secrets. [PR #2996](https://github.com/motioneso/moss/pull/2996)

#### Changed

- **Moss now runs tools it is sure about by itself.** With the Classifier switched on, Moss can now run a tool it is confident about without asking, and the confidence needed for tools that send things out or delete things is slightly lower. [PR #3045](https://github.com/motioneso/moss/pull/3045)
- **Clearer classifier controls on each connection.** Each connection now shows whether its safety check is off, getting ready, ready or needs attention, lets you keep a single tool out of it with an undo, and shows tools by a readable name. [PR #3033](https://github.com/motioneso/moss/pull/3033)
- **Your assistant's name now shows everywhere.** The name you give your assistant now appears throughout the app, including the loading screen, menu and settings, instead of the word Moss. [PR #3032](https://github.com/motioneso/moss/pull/3032)
- **Catch-up shows the emails worth your attention.** The catch-up section on Today now lists each email worth knowing about, who it is from and what it says, with buttons to open it, reply, turn it into a task, or dismiss it. [PR #3031](https://github.com/motioneso/moss/pull/3031)
- **A clearer page for each connection.** Opening a connection now uses the full width, groups its tools by what they do, marks the ones that ask before running, and lets you allow sending tools to send without asking. [PR #3014](https://github.com/motioneso/moss/pull/3014)
- **Today header contour lines are back.** The faint contour lines behind the Today header are back. [PR #3017](https://github.com/motioneso/moss/pull/3017)
- **Connection tools get ready for the classifier on their own.** When you turn on the classifier for a connection, Moss now prepares that connection's tools in the background, and again whenever you switch a tool back on, so you no longer review each tool by hand before it can be used. [PR #3009](https://github.com/motioneso/moss/pull/3009)
- **Safe connected tools run without asking.** When a connected service's tool is sorted as only looking things up or changing things, Moss now uses it in chat without asking you first, while sensitive tools, tools that send things out and tools not yet sorted still ask. [PR #3011](https://github.com/motioneso/moss/pull/3011)
- **Same date line on every page.** Every page now shows today's date under its title, the way Wellness does. [PR #3008](https://github.com/motioneso/moss/pull/3008)
- **Connected tools are sorted by what they do.** When you add or refresh a connection, Moss now asks your chat model to sort each of its tools by what it does, which uses some of your model allowance and shows up in your activity history. [PR #3006](https://github.com/motioneso/moss/pull/3006)
- **One activity history for everything Moss does.** Your Activity page now shows every kind of work Moss did for you, with what happened, how long it took, and the details of each step. Filter by time, module, or model; your choices are remembered. [PR #2976](https://github.com/motioneso/moss/pull/2976)

#### Added

- **Choose your page header colour.** Custom themes can now set the colour of the header at the top of every page. [PR #3021](https://github.com/motioneso/moss/pull/3021)
- **A redesigned theme editor with a nav bar color.** Your own color themes can now set the color of the navigation bar, pick from a pasted palette in every color box, and change a color by clicking that part of the preview. [PR #3004](https://github.com/motioneso/moss/pull/3004)

### 2026-10-03

#### Changed

- **A refreshed Tasks page.** Tasks now pairs a park-inspired layout with a visible list index, keeping quick capture and both task views close at hand. [PR #2972](https://github.com/motioneso/moss/pull/2972)
- **Small text on Today is easier to read.** The smallest labels and notes on the Today screen are a little larger, and the layout looks the same. [PR #2948](https://github.com/motioneso/moss/pull/2948)
- **Cleaner docked chat panel.** The chat panel beside your page now sits flush against the edge with a single divider, and the message box has one outline instead of two. [PR #2958](https://github.com/motioneso/moss/pull/2958)
- **Simpler tool switches.** Each tool in a connection now has a single on/off switch, and Moss no longer refuses to repeat the same request to a connected tool. [PR #2953](https://github.com/motioneso/moss/pull/2953)

#### Fixed

- **Tool group switches.** Turning a group of tools on or off in a connection now switches every tool in that group, and the group switch shows the right state. [PR #2992](https://github.com/motioneso/moss/pull/2992)
- **Account menu is easier to reach on phones.** The account area in the navigation now shows just your name and picture, and its menu is fully visible on a phone without scrolling. [PR #2988](https://github.com/motioneso/moss/pull/2988)
- **Readable model name in chat.** The model button above the chat box now shows the model's readable name instead of a long technical code. [PR #2980](https://github.com/motioneso/moss/pull/2980)
- **Trail Marker focus checks now expire after 30 days.** Trail Marker's focus checks are now deleted after 30 days as promised, and they are included in your data export and removed when your account is deleted. [PR #2977](https://github.com/motioneso/moss/pull/2977)
- **Starting a new chat stops the current reply.** Starting a new chat now stops the reply that was still being written, so it can no longer leak into the new chat. [PR #2963](https://github.com/motioneso/moss/pull/2963)
- **Refreshing your nudges on Today works again.** Refreshing the "On your radar" nudges on Today no longer fails with an error. [PR #2967](https://github.com/motioneso/moss/pull/2967)
- **Chat box no longer disappears while typing.** If no chat model is connected, the message box stays put while you type instead of vanishing, and your draft is never lost when the connection status loads. [PR #2965](https://github.com/motioneso/moss/pull/2965)

#### Added

- **Expand button for chat.** You can now expand the chat to fill the whole screen beside the menu, and History and private chat are in a new More menu. [PR #2961](https://github.com/motioneso/moss/pull/2961)
- **Temporary classifier shadow report.** Admins can open a temporary Shadow report from the Classifier row while the gate runs in Shadow, showing how often the classifier agreed with the main chat model over the last 7, 30 or 90 days. [PR #2964](https://github.com/motioneso/moss/pull/2964)

### 2026-10-02

#### Fixed

- **Easier tapping on Today for phones.** Small links and buttons on the Today screen, such as the section links under the headline, the add-medication plus and the team story links, are now easier to tap on a phone. [PR #2947](https://github.com/motioneso/moss/pull/2947)
- **No more blank page while Moss loads.** If Moss is slow to start, you now see the loading screen right away instead of an empty page. [PR #2944](https://github.com/motioneso/moss/pull/2944)
- **Sports no longer says "a quiet night" during a game.** The Tonight section on Today no longer claims a quiet night while one of your teams is playing or has already played. [PR #2945](https://github.com/motioneso/moss/pull/2945)
- **Easier-to-read text in a few places.** Some small notes on Today, faint labels in dark mode, the Delete account button and a warning number are now easier to read. [PR #2946](https://github.com/motioneso/moss/pull/2946)
- **Chat no longer says it is ready when no AI model is connected.** When no AI model is connected, the chat panel now says so and offers a Connect a provider button instead of a message box that goes nowhere. [PR #2926](https://github.com/motioneso/moss/pull/2926)
- **Today header shows the right time of day and why a briefing is missing.** The Today header no longer says "Morning briefing" in the afternoon, and when your briefing is not ready it now tells you why or when it will run. [PR #2929](https://github.com/motioneso/moss/pull/2929)
- **Your own sent emails no longer show as needing you.** Emails you sent yourself no longer appear in your briefings as waiting for your decision. [PR #2880](https://github.com/motioneso/moss/pull/2880)

#### Changed

- **Chat now sits beside the page on wide screens.** On a wide screen, opening chat now makes room for it next to what you are looking at, so you can see your day while you ask about it. [PR #2941](https://github.com/motioneso/moss/pull/2941)
- **Settings has a new look and one Connections page.** Settings now matches the rest of the app, your connected accounts, notes folder and services live together on one Connections page, and on phones you pick a section from a menu. [PR #2935](https://github.com/motioneso/moss/pull/2935)
- **Chat panel works better with the keyboard.** Opening the chat puts the cursor in the message box, Escape closes it and takes you back to where you were, and on a phone the Tab key no longer wanders off behind the chat. [PR #2938](https://github.com/motioneso/moss/pull/2938)
- **Quieter Today on empty days.** When your briefing, priorities and evening review are all empty, Today now shows a single short line instead of three separate empty messages. [PR #2931](https://github.com/motioneso/moss/pull/2931)
- **Model activity log now lists every model call.** The admin Model activity page now also shows chat replies, background jobs, memory embeddings, and account checks, not just some of the calls Moss makes. [PR #2904](https://github.com/motioneso/moss/pull/2904)
- **Settings fills the screen and reads more plainly.** Settings now uses the full width of your screen, the Activity page describes what Moss did in plain words, and a few Settings pages have clearer names: Your assistant, AI providers and What's new. [PR #2930](https://github.com/motioneso/moss/pull/2930)
- **The sorting model is now the classifier.** The assistant settings screen calls the sorting model the classifier and adds the new classifier gate choice, which stays off until a tool is approved. [PR #2897](https://github.com/motioneso/moss/pull/2897)

#### Added

- **Ask Moss to delete your classifier trial records.** You can now ask Moss in chat to delete the private trial records the classifier keeps about your messages; Moss asks you to confirm before it deletes anything. [PR #2937](https://github.com/motioneso/moss/pull/2937)
- **Choose which connected tools the classifier may use.** The connected-service screen now lets you review each tool before the classifier may use it, with a clear risk choice, a preview of what is sent, and a switch that never turns tools on by itself. [PR #2902](https://github.com/motioneso/moss/pull/2902)
- **Model activity log.** Administrators can review the model calls the assistant makes, with the time, kind, model and result, without exposing any chat content. [PR #2900](https://github.com/motioneso/moss/pull/2900)

### 2026-10-01

#### Changed

- **Steadier morning briefing order.** Your morning briefing now lists timed events in clock order before open-ended tasks, folds quiet events into the opening, and always gives sports its own heading. [PR #2849](https://github.com/motioneso/moss/pull/2849)

#### Fixed

- **Evening review stays on your day.** The evening review no longer adds made-up remarks about your email or account setup. [PR #2877](https://github.com/motioneso/moss/pull/2877)
- **Morning briefing keeps the day in time order.** The morning briefing now lists timed items in clock order and no longer adds a section that only repeats an event's name. [PR #2859](https://github.com/motioneso/moss/pull/2859)
- **Admins keep access to shared AI providers.** When an admin who set up a shared AI provider is later demoted, the remaining admins can still see and manage it. [PR #2855](https://github.com/motioneso/moss/pull/2855)
- **All-day events stay on the right day.** All-day calendar events now show on their own date in Today and in your briefings, instead of one day early when you are west of UTC. [PR #2852](https://github.com/motioneso/moss/pull/2852)
- **Today page jump links.** Jumping to a section on the Today page now leaves a gap below the top bar instead of tucking the section underneath it. [PR #2851](https://github.com/motioneso/moss/pull/2851)
- **Quote marks in chat tool steps.** Expanding a step in the chat now shows quote marks and ampersands as normal characters instead of strange codes. [PR #2848](https://github.com/motioneso/moss/pull/2848)

### 2026-09-30

#### Added

- **Tool updates are tested before they are used.** When a newer version of the Claude or Codex tools is available, Moss now tries it out first and keeps the current one if the test fails, and the AI providers screen tells you what happened and lets you try again. [PR #2836](https://github.com/motioneso/moss/pull/2836)
- **Provider cards show the installed AI tool version.** Each AI provider card now shows which version of its helper tool is installed, and a clear message appears when the tool is too old for the chosen model. [PR #2818](https://github.com/motioneso/moss/pull/2818)
- **Favorite models in the chat model picker.** The chat model picker now groups models by provider, and you can star models to keep them at the top. [PR #2812](https://github.com/motioneso/moss/pull/2812)

#### Fixed

- **Admins see models on shared AI providers.** When one admin sets up an AI provider, other admins now see its list of models instead of an empty list. [PR #2845](https://github.com/motioneso/moss/pull/2845)
- **Briefings skip finished commitments.** Your morning and evening briefings now only mention commitments that are still open, instead of ones you have already finished or dropped. [PR #2846](https://github.com/motioneso/moss/pull/2846)
- **Refresh models on a shared AI provider.** An administrator can now refresh or add models on an AI provider that another administrator set up, instead of getting an error. [PR #2840](https://github.com/motioneso/moss/pull/2840)
- **Fresher email, clearer sync errors.** New mail shows up sooner during long catch-ups, a failed sync now says why in plain words, and a message that keeps failing stops being retried forever. The Email extraction setting is now called Email reading. [PR #2819](https://github.com/motioneso/moss/pull/2819)

#### Changed

- **Clearer task blocks on Today.** Task blocks on your Today schedule now show a Flexible tag, say Proposed when Moss is suggesting one, and note which meeting a preparation block is for. [PR #2799](https://github.com/motioneso/moss/pull/2799)

### 2026-09-29

#### Fixed

- **Evening planning shows the evening report with headings.** When you plan tomorrow, the evening report now shows its sections with proper headings and paragraphs instead of one long block of text. [PR #2815](https://github.com/motioneso/moss/pull/2815)
- **Evening briefing links open the full report.** On Today in the evening, "Read the full evening briefing" and "What informed this?" now open the full evening report instead of doing nothing. [PR #2813](https://github.com/motioneso/moss/pull/2813)
- **Moss stays up when its database restarts.** Moss no longer shuts down briefly when its database restarts. [PR #2803](https://github.com/motioneso/moss/pull/2803)
- **Email sync no longer re-checks sorted mail.** Moss no longer re-reads email it has already sorted every time it syncs, and new mail now arrives on schedule even while an older catch-up is still running. [PR #2806](https://github.com/motioneso/moss/pull/2806)
- **Clearer sources in the morning report.** The list of what informed your report now shows plain names for each source, with what each contributed. [PR #2791](https://github.com/motioneso/moss/pull/2791)
- **Cleaner Today header.** The Today header no longer has a faint line pattern behind it, and "Prepared at" now shows am or pm. [PR #2795](https://github.com/motioneso/moss/pull/2795)

#### Added

- **Re-run a briefing from chat.** You can ask Moss in chat to re-run one of your briefings, and it tells you when the new one is ready. [PR #2811](https://github.com/motioneso/moss/pull/2811)
- **Notes on finished items and tomorrow's plan.** Your evening recap now shows a short note under each finished task, and the plan for tomorrow points out real free time and tucks away task blocks already on your calendar. [PR #2802](https://github.com/motioneso/moss/pull/2802)
- **Morning Today shows where your next errand is.** The morning Today page now adds a short note naming a later event today that has a place, with its time, and shows nothing when no event has one. [PR #2801](https://github.com/motioneso/moss/pull/2801)
- **News note on Today.** The news section on your Today page now has a short "Your news, in context" note under the smaller stories. [PR #2798](https://github.com/motioneso/moss/pull/2798)

#### Changed

- **Smarter email sorting.** Moss can now sort your email with your chosen sorting model, and it keeps receipts, confirmations and account notices out of your briefings while leaving them in your mail and search. [PR #2808](https://github.com/motioneso/moss/pull/2808)
- **Evening open loops offer choices.** In the evening, each open item now says why it is still open and lets you move it to tomorrow, pick another day, or let it go. [PR #2800](https://github.com/motioneso/moss/pull/2800)
- **Morning side column shows what moved overnight.** The morning Today page now tells you when a block in your plan moved since your morning report was prepared, and no longer repeats your counts and agenda beside the schedule. [PR #2797](https://github.com/motioneso/moss/pull/2797)

### 2026-09-28

#### Fixed

- **Evening Today no longer repeats the day's schedule.** The evening version of the Today page no longer shows a second copy of your schedule after the open loops. [PR #2794](https://github.com/motioneso/moss/pull/2794)
- **Sports on Today no longer comes up empty when the page loads.** Sports scores and headlines on the Today page now load reliably even when many things on the page are fetching at once. [PR #2780](https://github.com/motioneso/moss/pull/2780)
- **Sports live browser helper works in the packaged install.** Sports can use its live browser helper again to find game sources in the packaged install. [PR #2778](https://github.com/motioneso/moss/pull/2778)
- **Cleaner morning briefing text.** The morning briefing no longer shows stray "Headline:" and "Lead:" labels, and the full briefing now opens with a clear lead paragraph followed by lighter, easier-to-scan sections. [PR #2769](https://github.com/motioneso/moss/pull/2769)
- **Evening briefing mentions your email again.** The evening briefing now covers email that arrived today, including mail that may need you, suggested commitments and worth-knowing updates, instead of always saying there was no email. [PR #2772](https://github.com/motioneso/moss/pull/2772)
- **Morning briefing shows the right email and tasks.** The morning briefing now mentions email that may need you, suggested commitments and worth-knowing updates, and lists only tasks you finished since the last briefing instead of every task you ever completed. [PR #2768](https://github.com/motioneso/moss/pull/2768)
- **Evening briefing no longer repeats itself on Today.** The evening view on Today now shows each part of your evening briefing once, in the section it belongs to, instead of repeating the whole briefing three times. [PR #2762](https://github.com/motioneso/moss/pull/2762)

#### Changed

- **Fuller morning briefing.** Your morning briefing now walks through the day's events in order with their times and places, includes today's forecast, and says plainly what to prepare. [PR #2773](https://github.com/motioneso/moss/pull/2773)

### 2026-09-27

#### Fixed

- **Wrapped Tonight rows align with the section edge.** The first game on each row of the Sports Tonight list now lines up with the rest instead of sitting indented behind a stray divider line. [PR #2754](https://github.com/motioneso/moss/pull/2754)
- **News no longer repeats one story across outlets.** The news area on the Today screen no longer shows the exact same story more than once when several outlets carry it. [PR #2750](https://github.com/motioneso/moss/pull/2750)
- **The full morning briefing is properly formatted.** Headings, emphasis and lists in the morning briefing now display as formatting instead of stray symbols. [PR #2741](https://github.com/motioneso/moss/pull/2741)
- **Chat shows action results after a slow start.** Chat now shows what it did, and asks for approvals, even when chat finished setting up after the page opened. [PR #2740](https://github.com/motioneso/moss/pull/2740)

#### Changed

- **Morning report names what each source added.** The full morning briefing lists each source with its time and what it contributed to the report. [PR #2756](https://github.com/motioneso/moss/pull/2756)
- **Live game cards show the quarter, period, or inning.** A followed team's card that shows a live score now also shows where the game is (like "Q3 4:12"), and the card is the same height as when it shows the team's next game. [PR #2755](https://github.com/motioneso/moss/pull/2755)
- **Needs You includes at-risk tasks.** Today now groups overdue and at-risk tasks under Needs You and includes them in the count. [PR #2719](https://github.com/motioneso/moss/pull/2719)
- **A clearer full morning briefing.** The full morning briefing explains the day in more detail while Today stays focused on actions. [PR #2726](https://github.com/motioneso/moss/pull/2726)

#### Added

- **First-meeting card shows real preparation time.** Today's first-meeting card now tells you about a real preparation block before the meeting, when one exists, and links straight to that meeting instead of just the calendar. [PR #2758](https://github.com/motioneso/moss/pull/2758)
- **Open time and breaks in the day's schedule.** The Today page's schedule now shows the gaps between your task blocks and appointments — a short break, or open time — and tells you when the day's commitments are done. [PR #2751](https://github.com/motioneso/moss/pull/2751)

### 2026-09-26

#### Fixed

- **Persona preview hint for free-text personas.** The Assistant settings preview now invites you to press Preview to hear how your assistant actually sounds, instead of showing a made-up sample or an old one after you make changes. [PR #2725](https://github.com/motioneso/moss/pull/2725)
- **Assistant response preview works with connected agents.** Preview response now shows a real answer when your assistant uses a connected command-line agent. [PR #2739](https://github.com/motioneso/moss/pull/2739)
- **AI chats use selected provider.** Chats now use the AI assistant selected by an administrator. [PR #2727](https://github.com/motioneso/moss/pull/2727)
- **Removing this device fully turns off its push notifications.** Removing the device you are using from notification settings now also asks that browser to cancel its push registration, and turning notifications back on afterwards no longer leaves a duplicate device behind. [PR #2723](https://github.com/motioneso/moss/pull/2723)
- **Standings say when they could not be updated.** When the latest standings cannot be fetched, the standings area now says so instead of looking empty or out of date without explanation. [PR #2722](https://github.com/motioneso/moss/pull/2722)
- **Use newly available Codex models.** Codex chat can use newer models offered after refreshing the model list without requiring a new sign-in or installation. [PR #2721](https://github.com/motioneso/moss/pull/2721)
- **Old assistant activity history cleared out again.** Old assistant activity history is now cleared out on schedule again, instead of piling up forever. [PR #2724](https://github.com/motioneso/moss/pull/2724)
- **Clearer morning briefing recovery.** The morning briefing now explains when email may be behind, what informed the report when no evening plan was available, and when a retry needs attention. [PR #2711](https://github.com/motioneso/moss/pull/2711)
- **YOLO approvals for Codex tools.** Codex command requests now honor your active YOLO setting while retaining blocked-path checks. [PR #2718](https://github.com/motioneso/moss/pull/2718)
- **Newer Codex models.** Moss can now show newer models available through your Codex account. [PR #2716](https://github.com/motioneso/moss/pull/2716)

#### Added

- **Refresh stale email before the morning briefing.** When email has not synced in over a day, you can refresh it and see a new morning briefing once syncing completes. [PR #2715](https://github.com/motioneso/moss/pull/2715)

### 2026-09-25

#### Fixed

- **Clearer Today follow-up count.** Today’s follow-up count now includes visible loose ends, and email catch-up appears as a short informational summary. [PR #2710](https://github.com/motioneso/moss/pull/2710)
- **Keep the morning briefing open when today's plan is unavailable.** Your morning briefing stays open when today's task plan is unavailable, with a clear message. [PR #2704](https://github.com/motioneso/moss/pull/2704)
- **Codex works for everyone once an administrator connects it.** When an administrator connects Codex, everyone on the same Moss instance can now chat and run background tasks with it, without signing in themselves. [PR #2694](https://github.com/motioneso/moss/pull/2694)
- **Background AI tasks sign in reliably for every user.** Background tasks such as email sorting now sign in to Claude correctly for each person on a shared Moss instance. [PR #2693](https://github.com/motioneso/moss/pull/2693)

#### Changed

- **More control over tomorrow.** Moss previews placement edits before you save and uses your day-capacity choice to plan more or fewer task blocks. [PR #2712](https://github.com/motioneso/moss/pull/2712)

### 2026-09-24

#### Fixed

- **Background AI tasks work again with the newest Claude models.** Job scoring, briefings and email reading stopped working when Moss used the newest Claude model, and now run again. [PR #2688](https://github.com/motioneso/moss/pull/2688)
- **Moss knows where every setting lives.** Moss now points you to the right settings page when you ask it where to change something. [PR #2677](https://github.com/motioneso/moss/pull/2677)
- **Background AI jobs keep working after heavy use.** Background AI jobs like briefing writing and email sorting no longer stop working after heavy use. [PR #2675](https://github.com/motioneso/moss/pull/2675)
- **Sports scores are back.** Scores, results and schedules show up again on the Sports page and the Today card, and the Sports page now tells you when it could not get fresh scores. [PR #2684](https://github.com/motioneso/moss/pull/2684)
- **Briefings are written by your AI subscription.** Morning and evening briefings are now written by the AI model you signed in with, instead of arriving as a plain list. [PR #2665](https://github.com/motioneso/moss/pull/2665)
- **Backup briefing text no longer takes over Today.** When Moss cannot write your briefing, the Today page now keeps its normal header instead of showing a raw list of counts. [PR #2664](https://github.com/motioneso/moss/pull/2664)
- **Clearer chat error when per-user mode is off.** Chat now explains how to fix it when the server is set up without per-user mode, instead of showing a generic unavailable message. [PR #2544](https://github.com/motioneso/moss/pull/2544)
- **National team follows no longer pull in the whole World Cup.** Following a national team now shows that team's own news and keeps its tournament's standings out of the way unless the tournament is running. [PR #2663](https://github.com/motioneso/moss/pull/2663)
- **Morning briefings no longer fail when you follow sports teams.** Morning briefings now finish even if one source has a problem, and they can include your followed teams again. [PR #2658](https://github.com/motioneso/moss/pull/2658)
- **Readable account name in the sidebar.** The account name in the sidebar is readable again, and the Settings entry in the account menu no longer spills out of its box. [PR #2656](https://github.com/motioneso/moss/pull/2656)
- **Photos and team logos stay on Today.** Sports photos and team logos no longer disappear until a hard refresh, and more news stories on Today now show their photo. [PR #2654](https://github.com/motioneso/moss/pull/2654)
- **No false warning after saving tomorrow's plan.** Saving tomorrow's plan in the evening no longer shows a warning that the plan changed. [PR #2650](https://github.com/motioneso/moss/pull/2650)

#### Changed

- **Sports page team cards match Today.** The team cards along the top of the Sports page now use the same clean look as the sports cards on Today, with the next game shown as text at the bottom of each card. [PR #2667](https://github.com/motioneso/moss/pull/2667)
- **Chat skill suggestions use the normal font.** The skill suggestions that pop up while you type in chat now use the same font as the rest of the app. [PR #2668](https://github.com/motioneso/moss/pull/2668)
- **Next game lines up across your team cards on Today.** On Today, each team's next game now sits at the bottom of its card, so they line up neatly across the row. [PR #2666](https://github.com/motioneso/moss/pull/2666)
- **Faster News and Sports filters.** Your News and Sports filters now remember which stories they have already checked, so refreshing the page is quicker. [PR #2662](https://github.com/motioneso/moss/pull/2662)
- **Faster story filters with a sorting model.** When you set a sorting model, News and Sports use it to check stories against your saved preferences, so refreshes are much faster. [PR #2627](https://github.com/motioneso/moss/pull/2627)
- **Smoother dark mode details.** In dark mode, divider lines are easier to see and hover highlights now use a soft tint of your theme color instead of a bright block. [PR #2655](https://github.com/motioneso/moss/pull/2655)
- **Dark mode keeps your theme colors.** In dark mode every color theme now keeps its real accent color instead of switching to a pale version, and Sage looks right again. [PR #2653](https://github.com/motioneso/moss/pull/2653)
- **Cleaner followed teams on Today.** Your followed teams and leagues on the Today page now appear as newspaper-style columns with their logos and colors. [PR #2652](https://github.com/motioneso/moss/pull/2652)
- **Trail-map texture on the Today header.** The Today header now has a faint trail-map pattern behind it. [PR #2651](https://github.com/motioneso/moss/pull/2651)

#### Added

- **More women's leagues and standings that remember where you were.** Sports now covers more women's competitions and the Women's Pro Baseball League, and the standings picker opens the league and division you last looked at. [PR #2669](https://github.com/motioneso/moss/pull/2669)
- **Artwork for news stories without a photo.** When the lead story on Today has no photo, Moss now shows a drawn contour print in the story's topic colors instead of an empty space. [PR #2657](https://github.com/motioneso/moss/pull/2657)

### 2026-09-23

#### Changed

- **Pause All and a Focus switch.** The Trail Marker menu now has Pause All, plus a switch to pause just Focus, in Moss's forest green. [PR #2645](https://github.com/motioneso/moss/pull/2645)
- **Pause and Resume in the Trail Marker menu.** The Trail Marker menu now has one Pause / Resume button that stops everything, replacing Disconnect and Pause Focus. [PR #2635](https://github.com/motioneso/moss/pull/2635)
- **Simpler Trail Marker menu.** The Trail Marker menu no longer has Judge Now or Check for Updates; Trail Marker checks your focus on its own, and updates are in Settings. [PR #2631](https://github.com/motioneso/moss/pull/2631)

#### Fixed

- **Trail Marker privacy fixes.** Trail Marker now only ever looks at the window you're using, stops everything while paused, and forgets its settings when you log out. [PR #2644](https://github.com/motioneso/moss/pull/2644)
- **Trail Marker approval page styling.** The page where you approve a Mac for Trail Marker now uses Moss's usual heading style. [PR #2632](https://github.com/motioneso/moss/pull/2632)

#### Added

- **Choose apps Trail Marker never watches.** You can now pick apps, like your banking app, that Trail Marker never looks at, even when it watches your whole screen. [PR #2634](https://github.com/motioneso/moss/pull/2634)

### 2026-09-22

#### Fixed

- **Next match for soccer teams.** Soccer teams you follow now show their next match on the Sports page. [PR #2614](https://github.com/motioneso/moss/pull/2614)
- **Better email reviews for non-Gmail mailboxes.** Email arriving over a standard mail account is now reviewed using its message text instead of only its subject line. [PR #2598](https://github.com/motioneso/moss/pull/2598)
- **Assistant knows where settings live again.** The assistant no longer points at settings pages that no longer exist, and now describes Wellness, Memory, Notes, Tasks, Chat and connected accounts according to what they really do today. [PR #2622](https://github.com/motioneso/moss/pull/2622)
- **Host details show the app version and commit.** The Environment, Version, Commit and Deploy mode fields under Settings > Host > Technical details now show real values instead of being blank, and on a pinned release Moss tells you when a newer version is available. [PR #2601](https://github.com/motioneso/moss/pull/2601)

#### Changed

- **Clearer Mac linking; Trail Marker can now judge focus with Jev.** When you link a Mac, the approval page now lists exactly what that Mac will be able to do, and Settings explains how to connect it. Trail Marker's focus judgment can now use TypeSafe's Jev model, in addition to any other model you've configured. [PR #2584](https://github.com/motioneso/moss/pull/2584)
- **Marketing mail sorted straight away.** Marketing mail from senders you do not know is now left out sooner, without the extra review. [PR #2600](https://github.com/motioneso/moss/pull/2600)

#### Added

- **Trail Marker focus check-ins.** While a focus block you scheduled in Moss is on, Trail Marker can check which app you are in, and — when the title alone isn't enough to tell — can look at the screen once to describe it, then nudge you if you've drifted off task. [PR #2578](https://github.com/motioneso/moss/pull/2578)
- **Sorting model.** Pick a small, fast model to sort and filter your news and sports stories. If it does not answer, Moss tries your main model instead. [PR #2623](https://github.com/motioneso/moss/pull/2623)

### 2026-09-20

#### Added

- **Trail Marker for Mac (early build).** A Mac menu-bar app can now link to your account and show up under Active sessions; it does not observe your activity. [PR #2568](https://github.com/motioneso/moss/pull/2568)
- **Link a Mac to your account.** You can now approve a Mac companion app from your browser and see or sign out each linked Mac from Active sessions. [PR #2564](https://github.com/motioneso/moss/pull/2564)

#### Changed

- **Trail Marker menu and setup window redesign.** The Trail Marker menu-bar card and setup window now follow the approved design. [PR #2573](https://github.com/motioneso/moss/pull/2573)

### 2026-09-15

#### Changed

- **Today schedule reads as an editorial timeline.** The Today schedule now shows numbered head, legend and timeline rows with committed and proposed blocks visibly distinct, and the right rail leads with quick actions. No page behavior changes; section links and dialogs behave as before. [PR #2512](https://github.com/motioneso/moss/pull/2512)
- **Today opens with a hero band.** The Today page now opens with a dark green hero carrying Moss's assessment headline, summary, prepared time and weather, with the section links directly below. No page behavior changes; section links behave as before. [PR #2511](https://github.com/motioneso/moss/pull/2511)
- **Design-fidelity token foundation.** Adds the two missing Archivo weights and the shared theme-aware palette tokens later design slices build on. Nothing visible moves except semibold text now uses the true face. [PR #2504](https://github.com/motioneso/moss/pull/2504)
- **A prepared day, from evening to morning.** Today now plans tomorrow in the evening and reports overnight changes in the morning briefing. [PR #2502](https://github.com/motioneso/moss/pull/2502)

#### Added

- **Collapsible desktop navigation rail.** The sidebar now collapses to an icon-only rail on desktop via a Collapse navigation button, and remembers the choice across reloads. Phones keep the existing navigation drawer unchanged. [PR #2509](https://github.com/motioneso/moss/pull/2509)

### 2026-09-12

#### Added

- **Save a day-plan draft.** You can save evening intent and draft blocks on an existing saved day plan with revision protection. [PR #2471](https://github.com/motioneso/moss/pull/2471)
- **Save a day plan.** You can create an empty saved day plan for a chosen day and timezone. [PR #2469](https://github.com/motioneso/moss/pull/2469)

### 2026-09-11

#### Fixed

- **Shared CLI startup repair.** Moss automatically repairs older shared CLI installations so separate accounts can use the pinned software without reinstalling. [PR #2458](https://github.com/motioneso/moss/pull/2458)
- **Clarify Codex sign-in recovery.** Moss now distinguishes an account without a usable Codex sign-in from a provider failure and explains the administrator-only recovery path. [PR #2456](https://github.com/motioneso/moss/pull/2456)

### 2026-09-07

#### Changed

- **Workshop project list cleanup.** The Workshop project list page is tidier: renaming a project now lives in its menu, pressing Enter sends a chat message, and the page header and row highlighting got small visual polish. [PR #2405](https://github.com/motioneso/moss/pull/2405)

### 2026-09-06

#### Changed

- **Clearer message when an action is not approved.** When Moss does not approve an action, it now says so in plain words and asks the agent to tell you instead of trying again. [PR #2382](https://github.com/motioneso/moss/pull/2382)
- **A cleaner Workshop home page.** The Workshop home page now shows your projects in a simple list with a clear title bar, instead of a grid of cards, and drops an old, unused page. [PR #2364](https://github.com/motioneso/moss/pull/2364)
- **Email summaries that take too long are now dropped instead of arriving late.** If summarising an email takes longer than the allowed time, you now get no summary for that email instead of getting a correct summary a bit later than usual. [PR #2355](https://github.com/motioneso/moss/pull/2355)
- **A new display typeface and a lighter page colour across the app.** Headings use a new typeface and pages sit on a lighter background across the app. [PR #2333](https://github.com/motioneso/moss/pull/2333)
- **The assistant no longer asks permission every time it reads a web page.** When the assistant reads a web page for you, it now just does it, the same way it already does for a web search, instead of stopping to ask you to approve every single page it looks at. [PR #2331](https://github.com/motioneso/moss/pull/2331)

#### Fixed

- **Assistant chat home folder mismatch.** Fixed a problem that could make the assistant take a long time to answer, or fail with a confusing error, because of where its answer was being saved. [PR #2358](https://github.com/motioneso/moss/pull/2358)
- **Fresh accounts get working chat tools automatically.** A brand-new account running from source now gets a chat-tools folder it can actually write to, instead of silently failing because the old default pointed at a folder only the Docker image could create. [PR #2354](https://github.com/motioneso/moss/pull/2354)
- **A private module you are still building can now actually run.** A private module the owner is still building can now run and save its own data while it is still a draft, and nobody else can see or use it. [PR #2353](https://github.com/motioneso/moss/pull/2353)
- **App no longer sticks on the loading screen on slow days.** The app used to get stuck on its loading screen when one startup check was slow, and now it waits for the answer instead of asking again until nothing responds. [PR #2344](https://github.com/motioneso/moss/pull/2344)

#### Added

- **Project workspace with top bar trail.** Workshop projects now open as a chat window with the project name in the top bar, starting a project needs no form, Moss replies show formatting instead of raw marks, and you can rename a project from the top bar or delete it from the More button. [PR #2376](https://github.com/motioneso/moss/pull/2376)
- **Moss replies in Workshop projects.** When you save a message in a Workshop project, Moss now writes back a reply in the same conversation instead of leaving it waiting forever. [PR #2365](https://github.com/motioneso/moss/pull/2365)
- **Workshop projects.** You can now start a Workshop project, give it a name and a first request, and come back to it later with everything you have written saved. [PR #2307](https://github.com/motioneso/moss/pull/2307)

### 2026-09-05

#### Fixed

- **Chat can use its tools again.** Chat could answer questions but could not actually do anything with your information; it can now use its tools again. [PR #2318](https://github.com/motioneso/moss/pull/2318)
- **Email stops filling your day with things that are not really tasks.** Moss now decides for itself whether an email actually asks something of you, instead of turning ordinary mail into task suggestions, so your day view stays about real commitments. [PR #2279](https://github.com/motioneso/moss/pull/2279)
- **Publisher icons no longer touch the headline text.** In the news list on the Today page, the small publisher icon now has a little space between it and the headline instead of being pressed right up against it. [PR #2311](https://github.com/motioneso/moss/pull/2311)
- **Complete first-run setup.** New installations now generate all required credential keys and keep the selected release version during setup. [PR #2299](https://github.com/motioneso/moss/pull/2299)
- **News publisher icons.** Publisher icons on the Today news card now show for NPR and read clearly in both light and dark mode. [PR #2294](https://github.com/motioneso/moss/pull/2294)
- **Sports search results grouped by league.** Searching for a team in Sports settings now shows results grouped under their own league or sport, so teams with the same name in different sports are no longer mixed together. [PR #2281](https://github.com/motioneso/moss/pull/2281)
- **Chat settings "Set up" link opens Assistant & AI.** The Set up link under Voice input in Chat settings now opens the Assistant & AI page instead of Account & preferences. [PR #2220](https://github.com/motioneso/moss/pull/2220)

#### Added

- **Encryption keys screen covers all three key families.** Owners can now generate and rotate all three encryption keys from the Settings screen, and fresh installs start with a banner that walks them through setup instead of needing hand-edited secret files. [PR #2323](https://github.com/motioneso/moss/pull/2323)
- **Encryption keys screen in Admin settings.** Admins can now set up missing encryption keys from a new Encryption keys page instead of editing server files, and Moss tells them when a key needs attention. [PR #2315](https://github.com/motioneso/moss/pull/2315)
- **Push notifications.** You can now turn on browser push notifications so you see notifications from Moss even when the tab isn't open, from Settings -> Notifications. [PR #2234](https://github.com/motioneso/moss/pull/2234)
- **Web search is now on by default for chat.** Chat can now search the web automatically using your AI model's own built-in search, or a Brave Search key if you add one, so answers can include current information with sources shown. [PR #2280](https://github.com/motioneso/moss/pull/2280)
- **Sports settings shows whether each source has photos.** Each of your own sports sources now shows whether its stories are getting photos, and lets you stop using photos Moss found for it. [PR #2273](https://github.com/motioneso/moss/pull/2273)

#### Changed

- **News settings now say "sources" instead of "publications".** In the news settings, wording that used to say "publications" now says "sources", since a source can be a subreddit as well as a publication. [PR #2298](https://github.com/motioneso/moss/pull/2298)

### 2026-09-04

#### Changed

- **Verification codes never become a task.** A login or verification code email is now always left out of your task suggestions and daily summary, so a temporary sign-in code never shows up as something to act on. [PR #2257](https://github.com/motioneso/moss/pull/2257)
- **Today's news list shows publisher icons.** The News desk widget on Today now shows each story's publisher as a small icon instead of just the name, with the name still available if you hover over it. [PR #2252](https://github.com/motioneso/moss/pull/2252)

#### Fixed

- **Mode bindings now pick the newest model in the tier.** When several models share a tier (for example two Sonnets), the assistant now uses the most recently released one by default instead of whichever happened to register last. [PR #2219](https://github.com/motioneso/moss/pull/2219)
- **Settings search finds module settings.** Searching settings (for example, typing News) now also finds a module's own settings and takes you straight there. [PR #2254](https://github.com/motioneso/moss/pull/2254)

### 2026-09-01

#### Added

- **Modules Moss builds can add new things it can do.** When Moss finishes building a module with a new chat ability, that ability is [PR #2101](https://github.com/motioneso/moss/pull/2101)
- **Connect Moss to external tools.** You can now connect Moss to services that speak MCP or publish an OpenAPI spec from Settings, and use their features from chat. [PR #2171](https://github.com/motioneso/moss/pull/2171)

### 2026-08-31

#### Added

- **Moss can check the exact current time.** When Moss needs to know exactly what time it is, it can now check a live clock instead of relying only on stale context. [PR #2150](https://github.com/motioneso/moss/pull/2150)

#### Fixed

- **Timezone-safe meal logging.** Meals logged with a local time are now saved on the correct calendar day. [PR #2155](https://github.com/motioneso/moss/pull/2155)
- **More reliable memory and notes actions.** The assistant now looks for Moss's built-in tools first when saving or changing your information, instead of reporting a false failure after trying an unrelated tool. [PR #2144](https://github.com/motioneso/moss/pull/2144)
- **Show useful safe messages when note changes fail.** When a note change is blocked for a known safe reason, Moss now explains the reason instead of showing only a generic failure message. [PR #2148](https://github.com/motioneso/moss/pull/2148)

### 2026-08-30

#### Fixed

- **Chat action labels now say what actually happened.** the small label next to an assistant action now reports Executed, Allowed, Failed, or Denied instead of guessing whether something changed. [PR #2116](https://github.com/motioneso/moss/pull/2116)
- **Self-hosted HTTPS now works reliably from Firefox.** Fixed a bug where visiting your self-hosted server's address directly by its numeric network address in Firefox (rather than a name) could fail to load over a secure connection. [PR #2105](https://github.com/motioneso/moss/pull/2105)
- **Standings dropdown now updates immediately when you follow or unfollow a team.** Following or unfollowing a team in Settings now updates the standings dropdown on the Sports page right away, instead of showing outdated followed status until you navigated away and back. [PR #2094](https://github.com/motioneso/moss/pull/2094)
- **Removed the story feedback control from the sports Followed-teams strip.** The "More like this / Less like this" option no longer appears on the team cards in the Followed strip on the Sports page. It still appears everywhere else, including the same team cards on the Today page. [PR #2076](https://github.com/motioneso/moss/pull/2076)

#### Changed

- **Assistant always knows the current date and time.** The assistant now checks the real current date and time at the start of every message, so its answers about "today," "now," or elapsed time stay accurate even in long conversations. [PR #2129](https://github.com/motioneso/moss/pull/2129)

### 2026-08-29

#### Added

- **Curated sports standings leagues.** Users can choose which leagues appear in standings and quickly reach leagues connected to teams they follow. [PR #2069](https://github.com/motioneso/moss/pull/2069)

#### Changed

- **GitHub removed from Connected accounts.** The GitHub option no longer appears when you add a connected account, since GitHub support is not planned. [PR #2070](https://github.com/motioneso/moss/pull/2070)

### 2026-08-28

#### Added

- **Workflow approvals.** You can approve or reject a workflow step in chat, and approved steps continue safely. [PR #2065](https://github.com/motioneso/moss/pull/2065)

#### Fixed

- **Email sync and medication updates stay reliable.** Moss now preserves contact details when optional Google email extraction is unavailable and immediately shows newly added medications. [PR #2059](https://github.com/motioneso/moss/pull/2059)

#### Changed

- **Release notes stay grouped by date.** What's New now keeps updates together by the day they were released. [PR #1896](https://github.com/motioneso/moss/pull/1896)

### 2026-08-27

#### Added

- **Sports story preferences.** You can now tell Sports which stories you want to see more or less of and manage those choices in Sports Settings. [PR #2052](https://github.com/motioneso/moss/pull/2052)
- **Ask Moss about its health.** Moss can explain its current service health and request a news refresh when you ask. [PR #2056](https://github.com/motioneso/moss/pull/2056)
- **News story feedback.** You can now ask News for more or less of a story and manage those choices in News Settings. [PR #2049](https://github.com/motioneso/moss/pull/2049)
- **Chat with Google's Gemini.** You can now sign in to Google's Gemini and pick it for chat, alongside Claude and Codex. [PR #2048](https://github.com/motioneso/moss/pull/2048)
- **Sign in to Gemini from Settings.** You can now sign in to Google's Gemini command-line tool from Settings or the first-run wizard, the same way you already sign in to Claude and Codex. [PR #2042](https://github.com/motioneso/moss/pull/2042)
- **Install the Gemini command-line tool.** You can now install the Gemini command-line tool from the app, pinned to a known, verified version. [PR #2039](https://github.com/motioneso/moss/pull/2039)
- **Archiving status in Settings.** Settings now shows a short message if the daily chat archive to Notes couldn't run, so you know when it needs attention. [PR #1995](https://github.com/motioneso/moss/pull/1995)
- **Edit a saved medication.** You can now edit a medication's name, dose, or schedule after saving it, instead of removing it and adding it again. [PR #1989](https://github.com/motioneso/moss/pull/1989)
- **Add medications on any schedule.** You can now set up a medication on any schedule the app supports - every day, only on certain days of the week, every few days or weeks or months, monthly, or in a cycle of days on and days off - and see in plain words what you picked, along with the next three doses, before you save it. [PR #1985](https://github.com/motioneso/moss/pull/1985)
- **Save your chats to Notes.** You can now turn on a setting that saves a daily written copy of your chats into your notes, off by default, in a folder you choose. [PR #1980](https://github.com/motioneso/moss/pull/1980)
- **See your module build progress and get notified when it's done.** When you ask Moss to build you a new page and approve the plan, you're now taken straight to the Workshop page where you can watch it build, and you get a notification the moment it finishes or fails. [PR #1966](https://github.com/motioneso/moss/pull/1966)
- **Sports news source coverage.** Choose ESPN or custom publishers for entire sports, leagues, and teams to build a mixed news feed. [PR #1967](https://github.com/motioneso/moss/pull/1967)
- **Throw away a draft module.** If a module Moss built for you is not what you wanted, you can now delete it from the draft banner. [PR #1942](https://github.com/motioneso/moss/pull/1942)
- **Ask Moss for a new module right in chat.** Tell Moss what you want a new module to do and it will come back with a plan you can read and approve before any work starts. [PR #1940](https://github.com/motioneso/moss/pull/1940)
- **Fleet launcher and overnight viewer.** Start the fleet from one terminal screen, follow its lanes, pause work safely, and preview a rescue before starting it. [PR #1911](https://github.com/motioneso/moss/pull/1911)

### 2026-08-22

#### Added

- **Choose your weather place and temperature units.** You can choose the place used for your weather and switch temperatures between Celsius and Fahrenheit. [PR #1826](https://github.com/motioneso/moss/pull/1826)
- **Custom sports news sources.** You can now add your own sports news sources by URL in Sports settings, preview what Moss found, and assign them to your followed teams and leagues. [PR #1825](https://github.com/motioneso/moss/pull/1825)
- **Workshop page.** Admins now have a Workshop page showing which modules Moss is building, has finished, or has made live, with anything waiting on a decision from you called out first. [PR #1804](https://github.com/motioneso/moss/pull/1804)
- **Log a meal from the Food page.** The Food page now has its own Log a meal button, so you can
  add a meal without going through chat. [PR #1788](https://github.com/motioneso/moss/pull/1788)
- **Food tracking (Phase 1).** Log meals, get an estimated nutrition breakdown, and review what
  you've eaten so far today. [PR #1716](https://github.com/motioneso/moss/pull/1716)
- **More reliable calendar changes.** Creating, rescheduling, and deleting calendar events now
  goes through a more reliable lookup step, so the assistant confirms it has the right event
  before changing it. [PR #1703](https://github.com/motioneso/moss/pull/1703)
- **Recently Released.** Settings now includes a read-only release history so you can see what
  Moss has added, fixed, and changed. [PR #1630](https://github.com/motioneso/moss/pull/1630)
- **Recall relevant notes before answering.** Chat can use relevant notes as context before it
  answers, making note-backed conversations more useful. [PR #1619](https://github.com/motioneso/moss/pull/1619)
- **Threaded chat routing.** Chat sends now preserve the active thread surface so replies stay
  attached to the conversation you started. [PR #1574](https://github.com/motioneso/moss/pull/1574)
- **Vault ingestion.** Notes and other approved vault content can be ingested through the new
  allowlisted ingestion path. [PR #1606](https://github.com/motioneso/moss/pull/1606)
- **Approval-card summaries.** Action cards now prefer a module's user-facing action label when
  one is available. [PR #1492](https://github.com/motioneso/moss/pull/1492)

### 2026-08-27

#### Fixed

- **Workshop module builds start reliably.** Moss no longer submits a module-build step twice, so modules can be created reliably from the Workshop. [PR #2060](https://github.com/motioneso/moss/pull/2060)
- **Workshop build activity.** Workshop builds now keep moving after they start and show the last time the builder was confirmed active. [PR #2009](https://github.com/motioneso/moss/pull/2009)
- **ESPN images and stale page reloads.** Some ESPN game and team images were being blocked from loading, and a browser holding an old version of the page could get a confusing blank response instead of a clean "not found" when trying to reload; both are fixed. [PR #1996](https://github.com/motioneso/moss/pull/1996)
- **Workshop builds recover visibly.** Workshop builds now start reliably, show useful progress and failures, allow failed attempts to be discarded, and no longer show unreliable cost or time estimates. [PR #1991](https://github.com/motioneso/moss/pull/1991)
- **Chat archive now includes the whole day.** When you turn on chat archiving partway through the day, today's archived note now includes everything you chatted about earlier that day, not just messages sent after you turned it on. [PR #1988](https://github.com/motioneso/moss/pull/1988)
- **Readable chat archive headings, and no more backfilling old messages.** Each conversation in your daily chat archive note now shows a local time and the conversation's title instead of a raw computer timestamp. Also, turning archiving on partway through the day no longer pulls in messages you sent earlier that day before you turned it on. [PR #1984](https://github.com/motioneso/moss/pull/1984)
- **Workshop builds finish and respond.** The Workshop now completes builds, opens finished drafts, and responds when you stop, discard, revise, or share a module. [PR #1981](https://github.com/motioneso/moss/pull/1981)
- **Workshop buttons now work.** The Stop, Ask for a change, and Turn on for everyone buttons on the Workshop page now actually do something. [PR #1978](https://github.com/motioneso/moss/pull/1978)
- **Sports source assignment reviews.** Sports source coverage changes now work with existing feeds, and source cards show clean team and league badges instead of feed URLs. [PR #1977](https://github.com/motioneso/moss/pull/1977)
- **Workshop module builds.** Module builds no longer stall, and the Workshop only shows modules created by the signed-in user. [PR #1964](https://github.com/motioneso/moss/pull/1964)
- **Sports source setup and status layout.** Custom sports sources now recover legacy feed assignments and show clearer controls, team labels, status details, and errors. [PR #1956](https://github.com/motioneso/moss/pull/1956)
- **Custom sports sources now stay current.** Custom sports sources now refresh into Sports and Today, show accurate health, and offer clear recovery actions in Settings and through Moss. [PR #1929](https://github.com/motioneso/moss/pull/1929)
- **Polished everyday app screens.** Settings, tasks, navigation, notifications, and several module pages now use clearer labels, cleaner layouts, and more consistent controls. [PR #1938](https://github.com/motioneso/moss/pull/1938)
- **Latest releases appear first.** Recently Released now shows the newest Edge updates at the top, ahead of older weekly history. [PR #1908](https://github.com/motioneso/moss/pull/1908)
- **Clearer error messages when a built-in tool's connection breaks.** When a built-in assistant tool (like note search) fails because it can't reach something it depends on, the chat now shows a short, specific reason instead of a generic error. Note search also no longer fails outright when the built-in text-matching engine is in use. [PR #1892](https://github.com/motioneso/moss/pull/1892)

### 2026-08-22

#### Fixed

- **Photos and logos recover on their own.** A news photo or sports logo that failed to load because of a brief network hiccup now recovers on its own, instead of staying broken until you refresh the page. [PR #1874](https://github.com/motioneso/moss/pull/1874)
- **Job board shows a count when some roles can't be displayed.** The job-search board now tells you if it couldn't show some roles instead of leaving them out with no explanation. [PR #1844](https://github.com/motioneso/moss/pull/1844)
- **Activity log now shows failed actions as failed.** When the assistant tried to do something and the relevant app said it could not (for example, updating a task that no longer exists), the activity log used to record it as a success. It now correctly shows it as failed. [PR #1654](https://github.com/motioneso/moss/pull/1654)
- **Nav bar now switches color in dark mode.** The left navigation bar used to stay the same green shade when you switched to dark mode, out of step with the rest of the app. It now switches to match, like every other part of the interface. [PR #1810](https://github.com/motioneso/moss/pull/1810)
- **Private chat now stays closed correctly if the browser refocuses mid-close.** Fixed a rare case where switching away from the app while closing a private chat, then switching back, could leave the app showing the chat as closed even if the close didn't actually finish on the server. [PR #1801](https://github.com/motioneso/moss/pull/1801)
- **All-day events are seen when checking your calendar.** Availability is now checked a whole day
  at a time, so all-day entries are no longer missed when the assistant looks for free
  time. [PR #1786](https://github.com/motioneso/moss/pull/1786)
- **The assistant no longer says it did something when it only asked permission.** Granting a
  permission is reported as a permission grant, not as a finished action. [PR #1783](https://github.com/motioneso/moss/pull/1783)
- **Meals are logged on the right day.** Logging a meal late in the evening no longer files it under the next day. The assistant now uses your own timezone rather than guessing. [PR #1790](https://github.com/motioneso/moss/pull/1790)
- **All-day events no longer block scheduling.** Holidays, reminders, and other all-day calendar
  entries no longer make the assistant think a day is fully booked. [PR #1717](https://github.com/motioneso/moss/pull/1717)
- **Clearer, more accurate settings descriptions.** The assistant now gives better answers to
  "what can I do here" and explains errors more accurately across email, notes, memory, news,
  goals, tasks, wellness, weather, web research, AI, briefings, calendar, chat, commitments, and
  connectors settings. [PR #1726](https://github.com/motioneso/moss/pull/1726) · [PR #1727](https://github.com/motioneso/moss/pull/1727) · [PR #1728](https://github.com/motioneso/moss/pull/1728)
- **Data exports resume correctly.** Navigating away from Account & preferences and back no longer
  loses track of an in-progress export or starts a duplicate one. [PR #1653](https://github.com/motioneso/moss/pull/1653)
- **UI polish.** Clearer sidebar contrast, friendlier empty-state messages, improved spacing, and
  better hover feedback. [PR #1688](https://github.com/motioneso/moss/pull/1688)
- **Stale module backups no longer get stuck.** Old backup copies of a module are cleaned up
  properly instead of getting wedged or showing up as if they were real installed modules.
  [PR #1657](https://github.com/motioneso/moss/pull/1657)
- **Module version pins are honored exactly.** Updating a module now respects an exact version
  pin even when a different version is already on disk. [PR #1656](https://github.com/motioneso/moss/pull/1656)
- **Additional security hardening.** Further tightening of outbound network requests, external
  module input handling, and chat action validation. [PR #1601](https://github.com/motioneso/moss/pull/1601) · [PR #1613](https://github.com/motioneso/moss/pull/1613) · [PR #1663](https://github.com/motioneso/moss/pull/1663) · [PR #1690](https://github.com/motioneso/moss/pull/1690) · [PR #1691](https://github.com/motioneso/moss/pull/1691)
- **Safer external-module validation.** Patterned input validation now stays bounded and keeps
  the host responsive even for hostile input. [PR #1608](https://github.com/motioneso/moss/pull/1608)
- **Weather location overrides.** A manually selected weather location now remains authoritative
  instead of being replaced by an automatic lookup. [PR #1535](https://github.com/motioneso/moss/pull/1535)
- **Chat availability and approval recovery.** Chat now waits for the selected model route and
  restores approval cards reliably after the drawer is reopened. [PR #1482](https://github.com/motioneso/moss/pull/1482) · [PR #1494](https://github.com/motioneso/moss/pull/1494)

### 2026-08-27

#### Changed

- **Sports honours your story preferences.** The Sports page now takes account of the stories you have asked to see more or less of, while still showing you a genuinely major story on a subject you muted. [PR #2050](https://github.com/motioneso/moss/pull/2050)
- **Workshop page shows your real builds.** The Workshop page now shows your actual in-progress and finished module builds instead of a placeholder. [PR #1948](https://github.com/motioneso/moss/pull/1948)
- **One image for Sports source previews.** Moss now includes Sports public-source previews in its existing download while keeping browser discovery isolated. [PR #1947](https://github.com/motioneso/moss/pull/1947)
- **Weather chip now shows a 5-day forecast with hover detail.** The weather chip at the top of the Today page now shows a 5-day forecast strip instead of just current conditions. Hover or tab to any day to see humidity, dew point, wind, and high/low, and click a day to open the full forecast for your location in a new tab. [PR #1939](https://github.com/motioneso/moss/pull/1939)

### 2026-08-22

#### Changed

- **A new look for the weekly What's New page.** The weekly summary of what shipped now has a new design and is published again every Friday morning. [PR #1830](https://github.com/motioneso/moss/pull/1830)
- **The Food page uses the full width.** The Food page now lines up with the Finance and Job Search pages instead of sitting in a narrower column. [PR #1793](https://github.com/motioneso/moss/pull/1793)

## v0.1.16 — 2026-08-05

### Added

- **Guided Job Search onboarding.** Job Search now opens as a guided flow inside Moss, with
  dedicated search screens and an embedded assistant. Reloading restores the profile step you were
  on instead of sending you back to the start. [PR #1204](https://github.com/motioneso/Jarv1s/pull/1204) · [PR #1209](https://github.com/motioneso/Jarv1s/pull/1209) · [PR #1212](https://github.com/motioneso/Jarv1s/pull/1212) · [PR #1214](https://github.com/motioneso/Jarv1s/pull/1214) · [PR #1215](https://github.com/motioneso/Jarv1s/pull/1215)
- **Attach files and screenshots in chat.** You can attach files or paste screenshots directly into
  the chat drawer, keeping supporting material with the conversation instead of describing it
  separately. [PR #1156](https://github.com/motioneso/Jarv1s/pull/1156)
- **Finance reports that understand transfers.** The Finance module now produces spending,
  cash-flow, and net-worth reports and automatically pairs transfers so moving money between
  accounts does not look like income or spending. [PR #1163](https://github.com/motioneso/Jarv1s/pull/1163) · [PR #1173](https://github.com/motioneso/Jarv1s/pull/1173)
- **Weekly delivery reports.** A scheduled weekly report now summarizes what shipped, giving you a
  compact record of recent product changes without manually reviewing individual pull requests.
  [PR #1129](https://github.com/motioneso/Jarv1s/pull/1129)
- **App-grounded help.** Moss can now look up shipped screens, settings, prerequisites, and named
  fixes from the app's build artifact. The generated app map remains the authority for behavior and
  remediation.
- **Your timezone, everywhere (first slice).** Dates and times in chat answers, wellness history,
  and briefings now render in your configured timezone instead of UTC. More display surfaces are
  in progress. [PR #596](https://github.com/motioneso/Jarv1s/pull/596) · [#579](https://github.com/motioneso/Jarv1s/issues/579)
- **Delete calendar events.** Moss can now remove events from your calendar, not just read them.
  Ask it to cancel a meeting, clear a block, or tidy up stale events and it will handle the deletion
  directly. [PR #569](https://github.com/motioneso/Jarv1s/pull/569) · [#557](https://github.com/motioneso/Jarv1s/issues/557)
- **Automatic commitment extraction.** Moss now notices commitments in email, calendar events, and
  notes and surfaces what you have agreed to do or attend. [PR #570](https://github.com/motioneso/Jarv1s/pull/570) · [#537](https://github.com/motioneso/Jarv1s/issues/537)
- **Source-backed answers.** Moss answers now cite the specific messages, meetings, and notes they
  came from so you can verify the reasoning. [PR #571](https://github.com/motioneso/Jarv1s/pull/571) · [#539](https://github.com/motioneso/Jarv1s/issues/539)
- **Data freshness indicator.** The chat footer now shows how current the data behind each answer
  is, making it clear when a manual refresh would help. [PR #572](https://github.com/motioneso/Jarv1s/pull/572) · [#541](https://github.com/motioneso/Jarv1s/issues/541)
- **Automation audit log.** Every action Moss takes on your behalf is now recorded for review and
  export. [PR #573](https://github.com/motioneso/Jarv1s/pull/573) · [#540](https://github.com/motioneso/Jarv1s/issues/540)
- **People knowledge graph.** Moss now links the same person across emails, calendar events, and
  notes and provides tools to query their shared context. [PR #574](https://github.com/motioneso/Jarv1s/pull/574) · [#538](https://github.com/motioneso/Jarv1s/issues/538)

### Fixed

- **More resilient live chat.** Live chat now recovers from stale sessions, and multiline pasted
  messages no longer trigger false delivery failures or attachment-turn errors. [PR #1160](https://github.com/motioneso/Jarv1s/pull/1160) · [PR #1172](https://github.com/motioneso/Jarv1s/pull/1172) · [PR #1175](https://github.com/motioneso/Jarv1s/pull/1175)
- **Mobile menu always reachable.** The user menu no longer scrolls off screen on smaller
  viewports. [PR #591](https://github.com/motioneso/Jarv1s/pull/591) · [#524](https://github.com/motioneso/Jarv1s/issues/524)
- **Wellness notes reach Moss.** Free-text wellness check-in notes are now available when you ask
  about your wellbeing or patterns, and wellness exports work correctly. [PR #582](https://github.com/motioneso/Jarv1s/pull/582) · [#505](https://github.com/motioneso/Jarv1s/issues/505) · [#509](https://github.com/motioneso/Jarv1s/issues/509)
- **Cleaner chat actions.** Approve and reject controls now have correct spacing and labels, and the
  Today view no longer shows an irrelevant medication nudge. [PR #581](https://github.com/motioneso/Jarv1s/pull/581) · [#480](https://github.com/motioneso/Jarv1s/issues/480) · [#512](https://github.com/motioneso/Jarv1s/issues/512)

### Changed

- **Moss knows which screen you are viewing.** Moss can now use the current page and app context
  when answering, so in-app help needs less explanation. [PR #1126](https://github.com/motioneso/Jarv1s/pull/1126)
- **Easier module setup.** Settings now shows credential controls for registry-installed modules,
  making required connections visible where you manage the module. [PR #1178](https://github.com/motioneso/Jarv1s/pull/1178)
- **Cleaner Evening review.** The Sources freshness list has been removed from the Evening review
  so it no longer appends data-staleness details most people skip. [PR #595](https://github.com/motioneso/Jarv1s/pull/595) · [#586](https://github.com/motioneso/Jarv1s/issues/586)
- **Briefings list their actual sources.** Briefings settings now names the email accounts,
  calendars, and note folders feeding each briefing instead of showing only a count. [PR #594](https://github.com/motioneso/Jarv1s/pull/594) · [#506](https://github.com/motioneso/Jarv1s/issues/506)
- **Paste a Coolors palette to stage it immediately.** Pasting a Coolors URL or colour list in
  Appearance settings now updates the preview without a separate staging step. [PR #598](https://github.com/motioneso/Jarv1s/pull/598)
