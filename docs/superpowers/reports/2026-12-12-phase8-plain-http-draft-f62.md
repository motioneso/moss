# F62: plain-HTTP saved draft after the scheme change

JS-619, 2026-12-12. **Agent proof done; Ben loss/recovery decision.** The draft
does not appear in the new HTTPS composer. Its HTTP storage record was still
present after activation, read from the old page before navigating away.
This completes the browser proof requested by [F20](2026-12-12-phase8-part8-rehearsal-gaps-f20.md)
and the plain-HTTP row of [F43](2026-12-12-phase8-row7-ledger-f43.md), while leaving
the owner's decision open. No product behavior changes; row 7 stays **Partly**.

## Fresh browser crossing and controls

The task copied both permitted synthetic fixture disks and the guest key from the
F14 fixture, using `cp --reflink=auto --sparse=always`, and checked the copies
before booting. Only the copied server guest was booted. The old app and real
Chromium browser ran together there, with the prepared management MAC retained,
the guest clock reset and the restricted network probed before and after the run.
Two other guests were running at launch; available memory exceeded the required
floor. A 12 GiB host-memory guard accompanied the run; the final sample had
26 GiB available.

The run used preloaded published Docker images with `PHASE7_DOCKER_OFFLINE=1`,
the cached F14 exporter/importer and the cached F41 Rust server and compiled UI.
Hashes of the staged server, JavaScript, WebAssembly and exporter matched their
cached inputs. Nothing was compiled or downloaded. A fresh synthetic owner and
source stack were created; production, its containers/volumes and the live dev
database were not accessed.

One Chromium persistent context kept the **same profile, hostname, port and
imported account** throughout the completed crossing. The browser explicitly
navigated from HTTP to HTTPS after real export, import and activation. The
fixture's dual transport front forwarded to the old HTTP backend before the
move and the real HTTPS backend afterwards. It did not copy browser storage.
The fixture used a pinned certificate exception; this is neither a browser
redirect test nor certificate-trust distribution proof.

| Step                           | Observation and assertion                                                                                                                                                                                                      |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Save on old HTTP app           | Typed `F62 synthetic unsent HTTP draft` into the real composer. A direct `localStorage` read found that exact text in the owner-bound `moss.chatDrafts` record. Reloading HTTP and waiting for the saved text showed it again. |
| Do the move                    | Real exporter fenced the synthetic source. Import check, move and activation each passed; the imported owner signed in and enabled Sharing. Move driver exit: **0**.                                                           |
| Retained HTTP storage          | After activation, while the old document was still open, its storage read matched the pre-move record exactly. This happened before HTTPS navigation.                                                                          |
| New HTTPS app, before planting | Sign-in returned **200** and the Rust entry script was present. HTTPS `moss.chatDrafts` was absent and the visible composer was empty. Profile, hostname and port were unchanged.                                              |
| Positive detection control     | Planted the **exact HTTP record**, including its owner binding and draft slot, into HTTPS storage. Read-back matched; after reload, the Rust composer showed the exact draft text.                                             |
| Remove and restore             | Removing the HTTPS record and reloading made the composer empty. Restoring that record and reloading made the exact text appear again.                                                                                         |

The completed run's saved-record SHA-256 was
`c0e626610af9de43996864164aa65c33a45691542d66e893bae0161f9dcf6bad`.
This identifies the synthetic record without publishing its account identifier.
The initial HTTP read proves the draft was saved; planting the same record proves
that the new composer can display it. An empty HTTPS composer alone would not
have established either control.

Browser evidence is published in Herdr artifact **`rust-phase-8-follow-up-f-f2be`**,
titled **Rust phase 8 follow-up F62: plain-HTTP saved draft after the scheme change · Proof**:

- `http-saved.png`: cropped old composer showing the saved, reloaded HTTP draft.
- `https-missing.png`: cropped new composer, empty before any HTTPS planting.
- `https-planted.png`: cropped new composer showing the exact planted draft.
- Current observation JSON and real move/unit command output accompany the pictures.

These are actual browser captures clipped to the composer, with no address bar,
origin addresses, credentials or personal data. The task's `herdr-browser`
snapshots and storage evaluations independently observed all three states.

## What is lost, and what recovery would take

**The unfinished text is missing from the new HTTPS composer.** The move did not
erase the HTTP record in this test. Browser storage belongs to an origin, and
changing the scheme creates a different origin even with the same hostname and
port. The old web app and Rust composer both use `moss.chatDrafts`; both bind the
record to its owner. Compatible storage formats do not transfer a record between
origins. A server database/archive export does not collect each browser's local
drafts.

| Option for Ben                                     | What it requires and preserves                                                                                                                                                                                                                                                                                                                         |
| -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Accept the limitation with manual preservation     | Before changing the address, tell each affected user to copy unfinished text into a file or a saved note and verify it was saved. Repeat for each browser/profile and relevant draft. The user can paste it into the new composer afterwards. This avoids relying on the old origin remaining accessible.                                              |
| Require a one-time local draft export/import       | Build a separate pre-move export at the HTTP origin, then an explicit import at HTTPS. It must preserve owner and conversation bindings, avoid overwriting newer drafts and handle each browser/profile. This task's exact-record planting proves one record can render; it is not a recovery implementation or qualification.                         |
| Recover after the move, where HTTP storage remains | Use that same retained browser/profile to extract its old-origin storage through an appropriate browser recovery procedure. Simply opening HTTPS cannot read it. Availability depends on retained storage and access to that origin's data; cleared storage or a lost profile may leave no recoverable copy. No end-user procedure was qualified here. |

**Recommendation:** require an explicit pre-move warning and manual preservation
of unfinished text, unless Ben decides automatic continuity is required and
commissions the one-time export/import. Do not describe the move as carrying HTTP
drafts. No recovery was built, and no acceptance of this loss is inferred.

## Checks, limits and cleanup

- `pnpm test:rust-phase8-rehearsal-unit`: **78 tests pass**, exit **0**.
- Repository ESLint on the task-local browser driver: pass, exit **0**, using
  the existing tool from `~/Jarv1s`; no JavaScript or TypeScript is added to the repo.
- Both source-storage and HTTPS detection controls pass, including removal and restoration.

An initial crossing moved successfully but its driver tried to read the HTTP
storage through CDP after leaving that origin; Chromium refused because no HTTP
frame remained. It supplied no counted post-move outcome. A fresh source and
profile were then prepared in the same kept guest. During that preparation an
immediate reload assertion raced the old composer's thread loading; the corrected
driver waited for the exact saved text. The completed fresh crossing above used
the retained HTTP document for the post-activation storage read and finished all
controls. Earlier incomplete attempts are not combined into its result.

Not proven: automatic recovery; redirect behavior; certificate trust; final
installer qualification; real-user data; private drafts; attachments; multiple
draft slots, browsers or devices; unrelated Today widgets. The fixture displayed
unrelated Today retry states, which are outside this composer-only observation.

The owned guest was shut down, its copied disks and keys removed, and host port
reservations released. No host cargo target was created. Screenshots, driver and
receipts remain outside the repository in task scratch and the proof artifact.
The F43 row remains open for Ben's loss/recovery decision, so its counts do not
change: **176 tracked, 115 closed, 4 not needed, 57 open** overall;
**133 tracked, 104 closed, 4 not needed, 25 open** for row 7.
