# Docker-host move exporter (phase 7, part 16a)

`moss-docker-export` runs on Linux with the operator's Docker authority. It is a host move,
not an account export. It has no screen. Import, reconciliation, destination checks and activation
belong to parts 16b/16c; this command never starts the destination or restarts the source.

From `~/Jarv1s`, build with the declared Rust toolchain:

```bash
CARGO_BUILD_JOBS=1 CARGO_PROFILE_DEV_DEBUG=0 cargo +1.95.0 build --locked \
  --manifest-path rust-spike/Cargo.toml -p moss-backup --bin moss-docker-export
```

Supply a JSON plan with the source identities (these are placeholders):

```json
{
  "project": "source-compose-project",
  "postgres": "source-postgres-container",
  "database": "jarv1s",
  "writers": ["source-app-container", "source-worker-container"],
  "externalSupervisorsDisabled": true,
  "credentialsNotCarried": [],
  "mounts": [
    {
      "container": "source-app-container",
      "target": "/data/vaults",
      "archive": "vault",
      "disposition": "transferred"
    },
    {
      "container": "source-worker-container",
      "target": "/data/vaults",
      "disposition": "reconstructed",
      "reason": "The same source volume is captured from the app container"
    }
  ]
}
```

List every producer in `writers`, including combined supervisor containers, sidecars and agents.
Every container must belong to that Compose project. An unlisted running or restartable project
container blocks capture. Do not list the database twice. Every non-database mount needs exactly
one disposition:

- `transferred`: capture regular file bytes under a distinct `archive` root.
- `preserved-inactive`: capture bytes with a `reason`, for example module packages or CLI sessions
  needing qualification or sign-in. Import must not trust copied executable caches.
- `reconstructed`: record a `reason` without copying the mount, for example disposable sockets,
  model caches, or a second reference to an already captured volume. The operator is responsible
  for that classification; the exporter does not infer which mounts are expendable.

List any credential that cannot be carried in `credentialsNotCarried`, each with `kind` and `reason`.
Use an empty list only when the operator reports no such exceptions. Provider acceptance and
OS-bound session portability remain unqualified even when all original bytes were captured.

The database's `/var/lib/postgresql/data` mount travels as a custom dump; extra database mounts are
refused. Independent Notes roots and secret-file mounts must appear in the plan. Links and special
files block capture rather than silently disappear. Private paths, hashes, sizes, UID/GID/modes and
external-root mappings are inside the encrypted manifest. Import must map ownership and collisions.

Before confirming `externalSupervisorsDisabled`, disable host systemd/cron/Compose watchers and
external vault writers. Docker restart policies cannot prevent an outside service or operator from
explicitly starting a container. The flag records operator confirmation. Activation does not rely
on it: `docker::check_fence` also checks live state on the source host. It refuses a new container
in the source Compose project, a container mounting a source volume or bind-mounted folder, a
host process with a file open under a bind-mounted root, and an enabled systemd unit or cron
entry that names the project, its containers or its roots. The receipt's `guard` record holds the
projects, roots and terms it checks. Host processes owned by other users may be unreadable and
are reported as not covered. `moss-docker-export check-one-writer <receipt>` prints the report.
Writable-layer state outside mounted roots is not captured: first move any persistent unmounted
files into explicitly inventoried mounts.

Choose a new archive path in an existing private directory and run from a terminal:

```bash
moss-docker-export --config move-plan.json --output move.mossbak
```

Before it changes anything, the exporter reads every captured mount with `docker cp` (this works
on running containers) and refuses unmovable file names (path tricks, non-UTF-8 names, links,
special files, duplicates), listing each by name. The old app is still running when this happens.
It then prints that the old app and database are about to stop, with the exact `start-old-app` command for the receipt. A receipt still in `fencing` (stopped part way) is refused by `start-old-app`; start those containers by hand.

The exporter reserves the archive and a synced owner-only `move.fence.json` receipt before changing
the source. It sets all selected restart policies to `no`, verifies them, and stops and verifies
every writer. It disconnects the database's networks, refuses remaining client sessions, then runs
that container's `pg_dumpall --roles-only` and `pg_dump --format=custom` via `docker exec`, a local
PostgreSQL socket and read-only transactions. Owners and ACLs remain in the dump. After dumping,
the database is stopped too. Failure leaves the fence in place and removes the incomplete archive;
it never automatically brings the source back online. The receipt retains IDs, prior policies and
network names for deliberate recovery. The exporter does not delete source volumes or images.

A fresh recovery key is shown once on the controlling terminal after the archive is synced. Keep
it privately, separately from the archive. Words never enter JSON output or the receipt. Automation
may use `--recovery-fd FD` with an inherited private pipe above fd 2; regular files and stdout/stderr
are refused. No phrase is supplied in arguments or environment variables.

The archive uses part 4's unchanged `MOSSBAK1` reader/writer. The fresh recovery key wraps a fresh
master key, which wraps the data key and the complete container environment bundle. That bundle
preserves both current/retired keyrings and their JSON ordering, OAuth/signing/session configuration
and database credentials. Nested family-key stores remain in the full dump. Role password verifiers
are also inside the encrypted payload. Password expansion happens inside the PostgreSQL container;
Docker and PostgreSQL diagnostics are withheld. Dump/mount bytes stream into archive entries,
without staging a plaintext copy on the host. Memory zeroization and protection from Docker
administrators are not claimed.

The encrypted `moss-docker-move` version 1 manifest records image versions and immutable image IDs,
core schema version, complete core/module migration ledgers, module install states, account count, tables/extensions,
dump/roles/file hashes and sizes, ownership intent, mount dispositions and source fence/inventory.
It also records credential portability caveats: originals are retained, but CLI, OAuth and OS-bound
sessions remain inactive until the importer qualifies them. Provider acceptance is not tested.

The `R` entry contains SQL roles, unlike native backups' roles JSON; `D` is a custom dump and `F`
entries are mapped mount files. Part 16b must dispatch on the authenticated manifest kind/version;
the native-instance restore drill is not a Docker move importer. Before activation, compare the
archive's authenticated source fence inventory against the live source using:

```bash
moss-docker-export check-fence move.fence.json
```

Never trust a sidecar receipt without comparing it to the authenticated archive inventory.

## Inventory (phase 8, part 1)

```bash
moss-docker-export inventory --config plan.json
```

Read-only by construction. The command can run only Docker `inspect`, `ps`, and two fixed `exec`
shapes (a REPEATABLE READ READ ONLY snapshot through `psql`, and a `find -printf` size tally). Any
other Docker verb is refused in code, and nothing is stopped, started, written or fenced.

Plan keys: `project`, `database`, `postgres`, `writers`, `mounts` (same shape as the export plan),
plus optional `hostUnitDirs`, `hostCronPaths`, `procRoot`, and operator rules `moduleDispositions`,
`tableDispositions`, `roleDispositions`, `queueDispositions`. Each rule is
`{key, disposition, reason}` and the reason is required.

Output (JSON on stdout): containers, mounts, captured roots (file counts and bytes only), database
counts per table, migration ledgers, modules, roles, pg-boss job kinds with job counts per state,
schedules, host units and cron entries that start the project, host processes holding files open
under bind-mounted roots, and `parityChecklist`, the source for the phase 8 parity checklist.
Account counts appear; emails, names, file names, item text and secrets never do.

Every table, module, role, job kind, mount and container gets a disposition (transferred, preserved
inactive, reconstructed, or a plan rule). Anything left over is listed under `unclassified`, and the
command prints `inventory_unclassified` and exits 2. The classification data lives in
`data/phase8-classification.json`; a unit test fails when a module manifest job kind or module is
missing from it.

What it does not cover: host places the account cannot read are listed under `host.notCovered`;
classification of job kinds comes from manifests and code reading, not from running each kind.

Proof, with negative controls that break the inventory and require the proof to fail:

```bash
RUSTUP_HOME="$HOME/.rustup" pnpm test:rust-phase8-inventory
python3 rust-spike/backup/tools/phase8_inventory_negative_controls.py
```

## Rollback before any Rust write (phase 8, part 3b)

```bash
moss-docker-export retire-instance --instance <rust-instance-folder> --install <install-folder>
moss-docker-export release-fence <receipt>.fence.json --instance <rust-instance-folder>
```

`retire-instance` needs an `active` import. It removes the Rust service, takes its exclusive locks,
starts the Rust database alone and compares every imported table with the digests taken at the end
of the import. Any difference refuses with `rollback_rust_wrote` and names up to six tables. Otherwise
it writes `instance-retired` in the instance folder. From then on the launcher, the server and the
one-writer checks refuse to start with `app_import_rolled_back`.

`start-old-app RECEIPT --nothing-imported` starts the old app again after an export that never
led to an import (names refused on the import screen, or an abandoned export whose receipt reached `fenced`). It needs the
flag as the owner's confirmation that no Moss took the data. It starts the database alone, compares
it with the receipt's `originalDigest` when the export got far enough to record one, then restores
restart policies and networks and starts the app and worker. Activating the move marks the receipt (`dataTaken`) when it sits beside the archive, and `start-old-app` then refuses with `start_data_taken`; use `release-fence` after that Moss is retired. A move that was only checked or staged, or that was cancelled, leaves the receipt unmarked, so `start-old-app` still works. If the receipt is on another computer the mark cannot be written, so never run it after Activate.

`release-fence` refuses unless the instance is retired. It starts the old database alone and compares
row digests and vault file digests with the `originalDigest` in the receipt sidecar. A difference
refuses with `release_data_changed` and the old side stays stopped. Only then does it restore restart
policies, reconnect networks (aliases come from `networkAliases`) and start the old app and worker.

Not covered: restarting the old app after Rust took writes (part 4b) and converting Rust writes back (part 4c).

Proof, in a task-owned VM, with one cut protection per control:

```bash
python3 rust-spike/backup/tools/phase8_rollback_before_writes.py --vm <vm-folder>
```

## Rollback after Rust took writes (phase 8, part 4a)

```bash
moss-docker-export freeze-instance --instance <rust-instance-folder> --install <install-folder>
moss-docker-export verify-branch --instance <rust-instance-folder> --install <install-folder>
```

The import stores one hash per imported row in `moss_rollback.baseline_rows` inside the Rust database.
`freeze-instance` removes the service, takes the exclusive locks, lists every record added, changed or
removed since the import (per module and table, by record ID), and refuses with `rollback_no_writes`
when there are none (use `retire-instance`) or `rollback_list_mismatch` when the list disagrees with
the import's table digests. It then takes a backup, restores it into a scratch cluster, checks that the
copy shows the same list (`rollback_branch_differs` otherwise), pins the backup, sets the database
read-only and writes `rollback-branch.json` and an `instance-retired` marker with `writes: true`.
Side-effect receipts live in the pinned backup's database. Printed output holds counts only. The record
IDs stay in `rollback-branch.json` and appear in the import report under `rollbackBranch`, which the
launcher's import screen renders.

`verify-branch` restores the pinned backup on its own and checks it shows the recorded list. After a
freeze every start path refuses, and a direct write to the database is refused as read-only.
`release-fence` refuses with `release_rust_wrote` for such an instance.

Proof, in a task-owned VM, with one cut protection per control:

```bash
python3 rust-spike/backup/tools/phase8_rollback_after_writes.py --vm <vm-folder>
```

## Rollback reconciliation (part 4b)

After a rollback with Rust writes, the old app never starts on the original data. `reconcile-prepare`
leaves every old container stopped, clones the database and vault volumes into a recovery copy
(`moss-recovery-<id>-db|app|worker`, own network, restart policy `no`) and checks the copy's row and
mount digests against the original. It prints counts only (`jobsCompletedInRust`, `jobsHeldForOwner`,
`connectorsToReconnect`, `jobsOpenInCopy`) and keeps the plan, with its digest, in a private state file.

`reconcile-accept --digest <digest>` is the owner's acceptance. In one transaction on the copy it marks
jobs Rust completed as completed, holds jobs whose outcome is uncertain until the owner decides, and
sets connectors whose refresh token rotated in Rust to `error` so they are listed for reconnect. It reads
the marks back, then starts the app and worker clones with the original restart policies. A reboot
before acceptance starts no old container.

Supported shape today: one database container, one app container and one worker container, every
mount a Docker volume. A combined app container or a folder mount is refused by `reconcile-prepare`
before it creates any recovery volume, network or container. Held jobs stay set aside until the owner decides; the job IDs are in the
private `rollback-reconcile.json` and no screen lists them yet. Starting the original database to check
it writes engine housekeeping files (not rows) to the original volume, so "untouched" is proven at row,
job-state, connector-state and vault-file level.

Proof, in a task-owned VM, with one cut protection per control (skip mark, skip pause, skip hold, share
the original volumes, restart always). A fake Google peer on the VM records every request, so the proof
sees whether a stale token or a finished send reaches it.

```bash
python3 rust-spike/backup/tools/phase8_rollback_reconcile.py --vm <vm-folder>
```

Image cleanup: keep the old images and volumes. Images need a tag in `~/.config/docker-image-prune/keep`
or the label `keep-from-prune=true`.

## Executable proof

```bash
RUSTUP_HOME="$HOME/.rustup" \
CARGO_TARGET_DIR=/media/$USER/Downloads/unity-scratch/JS-440/target \
pnpm test:rust-phase7-docker-export

RUSTUP_HOME="$HOME/.rustup" \
CARGO_TARGET_DIR=/media/$USER/Downloads/unity-scratch/JS-440/target \
python3 rust-spike/backup/tools/docker_export_negative_controls.py
```

The runner creates a random Compose project using the published Moss image, pgvector PostgreSQL,
a devports-reserved port, generated private credentials and independent volumes. It runs the
image's migrations/app/worker, seeds an account/item/attachment, exports and opens with the part 4
reader, verifies all file hashes, renders the dump with `pg_restore`, and byte-searches the archive
and diagnostics for generated plaintext credentials and words. It checks live fence drift and
archive damage. It cleans the stack, volumes, port, fixture scratch and newly pulled images without
force-removing shared images. The reader fixture handles synthetic data only; it is not an importer.

The runner does not reboot the shared host or Docker daemon. It inspects persisted restart
settings, explicitly starts only the throwaway writers to clear Docker's manual-stop bit, kills
their processes and verifies Docker's real restart manager leaves them stopped. This recreates
abrupt process loss locally. On a disposable GitHub-hosted Linux runner only, CI instead restarts
the actual Docker daemon after verifying every container belongs to this proof project. A full host
reboot remains unproven. The no-fence control removes policy
changes and the exporter's corresponding checks in source; the runner's independent reboot-condition
assertion must fail. The plaintext control appends the unwrapped generated bundle; the same byte
search must fail. Controls restore/rebuild production source in `finally`. No bypass switches ship.

Linux CI is sufficient for this Docker-host part. The existing archive-engine workflow still covers
shared backup code on Linux, macOS and Windows. CI uses this directory's small CI-only `devports`
implementation; local runs always use the shared host's reservation command.
