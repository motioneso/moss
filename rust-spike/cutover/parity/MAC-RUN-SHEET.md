# Mac parity run (phase 8 part 6c): run sheet

One clean macOS virtual machine, one command, one file back. The times below are estimates. Nobody has run this on a Mac yet, so the first run may find a snag. If a step fails, stop, take a screenshot and send it. A failure is a result.

## What this checks

The same list of checks the Ubuntu and Fedora machines ran: sign-in, one read and one write per module, every background job kind, backup create and verify. The package is the unsigned Mac package, which counts for now (E4). The Mac-only dialogs (first-open warning, Keychain, firewall) were covered by the phase 7 sheet and are not repeated here.

Not driven on the VM, same as on Linux: chat with a real model, phone sharing, restore on a second machine, and the real Today screen in a browser. Those rows come back "incomplete" by design. The run is expected to report `incomplete`, never `fail`.

## What you need

- The VM setup from part B of the phase 7 sheet (UTM, a macOS VM with an admin user, and the clean copy `Moss gate clean`). Nothing new to set up.
- 8 GB of memory and 64 GB of disk for the VM, as before.
- Two files. The coordinator sends links when they say Ready.
  - `moss-parity-mac.zip` (the runner, about 1 MB).
  - `phase8-mac-parity-inputs.zip` (the Mac package and a small test helper, a few hundred MB).

## Steps

### 1. Fresh VM (2 minutes)

1. In UTM, delete any old `Moss gate run`.
2. Right-click `Moss gate clean`, choose Clone, name it `Moss gate run`.
3. Start `Moss gate run` and sign in.

### 2. Get the two files into the VM (5 to 15 minutes, depends on the download)

1. On your MacBook, download the two files from the links the coordinator sends. GitHub may ask you to sign in, and the package link expires after 7 days.
2. In UTM, open the VM settings, then Sharing, and pick a folder. Put the two files in that folder. Start the VM. The folder shows in Finder under Locations.
3. Copy both files into the VM's Downloads folder.
4. Double-click each `.zip` to unzip it. You should end up with two folders in Downloads, `moss-parity` and `phase8-mac-parity-inputs`.

If the shared folder does not appear, try Safari inside the VM with the same links, and tell the coordinator.

### 3. Open Terminal and check Python (1 minute, or 10 if it needs installing)

Open Terminal (Spotlight, type Terminal), then run:

```
python3 --version
```

If a box offers to install the command line developer tools, click Install and wait. It takes about 5 to 10 minutes. When it finishes, run the command again. It should print a version number.

### 4. Start the run (20 to 40 minutes, once)

Paste this one command and press Return:

```
python3 -I ~/Downloads/moss-parity/rust-spike/cutover/parity/guest_mac.py all --inputs ~/Downloads/phase8-mac-parity-inputs --out ~/results.json
```

What happens, with no clicks needed:

1. It installs Moss into Applications (about 1 minute).
2. It makes a test setup and starts its own database (about 3 to 5 minutes).
3. It runs every check (about 15 to 30 minutes). The terminal looks quiet for long stretches. That is normal.

A box may appear asking if Moss may use a Keychain item. It is unlikely, but if it does, click Always Allow. If it asks for a password, use the VM user's password. Take a screenshot of the box.

At the end the terminal prints a line like `{"pass": N, "fail": 0, "incomplete": M} incomplete`. Screenshot it.

### 5. Send back (2 minutes)

1. Send the file `results.json` from your home folder. In Terminal:

```
open ~
```

2. Send it with the screenshots to the coordinator (Taildrop or AirDrop to the MacBook, then onward as before).
3. Also run this and include the output:

```
sw_vers
```

### 6. Clean up (1 minute)

Shut the VM down from the Apple menu, then delete `Moss gate run` in UTM. Keep `Moss gate clean`.

## What the result means

| Result line                           | Meaning                                                                  |
| ------------------------------------- | ------------------------------------------------------------------------ |
| `fail` is 0, verdict `incomplete`     | The expected outcome. Every check that can run on a VM passed.           |
| `fail` above 0                        | A real difference on the Mac. Send the file. Do not rerun to get a pass. |
| The command stops early with an error | Setup broke. Send a screenshot of the last 20 lines.                     |
