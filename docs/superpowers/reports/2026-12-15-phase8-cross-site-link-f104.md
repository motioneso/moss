# Phase 8 F104: opening Moss from a link on another site (JS-672)

## Bug
A top-level visit from another site (a clicked link) got 403 `origin_or_sharing_refused`. The
policy refused every request labelled `Sec-Fetch-Site: cross-site`. Typing the address worked
(`none`) and same-origin worked.

## Fix
`Policy::check_for` (rust-spike/network/src/policy.rs) now allows a cross-site request when all hold:

- method is GET or HEAD
- `Sec-Fetch-Mode: navigate`
- `Sec-Fetch-Dest` is `document` or absent
- no `Origin` header
- path is not `/api` or under `/api/`

The boundary middleware passes the request path. `check` (no path) keeps the old strict behaviour.
Host and sharing checks still run first and are unchanged.

## Refusals kept, and why
| Refused | Why |
|---|---|
| Cross-site fetch or script request (mode cors/no-cors, dest empty) | A hostile page could read or probe Moss from the user's browser. |
| Cross-site POST/PUT/DELETE | Form-post CSRF. |
| Cross-site frame/iframe/embed (dest not document) | Clickjacking and embedding. |
| Any request with a wrong or null `Origin` | Unchanged rule; a real link click sends none. |
| Cross-site navigation to `/api/...` | No ordinary user clicks a link to an API path, and API GETs may carry data or side effects. Refusing costs nothing. |
| Wrong host, or remote peer while sharing is off | Unchanged; DNS rebinding and sharing switch. |

## Cookie
The session cookie is `SameSite=Lax` (rust-spike/safety-core/src/auth.rs), so the browser sends it
on a cross-site top-level GET. A visitor who is signed in lands signed in. A hostile page cannot
read the result of a navigation. The risk is a state-changing GET route outside `/api`; the
network crate declares none (pages, static assets, sign-in/setup), and the sign-in form check in
safety-core still refuses a cross-site navigation sign-in.

## Proof
`cross_site_page_visit_is_allowed_but_everything_else_cross_site_is_refused` in
rust-spike/network/tests/boundary.rs failed before the fix (403 where Ok was expected) and passes
after. It covers page visit pass, fetch/no-cors/iframe/POST/API-path/Origin/bad-host refusals.
Whole network crate suite passes.

## Not proven
- Not deployed; Ben's live server untouched. The coordinator updates after merge.
- Not checked against a real browser link click.
- Private-router GET routes outside the network crate were not audited for state change.
- No fix-ledger exists for these follow-ups, so no ledger row was added.
