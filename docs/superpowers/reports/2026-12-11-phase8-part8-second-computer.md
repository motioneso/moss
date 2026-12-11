# Phase 8 part 8 — second computer rehearsal

**Kill gate 3 remains open.** The two-guest run awaits VM slots.

Ten host rehearsal tests passed, including four domain configuration tests. Those four check the default restricted NIC, the optional loopback socket link, distinct guest MAC addresses with mirrored endpoints, and a display backed by a libvirt-managed Unix socket. The shared build produced a readable Debian desktop package. The synthetic export and import helpers built successfully.

On an isolated host display, the packaged app opened **Another computer**, accepted a closed loopback address, and showed “Moss isn't answering at this address.” The host run checked the exact message in the app's accessibility tree and captured the screen. The client guest must repeat this control alongside a successful connection.

The screenshot and test output are in Herdr proof artifact `rust-phase-8-follow-up-f-b545`. Three additional host driver tests passed. They validate the provisioning and sealed guest definitions against the installed libvirt schema and check that a third foreign guest blocks launch.

## Not proven

| Required observation | Result |
| --- | --- |
| Outbound probes fail from both running guests | Pending |
| Desktop connect fails with a wrong server address | Pending |
| Desktop connects to the moved synthetic server and the certificate code matches | Pending |
| Sign in, open Today and Notes, and complete chat with a local tool receipt | Pending |
| Repeat on a fresh copy with coordinator approval and remove it afterward | Pending |

Part 8 places the second VM check on the moved copy. A synthetic pass establishes that the rehearsal works. Closing kill gate 3 also requires evidence from a fresh real-data copy. No real data was copied in this run.
