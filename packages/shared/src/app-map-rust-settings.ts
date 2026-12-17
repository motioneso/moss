import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_SETTINGS_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-settings",
    runtime: "rust",
    label: "Rust Moss - Settings",
    description:
      "Settings opens from the Settings link in the navigation or from the account menu. The page lists its panes on the left in groups and shows the chosen pane beside them; on a phone the list is its own screen and a pane opens full width with a back arrow to All settings. You holds Your data. Your data is listed while the server runs its background jobs. This server holds AI, Modules (on a server installed with modules), and, for administrators only, Sharing, Backups and Updates. This computer shows only inside the desktop app and holds Desktop and Servers, which open the app's own screens. A member never sees the administrator panes, and their addresses lead a member back to Settings; the server refuses members on every administrator pane and its actions as well. The old addresses still open the same panes, and /settings/export opens Your data. Module settings stay behind each module's own cog. The account menu, in a browser and in the desktop app, lists Notifications, Settings, the same Your data and administrator panes the Settings list shows, Switch server in the desktop app, and Sign out.",
    path: "/settings",
    scope: "user"
  }
];
