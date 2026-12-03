# Phase 7 part 18: Windows unsigned rehearsal

Task: JS-459. Gate: `phase7_kill_gate_windows (unsigned rehearsal)`.

**In progress. No Windows kill-gate pass is claimed.** This is the unsigned rehearsal, separate
from the signed Windows exit gate. SmartScreen warnings are expected and will be recorded.
The governing checklist is the Phase 7 plan, row 18 and its kill-gate section (D5 and D7).

## Package and machine provenance

- Unchanged `Moss-7.0.0-setup.exe` from JS-447 / PR #4539's final successful
  Windows package run, Actions run `47038709771`.
- Package source commit: `65918fea195449edbe3d4a11c2d7e39875573a33`, merged as `c738bfa93`.
- The package source tree omits bootstrap and module changes present at the task base. Its
  results describe the recorded package source commit, not the complete current main branch.
- Installer size: 46,008,418 bytes.
- Installer SHA-256: `7287cc9e348bb10f556f62bdd15889f0b235f0ebc06b9f050e8299fdb75754ad`.
- The PE certificate table is empty (host inspection); guest SmartScreen behavior is not yet observed.
- The previously advertised Windows VM was absent from the designated scratch storage and
  libvirt inventory at takeover. Two separate QEMU/KVM VMs are being provisioned: the first with 6 GiB RAM and
  four virtual CPUs, the second with 4 GiB RAM and two virtual CPUs. Each has UEFI, TPM 2.0
  and its own 90 GiB sparse disk. Both use independent Windows installations; neither has Moss installed.
- Media: Windows 11 Enterprise evaluation, x86-64, downloaded from Microsoft's
  [evaluation download page](https://www.microsoft.com/en-us/evalcenter/download-windows-11-enterprise).
  ISO size: 8,225,329,152 bytes.
- ISO SHA-256: `bc3f24086ebadc94489066b5ad78089e2cf5c3491e90e790bb81a2b199c10e38`.

Both provisioning checkpoints were successfully restored. The first VM completed Windows setup,
created a separate local test account verified to belong only to the standard Users group, and
signed into that account. After a graceful shutdown, its clean pre-Moss disk snapshot was saved
with matching UEFI and TPM state. The VM was reset to that snapshot for the first run. The second
independent installation is completing Windows account setup. Disposable test credentials stay in
private scratch storage; neither VM has Moss installed yet.

The prepared guest configuration uses a private emulated Ethernet hub with a shared outbound
network connection for the second-machine checks; guest connectivity remains to be verified.
Host staging commands are preparation; Moss's acceptance steps use the
guest's graphical console. Screenshots, recordings and the second-machine acceptance checks
remain pending.

## Results

| Check                                                                                | Result  |
| ------------------------------------------------------------------------------------ | ------- |
| Browser download, unsigned warning, per-user install                                 | Not run |
| This computer, owner, sign-in, Today                                                 | Not run |
| Setup disk-encryption state                                                          | Not run |
| Verified backup; first-run restore on a second fresh machine; planted item           | Not run |
| Deliberately failing N+1 migration; old version and data retained                    | Not run |
| Real sign-out/sign-in and reboot logon task; Stop until Start                        | Not run |
| Sharing elevation approved/refused; second-machine access; off and uninstall cleanup | Not run |

## Local package checks

Run in `~/Jarv1s` on the task branch, without a database or production service:

```sh
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s rust-spike/shell/windows-packages -p test_windows_packages.py -v
PYTHONDONTWRITEBYTECODE=1 python3 rust-spike/shell/windows-packages/negative-controls.py
```

Both commands exited **0**: 38 contract tests passed; all supplied guard-removal controls passed.
These Linux-hosted contract checks do not establish Windows install or desktop behavior.

## Not proven

Every GUI result above, clean-snapshot resets, second-machine restore and networking, and the
required screenshots and recording. No real signing, signed-release validation, or final
Windows exit-gate pass is claimed.
