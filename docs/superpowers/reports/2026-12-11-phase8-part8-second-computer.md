# Phase 8 part 8 — second computer rehearsal

**Kill gate 3 passed on December 12.** The installed Linux desktop app connected to the moved server on both synthetic data and a fresh copy of real data. The second computer matched the certificate, signed in and opened Today on both.

## Synthetic move

Two Linux guests each had a restricted network interface and one end of a private socket link. The server guest exported, fenced and imported a generated Docker instance. The second guest ran the packaged desktop app.

| Check             | Observation                                                                                                                                                                                                                                                        |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Wrong address     | **Another computer** displayed “Moss isn't answering at this address.”                                                                                                                                                                                             |
| Correct address   | The app displayed the full certificate code retrieved from the moved server’s Sharing screen. The driver compared it before selecting **It matches**.                                                                                                              |
| Sign-in and Today | The generated owner signed in and opened Today. The app exposed the “Your day & preparation” link.                                                                                                                                                                 |
| Chat with a tool  | A turn sent through the desktop app reached the local model with the saved model and task tool. The receipt recorded the tool call, the tasks endpoint returned the created task, and the thread contained the assistant reply.                                    |
| Notes             | A nonempty Notes search sent through the app’s chat returned a tool error before the embedding endpoint was configured. The same search succeeded after pointing embeddings at the local fixture. The stand-in agent reported the gateway result back to the chat. |
| Outbound seal     | Three external TCP checks and one DNS lookup succeeded on each guest during provisioning. All eight failed after sealing, after sign-in, and again after Notes and chat.                                                                                           |

## Separate finding — Notes settings opened Connectors

From **Modules → Notes → Notes settings**, the desktop app showed **Connectors settings**, with mail and calendar connections. The Notes folder picker was absent. Both modules declared the same settings path, and the shell selected the first match. JS-573 fixed the button by giving Notes its own settings route. The fix merged on local main in `960666e17`. [PR 4663](https://github.com/motioneso/moss/pull/4663).

## Host checks

The guest chat fixture originally assumed a fixed PostgreSQL socket directory. A long destination path made the database select a shorter socket. Its rehearsal helper now reads the running database’s port and socket directory from its PID file. The regression failed against the previous helper and passed with the fix.

Eleven repository rehearsal tests, three scratch guest-driver tests and four scratch copy and desktop-driver tests passed. The recipe in Herdr artifact `rust-phase-8-follow-up-f-b545` includes the synthetic screenshots and check output.

## Fresh copy

The approved run used an independent copy of the hash-checked reference disk. The disposable source included a generated test owner and the private network origin before export. The import used the exported archive and reconciled it before activation. The second guest used a fresh desktop profile and signed in with the test owner.

| Check                                                                      | Result                           |
| -------------------------------------------------------------------------- | -------------------------------- |
| Export fenced the old services, import reconciled and activation completed | Pass                             |
| Both guests before connection                                              | 0 of 8 outbound probes succeeded |
| Wrong address rejected, correct certificate matched                        | Pass                             |
| Signed-in Today, Notes search through chat                                 | Pass                             |
| Chat tool, created task and assistant reply                                | Pass                             |
| Both guests after Notes and chat                                           | 0 of 8 outbound probes succeeded |
| Guests running after shutdown                                              | 0                                |
| Fresh server disk, client overlay and saved memory removed                 | Pass                             |
| Reference SHA-256, size, inode and modification time unchanged             | Pass                             |

## Not proven

- This rehearsal exercised Notes through chat search. It predates the JS-573 fix to the settings button.
- The rehearsal covered Today, Notes search and tool-backed chat. Other modules and other production cutover gates require their own evidence.
