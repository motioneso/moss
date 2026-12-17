import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_SETTINGS_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-settings",
    runtime: "rust",
    label: "Rust Moss - Settings",
    description:
      "Settings opens from the Settings link in the navigation or from the account menu. The page lists its panes on the left in groups and shows the chosen pane beside them; on a phone the list is its own screen and a pane opens full width with a back arrow to All settings. You holds Profile, Appearance and Your data, and a bare /settings opens Profile. Your data is listed while the server runs its background jobs. This server holds AI, Modules (on a server installed with modules), and, for administrators only, Sharing, Backups and Updates. This computer shows only inside the desktop app and holds Desktop and Servers, which open the app's own screens. A member never sees the administrator panes, and their addresses lead a member back to Settings; the server refuses members on every administrator pane and its actions as well. The old addresses still open the same panes, and /settings/export opens Your data. Module settings stay behind each module's own cog. The account menu, in a browser and in the desktop app, lists Notifications, Settings, the same Your data and administrator panes the Settings list shows, Switch server in the desktop app, and Sign out.",
    path: "/settings",
    scope: "user"
  },
  {
    id: "rust-profile",
    runtime: "rust",
    label: "Rust Moss - Profile",
    description:
      "Profile, in Settings under You, holds Name and time and Where you're signed in. Display name saves with Save and may be up to 60 characters; a longer name shows Name is too long. Use 60 characters or fewer. and stays in the field to fix, and the saved name also shows in the account menu. Time zone, Clock (24 hour or 12 hour) and Language and region (English (United States), English (United Kingdom), Français (France), Deutsch (Deutschland)) each save as soon as they change. Every change shows Saving, then what changed, settling into Saved and the time; a refused change goes back with the reason, and a lost connection shows Couldn't confirm with Check again. Where you're signed in lists each device you are signed in on, with when it was last active; Sign out ends one other session and Sign out everywhere else ends all but this one. The current session cannot be ended here; use Sign out in the account menu. A person can only change their own profile and sessions, administrators included.",
    path: "/settings/profile",
    scope: "user"
  },
  {
    id: "rust-appearance",
    runtime: "rust",
    label: "Rust Moss - Appearance",
    description:
      "Appearance, in Settings under You, holds Theme and Colour mode. Theme shows the built-in themes Forest, Sage, Canyon, Teal and Dusk as small previews; choosing one changes the whole app at once and saves it. Colour mode is Light, Dark or Match device, which follows the computer's setting. Both are saved to the account, so they follow the person to other browsers and the desktop app the next time Moss opens there. Each change shows Saving, then settles into Saved and the time; a refused change puts the previous look back with the reason. The custom theme editor is not in the Rust app yet.",
    path: "/settings/appearance",
    scope: "user"
  }
];
