import type {
  CoreAppSurfaceDeclaration,
  CoreAppErrorDeclaration,
  CoreAppRemediationDeclaration
} from "./app-map-core.js";

export const RUST_NOTIFICATION_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-notifications",
    runtime: "rust",
    label: "Rust Moss - Notifications",
    description:
      "Open Notifications from the account menu or navigation to read your own notices, including generic Wellness reminders. All and Unread show their loaded counts. The list shows title, body, date in your saved locale, and read state. A notice's title links to its source; an upgrade notice's title opens /settings/updates. Mark one read or Mark all read updates the list and the unread count, which sits beside Notifications in the sidebar. Another account, including an administrator, cannot read or mark your notices. Loading, empty, no unread, per-item write errors, bulk write errors and load retry states match the old page. A failed refresh keeps the last loaded list and counts; unknown counts stay unknown. Device delivery settings remain separate.",
    path: "/notifications",
    scope: "user"
  }
];

export const RUST_NOTIFICATION_ERRORS: readonly CoreAppErrorDeclaration[] = [
  {
    code: "core.notifications.unavailable",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-notifications-retry",
    description:
      "Notifications could not load or refresh, or a mark-read action failed. The page keeps the last loaded list on refresh failure and names item and bulk action failures separately."
  }
];

export const RUST_NOTIFICATION_REMEDIATIONS: readonly CoreAppRemediationDeclaration[] = [
  {
    id: "rust-notifications-retry",
    runtime: "rust",
    path: "/notifications",
    scope: "user",
    description:
      "Use Try again to reload notices. If a mark-read action failed, refresh to check its saved result, then retry the item or Mark all read if needed."
  }
];
