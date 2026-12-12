# Phase 8 part 8: authenticated installed return and client crossing (F35)

Task JS-592, following [F30](2026-12-12-phase8-part8-client-crossing-f30.md).

## Cause recorded before changing the driver

F35 copied F30's stopped pair into its own private scratch without modifying
F30. With coordinator clearance and the required memory floor, it booted the
same synthetic Linux server and client disks, reset both clocks, verified
sealed networking, and reclaimed the installed front port before resuming
only the already activated destination. A 12 GB memory guard remained active.
The installed browser profile, origin and draft record were retained.

The cause is the rehearsal driver's **reload of `/sign-in` after API sign-in**.
It does not enter the authenticated application. The kept-pair experiment
recorded these observations before any repository driver edit:

- API sign-in returns 200. The original profile has the secure session cookie
  scoped to `/`, and browser-side `/api/me` returns 200.
- Reloading `/sign-in` leaves `Sign in · Moss`, no `/moss-start.js`, and a
  successful authenticated read. The same result occurs with the service
  worker bypassed. The document response comes from the network.
- The worker is activated; its served source hash matches the Rust replacement
  `fa83068dfe8f3e6598aa765c4dd9bfa3da58bfee4d368a1848a7ba47061f8081`.
- Navigating that very same standalone window to `/` loads `/moss-start.js`,
  `/app.js` and `/app_bg.wasm`, each HTTP 200 from the network. The app reaches
  `/today`, exposes the real chat button and still returns `/api/me` 200.
  The profile marker matches and the saved draft record remains present.
- Submitting the real sign-in form in that profile also reaches `/today` with
  Rust DOM and authenticated reads. A normal member sign-in succeeds here.

This rules out the proposed cookie/profile-context, cached sign-in-shell and
missing app-script explanations for the reproduced stop. In current source,
`rust-spike/network/src/web.rs` serves `/sign-in` as a public static document;
`assets/access.js` navigates successful form sign-in to `/today`. Calling its
API directly omits that form navigation. No product defect was demonstrated
by this symptom, so there is no product or app-map change.

Evidence from this work is in F35 scratch: `f35-kept-auth.json`,
`f35-kept-sign-in.png`, `f35-kept-root.png`, and `f35-kept-pair.log`.
A separate host routing fixture using the repository's real sign-in HTML and
`access.js` reproduced sign 200/read 200/no app script after reload, and app
DOM after root navigation. That fixture verifies the driver assumption; it
is not a real Rust server or a crossing proof.

## Remaining work in this task

Driver correction, host regression, one clean crossing with its controls,
checks and final proof are still pending. No new client crossing is claimed
by the kept-pair diagnosis above.
