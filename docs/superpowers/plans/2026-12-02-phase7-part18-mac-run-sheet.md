# Phase 7 part 18 (Mac): run sheet

Steps for Ben to run the Mac fresh-machine check on the MacBook (Apple silicon). Source: the Phase 7
plan (row 18, the kill gate, "How each fresh machine is obtained", D1 and D6).

## What this run is

- **Unsigned rehearsal.** The Mac package is only ad hoc signed. Real signing (17a, 17b) waits on
  the Apple account keys. macOS will warn on first open, and step A3 shows how to get past it.
- **Reported separately.** The coordinator records this as the "unsigned rehearsal", not the final Mac
  gate. The final gate repeats these steps with the signed package.
- **Part A is a rehearsal only (D6).** A new user account shares machine-wide settings with your
  own account (firewall, Gatekeeper, Keychain trust), so it cannot prove a fresh Mac.
- **Part B is the real run.** A macOS virtual machine, reset to a clean snapshot before the run.
- **No terminal for the app steps.** The checks use clicks only. Terminal is used only to get and
  open the package.

## Before you start

1. Allow about 60 GB of free disk and 8 GB of free memory for the VM in Part B.
2. Make a folder on the desktop called `moss-gate-shots`. Every screenshot goes there.
3. Take screenshots with Command-Shift-3 (whole screen). Name them as the sheet says.
4. If a check fails, do not retry it to get a pass. Take the screenshot of the failure, write one
   line about what you did, and keep going. A failure is a result.

## Get the Mac package

The package is `Moss-7.0.0.dmg`, with `Moss.app` inside.

> **Gap to close before you run this.** The CI job `phase7_mac_package` builds the package in a
> throwaway runner but uploads only two small result files, not the app or the disk image. Ask the
> coordinator for a build that publishes `Moss-7.0.0.dmg` as a downloadable CI artifact from main,
> or for the file by Taildrop. Do not start Part A until you have the `.dmg`.

Once you have it:

1. Download the artifact zip, or accept the Taildrop. Unzip it if needed.
2. You should end up with one file named `Moss-7.0.0.dmg`.
3. Move it to a shared place both Part A and Part B can read, such as `/Users/Shared`.
4. Write down its checksum so the coordinator knows which build you ran. Run:

```
shasum -a 256 /Users/Shared/Moss-7.0.0.dmg
```

5. Screenshot the Terminal window. Name it `00-package-checksum.png`.

Building it yourself is not supported. The build script refuses to run outside CI.

## Part A: rehearsal in a new user account

Purpose: catch dead ends in these steps before you spend time on the VM.

### A1. Make the test account

1. Open System Settings, then Users & Groups.
2. Click Add Account (unlock with your password if asked).
3. Set Account type to Standard.
4. Name it `Moss Test`, with a short password you will remember.
5. Click Create User.
6. Log out of your account (Apple menu, then Log Out).
7. Log in as `Moss Test`.

### A2. Install and open (first-open dialog)

1. Open Finder, go to `/Users/Shared`, and double-click `Moss-7.0.0.dmg`.
2. In the window that opens, drag `Moss` onto the `Applications` link.
3. Eject the disk image (Finder sidebar, eject icon).
4. Open Applications and double-click `Moss`.

You should see: a macOS warning that Moss cannot be checked for malware, or that it is from an
unidentified developer. This is expected for the unsigned package.

5. Screenshot the warning. Name it `A-01-gatekeeper-warning.png`.

### A3. Get past the warning (Gatekeeper override)

The exact route depends on your macOS version.

1. Click Done (do not click Move to Trash).
2. Open System Settings, then Privacy & Security.
3. Scroll to the Security section.
4. Find the line saying Moss was blocked, and click Open Anyway.
5. Enter your password if asked.
6. In the next dialog, click Open Anyway again.
7. Screenshot the Privacy & Security page showing the Open Anyway line. Name it
   `A-02-open-anyway.png`.

On older macOS, right-click `Moss` in Applications, choose Open, then click Open in the dialog.

You should see: the Moss window opens. If it shows a message with `app_mac_translocated`, you opened
it from the disk image or a downloads folder. Quit it, make sure it is in Applications, and open
it again. Screenshot that message if you see it. Name it `A-03-translocated.png`.

### A4. First run, owner and Today

1. Choose This computer.
2. If macOS asks to let Moss use a Keychain item, screenshot the prompt (name it
   `A-04-keychain-prompt.png`), then click Allow. Note whether it asked for your password.
3. Create the owner account. Use any name and a password you can remember.
4. Write down the recovery words if the app shows them. You need them in step A9.
5. Sign in.
6. Open Today.
7. Screenshot Today. Name it `A-05-today.png`.

You should see: the app starts its own database with no terminal, and Today loads.

### A5. Disk encryption line

1. Open Setup in the app.
2. Find the disk encryption line. It says on, off or unknown.
3. Screenshot it. Name it `A-06-disk-encryption.png`.

You should see: a plain answer that matches System Settings, then Privacy & Security, then FileVault.
Note whether they agree.

### A6. Pgvector and clicks

1. Add one test item the app lets you save (a note, task or similar), and write down its name.
2. Click through every main screen once (the left menu).
3. Screenshot any screen that shows an error. Name it `A-07-error.png`.

You should see: no screen shows a database or "vector" error. This is the check that the
vector add-on loaded with the ad hoc signature.

### A7. Start at login

1. In the app settings, turn on Start Moss at login.
2. Quit Moss from its menu.
3. Log out of `Moss Test`, then log in again.
4. Wait up to a minute.

You should see: Moss opens by itself, or its server is running again. Screenshot the result.
Name it `A-08-start-at-login.png`. Also note whether Stop in the app keeps the server down until
you press Start.

### A8. Firewall prompt (Sharing)

1. In System Settings, then Network, then Firewall, note if the firewall is on or off.
2. In Moss, open Sharing and turn sharing on.

You should see, if the firewall is on: one macOS administrator password dialog, once. Screenshot it
(`A-09-firewall-prompt.png`). Approve it. Sharing shows as on.

3. From a second device on the same network (your phone browser works), open the address Moss shows.
   Note whether it loads.
4. Turn sharing off. Turn it on again and this time refuse the dialog (click Cancel). Screenshot
   the app (`A-10-firewall-refused.png`). Note that sharing stays off and the second device cannot
   load it.
5. With sharing off again, load the address on the second device. It should fail. In System Settings,
   Network, Firewall, Options, confirm no Moss entry is left in the list.
6. Turn sharing on, approve, then uninstall the instance from the app. Confirm the Moss entry is
   gone from the firewall list and any other entries are still there. Screenshot the list
   (`A-11b-firewall-list.png`).
7. If the firewall is off, confirm no dialog appears, and screenshot the app's message that records
   the disabled state (`A-11-firewall-off.png`).

### A9. Backup and restore

1. In the app, choose Back up now, with verify on.
2. Save the backup file to the Desktop of `Moss Test`. Write down its name.
3. Screenshot the finished backup. Name it `A-12-backup-done.png`.
4. Copy the backup file to `/Users/Shared`.
5. Log out of `Moss Test`. Log in to your own account, or create a second test account called
   `Moss Test 2` the same way as A1, and log in to it.
6. Install Moss the same way (A2 and A3).
7. On first run, choose Restore a backup (not This computer).
8. Pick the backup file from `/Users/Shared`.
9. Check the screen shows where the backup came from and where it will go.
10. Enter the recovery words from A4.
11. Screenshot the restore screen. Name it `A-13-restore.png`.
12. Sign in and find the item from A6. Screenshot it. Name it `A-14-planted-item.png`.
13. Repeat steps 7 to 10 with a wrong recovery word. Screenshot the message. Name it
    `A-15-wrong-words.png`.

You should see: the item comes back; a wrong word gives a plain message and leaves nothing
half-restored.

### A10. Update

The update check needs a version N+1 on the test update feed. The coordinator will tell you
whether a test feed is ready for this run. If it is not, write "update: not run, no feed" and skip.

1. Install the package, add a test item, and open the Updates screen.
2. Point the app at the test feed the coordinator gives you.
3. Apply the update that is built to fail.

You should see: the message "Update failed. Your previous version is running." and your test item
still there. Screenshot the message (`A-16-update-failed.png`) and the item
(`A-17-update-data-intact.png`).

### A11. Clean up Part A

1. Quit Moss, and turn off Start Moss at login in the app first.
2. Log in to your own account. In Users & Groups, delete `Moss Test` (and `Moss Test 2`),
   choosing Delete the home folder.
3. Copy screenshots to `moss-gate-shots` before deleting the account.

## Part B: the real run in a macOS virtual machine

### B1. Get a free VM app

Use **UTM** (free, open source, from `mac.getutm.app`, also in the Mac App Store as a paid
convenience copy). It runs macOS guests on Apple silicon using Apple's own virtualization
framework. Download the free version from the UTM site and drag it to Applications.

Apple limits you to two macOS guests per Mac, and the guest must be the same macOS version
as the host or older.

### B2. Make the VM

1. Open UTM and click Create a New Virtual Machine.
2. Choose Virtualize, then macOS.
3. Accept the offered macOS version (UTM downloads Apple's restore image).
4. Give it 4 CPU cores, 8 GB memory, and 64 GB disk.
5. Finish, then start the VM and click through Apple's setup.
6. Make one admin user, called `gate`, with a short password. Skip Apple ID sign-in, skip Siri
   and analytics. Do not sign in to iCloud.
7. Leave the firewall at its default (off). Note this in your notes. You will turn it on in B6.

### B3. Make the clean snapshot

1. In the VM, install nothing else. Do not copy Moss in yet.
2. Shut the VM down from the Apple menu.
3. In UTM, right-click the VM and choose Clone. Name the clone `Moss gate clean`.
4. Never start `Moss gate clean`. It is your reset point.

This is the way UTM keeps a clean copy for macOS guests. If your UTM version shows a Snapshots
control for this VM, you may use that instead, but cloning always works.

### B4. Reset before every run

1. Delete the working VM (right-click, Delete).
2. Right-click `Moss gate clean`, choose Clone, and name the clone `Moss gate run`.
3. Start `Moss gate run`.

Do this before each full pass. The VM now has no trace of any earlier Moss.

### B5. Get the package into the VM

1. Inside the VM, open Safari and download the `.dmg` from where the coordinator hosts it (a CI
   artifact needs a GitHub login, so ask for a direct link). Do not drag it in or use a shared
   folder, because those skip the internet-download mark that triggers the Gatekeeper warning.
2. Check the checksum matches Part A (step 4 of "Get the Mac package"):

```
shasum -a 256 ~/Downloads/Moss-7.0.0.dmg
```

3. Confirm the download carries the internet mark, and screenshot both outputs. Name it
   `B-00-package-checksum.png`.

```
xattr ~/Downloads/Moss-7.0.0.dmg
```

The output should list `com.apple.quarantine`. If it does not, the warning in A2 will not
appear, and the run does not count as a first-open check.

Downloading it inside the VM marks it as "from the internet", which is what
makes Gatekeeper show its warning. That is what the real run should see.

### B6. Run the checks

Repeat Part A steps A2 to A10 inside the VM, with these changes.

- Name screenshots `B-` instead of `A-` (for example `B-01-gatekeeper-warning.png`).
- In the VM, turn on the macOS firewall first (System Settings, Network, Firewall, On) so the
  firewall dialog in A8 appears. Do this for the on-case, and run A8 step 5 in a second pass with
  it off (clone from clean again).
- A7 (start at login) uses the VM's `gate` user, and a full VM restart instead of a log out. Do
  both: log out and in, then restart the VM and wait a minute after login.
- A9 (restore on a second fresh machine) needs a second clean VM. Make another clone from
  `Moss gate clean` (name it `Moss gate restore`), copy the backup into it, and run the restore
  there. Take the backup file out of the first VM by dragging it onto the host Desktop first.
- A8 step 3 (second device) can be your phone on the same wifi as the Mac. UTM's default network
  mode may hide the VM from other devices. In the VM's settings choose Bridged (Advanced) for the
  network before you start it, and set it back afterwards. If the phone still cannot reach the VM,
  say so in your notes.
- Do not run Part A and Part B on the same VM copy.

### B7. Clean up Part B

1. Take a Taildrop-ready copy of the screenshots (see below) before deleting anything.
2. Delete `Moss gate run` and `Moss gate restore`. Keep `Moss gate clean`.

## Send the results to the coordinator

1. Put every screenshot in `moss-gate-shots`. Add a plain text file called `notes.txt` with one
   line per check: pass, fail or not run, plus anything odd you saw.
2. Select the folder in Finder, right-click, choose Compress.
3. Right-click the zip, choose Share, then AirDrop or Taildrop, and send it to the build box.
   If Taildrop does not show the box, open the Tailscale menu on the Mac and check you are signed
   in to the same tailnet. If it still does not work, tell the coordinator and send it another way.
4. Tell the coordinator which part you ran (A, B or both), the macOS version, and the package
   checksum.

## Checks at a glance

| Check              | Part A step | What you should see                              | Screenshot                          |
| ------------------ | ----------- | ------------------------------------------------ | ----------------------------------- |
| First-open dialog  | A2          | Warning about unidentified developer             | `A-01-gatekeeper-warning` (or `B-`) |
| Override           | A3          | Open Anyway works, app opens                     | `02-open-anyway`                    |
| Keychain prompt    | A4          | One prompt, Allow works                          | `04-keychain-prompt`                |
| Today, clicks      | A4, A6      | Today loads, no screen errors                    | `05-today`, `07-error`              |
| Disk encryption    | A5          | On, off or unknown, matches FileVault            | `06-disk-encryption`                |
| pgvector load      | A6          | No database or vector errors                     | none if clean                       |
| Start at login     | A7          | Server back after login and restart              | `08-start-at-login`                 |
| Firewall prompt    | A8          | One admin dialog, approve and refuse both behave | `09` to `11`                        |
| Backup and restore | A9          | Item returns, wrong words refused                | `12` to `15`                        |
| Update             | A10         | Failed update keeps old version and data         | `16`, `17`                          |

## Not covered here

- Signed and notarized behavior (17a, 17b). The final gate repeats these steps with the signed package.
- A real second Mac. The phone or other computer in A8 stands in for it.
