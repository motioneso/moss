# Phase 8 F10: firewall definition while firewalld is stopped, and the backup fix in a release package

Both F9 leftovers are closed. The installer now saves the firewall definition while firewalld is stopped, and removal cleans up while it is stopped. The backup rows pass on an Ubuntu release package built from the fix.

## Firewall

| Step (Fedora 45, firewalld installed and stopped)                         | Result                                                                                                    |
| ------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Run the installer helper with the daemon stopped                          | Exit 0. Receipt and service definition written; zone read with `firewall-offline-cmd --get-default-zone`. |
| Start firewalld                                                           | The service is loaded and lists the port.                                                                 |
| Host request to the LAN port, sharing not on                              | No answer (connection refused or filtered).                                                               |
| Turn sharing on with the same `firewall-cmd` add commands the server runs | Host request returns HTTP 200.                                                                            |
| Stop firewalld, remove with the offline path, start firewalld             | Definition file gone, service unknown to firewalld, zone lists no Moss service (live and saved).          |

Design is unchanged. The installer defines the service but never assigns it to a zone. Sharing assigns it, so a stopped-daemon install now reaches the same state as a running-daemon install.

Offline removal needs `--remove-service-from-zone`. A bare `--remove-service` is read by `firewall-offline-cmd` as a lokkit option and exits 2. The first VM removal run hit this and a host test with mocked commands did not.

## Host tests

| Test                                                                                                             | Without the change | With it |
| ---------------------------------------------------------------------------------------------------------------- | ------------------ | ------- |
| Stopped install saves receipt and definition                                                                     | fails              | passes  |
| Stopped restore saves definition, asks the daemon nothing else                                                   | fails              | passes  |
| Stopped removal edits saved config and deletes the definition                                                    | error              | passes  |
| Port change while stopped never asks the daemon                                                                  | error              | passes  |
| Package removal of a shared instance while stopped skips the server's live-daemon removal and edits saved config | failure            | passes  |

35 installer tests pass.

## Backup

Release `.deb` built from `08ff1d428` (includes the capture fix), installed on a fresh Ubuntu 24.04 VM, run with `phase8_parity_linux.py --single`.

| Row             | Result |
| --------------- | ------ |
| `backup-create` | pass   |
| `backup-verify` | pass   |

Whole run: 42 pass, 0 fail, 76 incomplete. The incomplete rows need a second machine or outside services, as in earlier single-machine runs.

## Not proven

- Sharing was switched on with the same `firewall-cmd` commands the server runs, not through the server itself, and not through the installed package. No Fedora package was built.
- The removal run used the removal function directly on the VM, not a full package uninstall. The shared-instance removal path is covered by a host test with mocked commands only.
- If `firewall-offline-cmd` is missing, a stopped-daemon install or removal fails with a plain file-not-found error. It ships with firewalld, so this was not handled.
- The backup fix was never seen turning a failure into a pass. The F6 failure did not reproduce, so this shows the fixed package passes.
- The vanished-file path itself was not exercised in the VM. Its unit test covers it.
- The Postgres bundle and updater in the package came from an older package, not a fresh build. The app, server and launcher were built from the fix.
