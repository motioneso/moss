# F119: live server update to current main (fourth update, JS-687)

Counts, exit codes and pass/fail only. Same hand-run swap path as F105, F108 and F114.

## Update

| Item            | Result                                                                                                                                           |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Built from      | `c8ab3f474` (adds JS-685 batched approvals, JS-684 chat acts through the app, the "This computer" fix). Later main commits are design docs only. |
| Package SHA-256 | `1ce9ebba60d5...c5c0`                                                                                                                            |
| Install files   | 2,069 match the manifest, 0 mismatched, 0 unlisted, 0 missing                                                                                    |
| Server program  | same hash as built (`8d7fcd72...`)                                                                                                               |
| Down time       | about 3 s (13:28:13 to 13:28:16)                                                                                                                 |
| Program backup  | 2,235 of 2,235 entries, registered with `backup-made`                                                                                            |
| Build           | `-j 8`, under the shared build lock, shared target folder                                                                                        |

## Data checks

| Snapshot pair | Tables | Rows before / after   | Identical | Row count changed | Content changed, same count |
| ------------- | -----: | --------------------- | --------: | ----------------- | --------------------------- |
| Swap          |    376 | 4,668,004 / 4,668,004 |       374 | none              | 2 (job queue, schedules)    |

Both changes are live background work. Installed modules: 16 before and after, none changed.
Folder digests (vault 1,812, notes 5,440, modules 100 files) equal. The service restarted 0 times
and its log has 0 error lines since the swap.

## Live proof

- Port 1533 answers 303 within 2 s of the start.
- Claude sign-in held. The stored account configuration and configured models are digest-identical
  before and after, and the account folders were not touched (newest file dated before the swap).
  No chat was started and no credential value was read.
- The source pack is installed (10,592,333 bytes, listed in the manifest, hash matches).
- The desktop app's saved choice (`last`) names the live server, which answers.

## Not proven

- A chat turn after the swap (it needs the owner's sign-in; none was made).
- The new app opening the live server: the running app window holds its lock, so a second copy was
  not started. The running window still shows the old program until it is restarted.
- The batched approval card and chat-through-the-app in the live UI.
