# Gmail Connect and Push Options for Self-Hosted Moss — Research (F144)

**Date:** 2026-12-17
**Status:** Research only. No build approved.
**Follows:** `2026-12-17-email-on-arrival-design.md` (F141), `2026-12-17-google-signin-push-research.md` (F143)
**Sources:** Google's public pages as read on 2026-12-17. Nothing was signed up for, connected or created.

## Answer

- **The weekly re-sign-in comes from "Testing" mode.** Google: an External app in "Testing" "is issued a refresh token expiring in 7 days". Only the name, email and profile scopes are exempt.
- **Google now offers a "Personal" app type.** One Google page creates the project and the sign-in client in one step. Personal apps "do not require OAuth app verification, are not subject to the OAuth user cap or 7-day test user token expiration, and do not display the unverified app screen". The catch is that only the account that created it can sign in. It is still "create a Google app", but with no publishing, no submission, no warning screen and no weekly re-sign-in.
- **Gmail with an app password over IMAP needs no Google app at all.** IMAP IDLE gives real push over an outbound connection, so no public address is needed. It costs nothing. It covers mail only, because Google Calendar refuses passwords.
- **A Moss-owned, Google-verified app is not worth it now.** Every Gmail scope that can read mail or start push is restricted. That means about 6 weeks of review, and likely a security assessment every 12 months that the lab may charge for. Personal mode gives each user the same "no re-sign-in" result for free.
- **A public address buys almost nothing.** Gmail's own push (Pub/Sub) needs a billing account on the user's project whether it delivers by webhook or pull. IMAP IDLE works from any address with no billing.
- **Recommendation:**
  - **Default:** connect Gmail with an app password and IMAP IDLE.
  - **Calendar:** offer a Personal-mode Google client as the step up, for Calendar and the full Gmail API.
  - **Public address:** users with one get the same paths, since a public address adds nothing worth the billing setup.

## Today in Moss

| Item          | Today                                                                                                                                   |
| ------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Gmail sign-in | Each user makes a Google Cloud project, a Desktop client, a consent screen, then pastes the ID, secret and a loopback address into Moss |
| Scopes        | `gmail.modify` + `calendar`                                                                                                             |
| New mail      | 15-minute Gmail history poll. F141 plans a 2-minute mail-only poll                                                                      |
| Other IMAP    | Yahoo, Proton Bridge, iCloud and Fastmail already connect with app passwords. Gmail has no IMAP preset                                  |
| Alerts        | Ben's ruling is that important mail is raised only as a chat message. That holds for every path below                                   |

## 1. Gmail with an app password plus IMAP IDLE

### Can users still get one?

| Question            | Finding                                                                                                                                                                                                                                                   | Source                                                                                                                                                                                                                                                  |
| ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Personal Gmail      | Yes. "App passwords aren't recommended and are unnecessary in most cases", but the page still offers them. No 2025–2026 shutdown notice found                                                                                                             | [app passwords](https://support.google.com/accounts/answer/185833)                                                                                                                                                                                      |
| Needs               | "you need 2-Step Verification on your Google Account"                                                                                                                                                                                                     | same                                                                                                                                                                                                                                                    |
| Not offered when    | 2-Step Verification uses "only security keys"; the account is "a work, school, or another organization account"; the account "has Advanced Protection"                                                                                                    | same                                                                                                                                                                                                                                                    |
| Revoked when        | "we revoke your app passwords when you change your Google Account password". Gmail sign-in tokens are also revoked on a password change, so this applies to every path                                                                                    | same; [OAuth expiry](https://developers.google.com/identity/protocols/oauth2)                                                                                                                                                                           |
| Workspace           | **Unclear.** Google's account page says the option is missing for organization accounts. Google's Workspace pages say the March 2025 password shutdown excepts app passwords and that "Enforcing security keys disables app passwords". Needs a live test | [less secure apps transition](https://knowledge.workspace.google.com/admin/sync/transition-from-less-secure-apps-to-oauth), [2SV and legacy apps](https://knowledge.workspace.google.com/admin/security/how-2-step-verification-works-with-legacy-apps) |
| Advanced Protection | Blocked. "Apps that use app passwords instead of 2-Step Verification are blocked"                                                                                                                                                                         | [Advanced Protection FAQ](https://support.google.com/accounts/answer/7539956)                                                                                                                                                                           |
| IMAP switch         | None needed. "IMAP access is always turned on in Gmail" since January 2025                                                                                                                                                                                | [IMAP setup](https://support.google.com/mail/answer/7126229)                                                                                                                                                                                            |

### Push and limits

| Question             | Finding                                                                                                                                                      | Source                                                                                        |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------- |
| IDLE supported?      | Yes. Gmail lists `IDLE` in its capability reply                                                                                                              | [IMAP extensions](https://developers.google.com/workspace/gmail/imap/imap-extensions)         |
| Push speed           | **Not documented by Google.** Untested here. Plan a measurement before promising "seconds"                                                                   | —                                                                                             |
| Session length       | "Gmail IMAP sessions last up to approximately 24 hours". With an OAuth sign-in the session lasts about the token life, "usually 1 hour". Moss must reconnect | [IMAP and SMTP](https://developers.google.com/workspace/gmail/imap/imap-smtp)                 |
| Connections          | "up to 15 email clients at a time per account". Moss needs one per watched folder                                                                            | [IMAP setup](https://support.google.com/mail/answer/7126229)                                  |
| Bandwidth            | About 2,500 MB/day download, 500 MB/day upload. Read from a page summary, not verbatim                                                                       | [bandwidth limits](https://knowledge.workspace.google.com/admin/gmail/gmail-bandwidth-limits) |
| Which folder to IDLE | One IDLE watches one folder. `INBOX` misses mail a filter skips past the inbox; `[Gmail]/All Mail` catches everything                                        | Design note, not a Google claim                                                               |
| Backstop             | Keep the 15-minute poll F141 already plans, because a silent dropped connection looks like "no mail"                                                         | F141                                                                                          |

### What Moss keeps and loses versus the Gmail API

| Feature          | Over IMAP with an app password                                                                                                                                    |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Labels           | Kept. `X-GM-LABELS` reads, sets and searches labels                                                                                                               |
| Threads          | Kept. `X-GM-THRID` is the same thread id the Gmail API uses                                                                                                       |
| Message ids      | Kept. `X-GM-MSGID` is the same message id the Gmail API uses                                                                                                      |
| Gmail search     | Kept. `X-GM-RAW` takes Gmail web search syntax                                                                                                                    |
| Archive, read    | Kept, through labels and IMAP flags                                                                                                                               |
| Sending          | Likely, through SMTP. Google's SMTP page names OAuth only. App-password SMTP is implied by its device guidance but not stated outright                            |
| Incremental sync | Lost the Gmail history list. IMAP uses its own change tracking, so Moss's Gmail code path does not carry over                                                     |
| Calendar         | **Lost.** CalDAV "must use the OAuth 2.0 authentication scheme"; Basic auth gets 401 ([CalDAV](https://developers.google.com/workspace/calendar/caldav/v2/guide)) |
| Contacts, Drive  | Lost. Both need OAuth                                                                                                                                             |

Source for the `X-GM-*` rows: [IMAP extensions](https://developers.google.com/workspace/gmail/imap/imap-extensions).

## 2. Each user's own Google app

### Why the weekly re-sign-in happens

Google: "A Google Cloud Platform project with an OAuth consent screen configured for an external user type and a publishing status of 'Testing' is issued a refresh token expiring in 7 days" ([OAuth expiry](https://developers.google.com/identity/protocols/oauth2)). The audience page repeats it: "Authorizations by a test user will expire seven days from the time of consent" ([audience](https://support.google.com/cloud/answer/15549945)).

### Three ways out, compared

| Type                                  | What the one user does                                                                                                      | What they see at sign-in                    | Re-sign-in                 | Limits                                                                                                                         |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| External, "Testing" (today)           | Create project, consent screen, add self as test user, create client                                                        | Testing warning                             | **Every 7 days**           | 100 test users                                                                                                                 |
| External, "In production", unverified | Same as Testing, then press **Publish app**                                                                                 | Unverified-app warning before every consent | Only on revocation (below) | 100 new users per project, lifetime, "cannot be reset". Google says production apps "should complete the verification process" |
| **Personal** (new)                    | Open Google's Personal-mode page, pick a client type, accept terms, copy ID and secret. Turn on the Gmail and Calendar APIs | No unverified-app warning                   | Only on revocation (below) | Only the creating account can sign in. Others get `client_user_mismatch`. Cannot be changed later                              |
| Internal (Workspace only)             | Same as External, choose Internal                                                                                           | No unverified-app warning                   | Only on revocation (below) | Needs a Workspace organization. Admins may need to allow restricted Gmail scopes                                               |

Sources: [audience](https://support.google.com/cloud/answer/15549945), [get started](https://support.google.com/cloud/answer/15544987), [when verification is not needed](https://support.google.com/cloud/answer/13464323), [unverified apps](https://support.google.com/cloud/answer/7454865).

**Revocation still happens on every type.** Google lists a token unused for six months, a password change when the token has Gmail scopes, more than 100 live tokens per account per client, and the user or an admin removing access ([OAuth expiry](https://developers.google.com/identity/protocols/oauth2)). None of these is routine for one person.

### How painful is publishing for one person?

- **Steps:** one extra button, **Publish app**, on the Audience page. Google's page describes the button but not any dialog after it.
- **Verification prompts:** Google's restricted-scope page lists a "Personal use" exception. It covers apps where "you are the only user of your app or ... all of whom are known personally to you", and says "you don't need to submit it for review" ([restricted-scope verification](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification)). So unverified production use with restricted Gmail scopes is allowed for personal use.
- **Warning screen:** the user clicks through Google's unverified-app screen at each consent. Google shows the screen only as an image, so its wording is not quoted here. Users commonly report an "Advanced" link, then "Go to … (unsafe)". After that, sign-in is rare because the token lasts.
- **Real cost:** the click-through is small. The setup before it is the big part — the project, the consent screen and the client. Personal mode removes the warning and the publish step. It keeps a short version of that setup.
- **Existing projects:** a Testing or External project cannot be switched to Personal. A current user would create one new Personal project and sign in once.

### Personal mode: what is not yet known

- No Google page names Gmail or Calendar scopes as working in Personal mode. The pages say only that no "scope verification" is needed. This is the first thing to prove (see Not settled).
- One Google account per project. Each household member, and each extra Gmail account, needs its own project, created while signed in as that account.
- The onboarding page has an optional "Use this client for an AI-powered agent" tick box. Its effect is not documented for this use.
- No page says whether Personal mode is in preview, or when it launched.
- Advanced Protection allows "only verified third-party apps" to reach Gmail ([FAQ](https://support.google.com/accounts/answer/7539956)). Whether a Personal app counts is not stated.

## 3. A Moss-owned, Google-verified app

| Question               | Finding                                                                                                                                                                                                                                                                    | Source                                                                                                                                                                                                                      |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Restricted scopes      | `mail.google.com`, `gmail.readonly`, `gmail.modify`, `gmail.metadata`, `gmail.compose`, `gmail.insert` and the settings scopes are all restricted. `gmail.send` and two add-on message scopes are sensitive; `gmail.labels` and two add-on action scopes are non-sensitive | [Gmail scopes](https://developers.google.com/workspace/gmail/api/auth/scopes)                                                                                                                                               |
| Narrower scope?        | No help. `gmail.metadata` is restricted too, and `users.watch` needs one of four scopes that are all restricted                                                                                                                                                            | [users.watch](https://developers.google.com/workspace/gmail/api/reference/rest/v1/users/watch)                                                                                                                              |
| Review time            | About "6 weeks" for restricted scopes, not guaranteed                                                                                                                                                                                                                      | [verification FAQ](https://support.google.com/cloud/answer/13463817)                                                                                                                                                        |
| Security assessment    | Required when the app can "access data from or through a third-party server", repeated "at least every 12 months", a full retest "whether you have made any changes or not"                                                                                                | [restricted-scope verification](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification), [FAQ](https://support.google.com/cloud/answer/13463817)                        |
| Self-hosted exemption? | None stated. The listed exceptions are personal use, development, service-owned data, internal use and domain-wide installation                                                                                                                                            | same                                                                                                                                                                                                                        |
| Cost                   | Google charges nothing; the lab sets the price. **No primary price found.** Vendor claims run from about $500–720 a year (Unipile, Nango, per F143) to $15,000–75,000 (Truto marketing). A "free tier 2" route exists for some apps; terms unclear                         | [FAQ](https://support.google.com/cloud/answer/13463817)                                                                                                                                                                     |
| Also required          | Homepage, privacy policy, verified domain, demo video, Limited Use compliance. The app must "show full utilization" of `mail.google.com` to get it                                                                                                                         | [restricted-scope verification](https://developers.google.com/identity/protocols/oauth2/production-readiness/restricted-scope-verification), [XOAUTH2](https://developers.google.com/workspace/gmail/imap/xoauth2-protocol) |

This is the only route where a user just clicks "Sign in with Google". It is also the only route that would reach Advanced Protection users. It carries a yearly cost and review burden for the Moss project, and F143's relay adds a server to run.

## 4. Push routes

| Route                        | Works with no public address                                                                         | Needs                                                                                                                                                                                                                                                                     | Speed                                                               |
| ---------------------------- | ---------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| IMAP IDLE                    | Yes, outbound                                                                                        | An app password, or an OAuth sign-in with the `mail.google.com` scope ("The scope for IMAP, POP, and SMTP access is `https://mail.google.com/`", [XOAUTH2](https://developers.google.com/workspace/gmail/imap/xoauth2-protocol))                                          | Undocumented; untested                                              |
| Gmail watch + Pub/Sub pull   | Yes, outbound                                                                                        | Topic in the **same project** as the sign-in client ("must exactly match your Google developer project id", [users.watch](https://developers.google.com/workspace/gmail/api/reference/rest/v1/users/watch)), publish grant to Gmail, billing account, daily watch renewal | "Typically ... within a few seconds"; "might be delayed or dropped" |
| Gmail watch + Pub/Sub push   | No. "a publicly addressable server or a webhook" ([push](https://cloud.google.com/pubsub/docs/push)) | Same as pull, plus an HTTPS endpoint                                                                                                                                                                                                                                      | Same as pull                                                        |
| 2-minute history poll (F141) | Yes                                                                                                  | Any Gmail API sign-in                                                                                                                                                                                                                                                     | About 1 minute on average                                           |

- **Billing:** "A Google Cloud billing account is required to access the Google Cloud Free Tier", and Pub/Sub's free 10 GiB a month is part of that tier ([free tier](https://cloud.google.com/free/docs/free-cloud-features)). A free-trial billing account needs a card.
- **Watch renewal:** "You must call `watch` at least once every 7 days ... We recommend calling `watch` once per day" ([push guide](https://developers.google.com/workspace/gmail/api/guides/push)).
- **Google's own advice:** the push guide aims at "your backend server application" and still recommends polling for user-owned devices ([push guide](https://developers.google.com/workspace/gmail/api/guides/push)).

## 5. Other ideas checked

| Idea                                          | Verdict      | Why                                                                                                                                                                                                                                                                                                                                                            |
| --------------------------------------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Apps Script forwarding to the instance        | Weak         | No new-mail trigger exists. The fastest is a time trigger "every minute" ([triggers](https://developers.google.com/apps-script/guides/triggers/installable)), so it is a 1-minute poll. Consumer accounts get 90 minutes of trigger time a day ([quotas](https://developers.google.com/apps-script/guides/services/quotas)). It needs a public address to call |
| Gmail forwarding into a Moss-owned mailbox    | Weak         | The user verifies the forwarding address by link ([forwarding](https://support.google.com/mail/answer/10957)). Moss would then need its own inbound mailbox. Moss sees copies, so it cannot label or archive the originals                                                                                                                                     |
| Workspace add-ons                             | Ruled out    | Add-ons run "When a user reads or composes a message" ([add-ons](https://developers.google.com/workspace/add-ons/gmail)). No background trigger                                                                                                                                                                                                                |
| Vendors (Composio, Unipile, Nylas and others) | Not repeated | F143 covers them. Each holds the user's Google tokens and needs a Moss-run server                                                                                                                                                                                                                                                                              |

## 6. Comparison

| Path                                    | User setup                                                            | Re-sign-in                | Push speed                           | Public address | Cloud billing | Unlocks                                          | Privacy                                                                           | Moss project upkeep                                                                  |
| --------------------------------------- | --------------------------------------------------------------------- | ------------------------- | ------------------------------------ | -------------- | ------------- | ------------------------------------------------ | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| **A. App password + IMAP IDLE**         | Turn on 2-Step Verification, make an app password, paste it into Moss | On Google password change | IDLE; undocumented, expected seconds | No             | No            | Mail: read, labels, threads, search, likely send | Password stays on the user's server. It opens all mail, not just Gmail scopes     | Gmail IMAP preset plus the IDLE watcher F141 already plans. A second Gmail code path |
| Own External app, Testing (today)       | Project, consent screen, test user, client, paste-back                | **Every 7 days**          | 15-min poll today, 2-min planned     | No             | No            | Mail and Calendar                                | Token stays on the user's server                                                  | Exists                                                                               |
| Own External app, published, unverified | Same as Testing plus **Publish app**                                  | On revocation only        | Poll, or IDLE with `mail.google.com` | No             | No            | Mail and Calendar                                | Same                                                                              | Walkthrough text only                                                                |
| **B. Own Personal-mode app**            | One Google page, turn on two APIs, paste ID and secret, sign in once  | On revocation only        | Poll, or IDLE with `mail.google.com` | No             | No            | Mail and Calendar, full Gmail API                | Token stays on the user's server. `mail.google.com` widens access to full mailbox | Walkthrough text, a scope change, and the same IDLE watcher                          |
| Own app + Pub/Sub pull                  | B, plus topic, grant, subscription and a billing account              | On revocation only        | Seconds, per Google                  | No             | **Yes**       | Same as B                                        | Same as B; notifications pass through Google Cloud                                | A Pub/Sub client and daily watch renewal                                             |
| Own app + Pub/Sub push                  | As pull, plus an HTTPS endpoint                                       | On revocation only        | Seconds, per Google                  | **Yes**        | **Yes**       | Same as B                                        | Same as pull                                                                      | A webhook route and its security                                                     |
| Moss-owned verified app + relay (F143)  | Click "Sign in with Google"                                           | On revocation only        | Seconds                              | No             | Moss pays     | Mail and Calendar                                | Relay sees each address and change timing                                         | ~6-week review, likely yearly assessment, a relay server                             |
| Apps Script to instance                 | Paste a script, authorize it, set a trigger                           | None for the script       | ~1-minute poll                       | **Yes**        | No            | A wake-up signal only                            | The script reads mail in Google                                                   | A script template to support                                                         |

## 7. Recommendation

1. **Default for a typical self-hoster: Path A.** Ben's ruling asks to avoid creating a Google app and repeat sign-ins. Path A does both. It reuses Moss's existing IMAP connector and the IDLE watcher F141 already plans for other providers.
2. **Step up for Calendar: Path B.** Offer it on the Calendar screen and to anyone app passwords do not reach (security-key-only accounts, and Workspace if the live test fails). When Path B is connected, Moss can drop the app password and keep IDLE by adding the `mail.google.com` scope. No Google review applies, so the wider scope costs no paperwork, but the privacy note should say what it grants.
3. **User with a public address: the same two paths.** Pub/Sub push still needs a billing account and a same-project topic, and IDLE already gives push without them. Offer Pub/Sub only if measured IDLE delay proves too slow.
4. **Drop "publish your own External app" from the walkthrough.** Personal mode beats it on every row. Keep a migration note for current users on Testing apps.
5. **Park the Moss-owned verified app.** Revisit only if many users cannot use either path, for example Advanced Protection users.
6. **Before building, run the two checks in Not settled #1 and #2.** Both are cheap, and each decides a default.

### Walkthrough A: Connect Gmail (app password)

1. "Turn on 2-Step Verification in your Google Account." Link to the Google Account security page. Skip if already on.
2. "Create an app password." Link to Google's app passwords page. "Name it Moss and press Create."
3. "Copy the 16-letter password Google shows. You will only see it once."
4. "Paste it here with your Gmail address." Moss tests the connection and shows "Connected".
5. If the page says the option is not available, Moss explains the three reasons Google gives and offers Walkthrough B.
6. If Google later rejects the password, Moss posts one chat message: "Gmail stopped connecting, probably after a password change. Make a new app password." It links back to step 2.

### Walkthrough B: Connect Google with your own Personal app

1. "Open Google's Personal app page while signed in as the Gmail account you are connecting." Moss links straight to it.
2. "Pick Desktop app, accept the terms and press Continue."
3. "Copy the Client ID and Client secret into Moss. Google shows the secret once."
4. "Turn on Gmail and Calendar for this project." Moss links to each API's page in Google's API Library. Google says some tools pass a list of APIs to the onboarding page to enable them at step 1, but documents no format, so that shortcut is unverified.
5. "Press Sign in with Google." Google asks for consent with no warning screen. The browser ends on a page that will not load. "Copy that address into Moss." This is the paste-back Moss uses today.
6. Moss shows "Connected. Mail and Calendar are on, and Moss is watching for new mail."
7. For another Gmail account, repeat from step 1 signed in as that account.

## Not settled

1. **Restricted Gmail scopes in Personal mode.** Unproven. The check: a person with a spare Google account creates a Personal-mode Desktop client and signs in with `gmail.modify`, `mail.google.com` and `calendar`. They confirm there is no warning screen, then refresh the token after 8 days. This was not done, because this task may create no Google project.
2. **Workspace app passwords.** Google's pages disagree. Check one Workspace account without security-key enforcement.
3. **Gmail IDLE delay and drop timing.** Google publishes nothing. Measure it in the IDLE watcher spike.
4. **SMTP with an app password.** Google's SMTP page names OAuth only.
5. **Personal mode details.** Its launch or preview status, the effect of the "AI-powered agent" tick box, and whether Workspace admins or Advanced Protection block Personal apps.
6. **Assessment price.** There is no primary figure, and the vendor claims differ by a factor of 100.
7. **Bandwidth figure.** It was read from a page summary, not verbatim text.
