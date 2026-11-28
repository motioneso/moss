# Server update staging and switch (JS-441)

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
The new version's `moss-db` migrates and checks the restored cluster, without an app or worker.

Both stopped instance folders keep their fences while the directories and version selector change.
The activation record is flushed before the new instance's fence is removed or its service action
starts. The existing login registration continues to resolve the stable launcher. The old program
and original cluster stay under `versions/` and `update-*/retained/`, stopped, for part 9.
Folder selection uses a fenced interval followed by durable activation; it is not a transactional
rename of two directories. On failure, keep all copies and the journal. Automatic rollback,
restart/power-loss recovery and journal replay belong to part 9; this command does not implement them.
The program-folder lock currently serializes updates across instances sharing that program root.

## Native proof

On disposable CI with explicit `RUSTUP_HOME`, isolated `CARGO_TARGET_DIR`, and the pinned bundle:

```sh
pnpm test:rust-phase7-update-switch --scratch "$RUNNER_TEMP/update-proof" --postgres "$RUNNER_TEMP/postgres relocated"
python rust-spike/update-switch/tools/negative_controls.py -- --scratch "$RUNNER_TEMP/update-negative" --postgres "$RUNNER_TEMP/postgres relocated"
```

The runner builds N and N+1 native packages from this source; N+1 adds a harmless schema migration.
It generates a throwaway feed signing key and local HTTPS certificate, installs N with planted data
and a real account, applies N+1, checks existing sessions and fresh sign-in, data and file hashes,
and retains the stopped originals. An already-running native writer finishes before capture;
its file survives the switch. The source-removal controls must fail the same runner:
a damaged artifact passes its hash gate without the digest check, a late write is accepted without
its fence, a pre-existing writer is not drained when either side of its shared guard is removed,
and a new consumer appears before activation is recorded.
Generated keys, credentials, recovery words and data are deleted, never uploaded as artifacts.
Do not run this full journey on the memory-limited build box.
