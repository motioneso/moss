# Tasks package changes

## 0.1.13

- The Tasks screen opens with what is overdue and due today, keeps lists in an index beside the tasks, and gathers the rarer filters under one Filter button.
- A task opens on one page with its details in a side column, and lists and tags are edited in place.
- Task settings have their own page, `/settings/tasks`, inside the settings frame.

## 0.1.12

- The screens follow the theme and the light or dark mode chosen in Settings.

## 0.1.11

- Request the same execution budget as the other data-heavy shipped modules. Reading forty saved tasks exhausted the old default and returned an empty HTTP 400. Existing backups retain their installed Tasks version; update that package to receive the new budget.

## 0.1.10

- Add the public `createCalendarTask` call. It makes one open task from a calendar signal and returns the existing one when the same signal asks again, so a repeated briefing never doubles the task.

## 0.1.9

- Add the public `listDriftTasks` call. It rolls the caller's recurring series forward, then returns the caller's overdue and at-risk tasks (id, title, priority, due time, do time, effort) so the proactive scan can raise Today cards. It reads only the caller's own tasks.

## 0.1.8

- Required modules are installed automatically after owner setup on a fresh native installation.

## 0.1.6

- Extend the existing `getTaskReference` response with title, do time and effort, matching Calendar's existing saved-plan summary contract. No new call or permission; the caller's visibility still controls the read.

## 0.1.5

- Add the public `setBriefingTaskStatus` call. It moves the caller's own suggested task to open or archived, and an open task to archived. Done tasks and other people's tasks are refused or reported as not found.
- Add the public `createFollowUpTask` call, which makes one open task from a title and optional description.
- `listBriefingTasks` also accepts a list of task ids and then returns those tasks in any status, archived included, with the action-row fields.

## 0.1.4

- `listBriefingTasks` also accepts status `suggested`, which returns the caller's suggested tasks with description, source, source reference, update time and suggestion metadata, so Briefings can show action rows.
- `listBriefingTasks` returns only tasks owned by the caller, so tasks other people shared with them never reach a briefing.

## 0.1.3

- Add the public `listBriefingTasks` call, which gives Briefings the caller's open tasks, or tasks finished after a given time, with only id, title, status, due time and priority.

## 0.1.2

- Add the public `createMeetingTask` call, which makes one task from an accepted meeting action and returns the same task when asked again.

## 0.1.1

- Add the public `getTaskReference` call, which returns only a task's id, owner, status and due time to another module, read under the caller's account.

- Add Do First, At risk and Done today focus presets in both task views, using the saved account timezone for day filters. Presets replace status; choosing a status or clearing filters leaves focus.

- Keep task editor drafts while refreshing untouched fields after detail actions, including parent completion from the last subtask.

- Load task-detail panels independently, retry failed subtask and list-tag reads, and keep loaded details and unsaved drafts.

- Retain completed recurring-task history and list order when the same completion is retried; recreate a deleted next occurrence.

- Read and save the existing assistant task-change preference under Task settings.
- Keep the confirmed value after failed refreshes or saves, with independent load retries. Installed chat actions still ask for approval.

- Bind the endpoint differential adapter to the real Rust queue and worker-role compiled Tasks handler.
- Compare deferred completion, cross-account rejection, archive/reopen and repeated recurring completion with TypeScript, including worker results and saved rows.
- Run the compiled worker privacy removal control under the real worker database role. Installed worker dispatch and legacy queue policy remain unfinished.

- Restore the existing task assistant-policy read and write API, preserving canonical choices and legacy opt-outs.
- Use account-local day boundaries for focus, at-risk, overdue and summary reads, including daylight-saving changes.
- Compare those reads in UTC and four account timezones. Screen date controls and interpreted search still use UTC; lazy recurrence and installed chat policy remain unfinished.

- Retry activity reads without hiding other task details or losing loaded comments.
- Post comments with Enter, keep new lines with Shift+Enter, and retain rejected drafts.
- Refresh acknowledged comments without repeating the post; preserve comment line breaks.

- Add a task by title from the package screen, or carry the title into Details.
- Keep failed quick-capture titles and refresh acknowledged saves without creating another task.

- Interpret task searches from the package screen, remove individual conditions, and keep ordinary text search usable when AI is unavailable.
- Compare interpreted filtering with the unchanged legacy screen; retain UTC date behaviour until account timezone support arrives.

- Include, show only or hide lists, combine tag filters, and clear filters in the package screen.
- Show per-list counts after status and tags, before search; compare the filter model with the legacy screen over 800 combinations.

- Group List view by priority, highest first, with unprioritised tasks last.
- Order List and Grid groups by due date then title, using the legacy grid labels.
- Use Critical and Someday in the task editor and compare view grouping with the legacy screen.

- Add focus, at-risk and overdue routes and tools, plus a bounded twelve-row summary tool.
- Compare compiled drift and summary results with the TypeScript executors and check privacy with row-level security removed and restored.
- Days use UTC and recurring series are not advanced until the public actor-timezone seam exists.

- Delete lists through confirmed package-screen actions, HTTP and the assistant handler, optionally keeping tasks in another owned list.
- Preserve the final list across concurrent package deletion requests; check compiled privacy and lock-removal controls.

- Manage each list's tags in the package screen: create, rename and confirmed deletion, with draft protection.
- Check the compiled tag routes with privacy removal controls and verify browser tag persistence.

- Add the filtered task-list tool with legacy result ordering, tags and column order.
- Compare compiled list results and privacy against the TypeScript executor; local-day recurrence and installed chat dispatch remain unfinished.

- Add bounded owner-only heartbeat reads with revisions and time boundaries.
- Add deferred-status enqueue and worker handlers using the captured account.
- Check real queue enqueue/claim, a directly invoked compiled handler, and exact heartbeat results on a disposable database.
- Full queue policy parity, background authorization and remote-device proof remain unfinished.

- Add twelve compiled task, list, tag, activity and breakdown action handlers.
- Add ordered task breakdown with parent activity and invocation rollback.
- Compare mutation results with current TypeScript executors in the disposable gate.

- Repair initial screen loading when the frame loads before its bridge connects.
- Save task, list, tag, subtask and comment forms through the sandbox bridge.
- Apply the shared document typography inside the isolated package screen.
- Run Tasks Rust code as a Wasm component using the approved generated ABI binding.
- Add basic task, list, tag, activity and view preference routes over the shared host.
- Add task completion cascades, list moves and next-occurrence generation.
- Build reproducible unsigned archives with the unchanged Tasks migrations.
- Add package screens for tasks, lists, subtasks, tags and activity using the shared kit.
- Preserve saved dates and repeat rules on unrelated editor changes.
- Encode whole-number recurrence intervals consistently with the existing API.
- Add a disposable signed-install HTTPS UI check.
- Full screen/endpoint/tool/job parity, real-shell integration and remote-device proof remain unfinished.
