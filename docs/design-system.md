# Moss design system

The one reference for how Moss looks. Park Press direction, finished 2026-09-05. **Today is the
standard** (Ben, 2026-10-02): when this file and the Today screen disagree, Today wins and this
file gets fixed, except where Today breaks a standing rule or carries a known defect (see
[Known Today defects](#known-today-defects)). Tokens live in `apps/web/src/styles/tokens.css` and
shared primitives in `packages/ui/src/styles/`.

Reconciled 2026-10-10 against main `bc9e76d` and the current shared component implementation.
Historical specs remain dated design records; current source and verified behavior determine the
contracts below. Fixture checks are visual evidence, never live acceptance.

Workflow and the invented-class audit: `.claude/skills/design-system/SKILL.md`.

## Sources of truth

| What                           | Where                                                                                |
| ------------------------------ | ------------------------------------------------------------------------------------ |
| Tokens (every colour literal)  | `apps/web/src/styles/tokens.css`                                                     |
| Shared primitives (CSS)        | `packages/ui/src/styles/*.css`, imported by `packages/ui/src/styles.css`             |
| Shared primitives (React)      | `packages/ui/src/*.tsx`, exported from `@moss/ui`                                    |
| Legal variant/size/tone values | `packages/ui/OPTIONS.md`, `packages/ui/catalogue.json` (generated)                   |
| App screens (layout)           | `apps/web/src/styles/*.css`                                                          |
| Paper grain                    | `apps/web/src/styles/texture.css`                                                    |
| Runtime custom themes          | `apps/web/src/theme/theme-runtime.ts`                                                |
| Load order                     | `apps/web/src/styles/index.css`: tokens, then `@moss/ui/styles.css`, then app sheets |

Regenerate the catalogue with `pnpm build:ui-catalogue` after changing a component's prop types.

## Typography

| Token            | Value                                                   | Use                             |
| ---------------- | ------------------------------------------------------- | ------------------------------- |
| `--font-display` | `"Archivo", var(--font-sans)`                           | Headings, titles, mastheads     |
| `--font-sans`    | `"Archivo"`, Helvetica Neue, Helvetica, system-ui stack | Body, labels, eyebrows, numbers |

- Archivo is self-hosted from `apps/web/public/fonts/archivo/` (weights 400-900). Never add a
  remote font `@import`; it breaks the content security policy.
- Archivo is the one face for headings and body.
- Display and sans share one fallback chain, so they cannot drift apart on machines without
  Archivo.
- Numbers line up with `font-variant-numeric: tabular-nums`, not a fixed-width face.
- No serif, anywhere (Ben, 2026-09-24). There is no serif token.
- Monospace only for real code: chat code blocks (`.chatd-md code`) and code snippets
  (`.set2-note code`). Written as a local literal stack, never a token.
- Scale: `--text-2xs` 11px, `--text-xs` 12, `--text-sm` 13, `--text-md` 15, `--text-lg` 17,
  `--text-xl` 20, `--text-2xl` 24, `--text-3xl` 30, `--text-4xl` 38, `--text-5xl` 48,
  `--text-6xl` 60.
- **Floor: 11px (`--text-2xs`).** Nothing smaller, at any width, phone breakpoints included
  (#2918).
- Weights: `--weight-regular` 400 through `--weight-black` 900 (`medium`, `semibold`, `strong`
  650, `bold`, `heavy` 800).
- Leading: `--leading-none|tight|snug|normal|relaxed`. Tracking: `--tracking-tight|snug|normal|wide|caps`.
- Prose measure: `--measure` (66ch) or `--measure-narrow` (48ch). Only real prose gets a measure.

### Type roles

Today's reference sizes, with the token new code uses. Some editorial geometry intentionally
retains existing values; do not snap it to a different size during an accessibility repair.

| Role                          | Face, weight    | Token                               | Today ships                |
| ----------------------------- | --------------- | ----------------------------------- | -------------------------- |
| Hero headline                 | Display, 900    | `--text-3xl` to `--text-5xl`, 3.1vw | `clamp(30px, 3.1vw, 47px)` |
| Big number (next meeting)     | Display, 900    | `--text-4xl`                        | 39px                       |
| Section title (numbered head) | Display, 900    | `--text-2xl`                        | 25px                       |
| Desk title (numbered head)    | Display, 900    | `--text-2xl`                        | 25px                       |
| Lead story title (desks)      | Sans, 700       | `--text-3xl`                        | 29px, 27px below 1080px    |
| Rail item title               | Sans, 700       | `--text-xl`                         | 21px                       |
| Evening recap introduction    | Sans, 400       | `--text-lg`, leading 1.65           | 17px, 15px on phones       |
| Hero summary, lead body       | Sans, 400       | `--text-sm`, leading 1.6-1.65       | 14px                       |
| Notes, secondary body, links  | Sans, 400-600   | `--text-xs`, leading 1.6-1.65       | 12px                       |
| Meta, datelines, legends      | Sans, 400       | `--text-2xs`                        | 11px shared floor          |
| Eyebrow                       | Sans, 700, caps | `--text-2xs`, `--tracking-caps`     | 11px shared eyebrow        |
| Section number                | Sans, 700       | `--text-2xs`                        | 11px shared floor          |

- Display titles track tight: about -0.03em (Today: -1.5px on the hero, -0.7px at 25px).
- Ordinary body copy is dense: 12-14px. The one larger paragraph is the evening recap
  introduction, a short lede that opens the recap.
- Eyebrows: sans, `--text-2xs`, bold, `--tracking-caps`, uppercase, in `--accent-fg` on paper and
  `--hero-fg` on the hero (see the hero contrast rule under Colour).
- Masthead eyebrows use the shared eyebrow role. `MastheadDateline` retains its separate date
  treatment: 12px, weight 700 and 0.18em tracking.
- EmptyState titles are Archivo 24px, weight 900, or 48px (38px on phones) with `.jds-empty--page`.
- In the React app, chat empty, error and provider titles retain 19px. Both use
  Archivo, weight 600 and tight leading. Source-tray titles use Archivo 17px, weight 600 and
  1.3 leading. These compact titles do not replace Today's heavier editorial heads.

## Colour

Page is bone paper, cards are warm white, one living accent (forest) plus decorative gold.

| Role                 | Tokens                                                                               |
| -------------------- | ------------------------------------------------------------------------------------ |
| Page / surfaces      | `--bg` (`--paper`), `--surface`, `--surface-2`, `--surface-3`                        |
| Text                 | `--text`, `--text-muted`, `--text-subtle`, `--text-faint`, `--text-on-accent`        |
| Lines                | `--border-subtle`, `--border`, `--border-strong` (`--line*`)                         |
| Accent               | `--accent`, `--accent-hover`, `--accent-fg` (text), `--accent-soft`, `--accent-rule` |
| Gold (decoration)    | `--gold`, `--gold-strong`, `--gold-soft`, `--gold-ink`                               |
| Drift / caution      | `--warn*` (`--amber*`). Anti-shame, never error red                                  |
| Error / destructive  | `--danger*` (`--red*`). True errors and deletes only                                 |
| Quiet info           | `--info*` (`--steel*`)                                                               |
| Masthead band        | `--masthead-bg`, `-fg`, `-fg-muted`, `-accent`, `-rule`, `-action-bg`, `-action-fg`  |
| Today hero band      | Ground `--accent` (ships as `--forest`), `--hero-fg`, `--hero-fg-muted`, `--gold`    |
| Note fills           | `--sage-light` (plan and practical notes), `--forest-soft`                           |
| Dark "next up" block | `--rail-bg`, `--rail-fg`, `--rail-fg-muted`, `--rail-marker`. Not used on Today      |
| Hover                | `--hover-tint`, `--hover-raise`, `--surface-hover`                                   |
| Focus                | `--focus-ring`                                                                       |

- Use semantic aliases (`--text`, `--accent`, `--border`) over primitives (`--ink`, `--forest`,
  `--line`) where one exists. Today often reaches for primitives; follow its roles, not its names.
- Accent-coloured text is `--accent-fg`, never raw `--forest`. Dark mode keeps `--forest`
  unchanged, so forest text on charcoal reads at 1.8:1 (#2914).
- Gold is never semantic. Caution is amber; error is red.
- Plain `--gold` is for rules and marks only. Gold text uses `--gold-strong` (large) or
  `--gold-ink` (small); plain gold text fails contrast (#2914).
- Hero text: small text on the accent band uses `--hero-fg`. Public `Eyebrow tone="hero"`
  uses that role, not `--hero-fg-muted`, whose blend is against the darker `--hero-bg`.
  The current Today-specific sage override passes the named-theme matrix; retain the measured
  treatment rather than treating an old warning as a current failure.
- Shared muted Eyebrow, plain Masthead lede/dateline, AgendaRow metadata and instrument labels
  use `--text-faint`, tested on paper, surface and surface-2 in all ten named combinations.
  Light surface-3 is not a general muted-text ground; use normal text or verify a specific pair.
  Decorative `--ink-3`/`--ink-4` are not text contracts and are unchanged.
- `--focus-ring` is opaque `--accent-fg`, tested at 3:1 on the four neutral grounds. Field
  Masthead scopes it to `--masthead-fg`. Other reversed bands must supply their matching
  foreground. Custom themes remain user-controlled and require checks on their actual grounds.
- Wellness category/medication ramps are shared `--wellness-*` tokens. The six emotion names,
  seven medication hues and light/dark ramp meanings are preserved. Use `-ink` on `-soft/-soft2`
  and `-on-tint` on `-tint`; do not substitute white labels on the medium light-mode tint.
- Every text colour clears 4.5:1 (3:1 for large text) on every surface it sits on, not only on
  the page colour. Check `--text-faint` and destructive fills in dark mode (#2914).
- `--forest-*` is the accent slot. Themes re-point it, so "forest" means "the current accent".

## Themes

| Theme                    | How it is set                                                   |
| ------------------------ | --------------------------------------------------------------- |
| Default (forest)         | `:root`                                                         |
| Sage, Canyon, Teal, Dusk | `[data-theme="<name>"]`, re-points the accent ramp              |
| Dark (warm charcoal)     | `[data-color-mode="dark"]`, combinable with any park theme      |
| Custom                   | Runtime: paper, surface, ink, line, accent; accent ramp derived |

- Red, amber and steel stay locked in every theme.
- Tokens follow theme selection; they do not prove readable contrast on every ground. Custom
  palette warnings must describe the actual component pairs and never claim universal compliance.
- Isolated theme previews/probes opt into `.jds-theme-scope`, which re-declares the exact root
  tokens locally (including reduced motion). Apply the preview's own `data-theme` and
  `data-color-mode` on that node; custom palettes use the light base, matching the shell, and
  `applyThemeTokens` supplies their inline values. This resolves semantic aliases against the
  draft instead of inheriting resolved colors from an outer theme. It does not validate contrast.
- Check new UI in light, dark and at least one park theme.

## Spacing, radius, elevation

- Space: `--space-1` 4px, `-2` 8, `-3` 12, `-4` 16, `-5` 20, `-6` 24, `-7` 32, `-8` 40,
  `-9` 48, `-10` 64, `-11` 80, `-12` 96 (`-0-5` 2px, `-14` 128).
- Minimum gaps between neighbours. Nothing touches or crowds the next element, at any width:

  | Neighbours                                                        | Minimum gap               |
  | ----------------------------------------------------------------- | ------------------------- |
  | Lines inside one text block (eyebrow over title, title over meta) | `--space-1` 4px           |
  | Icon and its label; label and its control                         | `--space-2` 8px           |
  | Button, link or chip beside another, including wrapped rows       | `--space-2` 8px both ways |
  | Date and events inside the month grid                             | 3px, so a day fits more   |
  | Button or control and the text block above or below it            | `--space-3` 12px          |
  | Separate blocks inside a section                                  | `--space-5` 20px          |
  | Sections                                                          | `--space-7` 32px          |

  Set the gap on the parent (`gap`) so wrapping rows keep it. Check desktop and phone width.

- Radius: `--radius-xs` 4, `-sm` 6, `-md` 8, `-lg` 10, `--radius-card` 12, `-xl` 16,
  `-2xl` 22, `-pill`.
- Surfaces separate by hairline rules, not shadow. `--shadow-xs` and `--shadow-sm` are keyline
  rings; `--shadow-md|lg|xl`, `--shadow-pop`, `--shadow-drawer` are for things that float
  (dialogs, menus, drawers).
- Motion: `--dur-*`, `--ease-*`, `--transition-control`. Reduced motion is handled in `tokens.css`.

## Page width

- Use the horizontal space (Ben, reaffirmed 2026-08-19). Working screens run wide.
- Today: hero spans the whole content region, 16px in from each side (6px on phones). Body `.cmd-wrap` max
  1220px. Workshop: `.workshop-page` max 1220px. `--container` 1240px.
- Sidebar: pale, `--nav-w` 194px (168px at 1180px and below), collapsible to an icon rail.
- Phone: chat stays a drawer over the page.

## Page contract (every screen)

Screens differ in content. They share one frame.

### Frame

| Part         | Rule                                                                                                                             |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------- |
| Page title   | The top bar shows it once. The page does not repeat it                                                                           |
| Settings cog | Beside the title when the module has settings. No other settings link exists in the page                                         |
| Page root    | `.jds-page`. `--page-gutter` 32px (16px on a phone), `--page-top` 24px (16px on a phone), `--page-max` 1320px, starting at left  |
| Settings     | `.jds-page--settings` inside the settings frame. The frame draws the title and, on a sub page, a link back to its parent         |
| Band         | The dark band sits inside the page gutter on every Home screen, never edge to edge                                               |
| Sub page     | A back arrow, the title, then its actions at the right end. The band does not show on a sub page or when the page failed to load |
| Module frame | The module screen fills the area below the top bar and scrolls inside itself                                                     |
| Narrow frame | A narrow frame on a desktop keeps pointer-sized controls. Only touch devices get the 44px sizes                                  |

### Page types

| Type           | Opens with                                                                     | Screens                                                                    |
| -------------- | ------------------------------------------------------------------------------ | -------------------------------------------------------------------------- |
| Home           | `.jds-masthead--field.jds-masthead--compact` whose headline states a live fact | Tasks, Finance, Meals, Wellness. Today keeps its full hero                 |
| Working screen | One `.jds-toolbar` row: view control left, main action right                   | Calendar, Meetings, Notifications, Agents, News, Sports, Backtrack, Memory |
| Settings       | The settings index and one pane title                                          | Shell settings and module settings                                         |

`jds-btn--field` is the gold button for a dark band. Do not use it anywhere else.

### Shared pieces

| Piece             | Class                                                                            | Use                                                                                              |
| ----------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| Toolbar           | `.jds-toolbar`, `__end`                                                          | One row above the content. Filters go in one Filter menu, active filters show as removable chips |
| Tabs              | `.jds-tabbar`, `__actions`                                                       | Switches views. Scrolls sideways on a phone                                                      |
| Segmented control | `.jds-segmented`                                                                 | Switches a mode of one view, such as Day, Week and Month                                         |
| Stepper           | `.jds-stepper`                                                                   | Moves through days, weeks or months                                                              |
| Section head      | `.jds-section-head`                                                              | Archivo 20 / 700, actions at the right end. No numbers outside Today                             |
| Rows              | `.jds-rows`, `__main`, `__title`, `__actions`                                    | A list of records. `--inline` keeps the detail on the title's line                               |
| Setting section   | `.jds-setting-section`, `__head`, `__title`                                      | A titled group of settings with an optional action in the head                                   |
| Setting actions   | `.jds-setting-section__actions`                                                  | A row of buttons under a setting section's content                                               |
| Key code          | `.jds-keycode`                                                                   | A short code one screen shows for a person to compare                                            |
| Command           | `.jds-command`                                                                   | A terminal command to copy, wrapping on narrow screens                                           |
| Setting row       | `.jds-setting`, `__label`, `__detail`, `__control`                               | Label left, control right. `--stack` puts a wide field below its label on a phone                |
| Editable names    | One row per name with Save shown only after a change, as in Tasks lists and tags |
| Form              | `.jds-form`, `.jds-field`                                                        | A grid of labelled fields                                                                        |
| Inset             | `.jds-inset`                                                                     | A quiet panel inside a section, for a form or a detail that opens in place                       |
| Popover           | `.jds-popover`, `__panel`                                                        | A small panel tied to its button. `__panel--menu` for a list of choices                          |
| Loading           | `.jds-load`                                                                      | "Loading tasks". No dots after it, and never a ring without words                                |
| Prose             | `.jds-prose`                                                                     | Written text such as a briefing                                                                  |
| Stories           | `.jds-story-*` in `components-stories.css`                                       | The News and Sports front page: lead (large headline without a picture), cards, lines, sources   |
| Sports            | `components-sports-module.css`                                                   | Score bar, team card, standings, crest                                                           |
| Today             | `components-today.css`                                                           | Main column, rail and day plan rows for the Rust Today page                                      |

### Words and states

| State             | Rule                                                                                                                                                                                                                 |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Empty page        | `.jds-empty`, left-aligned; `.jds-empty--page` adds the contour art when it fills a page: one title without a full stop, one short line, one action, no icon. The toolbar does not repeat that action                |
| Empty section     | One `.jds-hint` line without a full stop, in settings and in Today blocks                                                                                                                                            |
| Failed load       | The empty-page shape, titled "Meetings could not be loaded", with a "Try again" button. A shell settings pane uses `LoadFailed`; one section of a pane uses `SectionWait`                                            |
| Failed section    | One red hint line with a link button at its end: "Requests could not be loaded. Try again". The shell uses `RetryLine`                                                                                               |
| Failed action     | "That could not be saved. Try again." in `.jds-hint--error` beside the control. Never an error code, web address or internal name on its own                                                                         |
| Date and time     | "Today 14:05", "Yesterday 09:30", "Mon, Dec 21", in the reader's own locale and 12 or 24 hour clock. No zone names. Modules use `momentText` and `clockText` from the guest bridge, shell screens use `crate::dates` |
| Explanatory lines | None. Keep a line only when the person needs it to choose, or when it reports a fault                                                                                                                                |

### Forms in the page

- A form is at most 480px wide and has no box around it, unless it opens under a row in a list.
- Its buttons start at the left edge, primary first and a quiet Cancel after it.
- Controls at the right end of a setting row keep the dialog order, quiet Cancel first and primary last.
- The last row of a list or of a setting group has no line under it.
- A list that can show more ends with a small secondary button inside `.jds-more`.

### Dialogs

- Head, body, foot. The close button sits inside `.jds-dialog__heading`, after the title.
- The foot starts with a quiet Cancel and ends with the primary or danger button.
- A dialog with several parts titles each with an `h3` in the shared section style. A dangerous part comes last, under a hairline.
- A confirmation is titled with a question, such as "Delete the plan?". It has no close button in its head. Escape and the backdrop still close it.
- Details of a record open in a centred dialog and never replace the page.
- Every dialog is at most 460px wide and keeps a 16px margin on a phone.
- The whole window dims with `--scrim`, also when a module opens the dialog inside its own frame.
- On a phone the foot buttons share the width equally.
- Modules use the browser's native `<dialog>` with the same classes.
- A long dialog keeps its head and foot in view and only the body scrolls.
- A line that opens to more uses `.jds-details` on its `<details>`. A button that does the same ends with a `.jds-details__arrow` span. The arrow turns over while open.
- An action that is neither cancel nor confirm, such as Remove, is a quiet button at the start of the foot with `.jds-dialog__foot-start`.
- Permissions are listed one plain line each. A line opens to the exact names behind it, and grants that read the same share a line.

### Themes in modules

- The app passes the theme and mode in the module frame's address and pushes later changes.
- The app keeps a module frame hidden until its theme is applied, so a dark app never flashes a light page.
- A module page sets no theme of its own.
- A module writes layout rules only. Colour, size and weight come from the shared sheets.

## Page anatomy (Today is the standard)

| Part                  | Shipped as                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Today band            | `.jds-band` (`components-band.css`): accent field, edge to edge, touching the bar above, with a 3px gold bottom rule and the contour art (`--band-art`). Eyebrow, headline, one lede that names the task to start with, then a ruled foot. The evening uses the deeper `--hero-bg`. The React app keeps `.today-hero`                                                                                                                      |
| Day plan              | The current item is marked Now and the following one Next                                                                                                                                                                                                                                                                                                                                                                                  |
| Split screen          | Sign-in, sign-up and first setup: the accent field with the headline on one side, the form on the other. The field sits on top on phones. Setup steps hide the sidebar and top bar                                                                                                                                                                                                                                                         |
| Chat opener           | An empty chat shows one large line and three starters. A starter fills the message box and never sends                                                                                                                                                                                                                                                                                                                                     |
| Report                | The briefing: `.jds-report-title` for the one headline, `.jds-prose--report` for the body                                                                                                                                                                                                                                                                                                                                                  |
| Section index         | `.today-hero__sections`: a hairline-ruled row of in-page links under the hero, 11px accent text                                                                                                                                                                                                                                                                                                                                            |
| Main grid             | `.cmd-grid`: content column plus 270px rail, 34px gap, ordinary `--border` keyline on the rail's left edge. Quick actions top the rail; the day plan spans both rows. Desks and widgets run full width below. One column at 1080px and below                                                                                                                                                                                               |
| Section               | `.jds-brief`: hairline top rule (`--border`), `--space-5` vertical padding, no card                                                                                                                                                                                                                                                                                                                                                        |
| Section head          | Numbered head: section number (accent, bold, 2px gold underline), display title, meta right-aligned. Day plan (`.tl-head`), desks (`.desk-head`), evening (`.ev-head`). Shared `SectionHead`, see below                                                                                                                                                                                                                                    |
| Desk head             | Numbered head with no rule beneath it. The desk section carries a 1px `--accent-rule` rule above instead                                                                                                                                                                                                                                                                                                                                   |
| Block head            | Smaller blocks inside a section (Start here, Overnight, Focus, Needs you): `.jds-brief__head` + `.jds-brief__kicker` (eyebrow) + `.jds-brief__title`                                                                                                                                                                                                                                                                                       |
| Rail block            | Flat, no card. Eyebrow plus a small accent title over a 2px `--accent-rule` underline, rows split by hairlines (`.well` inside `.cmd-aside`)                                                                                                                                                                                                                                                                                               |
| Next up               | Flat rail block: eyebrow, big display time in accent, sans title, muted note, underlined link, hairline beneath. Not the dark `--rail-*` block                                                                                                                                                                                                                                                                                             |
| Notes                 | Three shared `Note` variants; see below                                                                                                                                                                                                                                                                                                                                                                                                    |
| Links                 | Action links (open the briefing, meeting actions, hero links): `--accent-fg`, underlined, 4px offset, weight 600; `--hero-fg` on the hero. Section index links: accent, no underline at rest, underline on hover. Story headline links: normal ink, no accent. The news reading action still ships a 3px offset; new action links use 4px                                                                                                  |
| Rows                  | `<RowIndex>` (`.jds-index`): one bottom hairline per row (no implicit top rule), meta right-aligned; hover is a straight inset gold marker plus accent title, never a filled block. Rows stack on phones; `narrowMeta="beside"` keeps short meta, such as an amount and a row menu, beside the title                                                                                                                                       |
| Cards                 | `<Card>` (`.jds-card`): `--surface`, `--border`, `--radius-card`. For contained widgets in dialogs and settings. Today's sections and rail are not boxed                                                                                                                                                                                                                                                                                   |
| Hairlines             | `<Divider>` (`.jds-divider`, `--strong`, `--ink`, `--vertical`), `.jds-section-head__rule`                                                                                                                                                                                                                                                                                                                                                 |
| Eyebrows              | `.jds-eyebrow` (`--gold`, `--muted`, `--accent` tones), `.jds-masthead__eyebrow`                                                                                                                                                                                                                                                                                                                                                           |
| Small text            | `.jds-caption`, `.jds-label`                                                                                                                                                                                                                                                                                                                                                                                                               |
| Section-home masthead | Other sections' homes: `<Masthead tone="field">` (`.jds-masthead--field`), accent band, 4px gold bottom rule, eyebrow, Archivo title, optional lede and aside. In the Rust app it runs edge to edge, touches the bar or tabs above, carries `--band-art` and sets the title at 48px, weight 900. Action button `<Button variant="field">`. `MastheadFigures` sets labelled figures in the aside, such as the parts of a total in the title |
| Plain masthead        | `<Masthead>`: ink on paper, with `MastheadDateline` and `MastheadClock`                                                                                                                                                                                                                                                                                                                                                                    |
| Footers               | No shared section footer. Dialogs use `.jds-dialog__foot`; the briefing reader uses `.brief-reader__footer-*`                                                                                                                                                                                                                                                                                                                              |
| Paper grain           | `body::after` in `texture.css`; static, `--texture-opacity`                                                                                                                                                                                                                                                                                                                                                                                |

Workshop project screen: chat fixed to the viewport, only the thread scrolls, composer pinned at
the bottom; an artifact panel beside it whose tabs appear only once they have content.

### Notes

| Kind           | Look                                                                                                | Today example                            |
| -------------- | --------------------------------------------------------------------------------------------------- | ---------------------------------------- |
| Plan note      | `--sage-light` band, hairline top, `--text-xs` accent text (ships at 11px), one line plus an action | Under "Your day, laid out"               |
| Pull note      | Straight 2px gold left rule, eyebrow, `--text-xs` muted text, about 290px wide                      | "Your news, in context" in the news desk |
| Practical note | `--sage-light` fill, straight 2px gold left rule, `--text-xs` text in `--accent-fg`                 | "A little practical context" in the rail |

### Today's shared pieces (#2918)

Today invented these locally; they now live in `@moss/ui` and Today uses them. A new screen that
needs one uses the shared piece and never copies Today's local rules. Screens own width and margins
only. All text sits at or above the 11px floor.

| Pattern                | Shared piece                                                                                                                                                                             | Replaces                                                                                                                                            |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| Numbered section head  | `<SectionHead number title meta rule align wrap>`, `.jds-section-head`                                                                                                                   | `.tl-head`, `.desk-head`, `.ev-head`                                                                                                                |
| Eyebrow                | `<Eyebrow tone>` (`subtle`, `gold`, `muted`, `accent`, `hero`), bold, 11px                                                                                                               | `.today-hero__eyebrow`, `.well__eyebrow`, `.nw-twnote__eyebrow`, `.ev-tomorrow__eyebrow`                                                            |
| Notes                  | `<Note variant>` (`plan`, `pull`, `practical`), `.jds-note--*`                                                                                                                           | `.tl-note`, `.nw-twnote`, `.cmd-practical`                                                                                                          |
| Text-link buttons      | `<Button variant="link">` (retint with `--btn-link-color`)                                                                                                                               | `.today-hero__link`, `.cmd-next__link`                                                                                                              |
| Clickable row          | `<RowButton className>`, `.jds-rowbtn` (strips the native button look; the screen sets spacing and hover)                                                                                | `.jds-task__main`, `.loose-row__main`, `.ev-done__main`, `.ev-loop__open`, `.ev-tomorrow__item`, `.brief-snapshot__main`, `.plan-review__titlelink` |
| Expand/collapse toggle | `<DisclosureToggle expanded controls className>`, `.jds-disclosure` (sets `aria-expanded` and `aria-controls`; the screen draws the marker)                                              | `.brief-reader__schedule-toggle`, `.brief-reader__callout-disclosure`                                                                               |
| Period stepper         | `<PeriodStepper label previousLabel nextLabel onPrevious onNext disabled>`, `.jds-stepper` (arrow buttons named by the period they open; takes the masthead ink inside a field masthead) | `.fnm-month-step`                                                                                                                                   |

### Hand-built Today buttons (#2918)

Moved onto shared pieces: the hero, meeting and evening-plan text links, Check in, Done, the
evening choice buttons (`chip` look), Plan tomorrow, Chat, the briefing Accept, Dismiss, Reply,
Close and report-picker buttons, Undo and Retry (`link` look), and the medication plus, nudge
dismiss and medications dialog close (`IconButton`, retinted with `--iconbtn-*` variables).

Left as they are:

- Briefing tabs (`brief-reader__tab`). They are true tabs with tab roles, arrow-key movement and
  a panel link, so the shared `Segmented` control would change their look and keyboard behaviour.

Clickable rows and expand/collapse controls now use `RowButton` and `DisclosureToggle`.
The old missing-primitive list tracked closed work; do not create replacements. `DisclosureToggle`
reserves `::after` for its phone hit target, so a visual chevron is an aria-hidden child.

### Known Today defects

Current screen owners must verify wrapped link-row spacing and control behavior at phone widths.
Older warnings about raw-forest notes and absent texture do not describe the current shared
implementation. Today's sage secondary hero text currently clears 4.5:1 in the named themes,
including Teal; its portability to custom palettes remains a separate check.

## Primitives

Import from `@moss/ui`. Full option list in `packages/ui/OPTIONS.md`.

| Group     | Components                                                                                                            |
| --------- | --------------------------------------------------------------------------------------------------------------------- |
| Actions   | `Button`, `ButtonLink`, `IconButton`, `RowButton`, `DisclosureToggle`, `PeriodStepper`, `Menu`, `Segmented`, `Switch` |
| Forms     | `Field`, `FormLabel`, `Select`, `Combobox`                                                                            |
| Structure | `Masthead`, `Card`, `Divider`, `RowIndex`, `Dialog`, `PeekPanel`, `PeekCloseButton`, `HeldBanner`, `SelectionBar`     |
| Status    | `Badge`, `Chip`, `Indicator`, `StatTile`, `InfoTip`, `EmptyState`                                                     |
| Time/data | `AgendaRow`, `DayCell`, `EventChip`, `AllDayChip`, `MonthChip`, `MonthGrid`, `NowLine`, `TodayPill`, `WeatherChip`    |
| Identity  | `Avatar`, `BrandMark`, `CategoryDot`, `LegendSwatch`                                                                  |
| Chat      | `Thread`, `ActivityPeek`, `ChatFreshnessFooter` (from `chat-thread.tsx`)                                              |
| Charts    | `ColumnChart`, `TrendChart`                                                                                           |

- Use a component before a raw `jds-*` class. Use a listed option before adding one.
- Missing a variant? Extend the component's union type in `packages/ui/src/`, then run
  `pnpm build:ui-catalogue`.
- Missing a primitive? Add it to `packages/ui/src/` and `packages/ui/src/styles/`, never to the
  calling screen.
- Charts use the shared ones. `ColumnChart` takes one or two series plus an optional ink marker
  dot; `TrendChart` draws one dated line. Series one is `--steel` and series two is
  `--gold-strong` in every theme, because park themes re-point the accent and accent beside gold
  fails colour-blind separation in dark canyon. A single trend line takes `--accent-meter`.
- Both charts take optional `strong` (full-strength grid and line). `TrendChart` takes `zeroBased`.
  `ColumnChart` takes `tones` (`steel`, `gold`, `in`, `out`); `in` is `--accent-meter` and `out` is
  `--danger`, for money in and out. Defaults are unchanged.
- A chart never holds the only copy of a number. Keep the table on the same screen (a disclosure
  is fine), legend totals for two series, and the readout on hover, tap, focus and arrow keys.

## Interaction contracts

- For long forms, `Dialog scrollBody` keeps the heading and footer visible while only the body scrolls. The default retains whole-dialog scrolling. Use the shared option instead of local sticky-header or footer rules.
- `Dialog` remains inline so footer submit buttons keep their enclosing form. It generates title
  and description ids; an explicit `aria-labelledby` remains supported. Mount it only when open.
  Initial focus stays on an already-focused child, otherwise uses `initialFocusRef`, otherwise
  the dialog surface. Never choose the first destructive button automatically.
- Modal dialogs contain Tab/focus, isolate sibling subtrees with native `inert` and `aria-hidden`,
  lock body scroll, handle Escape and restore a surviving opener. Nested dialogs own their own
  Escape/isolation; cleanup restores previous attributes and scroll state. Newly inserted sibling
  nodes are isolated by a child-list observer. Supported browsers must implement native `inert`.
- Optional `closeLabel` adds a shared, named close button; `closeDisabled` marks pending state.
- `dismissOnEscape` and `dismissOnBackdrop` default true. Pending callers can disable them while
  also guarding their onClose action. `returnFocusRef` supplies an explicit surviving opener.
  A replacement dialog keeps its newly established focus instead of being overwritten by cleanup.
- `PeekPanel` is explicitly nonmodal by default. `modal={true}` requires `onClose`, owns the
  `.cal-peek-scrim` and uses the same lifecycle. Give it `aria-label` or `aria-labelledby`.
  The peek frame (`.cal-peek`, `.cal-peek-scrim`, `.cal-peek__head`, `.cal-peek__x`) is shared
  CSS in `@moss/ui`, so module peeks render the same frame as Calendar. `PeekCloseButton` draws
  the shared close cross and is labelled "Close details" unless the caller passes children or
  an `aria-label`.
- Responsive hosts may use `useDialogLifecycle({ref, enabled, modal, onClose, initialFocusRef,
returnFocusRef, dismissOnEscape, backdropRef})`; attach its returned onKeyDown to the focusable
  surface. A backdrop exception must be an aria-hidden, noninteractive scrim, not a content wrapper.
- `Menu` focuses an enabled item on open, supports Arrow Up/Down, Home/End, Escape and native Tab
  departure. Trigger Enter/Space retain native activation. `triggerContent`, `triggerVariant="content"`
  and `placement="top"` support the account menu without a second keyboard implementation.
  `triggerVariant="button"` draws a secondary button with the visible `triggerContent` and a
  chevron; `triggerLabel` stays the accessible name. Use it for a toolbar action that offers a
  choice, such as Export.
- `Select quiet` drops the box until hover or focus, for a value that is editable in place inside
  a dense table row. Use the default box anywhere the select is the main control.
- `SelectionBar` is a labelled region pinned to the bottom of its scroll container. Render it
  only while rows are selected; it holds the count and the bulk actions.
- Settings `Switch`, `Segmented`, `Avatar` and `Indicator` re-export canonical components. The
  compatibility Badge translates `pine` to `forest`. Settings `Field` accepts `controlId`, `hintId`,
  `errorId`, and `error`; the consumer supplies matching control id/aria-describedby/aria-invalid.
  Field wrappers are neutral by default so an independently labeled control has one label target.
  Use `group` explicitly for multiple independently labeled controls without `controlId`; arbitrary
  children are never automatically relabeled or cloned.
- Shared SectionHead keeps its 25px reference geometry and explicit bold weight; Today retains
  its heavier local heading treatment. RowIndex supplies bottom rules, not a top rule.

## Empty and loading states

- Don't render a section that has nothing useful to say (no "No plan yet" panels).
- Inline, inside a section: one quiet sentence, `role="status"`. The React Today uses
  `.cmd-empty` and `.agenda-clear`. The Rust app uses `.jds-hint`.
- Whole page or panel: `<EmptyState>` (`.jds-empty`) with title, optional description, and buttons
  passed as `actions` (left-aligned, 8px apart). When it stands in for a whole page, the Rust
  `EmptyState` takes `page: true` (`.jds-empty--page`): a large title and the contour art.
  Buttons passed as children land in the same slot, after any `actions`; new code should pass
  `actions`.
- A page that is still loading shows one `.jds-load` line at its top, never a bare spinner.
- A module screen appears once it has drawn its theme, so a dark page never flashes light. If that
  takes longer than 350 ms, the page around it shows `.jds-load` until then.
- No fake counts, no generic placeholder cards.
- Copy is sentence case and reads like the product talking, not documentation. Don't repeat the
  section name already on screen.

## Modules

| Module kind                           | Rule                                                                                      |
| ------------------------------------- | ----------------------------------------------------------------------------------------- |
| First-party (everything in this repo) | Use shared primitives and tokens fully, so every theme works. Module CSS does layout only |
| Third-party (installed)               | May style however it likes                                                                |

- A module's settings are reached by the cog icon in the page header, which the shell draws next to
  the module title when the module declares a settings page. A module never adds its own text
  Settings link.
- The News and Sports modules use the shared story layout. The older React styling
  (`packages/news/src/web/styles/`, `packages/sports/src/web/styles/`, `components-news.css`,
  `components-sports-*.css` apart from `components-sports-module.css`) is not precedent.
- A new module needs agreed mockups naming the primitives each screen uses before it is built.
  See `docs/DEVELOPMENT_STANDARDS.md`.

## Don'ts

- No coloured left edge on a card, panel or row, at rest or on hover. Task priority is a dot and a
  calendar event uses its fill. The 2px gold rule on pull and practical notes is the one exception.
- No text below 11px.
- No text colour under 4.5:1 (3:1 for large text) on any surface it sits on, in any theme or mode.
- No monospace outside real code.
- No serif.
- First-party code: no raw colours (hex, `rgb()`, `rgba()`) outside `tokens.css`.
- No invented `jds-*` classes. An undefined class renders as nothing, silently.
- No unstyled shadcn, Radix or Tailwind-default primitives.
- No soft drop shadows to separate flat surfaces.
- No angled stripe or hatch textures, literal park illustrations, landscapes, seals or mascots.
- No lucide `Sparkles` icon (lint-enforced).

## Checks

| Command                        | Catches                                                                     |
| ------------------------------ | --------------------------------------------------------------------------- |
| `pnpm check:design-tokens`     | App and shared-UI colour literals; undefined `var(--x)` references          |
| `pnpm check:ui-classes`        | Undefined public classes and bounded module-local hooks                     |
| `pnpm check:ui-catalogue`      | Stale `OPTIONS.md` / `catalogue.json`                                       |
| `pnpm check:migrated-sections` | Raw `jds-*` classes in migrated screens where a `@moss/ui` component exists |

The module-local class check currently enrolls News, Sports, Workshop, Backtrack, Meetings and
Finance. It checks direct JSX `className` attributes with literal/conditional/template/array expressions against that
module's own styles plus shared UI/host styles; a sibling module cannot supply its definitions.
Finance's static `MODULE_STYLES` contract is included. Unknown dynamic expressions fail;
finite dynamic domains and intentionally nonvisual test hooks need exact source-path contracts
with reasons, never blanket file/prefix exemptions. This is not a universal CSS reachability,
rendered-style or third-party-module validator. JSX object spreads, other props and runtime
`classList` updates are outside this bounded check. Finite dynamic contracts are reviewed
declarations, not inferred runtime guarantees.
