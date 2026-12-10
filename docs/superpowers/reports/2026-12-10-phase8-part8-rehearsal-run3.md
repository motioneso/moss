# Phase 8 part 8: rehearsal on the copy, run 3

Task JS-550. Build under test: `ad0ba8c22`. **Incomplete: the build passed; timed stages have not started.**

| Check                                                  | Run 3                                                                                  |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| Build and stage first-party packages and cutover tools | Pass, 20 packages                                                                      |
| Rehearsal copy unit checks                             | Pass, 6 tests                                                                          |
| Fresh copy and timed rehearsal stages                  | Not run; waiting for zero competing cargo jobs and VMs, with at least 12 GiB available |
| Modules, Finance and chat-to-tool journey              | Not run                                                                                |
| Cleanup and reference preservation                     | Not yet checked                                                                        |

## Timings

No timed stage has started. The build and quiet-box wait are preparation, not downtime.

## Not done / not proven

- Fresh-copy, export, import, activation, module navigation and reads, Finance, local-fixture chat, controls, reboot and both rollback paths.
- Browser proof, cleanup and final reference comparison.
- A successful move or production downtime estimate.
