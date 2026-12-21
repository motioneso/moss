# Guided Google setup, masked sign-in and browser takeover

- **Date:** 2026-12-20
- **Status:** Amended 2026-12-20 (JS-747) with Ben's finalized decisions (§12). No product code until
  Phase 0b mockups are approved.
- **Task:** JS-740 (amended by JS-747)
- **Builds on:** JS-729 (PR 4814, Personal-mode Google Calendar connect),
  [Gmail and Google Calendar full control](2026-12-19-gmail-calendar-full-control-design.md)
  (JS-745, Gmail moves to the Google OAuth app),
  [Gmail connect and push options](2026-12-17-gmail-connect-and-push-options.md),
  [Email read on arrival](2026-12-17-email-on-arrival-design.md),
  [Moss Computer](2026-10-23-moss-computer-persistent-desktop.md) §2 and §21,
  [Moss as agent harness](2026-12-18-moss-as-agent-harness-design.md) §3.5.

## 1. Problem

- A non-technical person cannot connect Gmail and Google Calendar today without reading Google
  Cloud Console. The current Connect Google screen is five lines of text and three links.
- An app left in Google's "Testing" status loses its sign-in every 7 days.
- Moving Gmail onto the Google OAuth app (JS-745) removes the app-password IMAP IDLE watcher, so a
  new user also needs guided setup for Gmail push notifications and Moss's recommended mail,
  calendar, briefing, and alert settings instead of hunting across six settings screens.
- Sites with no connector (shops, utilities, school portals) need a sign-in, saved site credentials,
  a terms click, or a bot check that only the person can do. Moss has no safe way to hand that over
  without exposing passwords to the agent.

## 2. Outcome

| Part                                            | What the person gets                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Desktop Google setup wizard, push & settings | One step per screen on desktop, a direct link to each Google page, a picture of where to click, and a box for what to copy back. Defaults straight to **Production (unverified)** (no 7-day expiry), connects Gmail and Google Calendar, walks through **Gmail push** setup (Pub/Sub pull / `users.watch`, with fast polling fallback), and finishes by configuring **recommended in-app settings**. Phase 0a proves token lifetime and push auth on a real account (§10). |
| B. Masked password entry & encrypted site vault | The agent's browser reaches a login form. Moss shows a secure box naming the verified site origin. The person types fresh or fills a saved site password from Moss's encrypted vault; the agent never sees the raw password.                                                                                                                                                                                                                                               |
| C. Live takeover                                | The person watches the agent's browser (a per-person Chromium managed by the Rust app) and takes the mouse and keyboard for a sign-in, terms page, or bot check, then hands control back.                                                                                                                                                                                                                                                                                  |

## 3. Google facts the design rests on

Read on Google's pages on 2026-12-17 and 2026-12-20 (cross-checked with
[Gmail connect and push options](2026-12-17-gmail-connect-and-push-options.md) and
[Email read on arrival](2026-12-17-email-on-arrival-design.md)).

| Fact                                                                                                                                                                                                                                                | Source                                                                                                                                                                                                              |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A project in "Testing" "is issued a refresh token expiring in 7 days"                                                                                                                                                                               | [OAuth 2.0 overview](https://developers.google.com/identity/protocols/oauth2)                                                                                                                                       |
| "In production" starts after "selecting the Publish app button"; an unverified app shows the unverified-app screen and is "limited to 100 new users"                                                                                                | [Audience](https://support.google.com/cloud/answer/15549945); [Unverified apps](https://support.google.com/cloud/answer/7454865)                                                                                    |
| A personal-use app ("fewer than 100 people, all of whom are known personally to you") does not need to submit for verification                                                                                                                      | [OAuth policies](https://developers.google.com/identity/protocols/oauth2/policies); [Restricted scopes](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification) |
| "Personal mode apps do not require OAuth app verification, are not subject to the OAuth user cap or 7-day test user token expiration, and do not display the unverified app screen"                                                                 | [Audience](https://support.google.com/cloud/answer/15549945)                                                                                                                                                        |
| Personal mode is chosen once; existing External apps "cannot be switched to Personal"; other accounts get `client_user_mismatch`                                                                                                                    | same                                                                                                                                                                                                                |
| "A developer must not direct a Google OAuth 2.0 authorization request to an embedded user-agent under the developer's control"                                                                                                                      | [OAuth policies](https://developers.google.com/identity/protocols/oauth2/policies)                                                                                                                                  |
| Gmail `users.watch` requires a Cloud Pub/Sub topic in the **same Google Cloud project** as the OAuth client, `roles/pubsub.publisher` granted to `gmail-api-push@system.gserviceaccount.com`, and renewal at least every 7 days (daily recommended) | [Gmail users.watch](https://developers.google.com/workspace/gmail/api/reference/rest/v1/users/watch); [Gmail push guide](https://developers.google.com/workspace/gmail/api/guides/push)                             |
| Cloud Pub/Sub Pull / StreamingPull works over an outbound connection with no public HTTPS endpoint; Push subscriptions require a public webhook                                                                                                     | [Pub/Sub pull & push](https://cloud.google.com/pubsub/docs/push)                                                                                                                                                    |
| Google Cloud's Always Free tier (10 GiB/month for Pub/Sub; a personal mailbox uses <15 MiB/month) requires a Cloud Billing account on file                                                                                                          | [Google Cloud Free Tier](https://cloud.google.com/free/docs/free-cloud-features)                                                                                                                                    |
| Gmail push notifications carry only `{emailAddress, historyId}` (no message text) and "might be delayed or dropped", so a fallback history poll is still required                                                                                   | [Gmail push guide](https://developers.google.com/workspace/gmail/api/guides/push)                                                                                                                                   |
| Gmail IMAP `IDLE` over OAuth (`XOAUTH2`) requires no Cloud Billing, but requires the full-mailbox `https://mail.google.com/` scope and OAuth IMAP sessions last ~1 hour                                                                             | [XOAUTH2](https://developers.google.com/workspace/gmail/imap/xoauth2-protocol); [IMAP and SMTP](https://developers.google.com/workspace/gmail/imap/imap-smtp)                                                       |

**Why the wizard cannot run Google inside Moss.** Moss's desktop app is a webview, and any
browser Moss drives is "an embedded user-agent under the developer's control". Google blocks
both for sign-in. Each Google step therefore opens in the person's own browser, and Moss only
shows the instructions beside it.

## 4. Invariants

1. **Secrets never reach the agent.** A typed password, saved site password, one-time code,
   Client secret, Pub/Sub subscriber key, or Google token never enters a model prompt, chat turn,
   tool result, screenshot sent to a model, log, job payload, or user export. Saved site passwords
   are encrypted at rest with AES-256-GCM (`SecretCipher`, `rust-spike/safety-core/src/secret.rs:116`)
   and injected directly by the host/browser service; the agent never reads or receives a raw
   password. The Option A agent browser exposes **no arbitrary page-JavaScript execution tool** to
   the agent (structured `http`/`https`-only navigation, accessibility snapshot, click, and
   non-secret input only; `javascript:`, `data:`, `blob:`, and `file:` URLs are refused),
   preventing pre-injected exfiltration scripts. The repo rule on security claims applies: each
   leak route in §7.3 needs a test seen failing with its guard removed.
2. **Owner only.** A wizard run, saved site credential, secure-entry box, and takeover session
   belong to one person under PostgreSQL row-level security (`owner-only`). No admin can open,
   read, watch, fill, or answer another person's.
3. **Origin-, field-, and form-bound vault fill.** A saved site password may only be filled into a
   visible `<input type="password">` element on a page whose browser-verified origin (scheme, host,
   and port) exactly matches the stored credential's origin, and whose enclosing form's resolved
   target (`form.action` / submit `formaction`, if inside a form) targets that same origin, and
   only after the owner confirms on the Secure sign-in card. The agent cannot supply or override
   the origin, field type, or form destination.
4. **The person's own browser for Google.** Moss never opens Google sign-in or Cloud Console
   in its webview or in an agent-driven browser (§3).
5. **One driver at a time.** During takeover the agent issues no browser input. Control returns
   only on the person's explicit press (Moss Computer §21).
6. **The agent hands over, never solves.** Bot checks, terms, age or identity statements, and
   "I am not a robot" boxes always go to the person.
7. **Feedback renders from the record.** Wizard progress, push health, applied settings, "entered",
   "your turn", and "back to Moss" come from stored state, never from model text.
8. **No new required setting.** Nothing here needs a hand-edited file or environment variable.
9. **Provider-agnostic.** Parts B and C are browser features, not tied to a model.

## 5. Existing seams

All paths and line numbers verified in `~/Jarv1s`.

| Seam                              | Where                                                                                                                                                                                                                                                                                  | Gives                                                                                                                                                                     | Gap                                                                                                                            |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| Connect Google screen             | `modules/connectors/ui/src/google.rs:20` (`GoogleConnect`), steps at `:42-58`, button "Open consent screen" at `:82`                                                                                                                                                                   | Personal-mode steps, Client ID and secret boxes (secret is a password box, `:74`), JSON file load (`:80`), paste-back of the localhost address                            | Text only. Personal-first copy. No per-step screens, pictures, progress, Production Publish path, push setup, or settings step |
| Google links                      | `modules/connectors/ui/src/google.rs:6-10`                                                                                                                                                                                                                                             | Personal page, Calendar API, Gmail API links                                                                                                                              | No project, branding, client, audience, billing, or Pub/Sub links                                                              |
| Consent and token exchange        | `modules/connectors/host/src/google.rs:26` (`LOOPBACK_REDIRECT = http://localhost:1`), `:27-31` (`CALENDAR_SCOPES`, `SCOPES`), `:248` (`build_auth_url_for_scopes`), `:419` (`calendar_only`)                                                                                          | Works when the server is remote, because Google redirects the person's own browser; requests `gmail.modify` + `calendar`                                                  | No `users.watch` call, optional `pubsub` OAuth scope / subscriber key handling, or push subscription config                    |
| Refusal messages                  | `modules/connectors/host/src/google.rs:318` (`authorize_refusal_message`), `:343` (`token_refusal_message`, `invalid_grant` at `:348`)                                                                                                                                                 | Plain text for `client_user_mismatch`, `access_denied`, `admin_policy_enforced` and more                                                                                  | Expired Testing sign-in looks the same as a removed one; copy still assumes Personal mode                                      |
| Host push watcher precedent       | `modules/connectors/host/src/imap_idle.rs:1-7` (`ImapIdleManager`)                                                                                                                                                                                                                     | Supervised host-side outbound watcher pattern (reconcile active accounts, backoff, clean shutdown, metadata-only sync triggers)                                           | Covers IMAP IDLE only; no Gmail Pub/Sub StreamingPull/Pull watcher or daily `users.watch` renewal yet                          |
| App map                           | `modules/connectors/moss.module.json` feature `connectors.google-connect` (7 error codes, `google-sign-in-needed` at `:426`), setting `connectors.connections` (`:999`)                                                                                                                | Declares the connect flow, errors, and Connections screen                                                                                                                 | Wizard steps, Production default, push setup/health, and setup-guide remedy not declared                                       |
| In-app settings surfaces          | `packages/shared/src/app-map-rust-settings.ts` (`/settings/profile`, `/settings/alerts`), `modules/email/ui/src/views.rs`, `modules/email/moss.module.json`, `modules/calendar/moss.module.json`, `modules/briefings/moss.module.json`, `rust-spike/shell/app/src/ask_first_routes.rs` | Owner-scoped APIs for time zone/clock, account grants, email chat alerts/quiet hours/briefings/task capture, calendar planning, briefings, alerts, and ask-first switches | Scattered across six pages; no curated "Recommended settings" wizard step                                                      |
| Secret & cipher types             | `rust-spike/safety-core/src/secret.rs:18` (`Secret`), `:64` (`assert_not_impl_any!`), `:116` (`SecretCipher`)                                                                                                                                                                          | Non-printable/non-serializable/zeroized `Secret` plus AES-256-GCM `SecretCipher` envelopes at rest                                                                        | Front-end inputs hold plain strings (`google.rs:24`); no `app.browser_site_credentials` table or vault-fill flow yet           |
| Approval cards                    | `rust-spike/shell/app/src/chat_approvals.rs:18` (`Action`), `:59` (`Book`)                                                                                                                                                                                                             | Pending ask-the-person records in chat                                                                                                                                    | No "secure entry / vault fill" or "your turn" kind                                                                             |
| Outlook helper browser            | `modules/connectors/host/src/outlook_scan.rs:1-4`, `:26`, `:66`                                                                                                                                                                                                                        | A helper program per person, reached only over loopback, that stops with `sign-in-needed`                                                                                 | Person must sign in outside Moss. No takeover                                                                                  |
| Browser debugging-protocol client | `rust-spike/module-host/src/browser/cdp.rs:1-4`                                                                                                                                                                                                                                        | Talks to Chromium over its debugging pipe                                                                                                                                 | Used only by the no-network renderer                                                                                           |
| Browser launcher                  | `rust-spike/module-host/src/browser/launch.rs:1-6`                                                                                                                                                                                                                                     | Starts pinned Chromium under `bwrap` in a namespace with no network                                                                                                       | Linux only, and deliberately offline                                                                                           |
| Host browser port                 | `rust-spike/module-host/src/browser/mod.rs:1-4`, `:72`                                                                                                                                                                                                                                 | Renders one confirmed page, returns evidence                                                                                                                              | Not interactive. Cannot sign in. Not an agent browser                                                                          |
| Agent sign-in hand-off            | `rust-spike/shell/app/src/agent_signin.rs:1-2`                                                                                                                                                                                                                                         | Pattern for letting only an allowlisted address leave a terminal                                                                                                          | Terminal only                                                                                                                  |
| Moss Computer                     | Spec §2 decisions 6 and 8, §21                                                                                                                                                                                                                                                         | Agreed takeover rules: watch, take over, agent paused, explicit return                                                                                                    | Rules only. Docker/noVNC, TypeScript era, not in the Rust app; superseded by Option A (§8.2)                                   |

**Not found:** the Rust app has no agent-driven, network-enabled per-person Chromium launcher yet
(Option A selected, §8.2), no Gmail Pub/Sub pull watcher / `users.watch` renewal job yet (§6.4),
and no encrypted site-password vault table or UI yet (§7).

## 6. Part A: Desktop Google setup wizard, Gmail push, and recommended settings

### 6.1 Paths

| Path                                     | Who                                                                                           | Result                                                                                                                                                    |
| ---------------------------------------- | --------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Production, unverified** (**default**) | Every new setup, and anyone upgrading an existing Testing app                                 | Covers Gmail (`gmail.modify`) + Calendar (`calendar`), no 7-day expiry, same project supports Cloud Pub/Sub, unverified-app click-through once at sign-in |
| **Personal app** (secondary / existing)  | Someone who already made a Personal app via earlier Moss (JS-729) and only needs to reconnect | No warning screen, no 7-day expiry, locked to the single creating account; Pub/Sub support unverified (see §6.4)                                          |

The wizard opens with one question: **"Have you made a Google app for Moss before?"**

- **No** (default) → **Production (unverified)** path from Step P1 (§6.2), then Gmail push (§6.4),
  then Recommended settings (§6.5).
- **Yes, an older Testing app** → The wizard checks whether Moss already has a stored Client ID
  and secret; if missing, it visits Step P3 first so the person can paste or load them. Otherwise
  it starts at Step P4 (§6.2) to confirm both the Calendar API and Gmail API are enabled,
  publishes that project at Steps P5–P6, does a fresh sign-in at P7–P8, then continues to Gmail
  push (§6.4) and Recommended settings (§6.5).
- **Yes, a Personal app** → Reconnect via §6.3, then Gmail push (§6.4, or offer to switch to a
  Production project if Personal blocks Pub/Sub) and Recommended settings (§6.5).

Direct links below are Google Cloud Console addresses. This spec checked via HTTP HEAD that each
API library link answers `200` and each Console workflow link redirects to Google's sign-in page
(`accounts.google.com/ServiceLogin`). The exact screen behind each is confirmed when screenshots are
captured in Phase 0b.

### 6.2 Default path: Production (unverified)

| #   | Screen says                                                                                                                                                                                 | Link                                                                                                                                  | Person copies back                      |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| P1  | Sign in to Google in your usual browser as the account you are connecting, then create a project named **"Moss"**                                                                           | `console.cloud.google.com/projectcreate`                                                                                              | —                                       |
| P2  | Open Google Auth Platform and press **Get started**. App name **"Moss"**, your email as support and contact email, Audience **External**, agree, **Create**                                 | `console.cloud.google.com/auth/overview`                                                                                              | —                                       |
| P3  | Create a client: type **Desktop app**, name **"Moss"**, **Create**. Copy the Client ID and Client secret, or download the JSON file (Google shows the secret once)                          | `console.cloud.google.com/auth/clients/create`                                                                                        | Client ID, Client secret (or JSON file) |
| P4  | (Existing Testing app starts here if Moss already has its Client ID and secret; otherwise P3 first.) Turn on both the **Google Calendar API** and the **Gmail API** for your "Moss" project | `console.cloud.google.com/apis/library/calendar-json.googleapis.com` and `console.cloud.google.com/apis/library/gmail.googleapis.com` | —                                       |
| P5  | Open **Audience**. Under **Publishing status** press **Publish app**, then **Confirm**. Do **not** submit for verification (personal use under 100 users needs none)                        | `console.cloud.google.com/auth/audience`                                                                                              | —                                       |
| P6  | Check the status reads **In production**                                                                                                                                                    | same                                                                                                                                  | —                                       |
| P7  | Press **Open consent screen** in Moss                                                                                                                                                       | consent address Moss builds (`gmail.modify` + `calendar`, plus `pubsub` if Phase 0a selects OAuth Pub/Sub auth and push is opted in)  | —                                       |
| P8  | Google says it hasn't verified this app. Press **Advanced**, then **Go to Moss (unsafe)**. Approve Gmail and Calendar. Copy the address of the page that will not load                      | —                                                                                                                                     | localhost address                       |
| P9  | Account connected — Moss verifies Gmail and Calendar access, then continues to **Gmail push** (§6.4) and **Recommended settings** (§6.5)                                                    | —                                                                                                                                     | —                                       |

A person upgrading an existing Testing app still does P7 and P8 even if they connected before.
Google states that Testing projects are issued 7-day refresh tokens; a fresh sign-in after
publishing guarantees a long-lived token and costs one minute.

### 6.3 Secondary path: existing Personal app

Kept for people who already created a Personal-mode client under JS-729 and are reconnecting.

| #   | Screen says                                                                                                                                   | Link                                              | Person copies back                      |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- | --------------------------------------- |
| A1  | Sign in to Google in your usual browser as the account that created the Personal app                                                          | —                                                 | —                                       |
| A2  | Open your Personal app page (if you need a new client, pick **Desktop app**, tick the terms, press **Continue**, and copy Client ID & secret) | `console.cloud.google.com/auth/overview/personal` | Client ID, Client secret (or JSON file) |
| A3  | Confirm both the **Google Calendar API** and the **Gmail API** are turned on for this project                                                 | as §6.2 step P4                                   | —                                       |
| A4  | Press **Open consent screen** in Moss. Approve. Copy the localhost address of the page that will not load                                     | consent address Moss builds                       | localhost address                       |
| A5  | Account connected — continues to **Gmail push** (§6.4) and **Recommended settings** (§6.5)                                                    | —                                                 | —                                       |

If Google refuses the Personal page or returns `client_user_mismatch`, the wizard offers the
default Production path (§6.2) from Step P1.

### 6.4 Guided Gmail push setup

Right after Google sign-in succeeds, the wizard walks the person through turning on near-real-time
Gmail arrival without needing a public HTTPS address on their Moss server.

**Primary push path: Gmail `users.watch` + Cloud Pub/Sub Pull** (same Google Cloud project as §6.2).

| #   | Screen says                                                                                                                                                                                                                                             | Link                                                          | Person copies back                                                            |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| G1  | Turn on the **Cloud Pub/Sub API** for your "Moss" project                                                                                                                                                                                               | `console.cloud.google.com/apis/library/pubsub.googleapis.com` | —                                                                             |
| G2  | Check **Billing** is linked on the project. Google requires a billing account on file even for Pub/Sub's Always Free 10 GiB/month tier (a personal mailbox uses <15 MiB/month, ~$0). Prefer not to add a card? Press **Skip push and use fast polling** | `console.cloud.google.com/billing`                            | —                                                                             |
| G3  | Open **Pub/Sub Topics**, create a topic named **`moss-gmail-push`**, open its **Permissions**, and add **`gmail-api-push@system.gserviceaccount.com`** with role **Pub/Sub Publisher**                                                                  | `console.cloud.google.com/cloudpubsub/topic`                  | Topic name (`projects/<project-id>/topics/moss-gmail-push`)                   |
| G4  | Open **Subscriptions**, create a **Pull** subscription named **`moss-gmail-push-sub`** on that topic (leave delivery type as **Pull** — no public URL needed)                                                                                           | `console.cloud.google.com/cloudpubsub/subscription/list`      | Subscription name (`projects/<project-id>/subscriptions/moss-gmail-push-sub`) |
| G5  | Press **Turn on Gmail push** in Moss. Moss calls `users.watch` on `INBOX`, checks the watch expiry, starts its outbound Pub/Sub pull watcher, and confirms **"Gmail push active"**                                                                      | —                                                             | —                                                                             |

- **Subscriber auth (settled in Phase 0a):** Phase 0a tests whether adding the
  `https://www.googleapis.com/auth/pubsub` scope to the user's OAuth client lets Moss pull from
  the subscription with zero extra keys.
  - If Phase 0a selects the OAuth `pubsub` scope, Moss either requests it during P7 (when the user
    plans to enable push) or runs a single incremental re-consent step at G5 (reusing the same
    loopback paste-back) when push is turned on later.
  - If Google blocks or complicates that scope on an unverified Desktop client, Step G4b adds
    creating one minimal `roles/pubsub.subscriber` service-account JSON key, uploaded to Moss and
    sealed at rest with `SecretCipher` (never logged, never returned, never visible to
    chat/agents).
- **Host watcher & renewal:** Moss runs an outbound host-side Pub/Sub pull watcher per enabled
  Google account (following the supervised `ImapIdleManager` pattern in
  `modules/connectors/host/src/imap_idle.rs`). Incoming `{emailAddress, historyId}` notices carry
  no mail text and simply enqueue the existing mail-only `google-sync` job (which triggers
  `email-understand` and Main-chat alerts per F141). A scheduled job renews `users.watch` daily
  (well inside Google's 7-day cap).
- **Fallback poll always stays on:** Because Google warns Pub/Sub messages may be delayed or
  dropped, Moss keeps the periodic `history.list` poll running as a safety net (15 minutes while
  push is healthy; fast 2-minute mail-only poll per F141 whenever push is skipped or degraded).
- **Personal-mode apps & no-billing alternative (evaluated in Phase 0a):** Phase 0a also checks
  (1) whether a Personal-mode auto-created project supports creating a Pub/Sub topic and calling
  `users.watch` (if not, §6.3 users who want push are guided to switch to the Production path),
  and (2) whether Gmail IMAP `IDLE` over OAuth (`XOAUTH2`) is worth offering as a no-billing
  fallback. Because `XOAUTH2` requires the wider `https://mail.google.com/` scope (which grants
  permanent delete and exceeds F162's `gmail.modify` scope), Pub/Sub Pull stays the recommended
  push path and 2-minute polling stays the zero-billing fallback unless Ben explicitly opts into
  `mail.google.com` after Phase 0a.

### 6.5 Recommended in-app settings

Before the final Done screen, the wizard shows one curated **"Recommended Moss settings"** screen
so a new user leaves with a well-tuned assistant instead of hunting through six settings panes.
Every item shows its current value, the recommended setting in plain words, a toggle/control to
adjust before saving, and a link to where it lives later. Nothing changes until the person presses
**Apply recommended settings** (or **Skip for now**).

| Settings group                    | Real Moss surface                                               | Recommended default in wizard                                                                                                                                                                                        |
| --------------------------------- | --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Time zone & clock**             | `/settings/profile`                                             | Confirm the person's local **Time zone** and **12/24-hour clock** (anchors briefings, quiet hours, and calendar times instead of falling back to Pacific)                                                            |
| **Account grants**                | `/settings/connections`                                         | **Email** = On, **Calendar** = On on the new Google connection. If an older Gmail app-password (`imap-gmail`) row is active, disable duplicate email sync and offer Delete (F162 §9 Q8)                              |
| **Important mail & quiet hours**  | `/settings/email` (`modules/email/ui/src/views.rs`)             | **Raise important email in chat** = On; **Quiet hours** = On (`22:00`–`07:00`, editable right here); **Include important email in briefings** = On; **Task creation** = Suggest; **Suggest tasks in briefings** = On |
| **Calendar planning & briefings** | `/settings/calendar`                                            | **Include in briefings** = On; **Use for planning** = On (keep automatic calendar writeback off/ask-first by default)                                                                                                |
| **Briefings & alert sensitivity** | `/settings/briefings`, `/settings/alerts`                       | Confirm morning briefing (`07:00`) and evening wind-down (`19:00`) times; **Include email signal** & **Include calendar signal** = On; **How often Moss speaks up** = Balanced                                       |
| **Ask me first safety defaults**  | `/settings/email`, `/settings/calendar` (`ask_first_routes.rs`) | Confirm all mail and calendar write, outbound, and destructive switches start **On** (Moss asks before sending, deleting, or editing; explain where to relax individual switches later)                              |

- Every write executes through the signed-in person's own owner-scoped routes/APIs (no admin
  bypass, never initiated by chat).
- The Done screen confirms what actually saved from the stored records (Invariant 7): connected
  Google account, Gmail & Calendar first sync status, Gmail push status (**Active** or **Fast
  polling**), and applied settings summary.

### 6.6 Screen layout and desktop-only scope

- **Desktop-only setup wizard for now** (§12 #4): Moss has no standalone phone app yet, and
  copying credentials and Pub/Sub resource names across Google Cloud Console tabs is a desktop
  workflow. On phone/narrow viewports, the Connections screen displays a short notice ("Open Moss
  on a computer to run the Google setup wizard") instead of a cramped multi-tab wizard.
- One step per screen on desktop, numbered, with Back and Next. Progress shows "Step 3 of 15"
  (adjusted by path and whether push is skipped).
- Each Console step: one plain sentence, a cropped screenshot with the button circled, an **Open
  in browser** button, and the paste box when the step needs one.
- The Client secret box (and any optional service-account key input) stays masked/file-loaded.
  The JSON file stays an option.
- Progress is saved per person (step number, chosen path, and non-secret push/settings checklist
  state — never a pasted secret, key, or redirect code), so leaving and returning resumes at the
  same step.
- Remote server: nothing changes, because every Google page opens in the person's own browser
  and the paste-back carries the code.

### 6.7 Screenshots and drift handling

- Captured by Ben or a throwaway Google account, never by an agent signed in as Ben. Agents may
  not create Google projects (JS-729 rule).
- Cropped to the control, with account email, project id, billing info, Client ID, and secret
  blurred before commit. The repo is public.
- Stored as module UI assets, each tagged with its capture date.
- **Drift handling (§12 #5):** Google moves Console buttons. Every Console step includes a **"This
  page looks different"** link. Clicking it:
  1. Immediately switches that step to text-only instructions so the person can keep going.
  2. Records the drifted step metadata locally (step id, path, screenshot capture date — never user
     secrets, account emails, or project ids) and offers two owner-safe recapture actions (neither
     auto-sends outside Moss and neither writes into another person's tasks, per Invariant 2):
     - **Create a task in my Tasks** (for the signed-in person's own list, e.g. when Ben is running
       his own install), and/or
     - **Report outdated screenshot** (opens a user-confirmed, pre-filled upstream issue link in
       the person's browser carrying only the step id, path, and capture date).
       Ben or a throwaway Google account then recaptures and redacts the updated screenshot.

### 6.8 Recovery

- Any refusal of the stored sign-in (status 400, 401 or 403 on refresh,
  `modules/connectors/host/src/google.rs:704-711`) marks the account as needing sign-in, declared
  as `google-sign-in-needed` (`modules/connectors/moss.module.json:426`). Moss cannot tell an
  expired Testing app from removed access. So no new error code: that remediation gains an **Open
  setup guide** button and the line "If this happened about a week after you connected, your
  Google app is probably still in Testing — publish it to Production and sign in once."
- `client_user_mismatch` and `admin_policy_enforced` keep their plain-English messages plus the
  same button. `client_user_mismatch` on a Personal app offers the default Production path (§6.2).
- **Push degradation:** If `users.watch` renewal fails or the Pub/Sub pull watcher encounters a
  non-transient auth/permission error (for example, topic deleted or Publisher role removed), Moss
  automatically keeps mail syncing via the fallback poll, marks push status as **Needs attention**
  with a plain reason on Connections, and offers a direct link back to Step G3/G5 in the wizard.

### 6.9 Phase 2 option: Chrome extension overlay

- A Moss extension, limited to `console.cloud.google.com`, outlines the next button on the real
  Console page and shows the step text beside it.
- It never reads or carries the Client secret or any key. The person still copies into Moss.
- Costs a one-time $5 Chrome Web Store fee and the normal review. Chrome only.
- Built only if the screenshot wizard shows people getting stuck (kill gate K2).

## 7. Part B: masked password entry and encrypted site-password vault

Encrypted saved-site-password storage **is in scope** (§12 #3). The agent never sees a raw
password, whether typed fresh or filled from the vault.

### 7.1 Flow: fresh entry, saving, and vault fill

1. **Request:** The agent's browser reaches a page with a password or one-time-code field. The
   agent calls one tool, `request_secure_entry`, naming the target field and the kind (`password`,
   `one_time_code`). Moss records which DOM node it targets; every check and freeze/unfreeze rule
   below keys on that node.
2. **Browser-verified origin, field type, and form target:** The browser service inspects the
   active page and target DOM node directly through Chromium (the agent cannot supply or override
   any of these):
   - Reads the page's exact origin (scheme, host, and port).
   - For `password`: requires a visible, interactive `<input type="password">` element (refusing
     plain text, search, comment, textarea, or hidden inputs).
   - For `one_time_code`: requires a single visible `<input>` element (never auto-saved or
     vault-filled).
   - If the target input belongs to a `<form>`, resolves the form's destination URL (`form.action`
     and any submit control `formaction`) and requires an exact origin match with the page origin;
     cross-origin form targets are refused.
3. **Secure sign-in card:** Moss checks the owner's encrypted site-password vault
   (`app.browser_site_credentials`, RLS `owner-only`) for exact-origin matches and shows a **Secure
   sign-in** card to the owner:
   - Displays the verified site origin prominently so the person can refuse a look-alike site.
   - If saved credentials exist for that exact origin (and kind is `password`), offers **Sign in
     with saved password** (showing label/username only, never the password) as the primary action,
     plus a manual masked entry fallback.
   - If entering manually (and kind is `password`, never `one_time_code`), offers an optional
     **"Save password for this site"** checkbox (with optional username/label).
   - Also offers **I'll do it myself** (starts Part C takeover) and **Cancel**.
4. **Submission (masked manual or vault fill):**
   - **Manual entry:** The value travels from the Moss screen directly to the server over the
     owner's authenticated session, wrapped in `Secret` (`rust-spike/safety-core/src/secret.rs:18`).
     If **"Save password for this site"** is checked, the server seals the origin, username, and
     password using `SecretCipher` (AES-256-GCM, `secret.rs:116`) into
     `app.browser_site_credentials` for that owner.
   - **Vault fill:** The owner clicks **Sign in with saved password** (referencing only the opaque
     credential id). The server re-checks ownership under RLS and re-verifies directly in Chromium
     that the active page's origin, target `<input type="password">` node, and enclosing form
     action origin still exactly match the stored credential's origin (refusing if the page
     navigated or mutated while the card was open). The server opens the `SecretCipher` envelope
     into an in-memory `Secret` (zeroized on drop); the raw password is **never sent to the
     frontend**.
   - In both cases, the server passes the `Secret` over the unlogged host-to-browser-service
     channel; the browser service types it into the recorded field via CDP input events and presses
     Enter. The agent never submits.
5. **Agent result:** The tool result is only `{"entered": true}` or `{"declined": true}` (or a
   refusal code such as origin/field/form mismatch without leaking any credential info).
6. **Vault management:** An owner-only **Saved site passwords** list in Settings lets the person
   view metadata (origin, username/label, created and last-used times — never the raw password),
   replace a password (masked write-only box), or delete a saved credential. Every vault route is
   `owner-only` under RLS and `blocked` from chat (`secret_bearing` / `self_authority`). Chromium's
   own built-in password manager stays **off** in the agent profile so saved passwords live in one
   encrypted, owner-scoped store.

### 7.2 Freeze and unfreeze

- **Freeze** starts when the card opens. Every agent browser tool except a plain wait returns
  `"secure entry in progress"`.
- **Unfreeze** happens only when the field Moss typed into is gone or empty. That covers a new
  page, a single-page app that removes the form, and a form that empties the field after a failed
  sign-in. It works the same for a password box and for a plain text box holding a one-time code.
- **Failed sign-in that keeps the value:** 10 seconds after submit, if the field still holds a
  value, the service clears it with browser input, then unfreezes. The card shows "That didn't
  work" with **Try again**.
- **Origin change while open:** If the page navigates to a different origin before the person
  confirms, the server cancels the fill, refuses to inject any saved credential, and tells the
  person the page changed.
- **Timeout:** an unanswered card closes after 5 minutes and the agent's call returns
  `{"declined": true}`.

### 7.3 Every route a secret could reach the agent

| Route                              | Guard                                                                                                                                                                                                                                                                                                                                                                                                                        | Test that must fail with the guard removed                                                                                                                                                                                                                            |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Screenshot or watch frame          | Frozen (§7.2); password fields render as dots anyway                                                                                                                                                                                                                                                                                                                                                                         | Agent screenshot during entry returns the frozen error                                                                                                                                                                                                                |
| Page snapshot or field value       | Frozen; unfreeze only once the typed-into field is gone or empty                                                                                                                                                                                                                                                                                                                                                             | Snapshot after a failed sign-in contains no typed or vault-filled characters                                                                                                                                                                                          |
| Pre-injected or live agent scripts | Option A agent browser exposes **no** arbitrary page-JavaScript execution tool to the agent (structured DOM/accessibility/click/input actions only), and navigation accepts **only `http://` and `https://` URLs** (refusing `javascript:`, `data:`, `blob:`, and `file:` schemes); if any scripting tool is ever added, secure entry must reload a clean document with agent scripting disabled on that origin before entry | Agent tool catalog exposes no script-eval tool, navigating to a `javascript:` / `data:` / `blob:` / `file:` URL is refused, and any future script tool is blocked/reloaded clean so an injected listener cannot capture the marker into DOM, storage, or agent output |
| Wrong target field type            | For `password`, browser service verifies the target node is a visible `<input type="password">` (refuses plain text, search, comment, textarea, or hidden fields); `one_time_code` never saves or vault-fills and targets one visible `<input>`                                                                                                                                                                              | Requesting password entry or vault fill on `<input type="text">` or `<textarea>` is refused; marker is never typed                                                                                                                                                    |
| Cross-origin form destination      | Browser service resolves enclosing `form.action` (and submit `formaction`) and refuses entry or vault fill when the resolved destination origin differs from the verified page/credential origin                                                                                                                                                                                                                             | Password entry or vault fill on a same-origin page whose form posts to another origin is refused; marker never leaves the browser                                                                                                                                     |
| Network capture                    | The agent gets no request-body capture tool; browser network logging off                                                                                                                                                                                                                                                                                                                                                     | Grep of every agent-visible tool result for the marker finds nothing                                                                                                                                                                                                  |
| Browser password manager           | Chromium's own password manager and autofill stay off in the agent profile (all saved passwords live only in Moss's encrypted vault)                                                                                                                                                                                                                                                                                         | Profile setting asserted at launch                                                                                                                                                                                                                                    |
| Encrypted vault at rest            | Sealed via `SecretCipher` (AES-256-GCM, `safety-core/src/secret.rs:116`) in `owner-only` RLS table `app.browser_site_credentials`; omitted from data exports                                                                                                                                                                                                                                                                 | DB row scan, cross-user/admin query, and data-export scan contain no plaintext marker                                                                                                                                                                                 |
| Vault-fill retrieval               | Server opens `Secret` directly to browser service after re-verifying exact origin match; raw password never returned to frontend or agent; vault routes chat-blocked                                                                                                                                                                                                                                                         | Frontend HTTP responses, wrong-origin fill attempt, and chat `app_callAction` all refuse/omit marker                                                                                                                                                                  |
| The Moss screen                    | Manual secure box is not bound to app state; value is read once on **Sign in**, sent, and cleared; vault fill never sends raw password to browser UI                                                                                                                                                                                                                                                                         | Screen test: after send or vault fill, box and app state hold no marker                                                                                                                                                                                               |
| Relay to the browser service       | Value carried as `Secret` (`safety-core/src/secret.rs:18`, zeroized on drop); request bodies on this route never logged                                                                                                                                                                                                                                                                                                      | Server log scan for the marker finds nothing                                                                                                                                                                                                                          |
| Takeover input relay               | Person's keystrokes during takeover pass through the relay unlogged; agent tools frozen while the person has control                                                                                                                                                                                                                                                                                                         | Marker typed during takeover is absent from server logs and agent outputs                                                                                                                                                                                             |
| Screencast relay                   | Frames go only to the owner's viewer, never to the agent or storage                                                                                                                                                                                                                                                                                                                                                          | Agent-visible outputs contain no frame captured during takeover                                                                                                                                                                                                       |
| Chat and approvals                 | Card result is a flag (`entered` / `declined`), never the value; vault metadata shown in cards/lists excludes passwords                                                                                                                                                                                                                                                                                                      | Chat record and approval views contain no marker                                                                                                                                                                                                                      |
| Job payloads                       | Entry and vault fill never run in a job; route call only                                                                                                                                                                                                                                                                                                                                                                     | Job payload schema has no value field                                                                                                                                                                                                                                 |
| Model prompt                       | Follows from the rows above                                                                                                                                                                                                                                                                                                                                                                                                  | End-to-end run with a marker value (both manual and vault-filled); marker absent from every prompt sent                                                                                                                                                               |

**Known limits.**

- The site's own page scripts see the password; that is the sign-in working.
- After sign-in the agent uses the session cookie, so it can act as the person on that site. The
  card shows the browser-verified origin so the person can refuse a look-alike site.
- During manual entry (not vault fill), the person's own device holds the typed value in memory
  until the box is cleared.

## 8. Part C: live takeover

### 8.1 Behaviour (rules from Moss Computer §21)

- **Watch:** a live view of the agent's browser beside the chat. The agent keeps working.
- **Take over:** the person presses **Take control**. Agent input stops at once; its calls return
  `"person has control"`. A bar shows "You have control" and **Hand back to Moss**.
- **Hand back:** explicit press only. The agent then re-reads the page before acting.
- **Asked for:** the agent calls `request_takeover` with a reason (`sign_in`, `terms`, `bot_check`,
  `other`). Moss shows a **Your turn** card. The agent waits.
- Leaving or disconnecting keeps control with the person until they return or 15 minutes pass,
  then the run stops and says so.
- The §7.3 rows for the input and screencast relays apply.

### 8.2 Agent browser architecture (chosen: Option A)

Ben selected **Option A: a per-person Chromium managed by the Rust app** (§12 #2).

- **How it runs:** Each person gets an isolated, per-person Chromium profile managed by the Rust
  server/app and driven over the Chrome DevTools Protocol, building on the existing CDP client
  (`rust-spike/module-host/src/browser/cdp.rs`). Control stays strictly loopback/pipe-only,
  reusing the loopback boundary of the Outlook helper (`modules/connectors/host/src/outlook_scan.rs:26`).
- **Watch & takeover:** Live view and manual takeover use Chromium's own screencast frames and
  CDP mouse/keyboard input events, relayed only over the owner's authenticated Moss session.
- **Cross-platform launcher work:** The existing offline renderer launcher
  (`rust-spike/module-host/src/browser/launch.rs:1-6`) is Linux-only and intentionally has no
  network. Building a network-enabled, per-person sandboxed Chromium launcher across Linux, macOS,
  and Windows (with Chromium's password manager disabled) is Phase 2a's primary risk and proof
  target.
- **Why Option B (Moss Computer Docker/noVNC) was rejected:** Although a full desktop handles
  native dialogs and its viewer passed r11 startup qualification, it is Docker- and Linux-bound,
  TypeScript-era, outside the Rust app, heavier per install, and takeover itself was never
  qualified. Rust Moss ships natively to Windows, macOS, and Linux where Docker is not assumed.

### 8.3 Google sign-in inside the agent browser

Google is reported to refuse sign-in from browsers it judges automated ("This browser or app may
not be secure"). This spec has not tested it. If it holds for Option A, Google accounts stay on
connectors and Part A, and Parts B and C serve other sites. Kill gate K1 measures it.

## 9. App map

Every phase updates the app map in the same PR.

| Phase | Owning surface                                                                         | Entries                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ----- | -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1     | `modules/connectors/moss.module.json`                                                  | `connectors.google-connect`: description names Production (unverified) default, existing Personal reconnect path, desktop-only step wizard, Gmail push setup (`users.watch` + Pub/Sub pull with OAuth `pubsub` scope or sealed subscriber key, and fast-poll fallback), recommended settings step, and "This page looks different" drift fallback (local task in the clicking person's own Tasks list and/or user-confirmed pre-filled upstream issue link with step id, path, and capture date only); `google-sign-in-needed` (`:426`) remediation gains the setup guide; new push health/error entries (`google-push-watch-failed`, `google-push-degraded`); `connectors.connections` setting text updated |
| 2b    | Core Rust app map (`packages/shared/src/app-map-core.ts` / `app-map-rust-settings.ts`) | New feature `browser.secure-entry` (with errors `secure-entry-expired`, `secure-entry-declined`, `secure-entry-failed`, `secure-entry-origin-changed`, `secure-entry-invalid-target`) and new owner-only setting `browser.saved-passwords` (`/settings/saved-passwords` or equivalent core settings pane)                                                                                                                                                                                                                                                                                                                                                                                                    |
| 3     | Core Rust app map (`packages/shared/src/app-map-core.ts`)                              | New feature `browser.takeover` with errors `takeover-timed-out`, `takeover-not-owner`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |

Any new Rust screen is declared in the shell route files that `tests/unit/app-map-integrity.test.ts`
reads (`:61-76`), and that file's "builds a separate Rust map" test (`:119`) runs before ready.

## 10. Phased plan

| Phase | Builds                                                                                                                                                                                                                                                                                                                                                               | Proof (live, real UI)                                                                                                                                                                                                                                      | Kill gate                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| ----- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0a    | Nothing. Ben or a throwaway Google account runs the **Production (unverified)** flow (`gmail.modify` + `calendar`) and tests **Gmail push** (`users.watch` + Cloud Pub/Sub Pull; checks OAuth `pubsub` scope vs service-account key; optionally checks Personal-mode Pub/Sub compatibility and `XOAUTH2` IDLE feasibility)                                           | Unverified-app click-through succeeds; Gmail & Calendar sync; refresh token still works 8 days later; a test email triggers a Pub/Sub pull notification in seconds                                                                                         | **K0:** settles Production token lifetime (>7 days) and locks the exact Gmail push subscriber auth (OAuth `pubsub` scope vs service-account key). **Fallback if Production fails:** if a published unverified token still expires after 7 days or Google refuses restricted scopes, fall back to Personal mode as the default (with push subject to the Phase 0a Personal check), or re-evaluate IMAP push or a verified app before Phase 1 locks the default |
| 0b    | Desktop mockups of every wizard screen (Production default, Testing upgrade, Personal reconnect, Gmail push steps, Recommended settings screen, drift fallback), the Secure sign-in + vault-fill card, Saved site passwords settings pane, and the takeover bar, using the design-system skill; Ben approves. Redacted Console screenshots captured in the same pass | Mockup links + redacted screenshot assets                                                                                                                                                                                                                  | —                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 1     | Part A desktop wizard in Connectors UI, saved progress, Production default + Personal reconnect, Gmail push steps + host Pub/Sub pull watcher & daily `users.watch` renewal + fast-poll fallback, Recommended settings step, "This page looks different" drift task flow, and recovery messages                                                                      | A throwaway account runs the full desktop wizard (Google connect → Gmail push → Recommended settings) end to end on a test copy; Gmail push fires on arrival; Calendar syncs; picture of each step                                                         | **K2:** if Ben completes it unaided in one sitting, the Chrome extension stays parked                                                                                                                                                                                                                                                                                                                                                                         |
| 2a    | Option A agent browser: per-person Chromium managed by the Rust app (built on `cdp.rs`, loopback control, cross-platform launcher, Chromium password manager off), no secrets yet                                                                                                                                                                                    | Agent opens and reads a public site on a test copy, on each target system (Linux, macOS, Windows)                                                                                                                                                          | **K1:** try Google sign-in by takeover in it. If refused, record it and keep Google out of Parts B and C                                                                                                                                                                                                                                                                                                                                                      |
| 2b    | Part B masked secure entry + encrypted site-password vault (`app.browser_site_credentials` with `SecretCipher`, save-on-submit, origin-verified vault fill, Settings management list) with all §7.3 guards                                                                                                                                                           | Sign in to a test login page on a scratch server with a marker password (manual entry + save, one failed attempt, then vault-fill on return, plus wrong-origin refusal); marker absent from every agent-visible output, log, frontend response, and export | Any §7.3 guard test that does not fail with its guard removed stops the phase                                                                                                                                                                                                                                                                                                                                                                                 |
| 3     | Part C watch and live takeover                                                                                                                                                                                                                                                                                                                                       | Take over mid-run, tick a test bot-check box, hand back; agent resumes                                                                                                                                                                                     | —                                                                                                                                                                                                                                                                                                                                                                                                                                                             |

Phase 1 can start while the 8-day wait in 0a runs (as soon as Phase 0a confirms Pub/Sub subscriber
auth and Phase 0b mockups are approved). Phase 1 ships alone and is judged before Phase 2 is
planned in detail. Owner of each kill gate: Ben.

Every verification command in the later plan is written unpiped, for example:

```bash
cargo test -p moss-connectors-ui > "$LOG" 2>&1; echo "EXIT=$?"   # expect EXIT=0
```

## 11. Out of scope

- A Moss-owned, Google-verified app (and any Moss-hosted push relay).
- Integrating external third-party password managers (1Password, Bitwarden, etc.); Moss's own
  encrypted site-password vault is in scope (§7).
- Phone-sized Google setup wizard and standalone Moss phone app flows (desktop-only for now, §6.6).
- Solving bot checks automatically.
- Payments in the agent browser.

## 12. Decisions (resolved 2026-12-20)

All open questions from JS-740 were finalized by Ben on 2026-12-20 (JS-747).

| #   | Topic                                  | Finalized decision (Ben, 2026-12-20)                                                                                                                                                                                                         | Where reflected                          |
| --- | -------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------- |
| 1   | Default Google path                    | **Resolved:** **Production (unverified)** right away (not Personal-first). Covers Gmail + Calendar in one project with no 7-day expiry; Personal stays as secondary/existing reconnect path.                                                 | §2, §6.1–§6.3, §9, §10                   |
| 2   | Agent browser source                   | **Resolved:** **Option A** — per-person Chromium managed by the Rust app (built on `cdp.rs`, loopback control; Option B Docker/noVNC rejected).                                                                                              | §2, §8.2, §9, §10                        |
| 3   | Encrypted saved-site-password storage  | **Resolved:** **In scope.** Saved site passwords stored encrypted at rest (`SecretCipher` AES-256-GCM, owner-only RLS) with masked/vault fill; agent never sees raw passwords.                                                               | §2, §4 (#1, #3), §7.1–§7.3, §9, §10, §11 |
| 4   | Phone / mobile wizard                  | **Resolved:** **Desktop-only setup wizard for now** (no standalone Moss phone app yet). Narrow viewports show a desktop-setup notice.                                                                                                        | §2, §6.6, §10, §11                       |
| 5   | Screenshot drift handling              | **Resolved:** **"This page looks different"** falls back to text instructions and opens a recapture task; Ben or a throwaway Google account recaptures and redacts.                                                                          | §6.7, §9, §10                            |
| 6   | Guided tour addition (push & settings) | **Resolved:** The Google setup wizard **must** also walk through setting up **Gmail push** (Pub/Sub pull / `users.watch`, or best supported push path with fast-poll fallback) **and** configuring the **recommended best in-app settings**. | §1–§3, §5, §6.4–§6.5, §9, §10            |
