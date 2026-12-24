# Moss professional restyle

Status: approved for overnight build, 2026-12-23. The two rough screens are published early and work does not wait on them.
Surface: the Rust server's screens, desktop and phone
Basis: Park Press (`docs/design-system.md`), with Today as the standard

## Goal

- Every screen looks like part of one app.
- The look stays Park Press. No new fonts, colours or decoration.
- One page contract covers every screen, and the shared kit owns it.

## Audit

Every route was opened on a test copy with sample data, at 1440 x 1000 and 390 x 844, in light mode.
Six routes were also opened in Canyon dark.

### Faults that affect every screen

| #   | Fault                                                                                        | Where                                                                  |
| --- | -------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| A1  | A chosen theme or dark mode does not reach module screens. They stay light.                  | All module pages, Today's module blocks                                |
| A2  | Two greens show side by side, because 14 modules hard-code the Sage theme.                   | Finance, Meals, Meetings, News, Sports, Wellness, others               |
| A3  | Each screen has its own left edge, width, top gap and title style.                           | All                                                                    |
| A4  | Module settings leave the settings frame. The index disappears and the top bar reads "Moss". | All module settings                                                    |
| A5  | Screens explain themselves in paragraphs.                                                    | Tasks, Email, News, Sports, Wellness, Calendar, Notes, Weather, Memory |
| A6  | Two tab styles do the same job.                                                              | Finance, Meals, Meetings, Calendar, News                               |
| A7  | Selects lack an arrow. File pickers and some checkboxes are the browser's own.               | Settings, Tasks, People, Finance                                       |
| A8  | Raw text reaches the screen, such as `null`, zone names, ISO dates and error names.          | Sports, Tasks, Profile                                                 |

### Faults by screen

| Screen                          | Fault                                                                                                               |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Sidebar                         | Rows sit 54px apart, so the list scrolls at 1000px. Calendar has a cube icon. Finance and Meals have dots.          |
| Tasks                           | The band repeats the page name. Eight filters wrap to two rows. Rows read as raw records. Details replace the page. |
| Calendar                        | The empty message takes a column beside the grid. On a phone, the month grid shrinks to a line.                     |
| Meetings                        | The table is cut off on a phone.                                                                                    |
| Finance                         | Tabs are cut off on a phone. The settings page opens with a large band.                                             |
| News, Sports                    | Empty picture boxes. Mismatched standings block.                                                                    |
| Wellness                        | Settings and Export are text buttons inside the page.                                                               |
| People, Devices                 | Content touches the settings index.                                                                                 |
| Data, Sharing, Backups, Modules | Headings differ from the other settings panes. Sharing is loose stacked text.                                       |
| Workshop                        | The sidebar links to a page that says "Not built in the Rust app yet".                                              |
| Module screens, phone           | The fixed frame height clips the bottom of the page.                                                                |

## Page contract

### Frame

| Part         | Rule                                                                                              |
| ------------ | ------------------------------------------------------------------------------------------------- |
| Page title   | The top bar shows it, once. Pages do not repeat it.                                               |
| Settings cog | It sits beside the title when the module has settings. No other settings link exists in the page. |
| Gutter       | 32px desktop, 16px phone. The page edge lines up with the top bar title.                          |
| Top gap      | 24px desktop, 16px phone.                                                                         |
| Width        | Content fills the page up to 1320px and starts at the left gutter.                                |
| Band         | It sits inside the page gutter on every Home screen.                                              |
| Height       | A module screen fills the area below the top bar exactly.                                         |
| Sidebar row  | 36px desktop, 44px phone.                                                                         |

### Page types

| Type           | Opens with                                       | Screens                                                                    |
| -------------- | ------------------------------------------------ | -------------------------------------------------------------------------- |
| Home           | A compact band whose headline states a live fact | Today, Tasks, Finance, Meals, Wellness                                     |
| Working screen | One toolbar row                                  | Calendar, Meetings, Notifications, Agents, News, Sports, Backtrack, Memory |
| Settings       | The settings index and one pane title            | All settings, including module settings                                    |

- A band never repeats the page name. Tasks reads "1 overdue, 3 due today".
- Today keeps its full-height band. Other bands are about 120px high.
- A toolbar row holds the view control on the left and the main action on the right.
- Secondary filters go in one Filter menu. Active filters show as removable chips.

### Type

| Role                   | Style                            |
| ---------------------- | -------------------------------- |
| Page title             | Archivo 20 / 700, in the top bar |
| Band headline          | Archivo 48 / 900                 |
| Section and pane title | Archivo 20 / 700                 |
| Sub-section title      | Archivo 16 / 600                 |
| Row title              | Archivo 14 / 600                 |
| Row detail             | Archivo 12, muted                |
| Label                  | Archivo 11, caps, tracked        |

### Patterns

| Pattern           | Rule                                                                                   |
| ----------------- | -------------------------------------------------------------------------------------- |
| Row               | 44px minimum, hairline below, title and detail on the left, quiet actions on the right |
| Tabs              | Underline tabs switch views. They scroll sideways on a phone.                          |
| Segmented control | It switches a mode of one view, such as Day, Week and Month.                           |
| Setting           | Label on the left, control on the right. They stack on a phone.                        |
| Empty state       | One title, one short line, one action. It replaces the content it stands in for.       |
| Table on a phone  | Rows stack. No sideways page scroll.                                                   |
| Dates             | "Today 14:05", "Yesterday 09:30", "Mon, Dec 21". No zone names.                        |
| Form controls     | Every select has an arrow. Checkboxes and file pickers use the kit.                    |
| Errors            | "Meetings could not be loaded" and a "Try again" button.                               |

### Copy

- Remove text that explains or reassures.
- Keep a line only when the person needs it to choose, or when it reports a fault.

## Brand pass (2026-12-24)

Judged against `docs/brand/brand-brief.md`. Moss is composed and concise, and it helps a person
recover without judgment.

| Screen           | Was generic                         | Now                                                                     |
| ---------------- | ----------------------------------- | ----------------------------------------------------------------------- |
| Today            | Inset card, equal weight everywhere | Edge-to-edge band, one task to start with, Now and Next in the day plan |
| Today wording    | Everything late read as a failure   | Slipped and due soon are separate, in plain words                       |
| Sign-in, sign-up | Form in a box                       | Split screen, greeting by the clock                                     |
| First setup      | Steps two and three were settings   | Three focused steps that end on Today                                   |
| Chat             | Blank drawer                        | One line and three starters                                             |
| Module banners   | Inset, plain                        | Edge to edge with the contour art                                       |
| Blank pages      | Small centred note                  | Large left-aligned line with the contour art                            |
| Briefing         | Headings of similar size            | One headline, then an article                                           |

The contour art is the one repeated picture. `/textures/hero-contours.svg` is served before
sign-in because the sign-in screen draws it. No other texture is.

These ideas need their own spec: grouping tasks by time of day, a guided tour after setup, and a
theme that follows the time of day.

## Theme delivery

- The host passes theme and mode names in the module frame's address and pushes later changes.
- The shared guest bridge applies them before the first paint.
- Every module ships the same bridge file. A test compares them.
- Module pages set no theme of their own. A test checks this.

## Module settings inside Settings

- A module settings path opens the Settings page with its index, and marks that module as current.
- The pane title comes from the module's settings label. Module pages drop their own title.
- The top bar cog on a module page links to the same path.
- The app map records the cog as the way in.

## Shared kit changes

| Piece                                                   | Home                                  |
| ------------------------------------------------------- | ------------------------------------- |
| Page and pane spacing, toolbar, row, tabs, settings row | `packages/ui/src/styles/`             |
| Select arrow, checkbox, file picker                     | `packages/ui/src/styles/`             |
| Frame height, sidebar density, header cog               | `rust-spike/shell/`                   |
| Rules and examples                                      | `docs/design-system.md`, UI catalogue |

Module stylesheets keep layout only.

## Slices

Each slice is one session and leaves the app consistent.

| Slice | Contents                                                                                   | Depends on |
| ----- | ------------------------------------------------------------------------------------------ | ---------- |
| 1     | Theme delivery, page contract in the kit, app frame, settings frame, Tasks, Email settings | none       |
| 2     | All remaining settings panes, shell and module                                             | 1          |
| 3     | Finance, Meals, Wellness                                                                   | 1          |
| 4     | Calendar, Meetings, Notifications, Agents                                                  | 1          |
| 5     | News, Sports, Memory, Backtrack, Briefings, Today's module blocks                          | 1          |

## Proof

- Before and after shots of each changed screen, from a test copy with real data paths.
- Desktop and phone. Light, dark and one park theme.
- No sideways page scroll at 390px. No control closer than 8px to its neighbour.

## Out of scope

- New features, and new or removed screens.
- Workshop's missing screen. The sidebar link needs a separate decision.
