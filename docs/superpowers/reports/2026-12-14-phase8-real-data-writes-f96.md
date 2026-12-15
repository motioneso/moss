# F96: Finance, Meals and Wellness writes on a private real-data copy

JS-665, 2026-12-15. Closes three rows of the [F43 ledger](2026-12-12-phase8-row7-ledger-f43.md) in the
stated scope below and adds one open row. **Row 7 stays Partly; this is not approval to move production.**

## Result

| Module                            | Write through the installed product | Withheld-write control                                  | Pass |
| --------------------------------- | ----------------------------------- | ------------------------------------------------------- | ---- |
| Finance                           | 2 own rows added, read back         | failed for the read-back reason, 0 rows added           | yes  |
| Meals                             | 3 own rows added, read back         | failed for the read-back reason, 0 rows added           | yes  |
| Wellness create with reminder on  | armed at create, 1+ job, 1 schedule | control (change not sent) fails the same judge          | yes  |
| Wellness schedule change          | new time listed and armed           | control (change not sent) fails the same judge          | yes  |
| Wellness reminder off             | listed off, slot and schedule gone  | control (still on) fails the same judge                 | yes  |
| Wellness saved notification       | 1 saved, owner sees it, read clears | control (saved notice deleted) fails the delivery judge | yes  |

Other owners' rows did not change. The check hashed every row of the 54 watched tables that belongs to
another owner before and after: **3617 rows present, digests equal**. Watched tables: Finance 28, Meals 20,
Wellness 5, plus the shared notifications table. Tables with no owner column are not watched. The copy held 5 real medication rows.

## What ran

1. Fresh private copy of prod's data by the rehearsal's read-only method (`source` stage). Prod stayed
   stopped throughout. Its three containers kept `Running=false` and the same finish time.
2. Moved into the current-main Rust build by the rehearsal path (`import` and `import-checks` stages).
3. A new throwaway disk layer over the moved copy, booted in an isolated VM with no outside network. The
   moved server came back by itself. The rehearsal's isolation probe passed before and after the writes.
4. The guest driver (`f96_real_writes_guest.py`) signed in as the rehearsal test account and wrote through
   the product's own HTTP routes. Each result is read back through the product and, for table counts and
   reminder state, through the database.
5. The layer, copy, overlays and build output were deleted. Cleanup is shown in the proof artifact attached to the task.

## Pass rule

Finance and Meals pass when the positive write adds at least one row of the test account's own, the
control fails with the reason "the write was accepted but the read did not show it" and adds none, and
every watched module has rows in its watched tables. Wellness passes when create, schedule change and
reminder off each match the judge and each control fails the same judge for the expected fact (the withheld change fails on the listed times,
the still-on reminder fails on the switch, the deleted notice fails on a missing result after a completed run). The whole run passes only when
other owners are unchanged and other owners' rows are present (a zero would prove nothing).

Unit tests with planted failures cover each judge (`test_f96_real_writes.py`, 20 tests). They include the
listing returning `HH:MM:SS` against the `HH:MM` the request sent.

## Gap found: features built into the old app do not come up installed after the move

Old prod listed only finance, food, job-search, meals and redos-probe as installed modules. Wellness was
built into the old app, so it had no install record. After the move its data is present (the 5 real
medication rows, and the old Wellness tables) but the Rust app lists Wellness as **not installed** and the
reminder table does not exist until it is installed.

The installed bundled copy is offered only to an instance admin. The rehearsal test account is a member,
so it could not see or install Wellness. This is a real move gap for any module that was built into the old
app, with Wellness as the example. A moved user would find the data but not the feature. Nothing in this
task changes that; it needs its own decision and fix.

## Stand-ins, all on the throwaway copy

- The test account was made an instance admin by SQL on the copy, then Wellness was installed through the
  product's own review and execute install route. Finance and Meals needed no stand-in.
- The Wellness delivery judge (the rehearsal's own, from earlier parts) nudges the due time of one reminder
  by SQL so the worker sees it as due now.
- The Postgres bundle for the build was borrowed from the earlier JS-f70 build folder.
- The rehearsal harness now expects the move to end every carried sign-in (JS-541, `import/database.rs`).
  Run 5 predates that change. Before the fix the import screen failed on the sessions table going from 91
  rows to 0. The rule is declared in `phase8_rehearsal.py` with a test that a leftover session is still a
  finding.

## Findings that did not block

- One other source database was not carried into the move (`otherDatabases`).
- The first read after the move found no module answering, because modules load about 46 s after the server
  answers (`reads`). The F96 driver now waits for the module catalog.

## Not proven

- Writes into a real owner's own records. The writes were made by the planted test account on the moved
  copy. They show the moved instance accepts and reads back writes next to real data, and that other owners'
  rows stay equal. They do not show that Ben's own account can write.
- Wellness installed by a non-admin, or installed without the admin stand-in. See the gap above.
- Real push, mail and outside services. This run is isolated by design.
- Writes after a move on Mac or Windows. This run is Linux only.
- A second fresh copy. Everything above is from one copy.

## Ledger changes

Three rows move to **Closed in stated scope**: Finance writes on real data, Meals writes on real data and
Wellness real-user-data changes. The install gap above is added as one new open row. Totals move to **179 tracked, 152 closed, 12 not needed,
15 open**. Row 7 alone moves to **135 tracked, 116 closed, 9 not needed, 10 open**.
