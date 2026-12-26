# F58: earlier adoption followed by host-update grant repair

JS-615, 2026-12-12. Scope: the F43 **Historical adopted-then-updated repair** row.
Production, its database, outbound sends, rollback, Windows and Mac were not exercised.

## History selection

Read-only searches of retained fixture notes, scripts, logs and image metadata did not
establish a preserved installation with the required earlier-adoption/host-update chain.
The F14 images retain a synthetic moved installation; they do not themselves establish
that history. The newest relevant upstream phase-7 tag predates the old install-owner
acceptance fix, so using that tag would not represent the required layout.

The coordinator explicitly approved reconstruction at untagged run-3 commit `ad0ba8c22`,
then updating to current main. **This is a reconstructed history, not a preserved real
installation.** The earlier host was built from an unmodified archive of that commit.
The current host uses main base `caf55754b` plus the F58 repair in `8b5ac8544`.
Both builds use separate scratch targets, the existing signed Finance/Meals release
packages, and Rust 1.95.0. No downloaded package or frozen migration was changed.

A real preserved installation would add independently accumulated role/policy drift,
real migration timing and evidence of its original installer/update sequence. Those
would improve historical coverage; they are not necessary to demonstrate repair of
this release-frozen old-broker layout. Qualification of one final installer and private
production-shape verification retain their separate ledger requirements.

## Disposable reconstruction

Both specified F14 disks were copied using reflink/sparse copies, then compared with
the originals and checked with `qemu-img check` before boot. Both comparisons matched,
inodes differed, and both checks returned zero. Only the server copy was booted.
The configured management MAC was retained. A memory guard protected the 12 GiB
reserve, and outbound TCP/DNS probes failed inside the restricted guest.
Neither source image was booted or modified; the excluded fixture was not searched.

The guest's private bundled PostgreSQL installation received synthetic Finance and
Meals data, using their exact signed-package frozen SQL and frozen legacy checksums:
42 Finance migrations, 27 Meals migrations, 24 Finance old-owner tables and 20 Meals
old-owner tables. The old broker's non-inheriting runtime memberships and owner-only
policies were reconstructed. Two synthetic accounts each received one Finance account
and one Meals kitchen; the second account is an administrator.

The earlier source-built `moss-server` executed the supported `install-module` CLI
against the signed local registry, approving Finance and Meals. Its one-shot elevated
module-install credential was available for that adoption only. The command succeeded.
It adopted the 44 old tables and legitimately applied four additional Finance package
migrations. The resulting mirrors contain 46 Finance and 27 Meals migrations. Legacy
owners, old policy bodies and all 44 forced-RLS table settings remained intact. App and
worker reads for both actors still failed with SQLSTATE `42501`, demonstrating the
historical missing-grant condition after a real earlier-host adoption.

The update uses source-built production CLI executables and the normal bundled-database
schema bootstrap on the installed guest database. It does not qualify an OS installer,
the app-update download/activation service, or a browser journey.

## Bug and repair

The existing database regression first ran an elevated audit, then an ordinary-login
audit. That ordering repaired the missing grant before the limited login was tested.
Removing the elevated audit produced a real failing test: six passed, one failed;
the Finance read returned SQLSTATE `42501`.

The limited migration login had no permission to `SET ROLE` to the old per-module table
owner. The audit checked that permission and silently skipped reconciliation. A new
bootstrap file delegates only the three fixed external-module install-owner roles to
`jarvis_migration_owner`, with `ADMIN FALSE`, `INHERIT FALSE`, `SET TRUE`. It rejects
owners with superuser, bypass-RLS, role-creation, database-creation or replication flags.
No applied migration was edited. Bootstrap performs no table-grant repair itself.

The existing database supervisor runs bootstrap as its administrative login under its
cluster DDL lock. **This existing administrative database-bootstrap step is still
required.** Subsequent module audits use the ordinary migration login; they do not need
an elevated module-install login or elevated audit. Runtime owner-role memberships and
migration-login privilege flags remain unchanged.

The database regression now exercises that ordering, revokes a repaired grant again,
and audits twice with the limited login. Real Wasm reads through both typed/transactional
and plain ports remain actor-scoped for app and worker, including the administrator.
Its deliberate RLS-removal control sees both accounts and fails the privacy assertion,
then restores RLS. All seven database tests pass.

An independent guest SQL control elevated the legacy owner inside a transaction:
bootstrap refused it (exit 3). Removing the privilege guard let the same operation
succeed (exit 0), making the refusal expectation fail. Both transactions rolled back. The actual Rust regression was also rerun with the
guard removed: six passed and the elevated-owner refusal assertion failed. Restoring
the guard is checked by the final database gate.

## Installed update and controls

The same installed package catalog was opened with the current host using
`install-module --export-list`. This constructs the same `Installer` whose startup
audits installed packages; it does not reinstall the modules. The runner read a
limited credential file containing no `install_url`, and explicitly removed
`MOSS_INSTALL_DATABASE_URL` from the child environment. All current-host audit
commands returned zero with both elevated-credential indicators false.

The installed database supervisor was stopped, then started normally with the current
schema tree. It reported ready after running bootstrap. The first schema-copy attempt
omitted adjacent backfill helpers and refused startup; copying the complete schema
tree fixed this proof setup. The successful tree contains 336 SQL files plus three
helpers. No module installer or elevated audit ran during that database update.

| Stage                                                           | Observed result                                                                                    |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Current host before database bootstrap                          | Audit returns zero; all eight reads fail with `42501`                                              |
| Bootstrap only                                                  | Migration login can SET both legacy owners; table SELECT grants still absent; all eight reads fail |
| Current host, limited audit                                     | All eight reads succeed, each returning only that actor's one row                                  |
| Revoke SELECT from app and worker on both representative tables | All eight reads fail with `42501`                                                                  |
| Current host, limited audit again                               | All eight reads succeed with one row each                                                          |
| Repeat the limited audit                                        | All eight reads still succeed with one row each                                                    |

The eight reads cover Finance accounts and Meals kitchens, both app/worker logins,
and both actors including the administrator. SQL uses transaction-local actor context.
The broader host regression additionally covers Meals plan/plan-day policies and real
Wasm database ports.

Before/after assertions compare the 44 legacy owners, both legacy migration-ledger
hashes, both module-adoption mirror hashes, the policy-body hash excluding role targets,
all 44 forced-RLS settings, runtime owner-role memberships and migration-login flags.
Every comparison passed. The migration login remains non-superuser, without createdb,
createrole, replication or bypass-RLS flags. Neither app, worker nor auth can SET a
legacy install-owner role. Only its normal migration-login SET membership changed.

**Disposition:** close this one ledger row in the approved reconstructed Finance/Meals
history scope. The preserved-install difference adds coverage of unknown historical
drift; it does not change the demonstrated repair mechanism for the supported shape.
The separate final-package and production-inventory requirements remain open.

## Verification and retained evidence

Scratch evidence is retained under the task's `js-f58` folder, outside the repository:

- `history-search.txt`, `deep-history-search.txt`, `remote-tags.txt`, `tag-capabilities.json`:
  bounded fixture/tag search and why the approved untagged history was needed.
- `copy-verification.json`, `guest-isolation.json`: copy validation and outbound controls.
- `build-old.log`, `build-current-isolated.log`: independently built earlier/current hosts.
  A first current build sharing the earlier build target was discarded after stale
  contract artifacts caused a compile error; the isolated build is the proof build.
- `seed-result.txt`, `old-adopt-result.txt`, `after-old-adoption.json` and its reads:
  successful earlier adoption, preserved metadata and the expected permission failures.
- `normal-update-bootstrap.json`, `bootstrap-only-snapshot.json`, `limited-audit-repair.json`,
  `limited-audit-reads.json`: normal bootstrap followed by limited audit/read proof.
- `broken-grant-reads.json`, `broken-grant-limited-repair.json`, `broken-grant-restored-reads.json`,
  `repeat-restored-reads.json`, `comparison.json`, `qualification-final.log`: failing grant
  control, two successful repairs/repeats and unchanged-state assertions.
- `security-control.json`, `gate-guard-removal/*152239-EMtBKf.log`: elevated-owner
  guard, protection-removal SQL control and the actual failing Rust refusal assertion.
- `gate-red/*150607-Ea5jVp.log`: missing-grant regression fails before the fix.
- `gate-green/*151021-A3HtWv.log`: seven database tests pass with the fix.
- `rehearsal-unit-final.log`: all 71 rehearsal unit tests pass.
- `app-map.log`: all 23 app-map integrity tests pass; scoped ESLint and Prettier pass.

The task-owned guest and database were shut down after proof; its SSH port was released.

## Not proven

- A preserved real installation's unrecorded history or drift.
- One final packaged installer/update-service/browser qualification.
- Job Search installed-history coverage; its fixed role is delegated, while Finance and
  Meals are the representative guest histories exercised here.
- Production inventory/data, a production move, outbound sends, rollback, Windows or Mac.
