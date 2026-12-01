# Server update staging, switch and rollback (JS-441, JS-442)

`moss-update apply PLAN_JSON` consumes an owner-installed plan with `programs`, `instance`,
`feed` (HTTPS), `keyId`, and `publicKey` (installed trust file). Optional `feedCa` names an
administrator-installed extra certificate root; it is never downloaded from the feed.
The local schema comes from the running database. The signed part-7 index selects the
OS, architecture and schema range; the downloaded tar must match its size and SHA-256.
Only regular files and directories are accepted. A signed `build.json` identifies the version,
OS and architecture. There are no screens or real signing keys in this part.

Apply journals each intent and completed boundary under a new `update-*` sibling of the instance.
It refuses another apply while the program lock is held.
Both selected and candidate servers must answer the internal `update-fence-protocol` capability
command. Earlier binaries without this protocol are refused before shutdown: a parent stop alone
cannot prove their detached installer children have drained. The persistent `update-fenced` marker
refuses server/worker starts and backup-protocol writers. Server and one-shot installer/lifecycle
children hold a shared consumer guard for their full lifetime. The updater drains it exclusively after stopping the server and before capture;
old runtime database logins are disabled and existing database sessions terminated. The backup
engine captures, restores and verifies the snapshot; the snapshot is pinned in its ledger.
`moss-update check PLAN_JSON` reads the same plan, fetches and verifies the signed index, and prints
`{"version":...}` for the release it would install. It downloads no package and changes nothing;
the app's update screens use it to offer a release before anyone agrees to install.

The new version's `moss-db` migrates and checks the restored cluster, without an app or worker.

Both stopped instance folders keep their fences while the directories and version selector change.
The activation record is flushed before the new instance's fence is removed or its service action
starts. The existing login registration continues to resolve the stable launcher. The old program
and original cluster stay under `versions/` and `update-*/retained/`, stopped.
Folder selection uses a fenced interval followed by durable activation; it is not a transactional
rename of two directories. Before activation, apply failures replay the same journal to restore
the original folders, program selector and fenced login roles, then restart the originally running
servers. Stopped servers stay stopped. Failure reports `app_update_failed_rolled_back`; preflight
verification refusal reports `app_update_verify_failed` without stopping the original server.

A durable `update-pending.json` in the program root identifies the journal and updater executable.
The stable launcher runs `moss-update recover PROGRAMS` before resolving folders on server/app
startup. If an apply still holds the update lock, recovery defers to its persistent fences.
Replay tolerates a torn final append and interrupted recovery renames. It drains real consumer
locks rather than trusting a stale running record, and stops orphaned restore-drill databases
before moving folders. The updater executable named by the pointer must remain installed until
recovery completes; do not remove an updater while its transaction is pending.

The durable `activated` record is irreversible: even without a recorded first write, recovery
only resumes the selected new generation. It never restores the old snapshot automatically.
If the selected generation, journal, database or consumer startup cannot be recovered, return
`app_update_recovery_needed` and retain the journal, old program, original and staged clusters
for an owner decision. There are no update screens in this part.
Ben's ruling (2026-11-28): a shared program update prepares **every** local server using it.
Installed first-run setup registers its canonical folder in the program inventory and records its
generation. Apply freezes registration and checks the signed build against every member's schema
before fencing the whole cohort. Each server gets a pinned snapshot, verified restore, staged
migration and check before any member is selected. Running servers resume only after the common
activation record; stopped servers keep their stopped marker. Direct app startup and launcher
startup refuse a missing or mismatched generation before database migration. Older programs without
the cohort protocol are refused. Deleted inventory folders are ignored; unregistered existing data
is never silently adopted. The program-folder lock serializes updates sharing that root.

## Native proof

On disposable CI with explicit `RUSTUP_HOME`, isolated `CARGO_TARGET_DIR`, and the pinned bundle:

```sh
pnpm test:rust-phase7-update-switch --scratch "$RUNNER_TEMP/update-proof" --postgres "$RUNNER_TEMP/postgres relocated"
python rust-spike/update-switch/tools/negative_controls.py -- --scratch "$RUNNER_TEMP/update-negative" --postgres "$RUNNER_TEMP/postgres relocated"
```

The runner builds N and N+1 native packages from this source; N+1 adds a harmless schema migration.
It generates a throwaway feed signing key and local HTTPS certificate, installs N with planted data
and a real account, applies N+1, checks existing sessions and fresh sign-in, data and file hashes,
and retains the stopped originals. A second running server and a stopped server each have their own
account and planted data; both must be staged and checked before the shared selector changes. An already-running native writer finishes before capture;
its file survives the switch. The source-removal controls must fail the same runner:
a damaged artifact passes its hash gate without the digest check, a late write is accepted without
its fence, a pre-existing writer is not drained when either side of its shared guard is removed,
a different generation is accepted without its startup guard, another server stays unfenced when
the cohort is dropped, and a new consumer appears before activation is recorded.
Generated keys, credentials, recovery words and data are deleted, never uploaded as artifacts.
Do not run this full journey on the memory-limited build box.

## Rollback and power-loss proof

On the same disposable native CI and pinned bundle, after the part-8 build:

```sh
pnpm test:rust-phase7-update-rollback --no-build --scratch "$RUNNER_TEMP/rollback-proof"
python rust-spike/update-switch/tools/rollback_negative_controls.py -- --scratch "$RUNNER_TEMP/rollback-negative"
```

The runner reuses the part-8 signed N/N+1 packages and local HTTPS feed, then signs a deliberately
failing migration. It discovers every apply journal boundary from a successful update, externally
kills the updater at each one, and restarts through the real stable launcher. It also kills replay
at its own recovery boundaries and tests an incomplete activation append. A partial shared-program
switch restores every member, preserving both running sessions and an owner-stopped server. The healthy fixture
must become runnable with planted data and sign-in intact; a recovery stop does not pass these
pre-activation cases.

After activation, a real acknowledged HTTP sign-out and a native file/database write must survive
a killed updater, server, service and database supervisor. A native fixture worker sends a real
HTTP action to a local receiver; after a kill at that action, startup must keep N+1 and the old
queued snapshot must never resend it. The fixture worker commits its claim before HTTP; this
qualifies the update branch decision, not general exactly-once delivery for arbitrary connectors.
Controls remove the activation rollback prohibition and launcher replay separately. The accepted
write and missing-folder kill case must fail at their named assertions. Generated test data and
keys are deleted by the runner, never uploaded.
