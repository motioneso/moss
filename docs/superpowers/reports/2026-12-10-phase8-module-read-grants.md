# Phase 8 moved-module read permissions — JS-556

Supplement to [rehearsal run 3](2026-12-10-phase8-part8-rehearsal-run3.md), 2026-12-10.

The fresh-copy failure is a table privilege **and** policy target mismatch. The old broker explicitly entered a module runtime role; the Rust host uses the app or worker runtime. The old role memberships have inheritance disabled.

## Exact diagnosis on the fresh copy

Both `jarvis_app_runtime` and `jarvis_worker_runtime` had schema `app` USAGE, but lacked SELECT, INSERT, UPDATE and DELETE on each table below. Each table already had ENABLE and FORCE row security. None has a dependent sequence, so sequence privileges were not involved.

| Table                  | Preserved owner              | Existing policy target       |
| ---------------------- | ---------------------------- | ---------------------------- |
| `app.finance_accounts` | `jarvis_mod_finance_install` | `jarvis_mod_finance_runtime` |
| `app.meals_kitchens`   | `jarvis_mod_meals_install`   | `jarvis_mod_meals_runtime`   |
| `app.meals_plan_days`  | `jarvis_mod_meals_install`   | `jarvis_mod_meals_runtime`   |

All four policies per table were permissive, with the applicable USING / WITH CHECK expression `owner_user_id = app.current_actor_user_id()`. Neither parent runtime was a target. Granting SELECT alone would therefore still leave those roles without an applicable read policy.

## Code repair

For every release-inventory-bound adopted external module table, installation now restores the same parent runtime CRUD grants as a fresh Rust install, enables and forces row security, and adds the two parent runtime targets only to policies naming that module's old runtime role. Existing predicates, commands, permissive/restrictive modes, other targets and table owners are preserved. Nothing grants to PUBLIC or adds a role that bypasses row security. Frozen SQL and migration checksums are unchanged.

Startup audits perform the same reconciliation, covering packages already adopted before this host update. The plain database port also retains the configured app or worker identity, matching the transactional database port. The app map describes restored reads with account privacy.

## Host regression and controls

The database gate uses synthetic rows and frozen Finance and Meals DDL with the copied tables' original install owners, runtime grants, non-inheriting memberships and per-command owner policies. It compares adoption with fresh installation, repeats adoption, removes grants and verifies startup audit repairs them, and exercises actual Wasm host calls through both database ports for app and worker roles. Two users, including an instance admin, each see only their own row. Policy metadata other than role targets stays identical; ENABLE and FORCE stay set.

Recorded local runs:

- **Before repair:** `test:rust-module-host-database`: 6 passed, 1 failed; the new test's first `app.finance_accounts` read reports SQLSTATE 42501.
- **After repair:** the same gate: 7 passed, 0 failed. Finance and Meals pass in adopted and fresh layouts.
- **Negative privacy control:** disabling RLS inside a rolled-back transaction exposes both synthetic rows; the same one-row privacy assertion fails as expected in all four layouts.
- Module host library tests: 87 passed. App map integrity: 23 passed. Changed TypeScript passes ESLint and Prettier; changed Rust passes rustfmt 1.95.0.

## Fresh-copy host reads

A new independent copy of the private reference disk was used. Only its database container was started. The baseline and fixed probes used the real module lifecycle, low-privilege app database connection, Wasmtime host and transactional database port with the module manifests. Expected counts were calculated privately for the selected actor and compared with host results. No row contents or account identifiers were exported.

| Module   | Baseline | Fixed | Fixed count |
| -------- | -------- | ----- | ----------- |
| Finance  | FAIL     | PASS  | 29          |
| Meals    | FAIL     | PASS  | 1           |
| Meetings | PASS     | PASS  | 59          |
| News     | PASS     | PASS  | 9           |
| Sports   | PASS     | PASS  | 8           |
| Wellness | PASS     | PASS  | 38          |

All 18 module schema adoptions passed. Post-repair metadata confirms both parent runtimes have CRUD on the three diagnosed tables; their original policy predicates and owners remain, with the parent runtime targets added and row security enabled and forced.

The task VM was stopped and undefined, and the independent disk, copied key and probe data were deleted. The private reference was used only as a read source.

## Not proven

- A repeat of the full export/import rehearsal, HTTP module routes or browser screens. The six reads above exercise the host database boundary directly through a small Wasm forwarding component.
- Real-copy cross-user reads or mutations. Isolation was tested with synthetic users; the private-copy proof reads counts only.
- Production rollout or GitHub CI. Local checks are this task's gate; production was not accessed.
