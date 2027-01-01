import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_SETTINGS_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-settings",
    runtime: "rust",
    label: "Rust Moss - Settings",
    description:
      "A Modules group lists the settings page of each installed, enabled module that has one (for example Connections for Gmail and Google, Email, Calendar, Notes folder, Weather), each opening that module's own settings screen; a module's page that only administrators may open is listed only for administrators, and a module that is off or removed has no entry. Settings opens from the account menu only, not from the navigation. The page lists its panes on the left in groups and shows the chosen pane beside them; on a phone the list is its own screen and a pane opens full width with a back arrow to All settings. You holds Profile, Appearance, Assistant, Alerts, Devices, Your data, Activity and What's new, and a bare /settings opens Profile. Your data is listed while the server runs its background jobs. This server holds AI, Modules (on a server installed with modules), and, for administrators only, People, Sharing, Backups, Updates and Server log. This computer shows only inside the desktop app and holds Desktop and Servers, which open the app's own screens. A member never sees the administrator panes, and their addresses lead a member back to Settings; the server refuses members on every administrator pane and its actions as well. The old addresses still open the same panes, and /settings/export opens Your data. The account menu, in a browser and in the desktop app, lists Settings, Switch server in the desktop app, and Sign out. Your data and the administrator panes open from inside Settings.",
    path: "/settings",
    scope: "user"
  },
  {
    id: "rust-profile",
    runtime: "rust",
    label: "Rust Moss - Profile",
    description:
      "Profile, in Settings under You, holds Name and time and Where you're signed in. Display name saves with Save and may be up to 60 characters; a longer name shows Name is too long. Use 60 characters or fewer. and stays in the field to fix, and the saved name also shows in the account menu. Time zone, Clock (24 hour or 12 hour) and Language and region (English (United States), English (United Kingdom), Français (France), Deutsch (Deutschland)) each save as soon as they change. Every change shows Saving, then what changed, settling into Saved and the time; a refused change goes back with the reason, and a lost connection shows Couldn't confirm with Check again. Where you're signed in lists each device you are signed in on, with when it was last active; Sign out ends one other session and Sign out everywhere else ends all but this one. The current session cannot be ended here; use Sign out in the account menu. Signing in again in the same browser replaces that browser's earlier sign-in. A person can only change their own profile and sessions, administrators included.",
    path: "/settings/profile",
    scope: "user"
  },
  {
    id: "rust-appearance",
    runtime: "rust",
    label: "Rust Moss - Appearance",
    description:
      "Appearance, in Settings under You, holds Theme, Color mode and Task colors. Theme shows the built-in themes Forest, Sage, Canyon, Teal and Dusk as small previews; choosing one changes the whole app at once and saves it. Color mode is Light, Dark or Match device, which follows the computer's setting. Task colors lets the person customise the four steady task status dot colours (Working, Needs you, Ready and Waiting) with 6-digit hex values and reset them back to theme defaults. All appearance choices are saved to the account, so they follow the person to other browsers and the desktop app the next time Moss opens there. Each change shows Saving, then settles into Saved and the time; a refused change puts the previous look back with the reason. The custom theme editor is not in the Rust app yet.",
    path: "/settings/appearance",
    scope: "user"
  },
  {
    id: "rust-assistant",
    runtime: "rust",
    label: "Rust Moss - Assistant",
    description:
      "Assistant, in Settings under You, holds Name and voice, Standing instructions and Approvals. Assistant name saves with Save and may be up to 80 characters; chat uses the new name from the next message and the chat labels after the page reloads. Answers is Brief, Balanced or Detailed and saves as soon as it changes. What Moss is told shows, with Show and Hide, the standing instructions Moss gives chat for this person, read only. Your instructions is a box underneath for the person's own instructions, up to 4,000 characters, saved with Save and used from the next chat message; saving it empty clears them. Chat cannot change these instructions itself. Under Approvals, Auto-approve actions shows for a person an administrator allowed and turns the person's own chat auto-approve on, after a confirmation, or off; when the administrator has it off for everyone the switch notes that. Ask before deleting and Ask before sending show for everyone and start on. While one is on, Moss asks before it deletes or sends, even with auto-approve on. While it is off, that delete or send is treated like any other change. An action with its own Ask me first switch follows that switch instead. Ask before deleting covers only removals. Other actions Moss cannot undo, such as changing a role, restoring a backup, installing a module or update, or changing network access, always ask. Chat cannot change either switch. Each change shows Saving, then settles into Saved and the time; a refused change goes back with the reason. A person can only change their own assistant settings, administrators included.",
    path: "/settings/assistant",
    scope: "user"
  },
  {
    id: "rust-alerts",
    runtime: "rust",
    label: "Rust Moss - Alerts",
    description:
      "Alerts, in Settings under You, holds In Moss and By email. Under In Moss, Speaking up is Quiet, Balanced or Proactive and saves as soon as it changes. Under By email, Email digest turns a summary email on or off; it cannot be turned on until an email account is connected and a module has alerts on, and the switch says which is missing. When on, How often is Daily or Weekly, Day appears for a weekly digest, and Time and Time zone set when it is sent. Each change shows Saving, then settles into Saved and the time; a refused change goes back with the reason. The list of notifications stays at Notifications. A person can only change their own alert settings, administrators included.",
    path: "/settings/alerts",
    scope: "user"
  },
  {
    id: "rust-activity",
    runtime: "rust",
    label: "Rust Moss - Activity",
    description:
      "Activity, in Settings under You, lists the person's own recent agent actions under Agent actions and model calls under Model calls, newest first, up to the last 50 of each, from GET /api/me/activity (agentActions and items). Agent actions records every agent write and device decision with what happened, the current target name (or id if deleted), the device that acted (or Server command), the time, and Result not recorded, Result unknown or Failed when it did not finish cleanly, never any message text or comments. Model calls says what each call was (Chat answer, Summary, Module task, Transcription, Indexed for search, Search lookup or Model call) with the time, the model and how long it took, and Failed when it did not finish. All, Chat and Jobs filter Model calls to everything, chat answers only, or everything except chat. Everyone sees only their own rows, administrators included; model calls the server makes for no one in particular are not listed. With nothing recorded yet the sections say No agent actions yet and No model calls yet.",
    path: "/settings/activity",
    scope: "user"
  },
  {
    id: "rust-whats-new",
    runtime: "rust",
    label: "Rust Moss - What's new",
    description:
      "What's new, in Settings under You, lists the release notes that ship with the installed server, grouped by date with the newest first. Each note shows its title with Added, Fixed or Changed beneath it. The four most recent dates show at first and Show older reveals the rest. Everyone can open it.",
    path: "/settings/whatsnew",
    scope: "user"
  },
  {
    id: "rust-server-log",
    runtime: "rust",
    label: "Rust Moss - Server log",
    description:
      "Server log, in Settings under This server and for administrators only, lists the last 100 server-wide events under Recent, newest first, each as one sentence with the time. It records sign-ins and new accounts, approving, turning down, promoting, demoting, deactivating and reactivating people, password resets, removing linked devices, module installs, updates, removals, data deletions and restores, turning access from other devices on or off, changes to the backup time and backup folder, adding an AI provider, changing the default chat model, auto-approve for this server and allowing it for everyone, linking and unlinking herdr, and the server updating to a new version. Each line names who did it but never carries message text, prompts, file paths, email addresses or other private content. A member never sees the pane and the server refuses them the list.",
    path: "/settings/log",
    scope: "admin"
  },
  {
    id: "rust-people",
    runtime: "rust",
    label: "Rust Moss - People",
    description:
      "People, in Settings under This server, is for administrators only. Members lists every account by name with its role (Owner, Admin or Member) and whether it is Active or Deactivated, never anything the person keeps in Moss. Make admin and Remove admin change the role, Sign out ends all of that person's sessions and linked devices, and Deactivate signs them out and stops them signing in until Reactivate. Your own row and the owner's row offer no actions, and the server refuses to remove the last active admin. Sign-ups holds the New sign-ups switch, off by default. While it is on, anyone who can reach Moss can create an account from any device, and every new account waits under Waiting for approval until an administrator acts; a waiting account can open nothing. Waiting for approval offers Approve and Reject, and Reject deletes the account and ends its sessions. Turning the switch off stops new sign-ups and leaves waiting accounts in place. Remove admin, Deactivate and Reject ask first. Each change shows its progress on the row, then settles into the time; a refused change shows the reason. Members who open People are sent back to Settings, and the server refuses them as well.",
    path: "/settings/people",
    scope: "admin"
  },
  {
    id: "rust-devices",
    runtime: "rust",
    label: "Rust Moss - Devices",
    description:
      "Devices, in Settings under You, approves, renames and removes the browsers that sign in to the account, and lists linked devices. An unapproved browser has Look only on agents and gets 403 device_approval_required (Approve this device to do that) on any agent write until approved here; removing a device signs it out immediately. Link a device explains how to start on the other device. This device shows in a browser that is not approved, and in an approved browser whose approval has lost its tie to the current sign-in, where Ask to approve asks for the password and restores it without a code. In a browser that is not approved, Ask to approve asks for the account password, then shows a six-digit code that lasts ten minutes, with Cancel request. One sign-in can ask five times; after that, sign in again. The first device on an account with no approved device yet is approved by the password alone, once per account. Otherwise an approved browser lists the request under Waiting for you with Approve and Deny; Approve shows the code to compare, then Codes match, approve. The waiting browser also shows, for when no approved device can be reached, the command to run on the server: moss-server devices approve --account EMAIL --code CODE --instance DIR. Approved lists each approved device with its name, kind and when it was last seen; Rename and Remove show only in an approved browser. Removing the browser in use signs it out. Each newly approved device is announced in the Main chat, except the browser that creates the account. On a server that does not box in agents (macOS, Windows, older Linux, an account signing in from a person's own home folder, or a server with a linked Herdr service) the page warns that approving a device does not protect agents there. Linked lists the Mac app (meeting recorder) and the Android phone app with name, kind and last seen; administrators see every account's linked devices with the owner's name, members only their own; Remove asks first and signs the device out, and it must be linked again to reconnect. Administrators also get a Mine and Everyone switch; Everyone is read-only and shows each approved device's owner, name, kind and last seen. A member cannot see or remove another person's device.",
    path: "/settings/devices",
    scope: "user"
  }
];
