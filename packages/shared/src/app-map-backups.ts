import type {
  CoreAppErrorDeclaration,
  CoreAppRemediationDeclaration,
  CoreAppSurfaceDeclaration
} from "./app-map-core.js";

export const BACKUP_SETTINGS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-backups",
    runtime: "rust",
    label: "Backups",
    description:
      "Administrators open Backups, a pane in Settings under This server, to make an encrypted backup, verify it with a restore drill, pin or unpin it, and restore a selected backup with recovery words. Backups omit two setup locks, module-install.lock and modules/modules/host.lock. The list shows newest first, sizes and Not verified, Verified, Verify failed and Pinned states. Change on the Folder row checks a new folder before anything moves: it must exist, sit outside Moss's own data, accept writes and have room for the backups. The desktop app offers a folder picker for a server on the same computer; a browser types the folder path. A confirm step names how many backups move and their size, then a progress bar counts each copied backup while Change stays disabled. Every copy is read back and must match its original before the folder changes; a failure leaves the old folder in use and says why, with Try again. The old copies are kept. Settings also hold a daily schedule at 03:00, 23:00 or Off on the server computer's clock, keeping seven daily and four weekly copies. A failed scheduled backup remains visible after reopening this page, with the locked-store, full-drive, permission or folder remedy. Restore checks a new copy, stops the old server and switches copies; the previous data is retained. Try again dismisses a failed restore result; Open Moss dismisses a completed one. A new manual backup also clears the previous restore result. Each action confirms its result where it was clicked: Back up now and the schedule under their own controls, a refused Verify or Pin on that backup's row, and a refused Restore at the top of the page. A working line shows while it runs, then what changed, settling into Saved with the time; a refusal says why, with Try again only where retrying can help, and a lost connection says Couldn't confirm with Check again. Changing the schedule no longer locks the rest of the page. This page shows backup metadata only. Recovery words are entered for restore and are never displayed here; the Recovery key row says In the desktop app.",
    path: "/settings/backups",
    scope: "admin"
  }
];

export const BACKUP_ERRORS: readonly CoreAppErrorDeclaration[] = [
  {
    code: "app_backup_verify_failed",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-backups-retry",
    description:
      "The restore drill failed. The backup shows Verify failed and cannot be restored from the list until verification succeeds."
  },
  {
    code: "app_backup_unavailable",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-backups-retry",
    description:
      "The backups folder is not reachable. Try again or choose a new folder. An unavailable selected folder is never recreated as an empty backup store; an explicit replacement leaves the old archives untouched and starts an empty store in the chosen folder."
  },
  {
    code: "app_backup_disk_full",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-backups-retry",
    description:
      "The drive holding the backups folder is full. Free some space or choose a new folder, then retry. The server log records the cause without file names."
  },
  {
    code: "app_backup_permission",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-backups-retry",
    description:
      "Moss is not allowed to write to the backups folder. Fix the folder's permissions or choose a new folder, then retry."
  },
  {
    code: "app_backup_database",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-backups-retry",
    description:
      "Moss could not read its own data to make the backup. Try again; if it keeps failing, restart Moss."
  },
  {
    code: "app_backup_failed",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-backups-retry",
    description:
      "A backup could not be made for a reason Moss cannot name. Try again; the server log records the stage and error number, never file names or contents."
  },
  {
    code: "app_backup_folder_missing",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-backups-retry",
    description:
      "The chosen backup folder does not exist or is not a full folder path. Nothing moved."
  },
  {
    code: "app_backup_folder_inside",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-backups-retry",
    description:
      "The chosen backup folder is inside Moss's own data, or holds it. Choose a folder outside it. Nothing moved."
  },
  {
    code: "app_backup_folder_same",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-backups-retry",
    description: "Backups already go to the chosen folder. Nothing moved."
  },
  {
    code: "app_backup_folder_taken",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-backups-retry",
    description:
      "The chosen folder already holds this server's backups, so a move would mix two sets. Choose another folder. Nothing moved."
  },
  {
    code: "app_backup_copy_mismatch",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-backups-retry",
    description:
      "A copied backup did not match its original during a folder move. The partial copy is removed and the old folder stays in use. Try again."
  },
  {
    code: "app_backup_busy",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-backups-retry",
    description: "Another backup operation is still running. Wait for it to finish, then retry."
  }
];

export const BACKUP_REMEDIATIONS: readonly CoreAppRemediationDeclaration[] = [
  {
    id: "rust-backups-retry",
    runtime: "rust",
    path: "/settings/backups",
    scope: "admin",
    description:
      "Retry reading the backups, change to a reachable folder on the server computer, or unlock its key store. For a failed verify, choose another verified copy or make and verify a new backup."
  }
];
