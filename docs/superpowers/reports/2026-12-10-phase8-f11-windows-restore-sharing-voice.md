# Phase 8 F11: Windows restore, phone sharing and the voice row (JS-563)

## Verdict

Partial. Phone sharing passes with a control that fails the sharing row only. Restore on a second machine passes, but its wrong-words control fails by a screen timeout, which does not by itself show the refusal was the cause. The voice row passes on Windows, but its control passed too, so no failing control exists for it. The review (round 1) required all three points to be stated this way.

## Build and machines

| Item     | Value                                                                                                                                                                                                  |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Build    | The MSVC installer from the F7 report (Moss-7.0.0-setup.exe, sha256 5749aad54617a206fb3f59c1e24e5a9846b06f764d5201edddc6676085412aa3), not re-downloaded                                               |
| Machines | Two Windows 11 guests (4 GB each) on throwaway overlays of the F7 clean snapshot, joined by a private link-local network                                                                               |
| Account  | Standard user. The permission prompt (UAC) asks for an admin password, answered from the host by typing the test password from a file                                                                  |
| Defender | One exclusion, for the agent folder only, on each overlay. Moss was never excluded and no Defender alert on Moss was seen. The detection history was not read and the exclusion could not be read back |

## Results

| Row                                       | Result                                                       | Evidence                                                                                                                                                                                                             |
| ----------------------------------------- | ------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| restore-second-vm                         | pass                                                         | Backup on machine A, archive copied to machine B, restored through the real restore screen, the original account signs in and its name shows, damaged archive and wrong recovery words both refused on screen        |
| phone-sharing                             | pass                                                         | Owner turns sharing on (UAC answered), machine B opens the server over the private link and signs in with the owner account (a read of the signed-in session), the owner turns sharing off, and machine B is refused |
| restore control (wrong recovery words)    | restore-second-vm fails, phone-sharing passes (weak control) | the restore screen times out waiting for the finished page. An earlier unrelated run ended with the same timeout, so the sharper evidence is the wrong-words step inside the positive pass, which the screen refuses |
| sharing control (sharing never turned on) | phone-sharing fails, restore-second-vm passes                | machine B cannot reach the server                                                                                                                                                                                    |
| chat.voice-request                        | pass                                                         | Full 15-row model pass on machine A: 14 pass, 1 incomplete (commitments-extraction, a known stub)                                                                                                                    |
| voice control (drawer reset removed)      | did not fail                                                 | The row also passed with the reset removed                                                                                                                                                                           |

## Findings

- Right after owner setup the first backups failed with Windows lock error 33 until the module host was up (four failures over about 100 seconds, then success). The holder of the lock is not identified. The driver now retries for up to three minutes, which hides it. A user who backs up straight after setup could hit the same error, so this is a product follow-up.
- The restore screen on a guest without hardware acceleration needed more than 120 seconds for its final steps. The guest copy of the restore script now waits up to 600 seconds. The shipped script is unchanged.
- The UAC dialog moves with its content, so the helper finds the Yes button from the dialog header. The guest screen also blanks after idle and has to be woken first.
- The exec output went through a command line limited to about 128 KB, which silently dropped large archive chunks. Output is now read from a file.
- Driver failures inside the guest used to be hidden by the PowerShell pipe. The host now checks an exit marker.

## Not proven

- That the restore control fails for the right reason. It fails by timing out on the finished page, and its run also drops the damaged-archive step. The positive pass does show the screen refusing wrong words, but that is not a control.
- That the sharing control fails because sharing is off. A dead private link would give the same refusal, and the control does not check the link separately.
- A failing control for the voice row. The skip switch is now logged in the run output, so a rerun can show it reached the guest.
- The archive copy is checked by size only, not by hash.
- The cause of the earlier voice failure. It passed with and without the drawer reset, so either the earlier failure was something else (instance state on that run) or the control switch did not reach the guest process. Neither is shown.
- Restore across two different installer versions, and restore of a large archive. The archive was small (about 1.3 MB).
- Sharing from a real phone. Machine B is a second Windows machine on a private link.
- The firewall rule was checked through the server's own answer and the second machine's access, not by reading the rule list.

## Not done

- Controls were run once each. The box was needed for another run after these results, so the fixes from review round 1 (secrets wording, missing result counted as incomplete, skip switch logged, tests moved above the main line) are covered by host tests only and were not re-run on Windows.
- The lock error 33 follow-up is not filed or fixed.

Nothing in the app changed. The new code is test harness only.

## Files

Guest drivers and the host orchestrator are in the parity folder (`guest_windows_restore.py`, `phase8_restore_share_windows.py`) with host tests. The voice control is `--skip-show-main` on the Windows parity script.

## Rerunning

The guests run under libvirt (raw qemu is not permitted for the build user), with a UDP link on loopback between them, no TPM, 4 GB each and a flat copy of the F7 clean snapshot as the overlay base. The helper that answers the permission prompt from the host lives outside the repo, because it depends on screen positions and a local password file. It must wake the guest screen first, because the guest screen blanks after idle.

The recovery words and the owner password are throwaway values for one disposable instance. They reach machine B as a command argument through the local exec program, so they appear in that program's process list on this host. They are never written to the results.
