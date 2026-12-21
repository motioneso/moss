# Guided Google setup, masked sign-in and browser takeover

- **Date:** 2026-12-20
- **Status:** Draft for Ben's approval. No product code until approved.
- **Task:** JS-740
- **Builds on:** JS-729 (PR 4814, Personal-mode Google Calendar connect),
  [Gmail connect and push options](2026-12-17-gmail-connect-and-push-options.md),
  [Moss Computer](2026-10-23-moss-computer-persistent-desktop.md) §2 and §21,
  [Moss as agent harness](2026-12-18-moss-as-agent-harness-design.md) §3.5.

## 1. Problem

- A non-technical person cannot connect Google Calendar today without reading Google Cloud
  Console. The current Connect Google screen is five lines of text and two links.
- An app left in Google's "Testing" status loses its sign-in every 7 days.
- Sites with no connector (shops, utilities, school portals) need a sign-in, a terms click or a
  bot check that only the person can do. Moss has no safe way to hand that over.

## 2. Outcome

| Part                     | What the person gets                                                                                                                                                                  |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Google setup wizard   | One step per screen, a direct link to each Google page, a picture of where to click, a box for what to copy back. Ends with a working Calendar connection that does not lapse weekly. |
| B. Masked password entry | The agent's browser reaches a login form. Moss shows a secure box naming the site. The person types; the agent never sees the value.                                                  |
| C. Live takeover         | The person watches the agent's browser and takes the mouse and keyboard for a sign-in, terms page or bot check, then hands control back.                                              |

## 3. Google facts the design rests on

Checked against Google's pages on 2026-12-20 (quotes in the proof artifact).

| Fact                                                                                                                                                                                | Source                                                                             |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| External apps in "Testing" get refresh tokens that expire in 7 days                                                                                                                 | [OAuth 2.0 overview](https://developers.google.com/identity/protocols/oauth2)      |
| "Personal mode apps do not require OAuth app verification, are not subject to the OAuth user cap or 7-day test user token expiration, and do not display the unverified app screen" | [Audience](https://support.google.com/cloud/answer/15549945)                       |
| Personal mode is chosen once; existing External apps "cannot be switched to Personal"; other accounts get `client_user_mismatch`                                                    | same                                                                               |
| "In production" starts when the person presses **Publish app**; an unverified app shows the unverified-app screen and is "limited to 100 new users"                                 | same; [Unverified apps](https://support.google.com/cloud/answer/7454865)           |
| A personal-use app ("fewer than 100 people, all known personally to you") is not a "production" app for verification purposes                                                       | [OAuth policies](https://developers.google.com/identity/protocols/oauth2/policies) |
| "A developer must not direct a Google OAuth 2.0 authorization request to an embedded user-agent under the developer's control"                                                      | same                                                                               |

**Why the wizard cannot run Google inside Moss.** Moss's desktop app is a webview, and any
browser Moss drives is "an embedded user-agent under the developer's control". Google blocks both
for sign-in. Each Google step therefore opens in the person's own browser, and Moss only shows
the instructions beside it.

## 4. Invariants

1. **Secrets never reach the agent.** A typed password, one-time code, Client secret or Google
   token never enters a model prompt, chat turn, tool result, screenshot sent to a model, log,
   job payload or export. The repo rule on security claims applies: each leak route in §7.3 needs
   a test seen failing with its guard removed.
2. **Owner only.** A wizard run, a secure-entry box and a takeover session belong to one person.
   No admin can open, watch or answer another person's.
3. **The person's own browser for Google.** Moss never opens Google sign-in or Cloud Console
   in its webview or in an agent-driven browser (§3).
4. **One driver at a time.** During takeover the agent issues no browser input. Control returns
   only on the person's explicit press (Moss Computer §21).
5. **The agent hands over, never solves.** Bot checks, terms, age or identity statements and
   "I am not a robot" boxes always go to the person.
6. **Feedback renders from the record.** Wizard progress, "entered", "your turn" and "back to
   Moss" come from stored state, never from model text.
7. **No new required setting.** Nothing here needs a hand-edited file or environment variable.
8. **Provider-agnostic.** Parts B and C are browser features, not tied to a model.

## 5. Existing seams

| Seam                       | Where                                                                                                                                                      | Gives                                                                                                                                          | Gap                                                                   |
| -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| Connect Google screen      | `modules/connectors/ui/src/google.rs:19` (`GoogleConnect`), steps at `:42-58`                                                                              | Personal-mode steps, Client ID and secret boxes (secret is a password box, `:74`), JSON file load (`:80`), paste-back of the localhost address | Text only. No per-step screens, pictures or progress. No Publish path |
| Google links               | `google.rs:6-10`                                                                                                                                           | Personal page, Calendar API, Gmail API links                                                                                                   | No project, audience or client links for the Publish path             |
| Consent and token exchange | `modules/connectors/host/src/google.rs:26` (`LOOPBACK_REDIRECT = http://localhost:1`), `:248` (`build_auth_url_for_scopes`), `:420` (calendar-only scopes) | Works when the server is remote, because Google redirects the person's own browser                                                             | None for Part A                                                       |
| Refusal messages           | `host/src/google.rs:318` (`authorize_refusal_message`)                                                                                                     | Plain text for `client_user_mismatch`, `access_denied`, `admin_policy_enforced` and more                                                       | No "your Testing app expired" message pointing at the wizard          |
| App map                    | `modules/connectors/moss.module.json` feature `connectors.google-connect` (6 error codes), setting `connectors.connections`                                | Declares the flow and its errors                                                                                                               | New wizard steps and errors not declared                              |
| Secret type                | `rust-spike/safety-core/src/secret.rs:18`, `:64`                                                                                                           | `Secret` cannot be printed, serialized or cloned                                                                                               | None                                                                  |
| Approval cards             | `rust-spike/shell/app/src/chat_approvals.rs:18` (`Action`), `:54` (`Book`)                                                                                 | Pending ask-the-person records in chat                                                                                                         | No "secure entry" or "your turn" kind                                 |
| Outlook helper browser     | `modules/connectors/host/src/outlook_scan.rs:1-4`, `:66`                                                                                                   | A loopback-only helper browser per person; stops with `sign-in-needed`                                                                         | Person must sign in outside Moss. No takeover                         |
| Host browser port          | `rust-spike/module-host/src/browser/mod.rs:1-4`, `:72`                                                                                                     | Renders one confirmed page with no network, returns evidence                                                                                   | Not interactive. Cannot sign in. Not an agent browser                 |
| Agent sign-in hand-off     | `rust-spike/shell/app/src/agent_signin.rs:1-2`                                                                                                             | Pattern for letting only an allowlisted address leave a terminal                                                                               | Terminal only                                                         |
| Moss Computer              | Spec §2 decisions 6 and 8, §21; qualified isolated on 2026-10-23 (r11)                                                                                     | Agreed takeover rules: watch, take over, agent paused, explicit return                                                                         | Docker/noVNC, TypeScript era, not in the Rust app                     |

**Not found:** the Rust app has no agent-driven, network-enabled browser for general sites. Parts
B and C need one. §8 ranks where it comes from.

## 6. Part A: Google setup wizard

### 6.1 Paths

| Path                                   | Who                                                                                      | Result                                                                          |
| -------------------------------------- | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| **Personal app** (recommended default) | New setup, personal Gmail account                                                        | No warning screen, no 7-day expiry, only this account can sign in               |
| **Publish an existing app**            | Someone already on a Testing app, or a Google account where the Personal page is refused | Unverified-app warning at each sign-in, no 7-day expiry, then one fresh sign-in |

The wizard asks one question first: "Have you made a Google app for Moss before?" Yes leads to
Publish; No leads to Personal. Personal-mode limits that are still unproven (Q1) decide whether
Publish also becomes the fallback when Personal fails.

### 6.2 Personal path steps

| #   | Screen says                                                                              | Link                                                                 | Person copies back                      |
| --- | ---------------------------------------------------------------------------------------- | -------------------------------------------------------------------- | --------------------------------------- |
| 1   | Sign in to Google in your usual browser as the account you are connecting                | —                                                                    | —                                       |
| 2   | Open Google's Personal app page                                                          | `console.cloud.google.com/auth/overview/personal`                    | —                                       |
| 3   | Pick **Desktop app**, tick the terms, press **Continue**                                 | same page                                                            | —                                       |
| 4   | Copy the Client ID and Client secret, or download the file. Google shows the secret once | same page                                                            | Client ID, Client secret (or JSON file) |
| 5   | Turn on the Google Calendar API (and Gmail API if mail is not on an app password)        | `console.cloud.google.com/apis/library/calendar-json.googleapis.com` | —                                       |
| 6   | Press **Sign in with Google**. Approve. The last page will not load; copy its address    | consent address Moss builds                                          | localhost address                       |
| 7   | Done: shows the account, "Calendar connected" and the first sync time                    | —                                                                    | —                                       |

### 6.3 Publish path steps

| #   | Screen says                                                                                      | Link                                     | Person copies back |
| --- | ------------------------------------------------------------------------------------------------ | ---------------------------------------- | ------------------ |
| 1   | Open your Google project's Audience page                                                         | `console.cloud.google.com/auth/audience` | —                  |
| 2   | Under **Publishing status**, press **Publish app**, then **Confirm**. Skip verification          | same                                     | —                  |
| 3   | Check the status now reads **In production**                                                     | same                                     | —                  |
| 4   | Sign in again. Your old sign-in still expires 7 days after it was made                           | consent address                          | localhost address  |
| 5   | Expect a "Google hasn't verified this app" screen. Press **Advanced**, then **Go to (your app)** | —                                        | —                  |

A person with no project yet on this path also gets create-project, branding and client steps.
That longer list is written in the mockup phase only if Q1 makes Publish a fallback for new users.

### 6.4 Screen layout

- One step per screen, numbered, with Back and Next. Progress shows "Step 3 of 7".
- Each step: one sentence, a cropped screenshot with the button circled, an **Open in browser**
  button, and the paste box when the step needs one.
- The Client secret box stays a password box. The JSON file stays an option.
- Progress is saved per person, so leaving and returning resumes at the same step.
- Remote server: nothing changes, because every Google page opens in the person's own browser
  and the paste-back carries the code.
- Phone: Q4.

### 6.5 Screenshots

- Captured by Ben or a throwaway Google account, never by an agent signed in as Ben. Agents may
  not create Google projects (JS-729 rule).
- Cropped to the control, with account email, project id, Client ID and secret blurred before
  commit. The repo is public.
- Stored as module UI assets, each tagged with its capture date.
- Google moves buttons. A "This page looks different" link on each step records which step and
  shows the text-only instructions. A quarterly recapture task keeps them current (Q5).

### 6.6 Recovery

- A Testing-app sign-in that expires (`invalid_grant` after 7 days) shows "Your Google sign-in
  lapsed because the app is still in Testing" and opens the Publish path at step 1.
- `client_user_mismatch` and `admin_policy_enforced` keep their current messages, plus an
  **Open setup guide** button.

### 6.7 Phase 2 option: Chrome extension overlay

- A Moss extension, limited to `console.cloud.google.com`, outlines the next button on the real
  Console page and shows the step text beside it.
- It never reads or carries the Client secret. The person still copies into Moss.
- Costs a one-time $5 Chrome Web Store fee and the normal review. Chrome only.
- Built only if the screenshot wizard shows people getting stuck (kill gate K2).

## 7. Part B: masked password entry

### 7.1 Flow

1. The agent's browser reaches a page with a password field. The agent calls one tool,
   `request_secure_entry`, naming the field and the kind (password, one-time code).
2. The browser service records the page's origin itself. The agent cannot set it.
3. Moss shows a **Secure sign-in** card to the owner: site origin, favicon, a masked box and
   **Enter** / **I'll do it myself** (which starts Part C).
4. The person types. The value goes from the Moss screen straight to the browser service over the
   owner's session, which types it into that field with browser input events.
5. The tool result is only `{"entered": true}` or `{"declined": true}`.
6. The person presses **Sign in** on the card, or the agent presses the page's submit button.
7. The card closes when the page leaves the form, or after 5 minutes.

Saving a password for reuse is out of scope (Q3).

### 7.2 While a secret sits in a field

From the moment the value is typed until the page navigates away from that form, the agent's
browser tools are **frozen** except navigation-free waiting. No screenshot, page read, script,
typing, or network log. A frozen call returns `"secure entry in progress"`.

### 7.3 Every route a secret could reach the agent

| Route                        | Guard                                                                                   | Test that must fail with the guard removed                               |
| ---------------------------- | --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| Screenshot or watch frame    | Tools frozen (§7.2); password fields render as dots anyway                              | Agent screenshot during entry returns the frozen error                   |
| Page snapshot or field value | Frozen; after unfreeze, snapshots blank every password field value and the filled field | Snapshot after entry contains no typed characters                        |
| Running a script in the page | Frozen; after unfreeze, script tool refused on that origin while a filled field exists  | Script reading `input.value` is refused                                  |
| Network capture              | Agent gets no request-body capture tool; browser logging off                            | Grep of every agent-visible tool result for the test value finds nothing |
| Saved-password autofill      | Browser password manager off in the agent profile                                       | Profile flag asserted at launch                                          |
| Logs                         | Value held only in `Secret` (`safety-core/src/secret.rs:18`)                            | Log scan for the test value finds nothing                                |
| Chat and approvals           | Card result is a flag, never the value                                                  | Chat record contains no test value                                       |
| Job payloads                 | Entry never runs in a job; route call only                                              | Job payload schema has no value field                                    |
| Model prompt                 | Follows from the rows above                                                             | End-to-end run with a marker value; marker absent from every prompt sent |

**Known limits.** The site's own page scripts see the password; that is the sign-in working. After
sign-in the agent uses the session cookie, so it can act as the person on that site. Before entry
the card states the origin so the person can refuse a look-alike site.

## 8. Part C: live takeover

### 8.1 Behaviour (from Moss Computer §21)

- **Watch:** a live view of the agent's browser beside the chat. The agent keeps working.
- **Take over:** the person presses **Take control**. Agent input stops at once; its calls return
  `"person has control"`. A bar shows "You have control" and **Hand back to Moss**.
- **Hand back:** explicit press only. The agent then re-reads the page before acting.
- **Asked for:** the agent calls `request_takeover` with a reason (sign-in, terms, bot check,
  other). Moss shows a **Your turn** card. The agent waits.
- Leaving or disconnecting keeps control with the person until they return or 15 minutes pass,
  then the run stops and says so.
- The same §7.3 table applies while the person has control: agent tools stay frozen.

### 8.2 Where the agent browser comes from (decision fork, Q2)

| Option                                                                                                                   | For                                                                                                                                                                                                                                              | Against                                                                              |
| ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------ |
| **A. A Chromium helper per person, driven over the browser's debugging protocol, like the Outlook helper** (recommended) | Runs inside the Rust app on Linux, macOS and Windows. Live view and takeover use the browser's own screencast and input events, sent over the owner's existing secure session. Reuses the Outlook helper's loopback rules (`outlook_scan.rs:26`) | New work: screencast relay, input relay, freeze logic                                |
| B. Moss Computer desktop with noVNC                                                                                      | Takeover design already agreed; a full desktop handles file pickers and pop-ups                                                                                                                                                                  | Docker and Linux bound, TypeScript-era, not in the Rust app, heavier on each install |

Steelman of B: a whole desktop covers sites that open native dialogs, and its takeover viewer is
already qualified. It loses on reach, because the Rust app ships to Windows and macOS where Docker
is not assumed.

### 8.3 Google sign-in inside the agent browser

Google is reported to refuse sign-in from browsers it judges automated ("This browser or app may not be secure"). This spec has not tested it. If it holds for option A, Google
accounts stay on connectors and Part A, and Parts B and C serve other sites. Kill gate K1 measures it.

## 9. App map

Every phase updates the app map in the same PR.

| Phase | Entries                                                                                                                                                                                       |
| ----- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1     | `connectors.google-connect`: description names both paths and the step screens; new error `google-testing-expired` with remediation "Open setup guide"; `connectors.connections` setting text |
| 2     | New feature `browser.secure-entry` with errors `secure-entry-expired`, `secure-entry-declined`, `secure-entry-origin-changed`                                                                 |
| 3     | New feature `browser.takeover` with errors `takeover-timed-out`, `takeover-not-owner`; any new Rust screen added to the route list in `tests/unit/app-map-integrity.test.ts:119`              |

The owning manifest for Phases 2 and 3 is decided with Q2.

## 10. Phased plan

| Phase | Builds                                                                                                                                 | Proof (live, real UI)                                                                                                   | Kill gate                                                                                          |
| ----- | -------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| 0     | Mockups of every wizard screen (both paths), the Secure sign-in card and the takeover bar, using the design-system skill; Ben approves | Mockup links                                                                                                            | —                                                                                                  |
| 1     | Part A wizard in the connectors UI, saved progress, Publish path, expiry message                                                       | Ben (or a throwaway account) runs the Personal path end to end on a test copy; Calendar syncs; screenshots of each step | **K2:** if Ben completes it unaided in one sitting, the extension stays parked                     |
| 2a    | Agent browser (option from Q2), no secrets yet                                                                                         | Agent opens and reads a public site on a test copy                                                                      | **K1:** try Google sign-in by takeover in it. If refused, record it and keep Google out of B and C |
| 2b    | Part B secure entry with the §7.3 guards                                                                                               | Sign in to a test login page on a scratch server with a marker password; marker absent from every agent-visible output  | Any guard test that does not fail with its guard removed stops the phase                           |
| 3     | Part C watch and takeover                                                                                                              | Take over mid-run, tick a test bot-check box, hand back; agent resumes                                                  | —                                                                                                  |

Phase 1 ships alone and is judged before Phase 2 is planned in detail. Owner of each kill gate:
Ben.

Every verification command in the later plan is written unpiped, for example:

```bash
cargo test -p moss-connectors-ui > "$LOG" 2>&1; echo "EXIT=$?"   # expect EXIT=0
```

## 11. Out of scope

- A Moss-owned, Google-verified app.
- Saving site passwords or connecting a password manager (Q3).
- Solving bot checks automatically.
- Payments in the agent browser.

## 12. Open questions for Ben

1. **Which Google path is the default?** Recommendation: Personal first, Publish for anyone on an
   existing Testing app. Your 2026-12-20 note says Publish; JS-729 shipped Personal on 2026-12-19
   and nobody has yet run a real Personal setup, so whether Google allows the Calendar scope there
   without a warning, and whether the token survives past 8 days, is still unproven.
2. **Where does the agent browser come from?** Recommendation: option A, a per-person Chromium
   helper in the Rust app (§8.2).
3. **Save site passwords?** Recommendation: not now. Each sign-in is typed fresh; the browser keeps
   the session cookie.
4. **Phone:** recommendation: the wizard opens on a phone but says "best on a computer" at the
   copy steps; secure entry and takeover work on the phone.
5. **Who recaptures screenshots when Google changes the Console?** Recommendation: each "This page
   looks different" report opens a task; Ben, or a throwaway Google account, recaptures. Agents
   cannot open the Console as Ben, so they cannot check drift themselves.
