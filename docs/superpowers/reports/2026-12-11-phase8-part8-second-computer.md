# Phase 8 part 8 — second computer rehearsal

**The second computer signed in and opened Today on the moved synthetic server. Kill gate 3 remains open.** The installed Linux desktop app ran in a separate guest and used its own **Another computer** screen. The run used generated fixtures throughout.

| Check | Observation |
| --- | --- |
| Wrong address | The client displayed “Moss isn't answering at this address.” |
| Correct address | The app displayed the fingerprint reported by the moved server’s Sharing screen. The driver compared the full code and accepted it. |
| Sign-in and Today | The generated owner signed in. The app exposed the “Your day & preparation” link on Today. |
| Outbound seal | With normal networking during provisioning, three external TCP probes and a DNS lookup succeeded in each guest. After sealing, all four failed in each guest. All eight failed again after the private connection. |

The server guest ran the synthetic Docker export, fence and import. The desktop guest and server each had a restricted network interface and one end of a dedicated loopback socket pair. Neither guest needed an external network to complete sign-in.

The guest chat fixture hit a PostgreSQL socket lookup error on the long destination path. The rehearsal helper now reads the running database’s port and socket directory from its PID file. The regression failed with the previous helper and passed with the fix. All eleven rehearsal host tests and three scratch driver checks passed.

Herdr proof artifact `rust-phase-8-follow-up-f-b545` contains the guest screenshots, probes and host results. The session driver and saved synthetic guests are in task scratch.

## Not proven

- The driver looked for a Notes navigation link. Notes exposes its folder read under Settings → Connections. This run captured no Notes read.
- The local model fixture started. The client did not complete a chat tool approval or produce a verified receipt.
- Memory repeatedly dropped below the 12 GiB floor. Both guests were saved and stopped. Resume the synthetic check at Notes, then verify the chat receipt.
- Part 8 calls for the second computer to reach the moved copy. Closing kill gate 3 requires repeating the completed synthetic procedure on a coordinator-approved fresh copy of real data. No real data was copied in this run.
