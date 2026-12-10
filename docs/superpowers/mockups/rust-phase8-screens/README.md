# Phase 8 screens: chat setup, real Today, check-ins, digest

JS-520, Phase 8 plan rows 6g, 6l, 6u24, 6u28, 6u28b and 6v. Open `index.html` for all four screens. Ben ruled
on 2026-12-08 that these drafts are agreed without a look-check stop; changes come after. Spec:
`docs/superpowers/specs/2026-12-08-rust-phase8-screens.md`.

These are static drafts. Screen-index links, state disclosures, switches, fields and the theme
picker work locally. Buttons never change Moss. Names, times and amounts are fictional.

Run a static server from `~/Jarv1s` (or this task's checkout) on a reserved port:

```bash
devports claim js520-mockups
```

Use the returned port in place of PORT:

```bash
python3 -m http.server PORT --bind 127.0.0.1
```

Open `/docs/superpowers/mockups/rust-phase8-screens/index.html` on that server. Stop the server
and run `devports release PORT` when finished. No build or database needed.

## Screens and shared pieces

`mockups.css` owns draft layout only; colour, type and controls come from the shared CSS. The
Today draft loads the real Today stylesheets.

| Draft              | Where                                | Phone | Shared pieces for implementation                   |
| ------------------ | ------------------------------------ | ----- | -------------------------------------------------- |
| P1 Chat setup      | First run step 2, then Settings / AI | Yes   | RowIndex, Badge, Button, Select, Field, EmptyState |
| P1 Agent sign-in   | Dialog from P1                       | Yes   | Dialog, Field, Button                              |
| P1 First chat      | Chat drawer                          | Yes   | EmptyState, Button                                 |
| P2 Today with data | Today                                | Yes   | Today hero, section heads, quick-actions rail      |
| P2 Fresh Today     | Today, new account                   | Yes   | Today hero, quiet line                             |
| P3 Check-ins       | Briefings header cog                 | Yes   | Switch, Segmented, Select, RowIndex, Button        |
| P3 Follow-through  | Calendar header cog                  | Yes   | Select, Switch, RowIndex                           |
| P4 Email digest    | Settings / Notifications             | Yes   | Switch, Segmented, Field (time), Select, RowIndex  |
| P4 Digest email    | The person's mail app                | Yes   | None (plain text mail)                             |
