# Phase 8: Codex sign-in, replace and account switch (JS-529)

Builds the old app's Codex connect flow in the Rust app. Follows the deferred list in
`2026-12-09-phase8-6j-ai-settings-checkpoint.md`. The ruling of 2026-12-09 stands: a shared sign-in
is copied into each member's agent home and members can read it. The server-owned canonical copy
and verified refresh promotion from 6j are unchanged.

## Old behaviour and where it lands

| Old step                                                                                                         | Old code                                                                  | Rust                                                                             |
| ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Run `codex login --device-auth`, poll mode                                                                       | `packages/cli-runner/src/login-adapters.ts` (codex adapter)               | `agent_catalog.rs` Codex agent (`mode: poll`); `agent_signin.rs` `begin`         |
| Only `auth.openai.com` paths `/codex/device`, `/authorize`, `/oauth` and a code shaped `XXXX-XXXXX` are surfaced | `login-adapters.ts`                                                       | `agent_catalog::authorization_url` (per-agent paths), `codex_login::device_code` |
| A still-working login settles ready without opening a flow                                                       | `login-service.ts` `start()`                                              | `agent_signin::short_circuit`                                                    |
| A finished login is re-checked before it is ready                                                                | `login-service.ts` `deriveStatus`                                         | `agent_signin::advance_device`                                                   |
| Ready login replaces the shared one, whatever account                                                            | `main.ts` `onLoginReady`, `codex-shared-login.ts:312` `promoteCodexLogin` | `codex_shared::promote` under the `SYNC` lock                                    |
| Vendor check: models request with bearer and account id; 401 refused; `visibility == "list"` slugs               | `provider-probe.ts`, `model-list-adapters.ts`                             | `codex_login::check`                                                             |
| Provider row `openai-compatible`, `cli`, `codex-acp`                                                             | `settings-ai-provider-catalog.ts:54`                                      | `agent_signin::persist`                                                          |
| Pinned `@openai/codex` 0.157.1 and `check_for_update_on_startup = false`                                         | `recipes/openai-compatible/npm-shrinkwrap.json`, `catalog.ts:122-155`     | `agent_catalog::recipe`, `begin` writes the config                               |

## Deliberate differences

- The old app promoted whatever file the login wrote. Here the login runs in a private per-flow
  folder with its own `CODEX_HOME`. The shared login is replaced only after a real vendor check of
  the new file passes, under the same lock as refresh promotion. A failed, refused, cancelled or
  expired sign-in deletes the folder and leaves the previous login untouched.
- Rust has no recorded-refusal memory. The short circuit makes a fresh real request instead. An
  unreachable vendor opens the flow rather than claiming Connected.
- An owner's existing home login becomes the shared one only through 6j's signature-verified,
  one-time adoption (`codex_shared::sync`), not by blind promotion.
- Replace is reachable only when the fresh check fails, as in the old app. "Sign in again" begins
  a login, which short-circuits when the login still works.
- Codex rows hold a sealed empty key. Connected means the canonical login is usable. Model choice
  skips the HTTP probe for Codex and keeps the chat capability only. Refresh models skips Codex
  rows, so Codex models update on sign-in.

## Secrets

A sign-in's output is read into a bounded buffer and only the allowlisted link and the exact code
shape are ever copied into a response. The login file is read by the server, checked, written to
the canonical path, and never serialised. Evidence in this change:

- `agent_catalog` test `a_codex_sign_in_surfaces_only_its_link_and_code_never_a_token` fails when
  the host allowlist is removed (observed).
- `codex_shared` tests cover replace, a bad file leaving the old login, and the flow folder.
- `codex_login` tests run the vendor check against a local fake for 200, 401, 503, bad JSON and a
  dead port.

## Fresh-VM proof

`rust-spike/cutover/parity/phase8_codex_signin_linux.py` installs a live-proof package on a fresh
Ubuntu VM, makes an owner and a non-admin member, and drives the real screen in a browser inside the
guest. A stand-in vendor (`codex_vendor.py`) signs login tokens with its own key and refuses retired
accounts. A stand-in `codex` program (`codex_standin.py`) runs the device sign-in and chat and prints
the access token on purpose, so a leak would show. 26 of 26 steps passed on the final run:

- A denied and a cancelled first sign-in leave nothing shared and no sign-in folder.
- Device sign-in as account A connects; owner chat and member chat both answer as account A.
- Sign in again with a working login makes no new device sign-in and leaves the file unchanged.
- With the vendor check unreachable, a denied and a cancelled sign-in leave the shared file byte
  for byte; chat still works on account A.
- After the vendor retires account A, owner chat fails; signing in as account B replaces the file;
  the next owner and member turns answer as account B with no vendor refusal.
- No minted token was found in the server folder (runner, logs, database; 3063 files) or the vendor
  stand-in's log, other than the owner-only login files. A token planted in a log file is reported
  by the same scan. The system journal, the rest of the home folder, and chat responses fetched
  outside the owner's page (owner and member chat calls) were not scanned.

## Not done

- An approved sign-in whose login then fails the vendor check was proven by host tests only
  (`codex_shared`, `agent_signin`), not in the VM. The VM covers denied and cancelled sign-ins.
- The steps that check the retired account's chat and the cancel folder are indirect: the vendor log
  shows the 401 and the single approval, but the steps themselves accept any non-success text.

- The real vendor: the real Codex program, sign-in page output, token refresh and model list.
  The stand-ins use the shapes the old adapter and Part 6j expect.
- Windows, macOS and phone views.
- One browser response body was lost to navigation; the file scan covers server-side places.
