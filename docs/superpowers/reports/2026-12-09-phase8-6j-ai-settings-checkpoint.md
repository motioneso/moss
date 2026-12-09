# Phase 8 part 6j: AI settings and agent sign-in

JS-526 remains in progress until the fresh-VM screen journey and final independent review finish. The earlier partial checkpoint has been extended with agent sign-in and live chat configuration. This report distinguishes source tracing, local tests and installed proof.

## Built behavior

- First-run step 2 and Settings / AI share the subscription connection, API-key form, model selector and real chat check. Continue requires a successful chat reply; Skip proceeds to sharing. The empty chat drawer links to AI setup.
- Subscription agents come from server-owned metadata. The native Claude adapter supports integrity-pinned installation, an allowlisted authorization link, code submission, polling, cancellation and retry. A completed sign-in seals its token in the owner's provider row. Discovered models start disabled. A fresh connection tries the lowest inferred model tier, using the legacy discovery tier hints; an unsuccessful live check leaves the owner able to choose explicitly.
- Compatible API endpoints discover their own model IDs. Refresh asks the saved endpoints again. Saving an owned default checks chat and summarization through the actual HTTP transport before enabling those capabilities. The default feeds module AI routing and the chat runner. Compatible-key chat installs the pinned native OpenCode program when it is missing.
- Owner-authorized handlers open `DataContext` with the authenticated `AccessContext`; existing RLS remains active. Administrative provider/model configuration and member personal overrides remain separate. Personal overrides retain the existing instance switch and per-model permission; administrator restrictions take priority.
- The runner's per-account configuration contains program/model metadata. The server opens the selected provider under the requesting account and sends the credential through the authenticated local runner socket. The runner supplies it to the selected agent through its environment. A configuration failure refuses the chat turn.
- Core app-map declarations and owning manifests describe the new routes and setup states. Native DTOs remain smaller than the legacy TypeScript schemas.

## Old-app code followed

The implementation follows `packages/settings/src/onboarding-routes.ts` and `packages/module-registry/src/onboarding-login.ts` for administrator-authorized login actions; `packages/cli-runner/src/login-adapters.ts` for the Claude `setup-token` flow and approved authentication hosts; and `packages/cli-runner/src/catalog.ts` plus its committed lockfiles for native installation. OpenCode's native package version and integrity come from the existing runner dependency and repository lockfile.

`packages/ai/src/routes.ts` and `repository.ts` establish authenticated provider creation, owner assignment, encryption before insertion and public provider DTOs. `packages/ai/src/model-discovery.ts` supplies the published-name tier hints. `packages/cli-runner/src/acp-launch-credential.ts` supplies the environment-based credential handoff precedent. The brief's explicit encrypted provider/agent-secret requirement takes precedence over the design draft's older agent-home custody wording.

## Credential receivers read

The native receivers read for this change are `rust-spike/shell/app/src/ai_settings.rs`, `agent_signin.rs`, `agent_catalog.rs`, `runner_config.rs`, `runner_credential.rs` and `module_ai.rs`. Discovery sends a sensitive Authorization header, follows no redirects, bounds its model response and discards remote error bodies. Provider DTOs are built from public columns. Provider names, addresses and model IDs that echo the submitted API key are rejected.

The stored envelope was traced through `rust-spike/safety-core/src/secret.rs` into `rust-spike/portability/src/secrets.rs`: AES-256-GCM, a fresh 12-byte IV, authentication tag and ciphertext. The same focused test fails with sealing removed and passes after restoration.

The runner receiving path was read in `rust-spike/agents/src/bin/moss-runner.rs`, `runner.rs`, `credential.rs`, `driver.rs`, `transport.rs`, `claude.rs`, `acp.rs` and `terminal.rs`. Configure is accepted after the authenticated socket handshake. Credentials are omitted from `accounts.json` and launch-debug formatting. Exact credential echoes are removed from parsed agent output, including tool arguments and object keys, and from captured stderr; raw turn errors are replaced by generic guidance. Removing this production redaction makes the actual subprocess-boundary test fail, then the restored test passes.

The module receiving path was read in `rust-spike/platform/adapters/src/lib.rs`, including the reqwest request builder and sensitive-header behavior in the checked reqwest dependency. A generated reply containing the provider key is refused before delivery to a module. Removing that guard makes the same adapter test fail; restoration passes. The rehearsal receiver `rust-spike/cutover/parity/standin_agent.py` reads the environment key and inline configuration and sends a request to the local model fixture; it writes no login credential file. The fixture records model/tool names and request digests, not authorization headers or prompt text.

These are claims about the code read and tested here. External vendor CLI internals and their optional logging/caching behavior have not been independently audited.

## Local checks from this work

- Agent subprocess credential-echo test passes; removing redaction fails on `credential escaped the protocol boundary`; restoration passes.
- AI settings: 2 tests pass; removing AES sealing fails on `plaintext storage refused`; restoration passes.
- HTTP adapters: 7 tests pass; removing output protection fails on `provider credential escaped into a module result`; restoration passes. Subscription Authorization sensitivity and omission from the request body are checked.
- Runner configuration: 5 tests pass. Model-selection regression: 1 passes, covering disabled overrides, disallowed models, stale choices, JSON routing and administrator pins. Authentication URL allowlist: 1 passes.
- Parity harness: 105 tests pass. Model fixtures: 10 tests pass. App-map integrity: 22 tests pass.
- Native server and UI checks pass. The final WebAssembly build and installed journey are still running.
- Changed JavaScript/TypeScript lint and Prettier checks pass. Design-token and UI-class audits pass; the Impeccable source detector reports no findings. Rendered desktop/phone audits remain pending.
- The isolated `verify:foundation` run stopped on four existing explicit-`any` errors in unchanged `chat-activity-live.ts` and `chat-archive-live.ts`. No live development database was used. The earlier repository typecheck passed; the unchanged job-disposition inventory exceeds the repository file-size limit.

## Reviews

Round 1 identified administrator-visible CLI fallback and personal-choice routing regressions; both were corrected. Its minor findings were also addressed. Round 2 identified a personal-override gate bypass and stale-selection behavior; both were corrected and locally tested. The coordinator authorized a third round, reserved for the final implementation after installed proof. It has not run yet.

## Not proven yet

- Fresh unsigned Linux package installation and real desktop/phone screen proof.
- Same-account chat failure before sign-in and success afterward.
- The screen-selected model reaching both a module AI job and a chat turn at the local fixture, including chat-tools task read-back.
- A second authenticated account failing to read the first account's provider secret.
- Rendered design-system and Impeccable audit results.
- Final independent review, the full foundation gate, Windows/macOS behavior and live vendor authentication.
- Other subscription adapters, full provider editing/removal, exact provider-reported price ordering, and legacy API schema parity.
