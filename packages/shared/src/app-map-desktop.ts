// The Rust desktop app's connect screen, its errors and their remediations.

import type {
  CoreAppErrorDeclaration,
  CoreAppRemediationDeclaration,
  CoreAppSurfaceDeclaration
} from "./app-map-core.js";

export const DESKTOP_APP_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-desktop-restore",
    runtime: "rust",
    label: "Restore a backup on a new computer",
    description:
      "After first-run restore publishes its new destination, Linux native packages ask to prepare this instance for the computer before first start, including its firewalld service. A refused or failed setup retains the restored data, shows Your backup is restored and offers Finish setup to retry without restoring again; sharing stays off. Desktop first-run restore, opened from Restore a backup on the first-run screen (and from Restore last backup after a failed update). Choose a backup file, inspect its source computer, date, Moss version and accounts, see the new destination, enter the recovery words and Restore. Every archive chunk is checked before staging is created. The database, files and credentials are checked in staging before a new instance is published. Existing instances are retained. Restored master keys use this computer's OS key store. Sign in with the restored account afterwards. This entry point has no backups list and does not provide the Settings Backups restore dialog.",
    path: "moss-app://localhost/index.html",
    scope: "user"
  },
  {
    id: "rust-docker-import",
    runtime: "rust",
    label: "Move from Docker",
    description:
      "Desktop first-run Docker import, opened from Move from Docker on the first-run screen. Before the export instructions and again before Activate this Moss, a short warning asks everyone to send or copy unsent chat messages: they stay in the old browser and will not appear in the new Moss. There is no draft export/import. Choose an export file, enter the export key words, then Check export shows where it came from, its accounts, size, the modules that are not carried over (Workshop and Food are not carried; they are listed by name, not as an error), the built-in features it will turn on at first start because their data moved (Meetings, News, Sports or Wellness, each only when the old app held data for it) and filename collisions before anything is written. Names with accents, symbols, emoji or other scripts move as they are; two names that differ only by letter case or by how an accent is typed count as the same name. A file whose name the computer cannot hold is listed on the screen by name with the reason, together with the command that starts the old app again, moss-docker-export start-old-app, which needs --nothing-imported. Under Folders, each captured folder that moves has a name field (the screen shows where it came from and a default name; the folder lands in the vault under the name chosen, and a clashing or unsafe name is refused with a plain reason). Changing a name turns Move off until Check export is pressed again. The same screen shows the shared-account notice before anything is approved: people on this Moss share one computer account, and computer-account access can reach every imported account's local data. Each imported account also gets that notice in its notices at first sign-in. Folder settings saved in an account (the notes folder and the people notes folder) are rewritten to the chosen destination during the move. Move copies into a new fenced Moss beside the existing ones, writes the new server's module settings (without keys, which the carried key bundle supplies) and ends in a reconciliation report that shows whether data, files and keys match. Every module the old app had installed and that Moss carries over comes up installed on the moved server's first start, with its data, and needs no acknowledgement; optional modules install from the copy that ships with Moss. Nothing starts until the owner presses Activate this Moss, which checks the Docker source is still stopped and starts exactly one Moss. Wrong words, a damaged export and an export that needs a newer Moss each show a plain reason and leave nothing half-moved. After a move is rolled back once Moss has taken writes, Show report also lists the records written since the move, per module with the record IDs and never their content, and names the pinned backup that keeps them; the old app does not have these records.",
    path: "moss-app://localhost/index.html",
    scope: "user"
  },
  {
    id: "rust-desktop-connect",
    runtime: "rust",
    label: "Rust Moss desktop app - choose and connect to a server",
    description:
      "On Windows, opening Moss requests focus for its window and starts its background programs and first-run helpers without terminal windows; database and server output keeps going to their existing logs, and setup failures still appear in the app. On Windows, backups accept the canonical instance path used by the desktop app and validate its ordinary drive path. Windows packages embed the offline first-party module bundle so a fresh owner can open the required modules without downloading them. Their module installer converts canonical instance drive paths at the database boundary and finishes saving module files before making them read-only, so fresh owner setup can finish installing that bundle. The Moss desktop app opens the server it used last. On first run it asks Where does your Moss live? with This computer, Another computer, Restore a backup and Move from Docker. This computer shows the Disk encryption result, then Servers; it sets up its first local server on the spot (a Setting up screen while the private database and secure address are made; new-server database setup allows up to ten minutes for initialization and migrations, while ordinary database restarts retain a three-minute limit) and starts it in the background if it is not running; the server keeps running after the window closes. Another computer takes an HTTPS address from that computer's Sharing screen. Public-authority certificates accepted by the operating system connect without a certificate comparison or pin; each connection checks OS trust. Self-signed certificates show a code and are saved only after It matches is pressed. Existing pins stay pinned: a saved pinned server whose certificate later changes shows the new code to compare again. Each saved server has its own sign-in. The Servers list (also at moss-app://servers) shows each server as Running, Stopped, Reachable or Can't reach, with Open, Start for a stopped local server, Stop (asks for confirmation before disconnecting people and stopping a local server and its database), Remove (other computers) and New server here, which asks for a name and makes another local server. Inside any server, the account menu at the bottom of the side bar has Switch server, which returns to this list. When a server cannot be reached the app names the reason and tries again with growing waits. The app reaches other computers only when their sharing is on. Each local server has its own sign-in service, independent of the app login entry: a systemd user unit on Linux, LaunchAgent on macOS or separate per-instance login item on Windows. Stop disables that service and keeps it down across app restarts and sign-ins until Start. On macOS Stop also removes its login file and is safe to repeat. On Linux a server gets at most three starts before automatic restarts are blocked; reconnecting does not clear that limit. After fixing the reported problem, Start clears the failure so it can try again. A cold start keeps waiting beyond twenty seconds while the service is still starting, with a five-minute readiness ceiling for a hung startup. Each explicit Start refreshes the restart budget. Program versions live side by side apart from data; the launcher selects the current version. Unsigned Linux preview packages seed programs into the owner's home folder without changing an update-selected version. Creating a local server finishes its installer through the system's native graphical administrator approval; where the system firewall supports it, a sharing rule definition for that account is loaded there without opening a port. If installer approval is refused or setup fails during new-server creation, Moss shows its setup error and tries to remove that unfinished new folder after stopping its database; retry from Create. Reinstalling the package restores retained local servers during installation, with their original public token, and Moss never asks for approval when it opens. A server that could not be restored still opens, but sharing it stays unavailable until the package is reinstalled. Removing the package stops registered local services and its background notifier, then removes its programs and login entries while retaining data and keys, including removal after the owner signs out. A visible Moss window must be quit before removal; notifiers from another installation are left running. Removal also accepts unchanged build metadata in retained update candidates, including after rollback; altered files still stop cleanup before any program is removed.",
    path: "moss-app://localhost/index.html",
    scope: "user"
  },
  {
    id: "rust-desktop-recovery-key",
    runtime: "rust",
    label: "Rust Moss desktop app - recovery key",
    description:
      "At first run on this computer, after the server is set up, the desktop app asks for OS authorization and then shows the 24 recovery words once on this screen. Backups open only with these words. The owner copies, prints or saves the words, then types three asked words to check the copy before continuing. A locked key store shows Your key store is locked with Unlock and retry. A missing or broken key store on a desktop session shows No key store found with Try again and no key-file choice. The words never appear in Settings or on another computer.",
    path: "moss-app://recovery-key",
    scope: "user"
  },
  {
    id: "rust-desktop-first-run",
    runtime: "rust",
    label: "Rust Moss desktop app - first run",
    description:
      "With no saved server the desktop app asks Where does your Moss live? and offers four choices. This computer makes a server here and shows the Disk encryption result. Another computer connects to a Moss you already run. Restore a backup and Move from Docker open their own screens. Add on Servers returns to these choices. The choices stack on a phone-width window.",
    path: "moss-app://localhost/index.html",
    scope: "user"
  },
  {
    id: "rust-desktop-disk-encryption",
    runtime: "rust",
    label: "Rust Moss desktop app - disk encryption result",
    description:
      "After This computer, a Disk encryption screen shows On, Off or Unknown for the disk that holds the new server's data, swap and crash dumps. On shows only when the check was verified and reported protection; any other result never reads as On and the screen makes no claim that data is protected. Off and Unknown show Open disk settings, which opens the operating system's disk encryption settings. Continue is always available, so an Off or Unknown result never blocks setup.",
    path: "moss-app://localhost/index.html",
    scope: "user"
  },
  {
    id: "rust-desktop-updates",
    runtime: "rust",
    label: "Rust Moss desktop app - updates",
    description:
      "Windows packages include the updater beside the desktop app, and packaging refuses a release without it. On Windows, restarted background services do not delay the final update result. Servers shows this computer's Moss version beside Check for updates, which is also in the tray menu. A check never stops or changes anything. Updates prefer the open local server, then the last local choice, when it still exists; otherwise they discover an existing local server, including one created by first-run restore. They prepare every local server sharing that program copy together. When a newer release is found, Moss X is ready offers Later and Update now; Later leaves a note on Servers. With Update automatically on in Desktop settings the release installs without asking. While updating, a progress list shows each finished step, and the app returns to Servers on the new version. A refused or failed update says Update failed. Your previous version is running. when the old version came back on its own data, or This update is not signed by Moss. when the release could not be verified, with Show details naming the code. When Moss could not finish the update safely it says Moss needs your help to finish the update. and offers Restore last backup, Show details and Servers. For an installed program with an existing local server, a check with missing or invalid feed configuration, an unavailable updater, or an unreachable feed says Could not check for updates. with Try again.",
    path: "moss-app://localhost/index.html",
    scope: "user"
  }
];

export const DESKTOP_APP_SETTINGS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-desktop-settings",
    runtime: "rust",
    label: "Rust Moss desktop settings",
    description:
      "From Servers, open Desktop settings. Start Moss at login, Update automatically, Desktop notifications and Send test notification each confirm their result under the control, with the time it was saved, or say why it failed with Try again. Start Moss at login registers this app and its selected data folder with the desktop session: XDG autostart on Linux, a per-user LaunchAgent on macOS, or the current user Run key on Windows; turn it off there to remove it. Versioned installs start through the current-version launcher at login. On Linux, older flat staged runtime installs start through moss-run; an install missing that launcher reports a settings error instead of registering a direct launch. The Version row shows the installed Moss version and when it was last checked, with Check now. Update automatically is off by default; turned on, a release found by a check installs without asking. Desktop notifications are off by default and can be allowed for server connections and stops, with Send test notification to check the desktop service. While connected, new unread notifications and new chat replies are checked every five seconds and produce generic banners when the server page is in the background. Windows banners require its notification-area icon. Existing items on the first visit to an account are quiet; banners contain no reminder or chat text. Pending banner receipts persist separately for each account: per saved-server profile on Linux and Windows, and per server address in the shared WebKit store on macOS. Accepted notification IDs also persist on the server for that account and profile's client ID; other profiles remain independent and chat acceptance remains local. Failed native delivery is retried while connected with increasing waits up to one minute; native success (or turning banners off) acknowledges the batch without marking bell items read. On Linux and Windows success means the desktop API accepted it; macOS only confirms submission to its legacy notification center and cannot detect denied OS permission, so a banner may be lost there. A slow Linux desktop service can block the window for up to a second per kind on each attempt. Returning to an account catches new items and pending delivery from the previous visit. Receipt writes that fail leave the batch pending, so a duplicate banner is possible. Corrupt or unavailable receipt storage pauses alerts. An explicitly configured Rust server module host runs approved module schedules without a connected desktop; its notification posts enter this same recipient feed only when their invocation transaction commits. This requires a pre-existing approved module catalog and host configuration. Module mute preferences are respected, but quiet-hours deferral, reminder metadata, links and deduplication remain unported; real reminder producers must remain disabled. Reminder authoring and installed native reminder delivery are not yet qualified. Closing or quitting the app still provides no background delivery, and notification clicks do not switch saved servers. When a StatusNotifier tray host is available, closing the window hides it and the tray icon reopens it with only the selected page visible; on Linux, a hidden setup page stays hidden when the window returns; the tray menu shows the last local server's Running or Stopped status, Open Moss, Stop server (with confirmation), Desktop settings and Quit app. Quit app exits while servers keep running. Without a tray host closing quits the app, except on macOS. Windows uses a notification-area icon (right-click opens the tray menu) and system notification balloons; macOS uses a menu-bar M with the same server controls and native notifications, whose delivery requires an installed app bundle and OS permission. On macOS the app also has a menu bar with a Moss menu (About Moss, Settings with Command-comma, which opens Desktop settings, Hide Moss, Hide Others, Show All, and Quit Moss with Command-Q, which works like Quit app), an Edit menu (Undo, Redo, Cut, Copy, Paste, Paste and Match Style, Delete, Select All), a View menu (Enter Full Screen with Control-Command-F) and a Window menu (Minimize with Command-M, Zoom, Close with Command-W, Bring All to Front), so Command-key shortcuts such as Command-V work in text boxes. On macOS the red close button and Command-W close the window and leave Moss running in the Dock, with or without the menu-bar M; clicking the Dock icon brings the window back, and Quit in the Dock icon's menu exits. These native backends are independently target-checked; native runtime qualification remains outstanding. If a setting cannot be saved or notifications are unavailable, this screen reports it and allows retry.",
    path: "moss-app://localhost/index.html",
    scope: "user"
  },
  {
    id: "rust-server-updates",
    runtime: "rust",
    label: "Updates",
    description:
      "Updates, in Settings under This server and also reachable from a phone, is for administrators only; a member is refused the pane and every update action with a message saying it needs an admin. Version shows the version this server runs and, when a newer one has been found, that it is ready. Check now asks the update server and settles into Up to date or Found and the version, or shows why the check failed with Try again, in plain words for each cause such as no internet connection, an update server that is not answering, or a signature that does not check out. A failed check keeps the newer version it found earlier and its Install and restart button. A check asked for while another check or an install is running is told so, and a second install while one runs shows the install already in progress. Install and restart first asks for confirmation, because the server backs up, installs the update and restarts, and is offline for a few minutes. While it installs, the pane shows each step: downloaded, checked the signature, installing and restarting Moss. When the server comes back the pane shows Updated to the new version; a refused update shows the reason next to the button, and the pane notes when it could not confirm the result. A copy that cannot update itself, such as a development build, says so instead of offering the buttons. Server health on the same pane shows how long the server has been running, the database size, whether background jobs and the chat helper are running, and the free space on the drives holding the data and backup folders, each with a plain status line. Health shows only sizes and running state, never anyone's private data. The desktop app on the computer that runs Moss can also check and install from Servers or the tray menu.",
    path: "/settings/updates",
    scope: "admin"
  }
];

export const DESKTOP_APP_ERRORS: readonly CoreAppErrorDeclaration[] = [
  {
    code: "app_recovery_authorization_required",
    runtime: "rust",
    class: "permission",
    remediationRef: "rust-app-keystore-retry",
    description:
      "OS authorization did not complete. Recovery words are not displayed; try again in the desktop app."
  },
  {
    code: "app_import_wrong_key",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-app-docker-import",
    description: "These words do not open this export. Check the export key words and try again."
  },
  {
    code: "app_import_damaged",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-app-docker-import",
    description: "This export is damaged. Choose another copy of the export."
  },
  {
    code: "app_import_too_new",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-app-docker-import",
    description: "This export needs a newer Moss. Update Moss, then check the export again."
  },
  {
    code: "app_backup_wrong_key",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-app-restore",
    description: "Those recovery words do not open this backup. Check all 24 words and try again."
  },
  {
    code: "app_backup_damaged",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-app-restore",
    description: "The chosen backup is damaged or incomplete. Choose another copy."
  },
  {
    code: "app_restore_destination",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-app-restore",
    description: "Choose a new destination. An existing instance or key entry is never overwritten."
  },
  {
    code: "app_restore_setup",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-app-restore",
    description:
      "The backup is restored but this computer's setup did not finish. The restored data is retained; Finish setup retries the computer's approval before sign-in."
  },
  {
    code: "app_restore_failed",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-app-restore",
    description: "Restore could not finish. Check free space and folder permissions and try again."
  },
  {
    code: "app_firewall_refused",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-network-sharing",
    description:
      "The firewall did not allow Moss, so sharing stays off or paused. The page shows this as an alert under the switch with Try again and Open firewall settings. An unknown firewall helper outcome keeps its cleanup record and asks the owner to retry. If Sharing says Paused and offers Resume, press Resume and allow the live firewall check. A refused or failed check preserves the paused state and rule record. A paused record with no Resume button cannot be resumed: turn sharing off, then on again. A stale rule is cleaned up on its own first, and the owner then tries again to turn sharing on, so one click never asks for approval for both a cleanup and an add. Otherwise turn sharing on again, or add Moss in the computer's firewall settings. If a firewall rule with Moss's exact marker name was made by someone else, Moss leaves it alone and refuses: rename or remove that rule, then try again. An old Moss rule from before ownership markers is never removed by Moss: remove it by hand, then press I removed the old rule to forget its local record. On Linux, Moss needs ufw or firewalld installed and turned on. If firewalld has not loaded the installer-owned service, sharing stays off: reinstall Moss or restart the firewall. Moss never reloads firewalld at runtime."
  },
  {
    code: "app_server_stop_failed",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-app-switch-server",
    description:
      "Stop names the failed step and gives a matching remedy: restore a missing server folder, check folder read/write permissions or file locking, check or disable the sign-in service or Windows task, sign back in if the macOS login session is unavailable, or wait and inspect the server and database logs if shutdown is still busy. The macOS login-file cleanup asks for LaunchAgents write permission. Retry Stop after the named remedy."
  },
  {
    code: "app_desktop_integration_failed",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-app-desktop-settings",
    description:
      "Desktop settings could not be saved, login autostart could not be changed, or the desktop notification service is unavailable."
  },
  {
    code: "app_update_check_failed",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-app-update-check",
    description:
      "Moss could not check for updates, including when its feed configuration is missing or invalid or its updater is unavailable. The screen says Could not check for updates. and offers Try again, and the Version row shows that the last check failed. Nothing was changed."
  },
  {
    code: "app_server_not_set_up",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-app-local-setup",
    description: "The desktop app found no prepared Moss instance on this computer."
  },
  {
    code: "app_server_did_not_start",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-app-switch-server",
    description:
      "The local Moss process exited before becoming reachable, or no starting process was found after twenty seconds. A live starting process or active background service keeps the app waiting beyond that initial window, up to a five-minute readiness ceiling."
  },
  {
    code: "app_server_service_failed",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-app-server-service",
    description:
      "Moss could not register or start this instance's background sign-in service, read its state, or it reached Linux's restart limit or the five-minute readiness ceiling. Check server.log and database.log in the server folder and fix the startup problem, then press Start. Stop failures preserve the failed step and remedy under app_server_stop_failed."
  },
  {
    code: "app_server_unreachable",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-app-switch-server",
    description: "The desktop app could not reach the saved server at its address."
  },
  {
    code: "app_not_a_moss_server",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-app-switch-server",
    description: "The address the desktop app tried answered, but not as a Moss server."
  },
  {
    code: "app_certificate_changed",
    runtime: "rust",
    class: "permission",
    remediationRef: "rust-app-compare-certificate",
    description:
      "A saved server presented a different certificate from the one the desktop app pinned."
  },
  {
    code: "app_server_too_old",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-app-switch-server",
    description: "The saved server is older than any version the desktop app can talk to."
  },
  {
    code: "app_keystore_locked",
    runtime: "rust",
    class: "permission",
    remediationRef: "rust-app-keystore-retry",
    description:
      "The operating system key store is locked, so Moss refuses to start. Unlock your key store, then try again."
  },
  {
    code: "app_keystore_unavailable",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-app-keystore-retry",
    description:
      "No key store was found, or it did not answer. Check your key store, then try again. On a desktop session setup stops here and offers no key file."
  },
  {
    code: "app_mac_translocated",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-app-mac-move-to-applications",
    description:
      "Moss was opened from a temporary translocated copy, so it refused to run. Move Moss to Applications and open it again."
  },
  {
    code: "app_too_old",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-app-switch-server",
    description: "The desktop app is older than any version the saved server can talk to."
  }
];

export const DESKTOP_APP_REMEDIATIONS: readonly CoreAppRemediationDeclaration[] = [
  {
    id: "rust-app-mac-move-to-applications",
    runtime: "rust",
    description:
      "Drag Moss into Applications, then open it from there. macOS ran the opened copy from a temporary translocated folder, and Moss refuses to run from that folder so its signed files and data stay in the installed place.",
    path: "moss-app://localhost/index.html",
    scope: "user"
  },
  {
    id: "rust-app-docker-import",
    runtime: "rust",
    description:
      "For wrong words, check the export key words against the words shown when the export was made. For a damaged export, choose another copy. When the export needs a newer Moss, update Moss first. The move writes a new Moss beside any existing ones and starts nothing until Activate this Moss is pressed.",
    path: "moss-app://localhost/index.html",
    scope: "user"
  },
  {
    id: "rust-app-restore",
    runtime: "rust",
    description:
      "After restored-computer setup is refused or fails, choose Finish setup and approve the computer’s request; the restored data does not need to be restored again. For wrong words, check all 24 words against the recovery sheet for this backup. For a damaged archive, choose another copy. Unlock the computer's key store if requested. Check free space and destination folder permissions before retrying. In Settings, Backups (/settings/backups), restore replaces the current server's data with a checked copy and retains the previous data. On a new computer, use Restore a backup in the desktop app: it creates a new instance, leaves existing instances available, then asks you to sign in with your restored account.",
    scope: "system"
  },
  {
    id: "rust-app-keystore-retry",
    runtime: "rust",
    description:
      "Unlock your key store when it is locked, then press Unlock and retry. When no key store is found, check your key store and press Try again. If OS authorization did not complete, press Try again and complete the computer's authorization prompt. A desktop session never offers a key file instead.",
    path: "moss-app://recovery-key",
    scope: "user"
  },
  {
    id: "rust-app-server-service",
    runtime: "rust",
    description:
      "Check your sign-in services and the server.log and database.log files in this server's folder, fix the startup problem, then press Start on Servers. Linux stops retrying after three starts until Start clears the failure; reconnecting keeps it failed. Stop shows a specific remedy for the failed shutdown step. A stopped server stays stopped until Start.",
    path: "moss-app://servers",
    scope: "user"
  },
  {
    id: "rust-app-desktop-settings",
    runtime: "rust",
    description:
      "Open Servers, Desktop settings. Retry the named action after checking folder permissions or the desktop notification service. If no tray host is available, closing the window quits the app on Linux and Windows; on macOS click the Dock icon to bring it back. Local servers keep running.",
    path: "moss-app://localhost/index.html",
    scope: "user"
  },
  {
    id: "rust-app-switch-server",
    runtime: "rust",
    description:
      "Press Try again, or Start it for this computer. To use another server, press Switch server and pick or add one. Update Moss on whichever side is older when versions do not match.",
    path: "moss-app://servers",
    scope: "user"
  },
  {
    id: "rust-app-compare-certificate",
    runtime: "rust",
    description:
      "Open Sharing on the other computer and compare its certificate code with the one the app shows. Press It matches only when every pair is the same; otherwise press Cancel.",
    path: "moss-app://localhost/index.html",
    scope: "user"
  },
  {
    id: "rust-app-update-check",
    runtime: "rust",
    description:
      "Press Try again. If it keeps failing, check this computer's internet connection and the update address, then check again from Servers. Moss keeps running its current version.",
    path: "moss-app://servers",
    scope: "user"
  },
  {
    id: "rust-app-local-setup",
    runtime: "rust",
    description:
      "The desktop app could not set up a server on this computer, and the screen says why: the copy of Moss came without its database, the OpenSSL program is missing, the database did not start (its log is in the server's folder), or this system is not supported yet. Fix what it names and try again, or press Switch server and add another computer that runs Moss. Unsigned Linux staging can include the app and server linked libraries, OpenSSL and public CA files. App-started local servers, database lifecycle commands and certificate generation select the moss-run runtime launcher when the install has a runtime folder; a missing launcher fails instead of falling back to a direct program. The launcher can also start the app, and Linux start at login uses it. The optional desktop stage adds WebKit helpers, its injected bundle, a GIO TLS backend, schemas, MIME data, fonts and a Mesa software renderer. Its runtime/rootfs payload must be deployed at the build platform's fixed absolute helper paths in a target root; the launcher reports missing payload files but does not check the version of existing system helpers. Other desktop resources are selected from the stage. This requires the build platform's ELF interpreter ABI, a POSIX shell and desktop session; it is not a relocatable desktop bundle or general installer. A manually inspected run in a clean ordinary-user software-rendered test desktop exercised the native keyboard flow through This computer with a fresh database, owner creation, sign-out and sign-in, then loaded Today from that local HTTPS server. Today still uses labelled sample data. Hardware rendering, media, full desktop login and general installation remain unqualified. To remove a staged install, first turn off Start Moss at login, quit the app and stop its servers, then run python3 uninstall.py from the install folder. Uninstall requires Python and the ordinary install owner, refuses changed files or live install executables, and keeps instance data and other unlisted files. It removes only staged files, not copies of the target-root payload deployed outside the install folder.",
    path: "moss-app://servers",
    scope: "system"
  }
];
