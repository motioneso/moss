# Phase 8 part 6j: partial AI settings checkpoint

JS-526 is **not feature complete**. This checkpoint uses the brief's explicit one-session partial-delivery allowance. It does not pass plan row 6j or the live-path gate. Keep the pull request in draft until the remaining work and real proof are complete.

## Implemented slice

- Native `/settings/ai` has an administrator's compatible-endpoint form and an account model selector. Provider model IDs come from the entered endpoint's model-list response, rather than a built-in model list. The screen explicitly says subscription sign-in and API-key chat are unavailable.
- The native handlers open `DataContext` with the authenticated account's `AccessContext`. Reads retain the existing RLS visibility of administrator provider metadata. Provider creation retains the old app's administrator permission and writes the provider plus discovered models in one transaction. Discovered models start disabled; an administrator explicitly enables a chosen model for chat. With no credential-storage key provisioned, the screen shows that connections are unavailable instead of an endless read error. These statements describe code paths, not a proven two-account RLS journey.
- The existing personal `chat.modelOverride` preference feeds the native router's personal override path, with the existing `ai.chat_model_override.enabled` setting and per-model `allow_user_override` flag. Existing administrator model/provider restrictions take priority. Other capabilities keep their existing routing ladder. A discovered model becomes chat-eligible only after its administrator chooses Save as chat model; no other capabilities are inferred.
- The existing CLI runner configuration reader follows the selected model, preserves the existing fallback to RLS-visible administrator CLI providers with a separate sign-in home for each account, and avoids falling back to a CLI provider when an API model was explicitly selected. Saving requests a configuration sync. API endpoints still do not provide drawer chat.
- Core app-map declarations and the expected Rust route list describe this limited behavior.

## Old-app references

Where the agreed P1 design is silent, `packages/ai/src/routes.ts:202` supplies the authenticated provider-create flow, administrator check and encryption-before-insert behavior. `packages/ai/src/repository.ts:500` supplies owner assignment, assistant-provider defaults and encrypted credential storage. `packages/ai/src/routes.ts:1289` supplies the public provider DTO precedent. `packages/ai/src/manifest.ts` already declares the provider, models and chat-model-override route paths; this checkpoint's smaller native DTOs are not a claim of legacy schema compatibility.

## Credential code read

The new native receiver is `rust-spike/shell/app/src/ai_settings.rs`: the submitted key is used for model discovery in a sensitive Authorization header, then passed to `SecretCipher::seal` before insertion into `encrypted_credential`. Discovery follows no redirects and discards remote error bodies. The response is constructed from public columns. Model-list IDs containing the submitted key are rejected.

The encryption recipient was read through `rust-spike/safety-core/src/secret.rs` (`seal`/`open`) into `rust-spike/portability/src/secrets.rs:224` (`JsonSecretCipher::encrypt_json`): `Aes256Gcm`, a fresh 12-byte IV, authentication tag and ciphertext envelope. The focused test verifies absence of plaintext in that envelope and successful reopening. Removing sealing made the same test fail; restoring sealing made it pass.

The downstream module path was read in `rust-spike/shell/app/src/module_ai.rs` and `rust-spike/platform/adapters/src/lib.rs`: the stored key is opened for an HTTP adapter's request header. The checked reqwest 0.12.28 request builder preserves the header's sensitive flag. This is source tracing, not an end-to-end leak audit.

The runner path was read in `rust-spike/shell/app/src/runner_config.rs`, `rust-spike/agents/src/bin/moss-runner.rs` (`parse_accounts`/`refresh`) and `rust-spike/agents/src/runner.rs` (`launch_spec`). The generated account entry contains the agent kind, executable, sign-in-home path and model. No API credential field is written by that configuration path. Agent sign-in and encryption of agent-managed credentials are not implemented or claimed by this checkpoint.

## Checks from this work

- Native server and UI (including a separate WebAssembly target check): `cargo +1.95.0 check --offline --locked --manifest-path rust-spike/shell/Cargo.toml -p moss-server -p moss-shell-ui -j 4` passed, with existing warnings.
- Native AI settings tests: 2 passed. With sealing removed, the credential test failed with `plaintext storage refused` (exit 101); after restoration, both tests passed again.
- Existing runner configuration tests: 5 passed. The router regression test checks override-off, a disallowed model, a stale disabled selection, JSON routing and administrator restrictions.
- App-map integrity: 22 passed.
- Changed TypeScript lint and Prettier checks passed. Design-token and UI-class audits passed. The Impeccable detector returned no findings on the new source/CSS; this does not establish rendered visual quality or accessibility.
- Repository-wide `pnpm typecheck` passed. Repository-wide lint fails on four existing explicit `any` uses in the unchanged chat activity/archive live-proof scripts.
- Repository-wide file-size check fails on the unchanged `rust-spike/cutover/parity/phase8-job-dispositions.json` (1,234 lines). The files added by this checkpoint are below the limit.

## Review fixes

Round 1 found two major regressions: loss of the existing administrator-visible CLI fallback and treating a personal chat choice as an all-capability administrator pin. Both were corrected. The three minor findings were also addressed: truthful missing-key state, disabled-by-default discovery with explicit activation, and one Settings navigation section with unrelated formatting changes removed. Round 2 found a further major override-gate bypass and a minor stale-selection fallback defect. The subsequent fix loads the existing administrator switch and model flag, uses `chat_override`, rejects disallowed saves, and ignores stale personal selections in runner configuration. This final fix is locally checked but **not independently reviewed**: the two-round limit is exhausted. Do not mark this final commit ready without a further authorized review.

## Not done / not proven

- Subscription agent discovery, install, sign-in dialog, stop/retry/logout and agent-secret AES-256-GCM custody.
- First-chat setup prompt, Check chat, readiness states and API-key drawer chat.
- Full provider editing/removal, fresh model refresh and actual capability verification. Enabling a discovered model relies on administrator confirmation that it supports chat.
- A native administrator control for the personal-model override switch. Existing imported settings control it.
- Automatic provisioning of the AI credential-storage key on a fresh install. Without it, adding a provider is unavailable; existing settings can still be read.
- Native API contract/manifest parity with the existing TypeScript schemas.
- Actual database writes, runtime RLS isolation, another account's denied read, restart persistence and concurrent saves.
- Chosen-model receipt at a real model fixture for both a module AI job and a chat turn; before-sign-in failure and after-sign-in success.
- Fresh VM installation, `chat-tools` parity row, desktop/phone browser runs, screenshots and rendered design/Impeccable audits.
- Full foundation gate and cross-platform behavior. No VM, dev server, production instance or live development database was used for this checkpoint.
