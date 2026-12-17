# Rust Moss Settings, brought back, plus confirmation on every action

- **Task:** JS-686 (F118)
- **Status:** approved by Ben 2026-12-16 (all five questions answered, mockups agreed)
- **Date:** 2026-12-16
- **Mockups:** `docs/superpowers/specs/mockups/rust-settings/` (open `index.html`)
- **Scope:** design only. No product code in this PR.

## 1. Why

Ben changed the backup folder and nothing on screen said it worked. The old app had one Settings
page with many settings and a toast or dialog for every change. Rust Moss has scattered settings:
an AI page in the app frame, four standalone pages reached from the account menu, module cogs and
a separate desktop app window. Several of them save without any sign.

This spec does three things.

1. Lists every setting, old and new, with where it lives in Rust Moss.
2. Sets one rule for feedback on every action, with the shared pieces that deliver it.
3. Lays out one Settings page and the build order to get there.

## 2. Inventory

### 2.1 Status values

| Status  | Meaning                                                                    |
| ------- | -------------------------------------------------------------------------- |
| present | Works in Rust Moss today with a screen                                     |
| partial | Some of it exists (server only, no screen, or a screen missing parts)      |
| missing | Not in Rust Moss                                                           |
| moved   | Lives behind a module cog or another screen; not a Settings pane           |
| drop    | Made sense only in the old Docker setup, or was a hidden trial. Not ported |
| new     | Rust Moss needs it; the old page never had it                              |

"Where it goes" names the new Settings group and pane from section 4. "Cog" means the module
header cog, which stays the only way into module settings.

### 2.2 Old Settings page, personal side

| Old pane / setting                                  | App map id                 | Rust today                                                              | Status  | Where it goes                  |
| --------------------------------------------------- | -------------------------- | ----------------------------------------------------------------------- | ------- | ------------------------------ |
| Account and preferences                             | `profile`                  | None                                                                    | missing | You / Profile                  |
| Display name                                        | `profile`                  | None (no profile route)                                                 | missing | You / Profile                  |
| Time zone                                           | `profile`                  | None                                                                    | missing | You / Profile                  |
| Date and time format                                | `profile`                  | None                                                                    | missing | You / Profile                  |
| Language and region                                 | `profile`                  | None                                                                    | missing | You / Profile                  |
| Location for weather                                | `profile`                  | Weather cog, saved per person                                           | moved   | Weather cog                    |
| Active sessions, sign out elsewhere                 | `profile`                  | Admin can sign a person out everywhere (server only)                    | partial | You / Profile                  |
| Your data export                                    | `profile-data-export`      | Standalone page, Prepare and Download with status                       | partial | You / Your data                |
| Delete account                                      | `profile`                  | Admin delete exists (server only); no self-delete                       | missing | You / Your data                |
| Trail Marker link                                   | `profile-trail-marker`     | Link page exists; no list of linked devices                             | partial | This server / Devices          |
| Mac app link                                        | `profile-mac-app`          | Replaced by the desktop app and Switch server                           | partial | This server / Devices          |
| Backtrack link                                      | `profile-backtrack`        | Backtrack cog                                                           | moved   | Backtrack cog                  |
| Appearance: theme                                   | `appearance`               | None                                                                    | missing | You / Appearance               |
| Appearance: colour mode                             | `appearance`               | None                                                                    | missing | You / Appearance               |
| Appearance: custom theme editor                     | `appearance`               | None                                                                    | missing | You / Appearance (later slice) |
| Your assistant                                      | `assistant`                | You / Assistant pane (slice 5)                                          | present | You / Assistant                |
| Assistant name                                      | `assistant-name`           | You / Assistant; chat uses the saved name                               | present | You / Assistant                |
| Behaviour (tone, length)                            | `assistant-behavior`       | You / Assistant: Brief, Balanced or Detailed answers                    | partial | You / Assistant                |
| Chat panel position                                 | `assistant-chat-panel`     | Chat drawer, no setting                                                 | moved   | Chat drawer behaviour          |
| Approvals and approved scopes                       | `assistant-approvals`      | Personal auto-approve in You / Assistant; no approved scopes list       | partial | You / Assistant                |
| Fast model                                          | `assistant-fast-model`     | Settings / AI chooses the chat model                                    | partial | This server / AI               |
| Priorities                                          | `priorities`               | None                                                                    | missing | Parked (question 5)            |
| Memory and context                                  | `memory`                   | Memory cog                                                              | moved   | Memory cog                     |
| Activity                                            | `activity`                 | You / Activity pane (slice 7b): own model calls                         | present | You / Activity                 |
| What's new                                          | `released`                 | You / What's new pane (slice 7b): shipped notes                         | present | You / What's new               |
| Search settings                                     | `settings`                 | None                                                                    | missing | Settings index search box      |
| Scheduled tasks                                     | `scheduled`                | None                                                                    | missing | Parked (question 5)            |
| Alerts and quiet hours                              | `alerts`                   | Phase 8 moved it to the Briefings cog                                   | moved   | Briefings cog                  |
| Quiet hours                                         | `alerts-quiet-hours`       | Phase 8 moved it to the Briefings cog                                   | moved   | Briefings cog                  |
| Schedule conflict warning                           | `alerts-schedule-conflict` | Phase 8 moved it to the Briefings cog                                   | moved   | Briefings cog                  |
| Allowed during quiet hours                          | `alerts-allowed-quiet`     | Phase 8 moved it to the Briefings cog                                   | moved   | Briefings cog                  |
| Check-ins                                           | `alerts-checkins`          | Phase 8 moved it to the Briefings cog                                   | moved   | Briefings cog                  |
| Moss check-ins (heartbeat) and proactive monitoring | `alerts-checkins`          | Briefings module serves the heartbeat and proactive monitoring settings | moved   | Briefings cog                  |
| Automatic email alerts                              | `alerts`                   | Switch in the Briefings cog check-ins view                              | moved   | Briefings cog                  |
| Email digest (time, time zone)                      | `alerts`                   | You / Alerts (slice 5)                                                  | present | You / Alerts                   |
| Push level (Quiet, Balanced, Proactive)             | `alerts`                   | You / Alerts (slice 5)                                                  | present | You / Alerts                   |
| Connections                                         | `connections`              | Connections cog                                                         | moved   | Connections cog                |
| Connections: app panel                              | `connections-app-panel`    | Connections cog                                                         | moved   | Connections cog                |
| Connections: tools                                  | `connections-tools`        | Connections cog                                                         | moved   | Connections cog                |
| Modules                                             | `modules`                  | Modules page in the app frame                                           | present | This server / Modules          |
| Skills                                              | `skills`                   | None                                                                    | missing | Parked (question 5)            |

### 2.3 Old Settings page, admin side

| Old pane / setting            | App map id                                                | Rust today                                              | Status  | Where it goes            |
| ----------------------------- | --------------------------------------------------------- | ------------------------------------------------------- | ------- | ------------------------ |
| People and access: members    | `people`                                                  | Server has list, approve, promote, deactivate, sign out | partial | This server / People     |
| Pending approval              | `people`                                                  | Server has approve and reject                           | partial | This server / People     |
| Allow new registrations       | `people`                                                  | None                                                    | missing | This server / People     |
| AI providers                  | `aiproviders`                                             | Settings / AI: providers, models, chat check            | present | This server / AI         |
| Provider cards                | `aiproviders-provider-cards`                              | Settings / AI                                           | present | This server / AI         |
| Model roles                   | `aiproviders-model-roles`                                 | Settings / AI, chat model only                          | partial | This server / AI         |
| Decision models and their use | `aiproviders-decision-models`, `aiproviders-decision-use` | None                                                    | missing | This server / AI         |
| Classifier                    | `aiproviders-classifier`                                  | None                                                    | missing | This server / AI         |
| Transcription                 | `aiproviders-transcription`                               | Meetings cog                                            | moved   | Meetings cog             |
| Meeting chat                  | `aiproviders-meeting-chat`                                | Meetings cog                                            | moved   | Meetings cog             |
| Web search key                | `aiproviders-web-search`                                  | Web research setting points at Settings / AI            | partial | This server / AI         |
| CLI chat sign-in              | `aiproviders-cli-chat`                                    | Agent sign-in in Settings / AI                          | present | This server / AI         |
| Codex connection              | `aiproviders-codex-connection`                            | Agent sign-in in Settings / AI                          | present | This server / AI         |
| CLI software install          | `aiproviders-cli-software`                                | The desktop app ships the agents                        | drop    | Docker only              |
| Instance modules              | `instmods`                                                | Modules page: On or Off for everyone, registries        | present | This server / Modules    |
| Connector oversight           | `oversight`                                               | None                                                    | missing | Parked (question 5)      |
| Audit: recent activity        | `audit`                                                   | This server / Server log pane, admin only (slice 7b)    | present | This server / Server log |
| Audit: export instance data   | `audit`                                                   | Replaced by Backups                                     | drop    | Docker only              |
| Audit: backup and restore     | `audit`                                                   | Backups page                                            | partial | This server / Backups    |
| Restart app                   | `host`                                                    | Desktop app Start and Stop                              | partial | This computer / Server   |
| Check system health           | `host`                                                    | None                                                    | missing | This server / Updates    |
| Advanced host setup           | `host`                                                    | No host to set up                                       | drop    | Docker only              |
| Runtime: session multiplexer  | `host`                                                    | No equivalent                                           | drop    | Docker only              |
| Encryption keys (family keys) | `enckeys`                                                 | Recovery key in the desktop app                         | drop    | Docker only              |
| Shadow report                 | `shadowreport`                                            | Hidden trial                                            | drop    | Not ported               |

### 2.4 Rust Moss settings the old page never had

| Setting                                                         | App map id / source                            | Rust today                                                               | Status       | Where it goes                                           |
| --------------------------------------------------------------- | ---------------------------------------------- | ------------------------------------------------------------------------ | ------------ | ------------------------------------------------------- |
| Backups: folder, schedule, keep, back up now, restore           | `/settings/backups`                            | Standalone page outside the app frame; folder and schedule save silently | new, partial | This server / Backups                                   |
| Updates: version, check, install                                | `/settings/updates`                            | Standalone page, read only                                               | new, partial | This server / Updates                                   |
| Share on your network                                           | `rust-network-sharing`, `rust-trusted-address` | Standalone page; success clears the status line                          | new, partial | This server / Sharing                                   |
| Detailed logging                                                | `rust-network-sharing`                         | Standalone page; saves silently                                          | new, partial | This server / Sharing                                   |
| Connected devices (phones, rings, computers, meeting recorders) | pairing routes                                 | Pairing flows work; no list to see or remove them                        | new, missing | This server / Devices                                   |
| Standing instructions for chat                                  | chat spec section 3.5                          | You / Assistant shows them read only, with Your instructions underneath  | new, present | You / Assistant                                         |
| Auto-approve actions (YOLO)                                     | JS-684                                         | Personal switch in You / Assistant; instance switch in Settings / AI     | new, present | You / Assistant (personal), This server / AI (instance) |
| Module automatic updates and quiet time                         | Modules page                                   | Per-module switches, silent on success                                   | new, present | This server / Modules                                   |
| Start Moss at login                                             | desktop app                                    | Desktop settings                                                         | new, present | This computer                                           |
| Update automatically                                            | desktop app                                    | Desktop settings                                                         | new, present | This computer                                           |
| Desktop notifications and test                                  | desktop app                                    | Desktop settings                                                         | new, present | This computer                                           |
| Disk encryption                                                 | desktop app                                    | Desktop settings                                                         | new, present | This computer                                           |
| Recovery key                                                    | desktop app                                    | Desktop app only                                                         | new, present | This computer                                           |
| Servers: this computer, another, switch                         | desktop app                                    | Servers screen                                                           | new, present | This computer / Server                                  |
| Android hardware                                                | `android-hardware`                             | Native page inside the Android app only                                  | present      | Android app (unchanged)                                 |

### 2.5 Module cog settings (unchanged, listed for coverage)

These stay behind each module's header cog. The Settings page never links to them as text.

| Module       | Setting ids                                            |
| ------------ | ------------------------------------------------------ |
| Backtrack    | `backtrack.module-settings`                            |
| Briefings    | `briefings.settings`                                   |
| Calendar     | `calendar.automation`                                  |
| Commitments  | `commitments.module-settings`                          |
| Connections  | `connectors.connections`                               |
| Email        | `email.module-settings`                                |
| Finance      | `finance.settings`                                     |
| Goals        | `goals.module-settings`                                |
| Meals        | `meals.module-settings`                                |
| Meetings     | `meetings.module-settings`                             |
| Memory       | `memory.screen`, `memory.embedding` (admin)            |
| News         | `news.prefs`                                           |
| Notes        | `notes.source`                                         |
| People       | `people.settings`                                      |
| Scratchpad   | `scratchpad.module-settings`                           |
| Sports       | `sports.follows`, `sports.sources`                     |
| Tasks        | `tasks.assistant-actions`                              |
| Weather      | `weather.location`                                     |
| Web research | `web.search_engine` (admin, shown in This server / AI) |
| Wellness     | `wellness.ai-consent`                                  |

### 2.6 Rust settings routes today

| Route                          | App map id                      | What it is                          | Where it goes            |
| ------------------------------ | ------------------------------- | ----------------------------------- | ------------------------ |
| `/settings`                    | `settings`, `rust-settings`     | Settings index (slice 3)            | Settings index           |
| `/settings/profile`            | `profile`, `rust-profile`       | Profile pane (slice 4)              | You / Profile            |
| `/settings/appearance`         | `appearance`, `rust-appearance` | Appearance pane (slice 4)           | You / Appearance         |
| `/settings/assistant`          | `assistant`, `rust-assistant`   | Assistant pane (slice 5)            | You / Assistant          |
| `/settings/alerts`             | `alerts`, `rust-alerts`         | Alerts pane (slice 5)               | You / Alerts             |
| `/settings/activity`           | `activity`, `rust-activity`     | Activity pane (slice 7b)            | You / Activity           |
| `/settings/whatsnew`           | `released`, `rust-whats-new`    | What's new pane (slice 7b)          | You / What's new         |
| `/settings/ai`                 | `aiproviders`                   | AI page in the app frame            | This server / AI         |
| `/settings/modules`            | `modules`                       | Modules page in the app frame       | This server / Modules    |
| `/settings/modules/registries` | `instmods`                      | Module sources                      | This server / Modules    |
| `/settings/modules/local`      | `instmods`                      | Install a package from a file       | This server / Modules    |
| `/settings/sharing`            | `rust-network-sharing`          | Sharing pane, admin only (slice 3)  | This server / Sharing    |
| `/settings/export`             | `rust-data-export`              | Old address; opens `/settings/data` | You / Your data          |
| `/settings/data`               | `rust-data-export`              | Your data pane (slice 3)            | You / Your data          |
| `/settings/backups`            | `rust-backups`                  | Backups pane, admin only (slice 3)  | This server / Backups    |
| `/settings/updates`            | `rust-server-updates`           | Updates pane, admin only (slice 3)  | This server / Updates    |
| `/settings/log`                | `audit`, `rust-server-log`      | Server log, admin only (slice 7b)   | This server / Server log |

Rust routes outside `/settings` that touch settings:

| Route            | What it is                                      | Where it goes                                                                                           |
| ---------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| `/notifications` | The notification list, opened from account menu | Stays as the list, and the account menu entry stays. The settings pane is named Alerts to avoid a clash |

### 2.7 Coverage check

`docs/superpowers/specs/mockups/rust-settings/check_inventory.py` fails if any app map settings id,
any module manifest settings id, or any `/settings` route string in the Rust shell is missing from
this file. Run it after editing the inventory. It does not see settings that only exist as server
routes or as controls inside a pane, such as the heartbeat settings; those were checked by hand
against the old panes and the Rust server routes.

## 3. Confirmation on every action

### 3.1 The rule

Every action a person takes shows, in the place they took it, that it worked or why it failed.

- **At the control.** The result appears beside or under the button, switch or field the person
  used. A page-top line or a corner toast alone does not count.
- **Pending.** Any action that waits on the server shows it is working within 300 ms. The control
  that started it shows the working state; unrelated controls stay usable.
- **Done.** A short line names what changed: "Saved", "Backups now go to Backups drive",
  "Sharing on". It settles into a quiet timestamp ("Saved 11:02") and stays until the next change.
- **Failed.** The control goes back to the value the server actually holds. A line in plain words
  says why. Retry appears when trying again could help; a rejected value stays in the field to
  fix. The line uses `role="alert"`.
- **Unknown.** If the request times out or the connection drops, the line says "Couldn't confirm"
  with Check again, which re-reads the server.
- **Long actions.** Anything that can take more than 2 seconds shows progress with steps or a
  count ("Copying 12 of 40 backups"). The person can leave the page; the work carries on.
- **Toast only after leaving.** A toast appears only when the result arrives after the person has
  left the place they acted, or when background work finishes (a backup, an update ready).
- **Destructive actions** confirm first in a dialog, then follow the rule above.

### 3.2 What counts as silent

An action is silent when, after it finishes, nothing near the control says what happened. A
switch that flips by itself is silent when the save goes to the server, because the flip happens
before the server answers. A swapped value with no line is silent.

### 3.3 Shared pieces

| Surface                         | Piece                                       | Built from                         |
| ------------------------------- | ------------------------------------------- | ---------------------------------- |
| Leptos app frame and module UIs | `ActionStatus` component in `module-ui`     | `jds-hint`, `jds-indicator`, icons |
| Long actions                    | `ActionProgress` component in `module-ui`   | `jds-progress`, step list          |
| Background results              | `Toast` in the shell frame                  | `jds-toast` ready, drift, error    |
| Confirm before destructive      | Existing dialog                             | `jds-dialog`, type-to-confirm      |
| Standalone pages (until moved)  | `status.js` with the same markup and states | same classes                       |
| Desktop app                     | Same helper in `connect.js`                 | same classes                       |

None of these pieces exists yet; slice 1 builds them. Today every Leptos screen hand-builds its
own status line.
`ActionStatus` replaces those lines so every screen behaves the same. Module cog pages get it
through `module-ui`. Its styles are a new shared primitive in `packages/ui/src/styles/`, which the
Rust shell CSS build already pulls in, so the standalone pages and the desktop app use the same
classes.

### 3.4 Silent actions today

| Where            | Action                                                | What happens now                                                                                                       |
| ---------------- | ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Backups          | Change folder                                         | All buttons lock while every backup copies, no progress, then the path swaps with no message. Same folder does nothing |
| Backups          | Schedule                                              | Saves with no message                                                                                                  |
| Backups          | Errors                                                | Shown only at the top of the page, away from the control                                                               |
| Sharing          | Share on your network on or off                       | "Waiting for your firewall" clears to nothing                                                                          |
| Sharing          | Detailed logging                                      | Saves with no message                                                                                                  |
| Modules          | Automatic updates, Quiet time, On or Off for everyone | Switch flips, no message on success                                                                                    |
| Module page      | Pin and Unpin                                         | Button changes, no message                                                                                             |
| Updates          | Whole page                                            | No Check now, no Install                                                                                               |
| Desktop app      | Start at login, Update automatically, Notifications   | Switch flips, no message                                                                                               |
| Standalone pages | All                                                   | Open outside the app frame, so the rail and back path are gone                                                         |

Slice 1 fixes every row above except the backup folder move (slice 2), Updates actions (slice 7)
and moving the standalone pages into the frame (slice 3).

### 3.4.1 Module cog audit (slice 1)

Slice 1 read the code behind every module cog. Each module's own screen still needs fixing; the
shared CSS from 3.3 is already loaded in module frames, so each fix is that module's own change.

| Module      | Silent today                                                | Already confirms                              |
| ----------- | ----------------------------------------------------------- | --------------------------------------------- |
| Backtrack   | Pause recording switch                                      | Delete ranges say how many were deleted       |
| Briefings   | Briefing on or off and its time; source switches            | Failures                                      |
| Calendar    | None                                                        | "Settings saved."                             |
| Commitments | No cog page                                                 |                                               |
| Connections | Email and Calendar switches for each account                | Connect Google                                |
| Email       | Save                                                        | Failures                                      |
| Finance     | None                                                        | Undo marks the row "Undone"                   |
| Goals       | No cog page                                                 |                                               |
| Meals       | Units; pantry mode                                          | Failures                                      |
| Meetings    | Recording, language and summary choices                     | Vocabulary saved or cleared                   |
| Memory      | Add, correct, replace, mark stale, forget                   | Failures                                      |
| Memory (AI) | Save and turn off the embedding model                       | Failures                                      |
| News        | Remove an added source; add or remove an excluded publisher | Source and topic choices say "Saved"          |
| Notes       | None                                                        | Folder linked or unlinked; sync requested     |
| People      | None                                                        | Folder saved; name saved; suggestions updated |
| Scratchpad  | None                                                        | "Saved"                                       |
| Sports      | Follow and Unfollow                                         | Failures                                      |
| Tasks       | None                                                        | Saved line                                    |
| Weather     | Fahrenheit or Celsius                                       | Location saved                                |
| Wellness    | Assistant access switch                                     | Failures                                      |

### 3.5 Backup folder, redesigned

1. Change opens a dialog. In the desktop app it opens the computer's folder picker; in a browser
   it takes a typed path.
2. Moss checks the folder before anything moves and says the result inline: not found, no space,
   already has backups.
3. Confirm shows what will happen: "Move 40 backups (3.2 GB) to Backups drive".
4. Progress shows the count. The page stays usable and the person can leave.
5. Done says "Backups now go to Backups drive. 40 moved." and settles to "Changed 11:02".
6. Failed leaves the old folder in use and says why, with Retry.

The server needs a progress report for the move. Today the move runs inside one request.

## 4. The Settings page

### 4.1 Layout

- One route, `/settings`, inside the app frame. Panes are `/settings/<pane>`.
- A left index lists the panes in three groups. The pane fills the rest of the width.
- On a phone the index is the first screen; a pane opens full width with a back arrow.
- The account menu keeps short links to Sharing, Your data, Backups and Updates, now opening the
  pane inside the frame.
- The standalone pages move into the frame.

### 4.2 Groups and panes

| Group         | Who sees it                 | Panes                                                                                   |
| ------------- | --------------------------- | --------------------------------------------------------------------------------------- |
| You           | Everyone                    | Profile, Appearance, Assistant, Alerts, Your data, Activity, What's new                 |
| This server   | Admins; members see Devices | AI, People, Modules, Sharing, Backups, Updates, Devices, Server log                     |
| This computer | Desktop app only            | Desktop (start at login, updates, notifications, disk encryption, recovery key), Server |

### 4.3 Look

Park Press, matching the agreed chat mockups. Hairline-ruled sections, Archivo headings, no boxed
cards, no coloured left border. Short labels, no explanatory lines on screen.

## 5. Build order

Each slice fits one session and updates the app map in the same PR.

| Slice | Work                                                                                                                                                                                                                                  |
| ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1     | `ActionStatus`, `ActionProgress`, `Toast`; `status.js`; fix every silent action in 3.4 except the backup folder move; audit module cogs                                                                                               |
| 2     | Backup folder move with progress, folder picker in the desktop app, check before move                                                                                                                                                 |
| 3     | `/settings` shell with the index and groups; move Sharing, Backups, Updates, Your data into the frame                                                                                                                                 |
| 4     | You / Profile and Appearance, with their server routes                                                                                                                                                                                |
| 5     | You / Assistant (name, standing instructions, auto-approve) and Alerts (digest, push level). JS-684 ships auto-approve in Settings / AI; this slice moves the personal switch to You / Assistant and leaves the instance switch in AI |
| 6     | This server / People and Devices                                                                                                                                                                                                      |
| 7     | Updates actions and server health; You / Activity; This server / Server log; What's new                                                                                                                                               |

## 6. Questions for Ben

**Answered 2026-12-16.** Ben chose the recommended option on all five questions and agreed the
mockups ("Yes, build it"). The recommendations below are the decisions.

1. **Settings shape.** One page with You, This server and This computer groups, with admin panes
   hidden from members, or the old Personal and Admin switch?
   _Recommended: groups._ Everything is one click away, and members never see admin panes.
2. **Success line.** After "Saved", should the line fade away, or settle into a quiet "Saved 11:02"
   that stays until the next change?
   _Recommended: settle and stay._ Someone who looks back later can still see it worked.
3. **Backup folder.** When the folder changes, move the old backups to the new folder (with
   progress), or start fresh and leave the old ones?
   _Recommended: move them, with progress._ That is what Moss does now, just visibly.
4. **Standing instructions.** Show what Moss is told, and let each person add their own lines?
   _Recommended: yes._ The built part stays read only; "Your instructions" is a box underneath.
5. **Old panes to park.** Priorities, Skills, Scheduled tasks and Connector oversight have no Rust
   feature behind them. Park them until their features come back?
   _Recommended: park them._ The Docker-only rows in section 2 are dropped either way.
