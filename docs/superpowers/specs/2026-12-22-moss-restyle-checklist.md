# Moss restyle checklist

Tracks `2026-12-22-moss-professional-restyle-design.md`.

- `x` means a shot taken after the change was checked for margins, alignment, spacing and match with the other screens.
- `D` is desktop at 1440 x 1000. `P` is phone at 390 x 844. `2` is the second pass over the finished app.

## App frame

| Screen or state                | D   | P   | 2   |
| ------------------------------ | --- | --- | --- |
| Sidebar and top bar            | x   | x   | x   |
| Phone menu                     | x   | x   | x   |
| Account menu                   | x   | x   | x   |
| Chat drawer, empty             | x   | x   | x   |
| Chat drawer, with messages     |     |     |     |
| Sign in                        | x   | x   | x   |
| Create the owner account       | x   | x   | x   |
| First setup, AI step           | x   | x   | x   |
| First setup, sharing step      | x   | x   | x   |
| Sign-ups closed, setup done    | x   | x   | x   |
| Page not found, module missing | x   | x   | x   |
| Screen could not be opened     |     |     |     |
| Desktop app's own screens      |     |     |     |
| Blank pages, large             | x   | x   | x   |
| Loading, every page            |     |     |     |
| Failed to load, every page     |     |     |     |
| 12-hour clock                  | x   | x   | x   |
| Dark mode and park themes      | x   | x   | x   |

## Main screens

| Screen or state                        | D   | P   | 2   |
| -------------------------------------- | --- | --- | --- |
| Today, hero                            | x   | x   | x   |
| Today, module blocks                   | x   | x   | x   |
| Tasks list                             | x   | x   | x   |
| Tasks grid                             | x   | x   | x   |
| Tasks, one task and new task           | x   | x   | x   |
| Tasks, new list, lists and tags        | x   | x   | x   |
| Tasks, delete and discard dialogs      | x   | x   | x   |
| Tasks, empty and no match              | x   | x   | x   |
| Calendar day, week, month              | x   | x   | x   |
| Calendar event, empty, not connected   | x   | x   | x   |
| Meetings list, empty                   | x   | x   | x   |
| Meetings, open meeting                 | x   | x   | x   |
| News                                   | x   | x   | x   |
| News story menu, add source            | x   | x   | x   |
| Sports, top and lower page             | x   | x   | x   |
| Meals, plan                            | x   | x   | x   |
| Meals, list, pantry, recipes, log      |     |     |     |
| Meals dialogs                          | x   | x   | x   |
| Finance overview                       | x   | x   | x   |
| Finance transactions, accounts, others | x   | x   | x   |
| Finance dialogs                        | x   | x   | x   |
| Wellness, top and lower page           | x   | x   | x   |
| Wellness check-in, medication, notes   | x   | x   | x   |
| Agents list, new agent, agent chat     |     |     |     |
| Move from Herdr                        |     |     |     |
| Notifications                          | x   | x   | x   |
| Briefing reader                        | x   | x   | x   |
| Scratchpad                             | x   | x   | x   |
| Weather forecast                       |     |     |     |

## Settings, app

| Pane                                  | D   | P   | 2   |
| ------------------------------------- | --- | --- | --- |
| Settings index                        | x   | x   | x   |
| Profile                               | x   | x   | x   |
| Appearance                            | x   | x   | x   |
| Assistant                             | x   | x   | x   |
| Alerts                                | x   | x   | x   |
| Data                                  | x   | x   | x   |
| Activity                              | x   | x   | x   |
| What's new                            | x   | x   | x   |
| AI                                    | x   | x   | x   |
| People, add and remove dialogs        |     |     |     |
| Modules, installed and browse         | x   | x   | x   |
| Module detail, install, trust, update |     |     |     |
| Module registries                     |     |     |     |
| Local modules                         | x   | x   | x   |
| Sharing, switch dialog                | x   | x   | x   |
| Backups, restore and folder dialogs   |     |     |     |
| Updates                               | x   | x   | x   |
| Devices                               | x   | x   | x   |
| Log                                   | x   | x   | x   |

## Settings, modules

| Pane                 | D   | P   | 2   |
| -------------------- | --- | --- | --- |
| Connections          | x   | x   | x   |
| Email                | x   | x   | x   |
| Tasks                | x   | x   | x   |
| Calendar             | x   | x   | x   |
| Notes                | x   | x   | x   |
| Memory               | x   | x   | x   |
| Memory, people       | x   | x   | x   |
| Memory, search model | x   | x   | x   |
| Weather              | x   | x   | x   |
| Backtrack            | x   | x   | x   |
| Briefings            | x   | x   | x   |
| News                 | x   | x   | x   |
| Sports               | x   | x   | x   |
| Finance              | x   | x   | x   |
| Meals                | x   | x   | x   |
| Meetings             | x   | x   | x   |
| Wellness             | x   | x   | x   |
| Scratchpad           | x   | x   | x   |

## Not done

| Item                                                | Why                                                                                                  |
| --------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Workshop                                            | The Rust app has no such screen yet.                                                                 |
| Commitments, Goals                                  | Neither has a settings screen. Their Today blocks count.                                             |
| Chat drawer, with messages                          | The test copy has no AI. Only the layout was checked, with sample messages.                          |
| Screen could not be opened, loading, failed to load | Checked only by making requests fail or hang.                                                        |
| Desktop app's own screens                           | Checked in a browser, not in its own window.                                                         |
| Agents                                              | The empty list was checked. New agent, agent chat and Move from Herdr were checked with sample data. |
| Weather forecast                                    | Today shows the current weather and passed. No screen opens the forecast page.                       |
| Meals recipes                                       | Recipes need an AI meal plan. The plan, list, pantry and log passed.                                 |
| People, add and remove                              | Both need a notes folder shared with the person. The page passed.                                    |
| Module install, trust, restore and update           | Detail and remove passed. The rest showed only their unavailable state.                              |
| Module registries                                   | The list passed. The changed fingerprint warning was not shown.                                      |
| Backups, restore                                    | Restore needs a recovery key store. The page and folder dialog passed.                               |
