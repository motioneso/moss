# Phase 8 part 6j: AI settings and agent sign-in

AI setup, agent sign-in and live runner configuration are implemented. The fresh Ubuntu VM journey below uses the real screens and model fixture. Final independent review is recorded on the reviewed commit in Herdr; acceptance remains with the person.

## Built behavior

- First-run step 2 and Settings / AI share the subscription connection, API-key form, model selector and real chat check. Continue requires a successful chat reply, checked from the persisted failure flag rather than message wording; Skip proceeds to sharing. The empty chat drawer links to AI setup.
- Subscription agents come from server-owned metadata. The native Claude adapter supports integrity-pinned installation, an allowlisted authorization link, code submission, polling, cancellation and retry. A completed sign-in seals its token in the owner's provider row. Discovered models start disabled. A fresh connection tries the lowest inferred model tier, using the legacy discovery tier hints; an unsuccessful live check leaves the owner able to choose explicitly.
- Compatible API endpoints discover their own model IDs. Refresh asks the saved endpoints again. Saving an owned default checks chat and summarization through the actual HTTP transport before enabling those capabilities. The default feeds module AI routing and the chat runner. Compatible-key chat installs the pinned native OpenCode program when it is missing.
- Owner-authorized handlers open `DataContext` with the authenticated `AccessContext`; existing RLS remains active. Administrative provider/model configuration and member personal overrides remain separate. Personal overrides retain the existing instance switch and per-model permission; administrator restrictions take priority.
- The runner's per-account configuration contains program/model metadata. The server opens the selected provider under the requesting account and sends its credential through the authenticated local runner socket only when that account owns the provider. Shared administrator-visible metadata grants no runner credential. The runner supplies it to the selected agent through its environment. A configuration failure refuses the chat turn.
- Core app-map declarations and owning manifests describe the new routes and setup states. Native DTOs remain smaller than the legacy TypeScript schemas.

## Old-app code followed

The implementation follows `packages/settings/src/onboarding-routes.ts` and `packages/module-registry/src/onboarding-login.ts` for administrator-authorized login actions; `packages/cli-runner/src/login-adapters.ts` for the Claude `setup-token` flow and approved authentication hosts; and `packages/cli-runner/src/catalog.ts` plus its committed lockfiles for native installation. OpenCode's native package version and integrity come from the existing runner dependency and repository lockfile.

`packages/ai/src/routes.ts` and `repository.ts` establish authenticated provider creation, owner assignment, encryption before insertion and public provider DTOs. `packages/ai/src/model-discovery.ts` supplies the published-name tier hints. `packages/cli-runner/src/acp-launch-credential.ts` supplies the environment-based credential handoff precedent. The brief's explicit encrypted provider/agent-secret requirement takes precedence over the design draft's older agent-home custody wording.

## Credential receivers read

The native receivers read for this change are `rust-spike/shell/app/src/ai_settings.rs`, `agent_signin.rs`, `agent_catalog.rs`, `runner_config.rs`, `runner_credential.rs` and `module_ai.rs`. Discovery sends a sensitive Authorization header, follows no redirects, bounds its model response and discards remote error bodies. Provider DTOs are built from public columns. Provider names, addresses and model IDs that echo the submitted API key are rejected.

The stored envelope was traced through `rust-spike/safety-core/src/secret.rs` into `rust-spike/portability/src/secrets.rs`: AES-256-GCM, a fresh 12-byte IV, authentication tag and ciphertext. The same focused test fails with sealing removed and passes after restoration.

The credential entry points read are the sealed provider receiver and authenticated configure operation (`runner_credential.rs`, `agents/src/bin/moss-runner.rs`), its per-account in-memory storage and launch (`agents/src/runner.rs`), and both environment adapters (`agents/src/credential.rs`): subscription tokens become `CLAUDE_CODE_OAUTH_TOKEN`; compatible keys become `MOSS_AI_KEY`, referenced by inline OpenCode configuration. Legacy imported CLI rows with no sealed envelope receive no socket credential and use only that same account's sign-in home (`runner_config.rs`, `runner.rs`, `driver.rs`). Transport and terminal launch clear inherited environments before applying the explicit launch variables.

The runner receiving path was read in `rust-spike/agents/src/bin/moss-runner.rs`, `runner.rs`, `credential.rs`, `driver.rs`, `transport.rs`, `claude.rs`, `acp.rs` and `terminal.rs`. Configure is accepted after the authenticated socket handshake. Credentials are omitted from `accounts.json` and launch-debug formatting. Exact credential echoes are removed from parsed agent output, including arguments carried in those output messages and object keys, and from captured stderr; raw turn errors are replaced by generic guidance. Removing this production redaction makes the actual subprocess-boundary test fail, then the restored test passes.

The module receiving path was read in `rust-spike/platform/adapters/src/lib.rs`, including the reqwest request builder and sensitive-header behavior in the checked reqwest dependency. A generated reply containing the provider key is refused before delivery to a module. Removing that guard makes the same adapter test fail; restoration passes. The rehearsal receiver `rust-spike/cutover/parity/standin_agent.py` reads the environment key and inline configuration and sends a request to the local model fixture; it writes no login credential file. Its Gateway subprocess explicitly inherits its agent environment, including the synthetic model key; `agents/src/bin/moss-tool-gateway.rs` reads only its socket and lease-file variables and forwards tool calls to `agents/src/gateway.rs`. That direct gateway path is separate from parsed-output redaction, and arbitrary transformed secret exfiltration by an external agent is not claimed prevented. Ownership refusal protects other accounts from being given the provider key in the first place. The fixture records model/tool names and request digests, not authorization headers or prompt text.

These are claims about the code read and tested here. External vendor CLI internals and their optional logging/caching behavior have not been independently audited.

## Local checks from this work

- Agent subprocess credential-echo test passes; removing redaction fails on `credential escaped the protocol boundary`; restoration passes.
- AI settings: 2 tests pass; removing AES sealing fails on `plaintext storage refused`; restoration passes.
- HTTP adapters: 7 tests pass; removing output protection fails on `provider credential escaped into a module result`; restoration passes. Subscription Authorization sensitivity and omission from the request body are checked.
- Runner configuration: 5 tests pass. Model-selection regression: 1 passes, covering disabled overrides, disallowed models, stale choices, JSON routing and administrator pins. Authentication URL allowlist: 1 passes.
- Parity harness: 105 tests pass. Model fixtures: 10 tests pass. App-map integrity: 22 tests pass.
- Native server and UI checks, WebAssembly builds and the unsigned Debian package build pass. The final heading correction also builds as WebAssembly.
- Changed JavaScript/TypeScript lint and Prettier checks pass. Design-token and UI-class audits pass; the Impeccable source detector reports no findings. Rendered results are below.
- The isolated `verify:foundation` run stopped on four existing explicit-`any` errors in unchanged `chat-activity-live.ts` and `chat-archive-live.ts`. No live development database was used. The earlier repository typecheck passed; the unchanged job-disposition inventory exceeds the repository file-size limit.

## Reviews

Round 1 identified administrator-visible CLI fallback and personal-choice routing regressions; both were corrected. Its minor findings were also addressed. Round 2 identified a personal-override gate bypass and stale-selection behavior; both were corrected and locally tested. Round 3 identified cross-owner runner credential delivery and a chat check that treated the interrupted-reply note as success. Both were corrected: runner selection requires ownership, the credential receiver independently checks ownership, and stored chat failure state reaches the check. Removing either receiver ownership or failed-reply protection makes its regression fail; restoring each passes. The credential test covers both subscription and compatible-key envelopes and the imported-home fallback. The coordinator authorized round 4 for the corrected final commit.

Round 3's minor member-control guidance, unconditional chat-ready label and member-triggered agent download were corrected. Claude live sign-in remains explicitly unproven; the offline fixture uses OpenCode. The real check intentionally leaves its hello turn in the drawer, matching the agreed real-chat check rather than an endpoint ping. Claude authentication literals belong to the native protocol adapter path; they do not choose a provider/model for a feature. These two minor findings remain below the must-fix bar. The full foundation gate cannot reach unit/integration stages until its unchanged lint failures are resolved; focused checks are listed separately.

## Installed proof

The disposable Ubuntu 24.04 VM started without Moss programs or data. Its copy-on-write base remained unchanged. This branch built its own unsigned debug Debian package with all 20 normal first-party module packages and the supplied prebuilt PostgreSQL/updater. No provider or model table was seeded by a test.

The first unoptimized debug server spent several minutes validating modules. The same server source was rebuilt with optimized `cranelift-codegen` and `regalloc2` dependencies, retaining validation, and installed from its rebuilt package. The guest binary digest matched the packaged server. The last screen-only correction was rebuilt into the package and its packaged web assets copied into the guest's existing same-version program folder; the normal bootstrap deliberately does not replace an already selected version. Accounts and choices were retained throughout this test-VM refresh.

- The owner was created through the setup page. Before sign-in, a message sent through the real chat drawer finished with the interrupted-reply message and no model fixture call. The AI DTO reported `chatReady: false` and no providers/models.
- The owner clicked Install and Sign in on the fixture agent row. The real dialog displayed the allowlisted authorization link, accepted a generated code, polled completion and showed Connected. The fixture agent replaces external vendor authentication in this offline rehearsal; the dialog and server path are real.
- The owner selected the discovered model and clicked Save as chat model, then Send a test message. The same account received `fixture reply from fixture-model`; the screen showed Chat works and enabled Continue. The fixture recorded that model through the runner.
- The owner added a compatible endpoint through Name, Address and API key. The generated key was never printed; the input cleared. Its discovered model was selected and saved through the screen. Both resulting provider rows belonged to the owner and held AES-256-GCM envelopes with 12-byte IVs and 16-byte tags. The runner file contained only `kind`, `model`, `person_home`, `program` and `sign_in_home` metadata fields.
- Meetings was installed through the product's review/approve operation API. Posting a synthetic transcript through its real public API queued `meetings:meetings.stop-summary`; the job completed on its first attempt. The model fixture recorded the selected model, and the real outputs route returned the stored summary artifact with Fixture overview and cited evidence.
- A real chat-drawer turn requested `tasks_create` with a unique title. The fixture received the selected model with that tool offered and returned the tool call. The actual Tasks route contained the new title and the thread contained the answer. The existing `chat_row.judge` returned pass; its provider-seeding runner was never used. Task creation completed under the existing tool policy without a pending approval card.
- A second non-admin identity was created by the test fixture, copying a password hash inside SQL without reading it. That account signed in through the page. Its provider/model responses contained neither credential fields nor the owner's generated API key. Login begin and model refresh returned 403; setting the owner's default returned 422. Public provider names remained visible under existing RLS policy; provider-row invisibility is not claimed.

Full desktop and phone captures, sanitized command output, fixture receipts, package digest and the before/after pair are published in the task's single Proof artifact. No screenshot contains a submitted key or code.

## Installed regression checks after review 3

The corrected package was rebuilt from commit `8b9a34475` and installed on the same task-owned Ubuntu overlay through system libvirt. The selected program version was refreshed from that package; existing screen-created provider/model rows were retained. Its running server digest matches the new packaged binary.

The fixture member signed in through the real page. Both `isInstanceAdmin` and `isBootstrapOwner` are false. A message sent through the real phone drawer ended with `failed: true`. Provider responses contained only public fields, `chatReady` was false, the runner configuration had no member entry, and the model fixture recorded zero requests across both member attempts. This extends the earlier response-only isolation proof to the actual member chat path.

With the model fixture stopped, the owner clicked Send a test message on the real setup page. The stored reply reported `failed: true`; the screen showed “The test message got no reply. Try again.” and Continue stayed disabled. Restoring the fixture and repeating the same check returned the fixture reply in 0.6 seconds, set `failed: false`, showed Chat works and enabled Continue. Both states are recorded in the proof artifact. The test identities' passwords were reset privately by a fixture solely to repeat page sign-in; no provider/model row was seeded.

## Rendered design-system and Impeccable audit

The agreed two-column desktop layout becomes one column at 390 pixels. The subscription row, API form, model chooser, chat check and setup actions remain in their intended groups. Shared Masthead/brief title styles corrected a missing display-font finding; Archivo loaded after the correction. Phone inputs, selects and buttons measured 44 pixels high, no horizontal overflow occurred, and no checked text was below 11 pixels. The sign-in dialog fit the phone viewport, isolated the background and closed with Escape.

The AI surface and sign-in dialog have zero axe violations at the tested desktop/phone sizes; the phone dark theme also has zero. Axe leaves paper-texture contrast for manual review. Computed text against its nearest opaque ground measured at least 4.66:1 in light mode and 6.33:1 in dark mode; the texture itself was not pixel-measured. Reduced motion was enabled. Source token/class audits and the Impeccable detector pass.

Impeccable audit: accessibility 3/4, performance 3/4, responsive 4/4, theming 4/4, implementation integrity 4/4 (18/20). The whole-page desktop scan also finds the unchanged shared sidebar's muted labels at 4.45:1. That existing frame contrast issue is outside this lane and remains recorded; no whole-page WCAG conformance claim is made. Cold debug bundle startup and texture contrast prevent an unqualified performance/accessibility score.

## Not proven

- Live vendor authentication, including the Claude-specific runtime sign-in path, external vendor CLI internals and optional logging/caching behavior; the VM used the repository's stand-in agent and local model fixture.
- Other subscription adapters, full provider editing/removal, exact provider-reported price ordering, full legacy API schema parity, and Windows/macOS behavior.
- Full foundation gate: four existing explicit-`any` errors remain in unchanged chat proof scripts. The unchanged job-disposition inventory also exceeds the repository file-size limit.
- Whole-page accessibility conformance: existing sidebar contrast and pixel-measured paper-texture contrast remain outside the proven AI controls.
