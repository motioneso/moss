# Bring-Your-Own Wallet Checkout

- **Status:** Direction settled by Ben on 2026-12-21 (§10). No product code written. Implementation
  waits on the Phase 0b screen mockups and a GitHub `task` issue per phase.
- **Task:** JS-735 (spec), trimmed to the wallet-only model in JS-759.
- **Date:** 2026-12-21
- **Scope:** Core Rust host (`rust-spike/`), owning-package Postgres SQL (`packages/payments/sql/`),
  shared app-map metadata (`packages/shared/`, `modules/connectors/moss.module.json` and
  `tests/unit/app-map-integrity.test.ts`). Design-only in this PR.
- **Builds on:** Internal payments & parity backlog note (2026-12-20, item 10, kept outside this
  public repo),
  [Guided Google setup, masked sign-in and browser takeover](2026-12-20-guided-google-setup-and-browser-handoff-design.md)
  (JS-740/JS-747, §7–§8),
  [Agent-authored custom connectors with surrogate-token vault](2026-12-21-agent-authored-custom-connectors-design.md)
  (JS-734, egress client only),
  [Rust Moss Settings and confirmation on every action](2026-12-16-rust-settings-and-confirmations-design.md).

Every security and provider statement below carries a verification mark per
`docs/DEVELOPMENT_STANDARDS.md`: **read in code** (verified in `~/Jarv1s` on 2026-12-21), **verified
in provider docs (2026-12-21)**, **searched, not found**, or **proposed**.

---

## 1. Framing, Problem & Goal

**Framing (Ben, 2026-12-20, narrowed 2026-12-21):** Moss is **not** a wallet, card issuer, or
payment service. Moss never custodies funds, never touches, sees, stores, or types card numbers, and
never sets up financial infrastructure for anyone. Moss connects only to wallets the person already
has (Stripe Link, Shop Pay, PayPal, Apple Pay, Google Pay) and lets the wallet take the payment.

**Problem:** Moss can research products and, once JS-740/747's Option A agent browser ships,
navigate stores and fill carts. It has no safe purchasing boundary:

- Existing chat approval cards (`rust-spike/shell/app/src/chat_approvals.rs`) have no purchase-bound
  authorization, allow turn-level grants on non-danger actions, and cannot attach a purchase to a
  scheduled or conditional watch.
- Signing into a wallet inside the persistent agent browser profile would leave wallet cookies
  behind after hand-back, so the agent could later click "Pay now" with no approval card.
- An approval card raised before tax and shipping are known shows the person a number that is not
  what they will pay.

**Goal:** One non-custodial **Wallet Checkout Coordinator** in the Rust host, with one purchase
boundary and two wallet paths:

1. **Tier 1: Wallet Handoff** (Stripe Link, Shop Pay, PayPal, Apple/Google Pay). No setup. Moss
   prepares the cart to the final order-review total, then hands checkout to the person's own
   wallet, either as a checkout link in their own browser or as a live takeover in a **disposable
   browser context wiped on hand-back**. The person pays; Moss types nothing.
2. **Tier 3: Delegated Wallet Tokens** (Stripe Shared Payment Tokens, Shopify UCP / Shop Pay, PayPal
   agentic checkout, as each wallet opens them to self-hosted agents). The wallet issues a token
   bound to one merchant, one maximum amount, and a short lifetime. Moss passes the token to the
   merchant and never holds a card number. Unattended buying waits for this tier.

The tier numbers match earlier JS-735 drafts. Tier 2 (a user-owned single-use virtual-card API) was
removed on 2026-12-21 (§10 D1).

---

## 2. Hard Invariants

1. **Non-custodial, no card numbers anywhere.** Moss holds no funds and operates no wallet. No Moss
   flow requests, receives, stores, or types a card number, CVV, or expiry. No Postgres table has a
   column for one. Moss never opens an account, issues a card, or creates any other financial
   instrument for a person. Moss persists only non-secret wallet display metadata (Tier 1) and, for
   Tier 3, the wallet's sealed delegated-access grant (**proposed**). This invariant describes what
   Moss's flows do. It is not an enforced boundary against a person typing card details during
   takeover, which passes through the JS-740/747 input relay unlogged (§6 Known Limit 5).
2. **Final total before any card.** Moss raises a purchase approval card only after the checkout has
   reached the store's final order-review screen, with tax and shipping included. The card shows
   that exact total. There is no "up to" ceiling amount in v1. Finding the final total reads the
   page, so it is a best-effort check with a refusal path (§6 Known Limit 7) (**proposed**).
3. **Exact-scope approval card on every purchase.** Every purchase raises a dedicated, ungrouped
   approval card (`ApprovalKind::Purchase`) showing host-verified **merchant** (name + HTTPS
   origin), **item(s)** (summary + quantity), **total** (minor units, tax and shipping included),
   **currency** (ISO 4217), and **wallet**. Purchase tools set `risk: Risk::Destructive`,
   `confirm_under_yolo: true`, and `CallFacts.force_confirm = true`, so neither YOLO mode
   (`rust-spike/agents/src/approvals.rs:208-238`, where `force_confirm` at `:209` returns before
   switched tools at `:217` and YOLO at `:227`, **read in code**) nor turn grants
   (`decide_for_turn`, `chat_approvals.rs:141-171`) nor batch decisions (`decide_batch`,
   `chat_approvals.rs:233-294`, **read in code**) can auto-approve or bundle a purchase. Approving a
   card mints a single-use, 5-minute host authorization bound to the SHA-256 hash of
   `(merchant_origin, checkout_url_normalized, item_summary, quantity, amount_minor, currency, wallet_connection_id)`
   (**proposed**).
4. **Watches prepare, the person pays.** A scheduled or conditional purchase watch only prepares the
   cart and asks. When its trigger fires, the host prepares the cart to final review and posts the
   normal purchase card into chat for one-tap wallet approval. No v1 path spends without the person
   tapping Approve. Unattended buying arrives only with Tier 3 tokens whose scope the wallet itself
   enforces (Phase 4, **proposed**).
5. **Owner-only isolation, no admin bypass.** Wallet connections, purchase authorizations, watches,
   and purchase receipts use PostgreSQL `FORCE ROW LEVEL SECURITY`
   (`owner_user_id = app.current_actor_user_id()`). Admins cannot inspect, edit, approve, stop, or
   invoke another person's wallets or purchases (**proposed**, matching `CLAUDE.md`).
6. **Zero new required deployment config & strict module isolation.** Tier 3 grants seal with
   `SecretCipher::connectors` (`rust-spike/safety-core/src/secret.rs:122`, keyed by `connector-key`,
   already in keystore custody at `rust-spike/keystore/src/database_secrets.rs:6-15`, **read in
   code**), adding zero required env vars. Checkout lives in the core Rust host. It never imports
   `modules/finance/` internals or queries `app.finance_*` tables, and it never writes receipts into
   Finance (§10 D5) (**proposed**).
7. **Outside-content tainting & prompt-cache discipline.** Merchant pages and wallet API responses
   mark the chat thread tainted (`OutsideSource::Web` / `OutsideSource::ConnectedService`, **read in
   code** at `rust-spike/shell/app/src/chat_provenance.rs:20-28`), and the purchase card shows the
   taint visibly. Static chat standing instructions stay byte-stable per user. The agent discovers
   connected wallets through an owner-scoped read tool, never through the prompt prefix
   (**proposed**).

---

## 3. Wallet Paths Compared

| Path                         | Examples                                                                       | Setup for the person                                                                                                                                                                                                                                                        | Security                                                                                                                                                                                                      | Merchant coverage                                                                                                                                                                                                                 | Unattended buying?                                          | Ready today?                                                                                                                                          |
| ---------------------------- | ------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Tier 1: Wallet Handoff**   | Stripe Link, Shop Pay, PayPal, Apple/Google Pay                                | **None.** Uses wallets the person already has. No API keys, no new account                                                                                                                                                                                                  | **Highest.** Moss holds no wallet credentials and no card numbers. The wallet runs its own SCA, passkey, or 2FA with the person. The disposable takeover context stops wallet cookies outliving the hand-back | **Broad** (**proposed**). Link mode needs a shareable cart URL. Takeover mode covers cookie-backed carts, except strict device-bound storage carts. Apple/Google Pay inside the takeover browser is unverified; Phase 2 checks it | **No.** A watch prepares the cart and asks; the person pays | **Next to build.** Both modes need JS-740/747's networked agent browser (Phase 2a) to reach and read the final total; takeover also needs its Phase 3 |
| **Tier 3: Delegated Tokens** | Stripe Shared Payment Tokens (`spt_...`) + ACP; Shopify UCP + Shop Pay; PayPal | **Low once open** (wallet sign-in, no bank KYC). **Blocked today** for self-hosted personal agents: PayPal Orders v2 needs a Business account; Stripe SPT consumer issuance and ACP/UCP merchant adoption are still rolling out (**verified in provider docs, 2026-12-21**) | **Highest for API checkout.** The wallet binds each token to one seller, one maximum amount, a currency, and a short lifetime. No card number exists anywhere Moss can reach. No browser form fill            | **Narrow today** (ACP/UCP-enabled merchants only)                                                                                                                                                                                 | **Yes**, within the scope the wallet's token enforces       | **Deferred to Phase 4.** Probed in the Phase 0a spike; v1 does not wait for it                                                                        |

**Path:** Ship Tier 1 first. It needs no setup, works worldwide, and proves the purchase card, the
final-total rule, watches, and receipts. Add each Tier 3 wallet behind the same host trait as it
opens delegated tokens to self-hosted agents.

---

## 4. Audit of Existing Rust Seams

All file paths and line numbers below were **read in code** in `~/Jarv1s` on 2026-12-21.

| Seam                                      | Verified location                                                                                                                                                         | What it already gives                                                                                                                                                                                                                                           | Gaps for wallet checkout                                                                                                                                                                                                                                       |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Policy & YOLO gate**                    | `rust-spike/agents/src/approvals.rs:34-48,166-189,208-246`; `rust-spike/agents/src/gateway.rs:34-50`                                                                      | `ToolHost::resolve` supplies per-call `ToolFacts` + `CallFacts`; `call.force_confirm` (`:209`) returns `Route::Confirm` before switched tools (`:217`) and YOLO (`:227`); `confirm_under_yolo` and `Risk::Destructive` also block YOLO auto-run (`:168`).       | No payment tool family or host-verified checkout resolver in `ToolHost::resolve` yet (**searched, not found**).                                                                                                                                                |
| **Chat approval cards & turn grants**     | `rust-spike/shell/contract/src/lib.rs:245-248`; `rust-spike/shell/app/src/chat_approvals.rs:110-171,233-294,336-354,431-437,444-459`                                      | Typed `ApprovalView` + `CardField` (raw tool params stay server-side); `consume` (`:336-354`) matches exact `(actor, turn, module, tool, parameters)` once and marks it `Used`; `allow_for_turn` (`:431-437`) already blocks `danger`, `tainted` and `content`. | `ApprovalKind` (`lib.rs:245-248`) has only `Action` and `Permission`; the approval book is in-memory per turn (no durable authorization table); `group_key` (`:444-459`) groups identical `(turn, kind, module, tool)` calls unless `Purchase` returns `None`. |
| **Conversation taint / provenance**       | `rust-spike/shell/app/src/chat_provenance.rs:20-28,44-48`                                                                                                                 | `OutsideSource::Web` and `OutsideSource::ConnectedService`; `ProvenancePort` marks and reads tainted threads.                                                                                                                                                   | Approval cards do not yet show a purchase-specific taint notice naming the outside source.                                                                                                                                                                     |
| **Secrets & keystore**                    | `rust-spike/safety-core/src/secret.rs:116-122`; `rust-spike/keystore/src/database_secrets.rs:6-15`                                                                        | `SecretCipher::connectors` (AES-256-GCM under keystore-managed `connector-key`, zero new env vars).                                                                                                                                                             | Used only for Tier 3 grants (Phase 4). Tier 1 stores no secret.                                                                                                                                                                                                |
| **Data export**                           | `rust-spike/host-jobs/src/export_sql.rs:190`                                                                                                                              | `encrypted_credential IS NOT NULL AS "hasCredential"` boolean-only projection.                                                                                                                                                                                  | Wallet connections and receipts are not exported yet.                                                                                                                                                                                                          |
| **Existing Connections screen**           | `modules/connectors/moss.module.json:948-953` (`/settings/connections`)                                                                                                   | The per-person Connections screen for mail and calendar accounts, owned by the `connectors` module and listed in Settings under Modules.                                                                                                                        | No wallet group. Checkout lives in the core host, so the screen needs a declared host API to list and remove wallets (§5.4).                                                                                                                                   |
| **Rust app-map builder**                  | `scripts/build-app-map.ts:40-43,77-79`; `packages/shared/src/app-map-rust-settings.ts:32`; `packages/shared/src/app-map-rust-chat.ts:23,37`                               | `buildAppMap({ runtime: "rust" })` includes only core entries tagged `runtime: "rust"` (`belongs` filter).                                                                                                                                                      | Every new core feature, error and remediation must carry `runtime: "rust"`; approval and YOLO wording in `rust-assistant`, `rust-chat-batched-approvals` and `rust-chat-acts-through-app` must name purchases.                                                 |
| **JS-734 egress client**                  | Spec `2026-12-21-agent-authored-custom-connectors-design.md` §4.3 (planned `rust-spike/connector-broker/`)                                                                | DNS-pinned, SSRF-guarded egress (`no_proxy`, `Policy::none`, 3-hop cap, metadata IPs blocked).                                                                                                                                                                  | Not built yet. Watch price and stock checks (Phase 3) and Tier 3 calls (Phase 4) depend on it.                                                                                                                                                                 |
| **Agent browser & takeover (JS-740/747)** | `rust-spike/module-host/src/browser/{cdp.rs,launch.rs,mod.rs}`; Spec `2026-12-20-guided-google-setup-and-browser-handoff-design.md` §7.3 (line 391), §8.1, §11 (line 486) | Existing offline CDP client (`cdp.rs`); JS-740/747 Phases 2a–3 add per-person networked Chromium, no agent JS-eval tool, `http`/`https`-only navigation, freeze/unfreeze, and live takeover with an unlogged input relay (line 391).                            | §11 (line 486) keeps "Payments in the agent browser" out of scope. This spec needs no amendment, because Moss never fills a payment field (§5.3).                                                                                                              |
| **Host scheduled jobs**                   | `rust-spike/host-jobs/src/lib.rs:44-94`; `rust-spike/host-jobs/src/scheduled_read.rs:1-11`                                                                                | Metadata-only job params (`Param::Uuid`, `Int`, `Enum` at `:76-79`), leases, retries with backoff (`:90-94`), and the lease-plus-watchdog pattern in `scheduled_read.rs`.                                                                                       | No `PurchaseWatchCheck` job kind yet (**searched, not found**).                                                                                                                                                                                                |
| **Finance module**                        | `modules/finance/moss.module.json:15-16,144`                                                                                                                              | Owner-only Plaid bank sync and a manual ledger tool (`finance.manual.entry-create`).                                                                                                                                                                            | Separate Wasm module. Receipts stay out of it (§10 D5).                                                                                                                                                                                                        |

---

## 5. Architecture

```text
  Owner Browser (HTTPS + session cookie)               Agent Process (Tool Gateway)
         │  1. Wallets group on Connections                │  • payment_list_wallets, payment_list_receipts (Read)
         │  2. Purchase card (final total)                 │  • payment_prepare_purchase (Always Confirm)
         │  3. Tier 1: checkout link / wiped takeover      │  • payment_watch_propose (Always Confirm)
         │  4. Watch pings arrive as chat messages         │  (NO spend tool; NEVER sees wallet grants)
         ▼                                                 ▼
  ┌─────────────────────────────────────────────────────────────────────────────────────────┐
  │ Moss Rust Host — Wallet Checkout Coordinator (owner-scoped DataContext + FORCE RLS)     │
  │                                                                                         │
  │  • Wallet connections (app.wallet_connections; Tier 3 grant sealed, Tier 1 none)        │
  │  • Authorization ledger (app.payment_authorizations; single-use, 7-field scope hash,    │
  │      immune to YOLO, turn grants and batch decisions)                                   │
  │  • Final-total check (live order-review total read by the host before any card)         │
  │  • Wallet adapters behind one PaymentConnector trait                                    │
  │      - Tier 1: WalletHandoffAdapter (checkout link / disposable takeover context)       │
  │      - Tier 3: DelegatedTokenAdapter slot (Stripe SPT/ACP, Shopify UCP — Phase 4)       │
  │  • Purchase watches (app.purchase_watches) + PurchaseWatchCheck host job                │
  │  • Receipts (app.payment_purchases), separate from Finance                              │
  └─────────────────────────────────────────────────────────────────────────────────────────┘
```

### 5.1 Data Model (Postgres, `FORCE ROW LEVEL SECURITY`, `owner-only`)

New SQL files live in `packages/payments/sql/`, never in `infra/postgres/migrations/` and never
editing applied migrations. **No table has a card-number, CVV, or expiry column.**

1. **`app.wallet_connections`**
   - `id uuid primary key`, `owner_user_id uuid not null`, `display_name text not null`,
     `tier text not null` (`wallet_handoff` | `delegated_token`), `provider text not null`
     (`stripe_link` | `shop_pay` | `paypal` | `apple_pay` | `google_pay` | `stripe_spt` |
     `shopify_ucp`), unique `(owner_user_id, provider)`.
   - `status text not null` (`active` | `needs_reauth` | `disabled`).
   - `encrypted_credential jsonb` (`NULL` for Tier 1; `SecretCipher::connectors` envelope for a Tier
     3 grant, never selected in list queries, exported only as `"hasCredential"`).
   - `created_at`, `updated_at`, `last_used_at`.
2. **`app.payment_authorizations`** (single-use exact-scope approvals)
   - `id uuid primary key`, `owner_user_id uuid not null`, `wallet_connection_id uuid not null`,
     `thread_id uuid`, `turn_id text`, `watch_id uuid` (nullable; set when a watch raised the card;
     no foreign key until Phase 3 creates `app.purchase_watches`).
   - Exact approved scope, all seven fields hashed into `scope_sha256`:
     `merchant_origin text not null` (`https://host[:port]`), `checkout_url text not null`,
     `item_summary text not null`, `quantity int not null default 1`, `amount_minor bigint not null`
     (final total with tax and shipping), `currency char(3) not null`, `wallet_connection_id`. Also
     stored, not hashed: `merchant_name text not null`, `scope_sha256 text not null`.
   - `tainted_at_proposal boolean not null`, `status text not null` (`pending` | `approved` |
     `handed_off` | `completed` | `declined` | `expired` | `failed` | `aborted`), `expires_at` (5
     minutes after approval), `consumed_at`, `idempotency_key uuid not null unique`.
3. **`app.purchase_watches`** (scheduled or conditional; prepare and ask only)
   - `id uuid primary key`, `owner_user_id uuid not null`, `thread_id uuid not null` (where the ping
     is posted), `wallet_connection_id uuid not null`.
   - Bounds (`CHECK` constraints enforce `max_amount_minor > 0`, `max_quantity >= 1`,
     `expires_at > created_at`): `merchant_name text not null`, `merchant_origin text not null`,
     `item_url text not null`, `item_title text not null`, `item_sku text` (nullable),
     `max_quantity int not null`, `max_amount_minor bigint not null`, `currency char(3) not null`,
     `trigger_kind text not null` (`scheduled` | `price_drop` | `back_in_stock`),
     `trigger_spec jsonb not null` (`run_at`, or `target_price_minor` + check interval),
     `expires_at timestamptz not null`.
   - `status text not null` (`pending_approval` | `active` | `preparing` | `asked` |
     `needs_attention` | `stopped` | `expired`), `approved_at`, `stopped_at`, `last_checked_at`,
     `last_error_code`. A watch fires once in v1; recurrence is deferred (§10 Q1).
4. **`app.payment_purchases`** (owner-only receipts)
   - `id uuid primary key`, `owner_user_id uuid not null`, `authorization_id uuid not null unique`,
     `wallet_connection_id uuid not null`, `merchant_name`, `merchant_origin`, `item_summary`,
     `quantity`, `amount_minor`, `currency`, `status` (`completed` | `uncertain` | `failed` |
     `aborted`), `verification_source text not null` (`owner_reported` | `host_observed` |
     `provider_confirmed`), `provider_reference text` (opaque wallet order or token id),
     `merchant_order_ref text`, `created_at`.
   - Separate from `app.admin_audit_events`, so admins never see another person's purchases.
   - Never written into `modules/finance/` (§10 D5).

Phase 4 adds `app.payment_preapprovals` for unattended Tier 3 purchases (§5.2 Flow C).

### 5.2 Purchase Flows

#### Flow A — Tier 1 Wallet Handoff (v1)

1. The agent researches and fills the cart in the agent browser, then advances checkout to the
   store's **final order-review screen**, where tax and shipping are shown.
2. The agent calls `payment_prepare_purchase` with the wallet, merchant, item summary, quantity, and
   either the active agent-browser tab or a shareable checkout URL.
3. **Final-total check.** For a browser-backed checkout, the host reads the order-review total and
   currency from the live page through CDP, checks the tab is `https://` on `merchant_origin`, and
   refuses (`payment_total_not_final`) when it cannot find a final total. For a shareable link with
   no browser session, the host loads the link in a clean context and reads the same total; if the
   store shows no final total before payment, the host refuses rather than raising a card on an
   estimate.
4. The host computes `scope_sha256`, inserts a `pending` row in `app.payment_authorizations`, and
   raises an ungrouped `ApprovalKind::Purchase` card (`force_confirm = true`,
   `allow_for_turn = false`).
5. The owner reviews **Merchant, Item(s) & Quantity, Total, Currency, Wallet** (plus the taint
   notice when outside content entered the chat) and taps **Approve & pay with <wallet>**:
   - **Checkout-link mode** (stores with shareable cart links): the host opens the verified
     `https://` checkout URL in the owner's own browser, where the wallet completes payment. Payment
     finishes outside Moss, so the card is advisory there; the 5-minute TTL and `scope_sha256`
     govern Moss's handoff only. The receipt is `verification_source = 'owner_reported'`.
   - **Takeover mode** (cookie-backed carts, or full-page hosted wallet checkouts such as
     `checkout.stripe.com`, `pay.shopify.com`, `www.paypal.com/checkoutnow`): the host creates a
     **disposable CDP `BrowserContext`** (`Target.createBrowserContext`) and copies
     `merchant_origin` cookies into it one way only, never wallet-provider cookies and never back
     into the agent profile. It freezes the agent's browser tools and gives the owner JS-740/747
     live takeover (§8.1) to sign into their wallet and pay. On **Hand back to Moss** (or timeout or
     abort), the host reads only the non-sensitive order-confirmation summary, if one is showing,
     and **disposes the whole context**, wiping wallet cookies, storage, and sessions (**proposed**;
     proven by the Phase 2 negative control).
6. The host records the receipt (`owner_reported` for link mode, `host_observed` when a confirmation
   was read at hand-back) and returns only `{ status, merchant_order_ref }` to the agent.

#### Flow B — Purchase Watches (v1: prepare the cart, ping, one-tap approval)

1. The agent calls `payment_watch_propose` with every bound in `app.purchase_watches`. The host
   refuses when any bound is missing or wildcarded.
2. The host raises an ungrouped `ApprovalKind::Purchase` card in watch form (`force_confirm = true`,
   `allow_for_turn = false`) that lists every bound and says plainly that Moss will ask again before
   paying. Approving it activates the watch; it authorizes no spending.
3. The host `PurchaseWatchCheck` job (metadata-only payload `{ ownerUserId, watchId }`) owns the
   watch. No chat agent has a tool that fires it.
   - **Trigger check.** For `scheduled`, `now() >= run_at`. For `price_drop` / `back_in_stock`, the
     job fetches `item_url` through **JS-734's SSRF-guarded, DNS-pinned egress client** (`https://`
     only, private and metadata IPs blocked, 3-hop redirect cap, never raw `reqwest`) and checks the
     condition. If it does not hold, the job exits without preparing anything.
   - **Atomic claim.** One Postgres `UPDATE ... SET status = 'preparing'` re-checks
     `status = 'active'`, `expires_at > now()`, and `stopped_at IS NULL`, so concurrent workers
     prepare at most one cart.
   - **Cart prep.** The job starts an isolated cart-prep session with **no payment tools and no
     wallet access** (navigation and cart actions only, scoped to `merchant_origin`). It stops at
     the final order-review screen and returns control to the job.
   - **Bounds check.** The host reads the live final total (Flow A step 3) and checks
     `live_total <= max_amount_minor`, `quantity <= max_quantity`, `currency`, and
     `merchant_origin`. On a miss, or on a CAPTCHA, sign-in wall, or unrecognized layout, the watch
     moves to `needs_attention` and the owner is told in chat.
   - **Ping.** On success the host raises the normal Flow A purchase card for the exact final total
     and posts it as a **chat message** in the watch's thread; a phone push announces that message.
     The watch moves to `asked`. The owner's one tap continues through Flow A step 5.

#### Flow C — Tier 3 Delegated Tokens (Phase 4)

Behind the same `PaymentConnector` trait, after the exact-scope purchase card the host asks the
wallet for a token bound to one seller, the exact final total, the currency, and a short lifetime
(for example a Stripe `spt_...` through Link, or a Shopify UCP checkout token). It submits the token
over HTTPS to the merchant's ACP/UCP checkout endpoint through the JS-734 egress client. No card
number exists anywhere Moss can reach, and there is no browser form fill.

Phase 4 also adds **unattended purchases** for Tier 3 wallets only. A preapproval
(`app.payment_preapprovals`) is opt-in, approved on its own card, and carries hard bounds: exact
`merchant_origin`, `item_url` + `item_title`, `max_quantity`, `max_amount_minor` + `currency`, the
Tier 3 `wallet_connection_id`, `max_uses`, and a required `expires_at`. Only the host watch job can
use one, after re-checking every bound and the trigger in one atomic claim. The wallet's own token
scope then caps what that purchase can spend. No chat agent receives a tool that runs a preapproval.
Phase 4 settles the recurrence and use limits (§10 Q1).

### 5.3 Why the browser spec needs no amendment

JS-740/747 §11 (line 486) keeps "Payments in the agent browser" out of scope, and §7.3 (line 384)
refuses cross-origin form targets. This spec stays inside both rules:

- Moss never fills a payment field. In takeover mode the owner signs into their wallet and pays,
  while the agent's tools are frozen.
- The wallet session lives in a disposable context created for one takeover and destroyed at
  hand-back. It never enters the agent's persistent profile.
- Keystrokes during takeover pass through JS-740/747's input relay unlogged (§7.3, line 391), as for
  any other takeover.

### 5.4 Where wallets appear

v1 has no dedicated payments settings screen (§10 D4). Wallets show as a small **Wallets** group on
the existing Connections screen (`/settings/connections`):

- One row per wallet: name, status, **Remove**. Tier 1 wallets need no sign-in; adding one records
  that the person uses it. Tier 3 wallets (Phase 4) add **Connect** and **Reconnect**.
- Under the rows, a short **Watching** list with one **Stop** button per active watch.
- Receipts appear as the chat message that closes each purchase, through the `payment_list_receipts`
  read tool, and in the data export. A receipts screen is out of v1.

The Connections screen belongs to the `connectors` module, and the wallet tables belong to the core
host. The host therefore exposes the Wallets group through a declared host API that the module
screen reads, so the module never queries payment tables (**proposed**). If the Phase 0b mockup
review finds a module screen cannot host a core-owned group, the fallback is one core pane,
`/settings/wallets`, listed directly beside Connections, with the same single list and no sub-pages.

---

## 6. Threat Model & Verification Matrix

Per `docs/DEVELOPMENT_STANDARDS.md` → _Claims About Security Properties_, every guard below needs a
test observed **failing** when the guard is removed.

| Attack / leak vector                                                                   | Guard                                                                                                                                                                         | Negative-control test (must fail without the guard)                                                                                                                                                                |
| -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Agent clicks "Pay now" after takeover using a lingering wallet login                   | Takeover runs in a disposable CDP `BrowserContext` (one-way merchant-origin cookie copy, never copied back), disposed on hand-back or abort                                   | Takeover on a test storefront that sets a wallet auth cookie; after hand-back the agent context has no wallet cookie and cannot pay (observed surviving with disposal removed)                                     |
| Card raised on an estimate that later grows with tax or shipping                       | Host reads the final order-review total from the live page before raising a card; refuses with `payment_total_not_final` when none is found                                   | Test storefront whose cart page shows a subtotal and whose review page adds tax: calling from the cart page refuses; from the review page the card shows the taxed total                                           |
| Prompt injection triggers an unapproved purchase or abuses YOLO, turn grants, batching | `ApprovalKind::Purchase` sets `force_confirm = true`, `confirm_under_yolo = true`, `Risk::Destructive`, `allow_for_turn = false`, and `group_key = None`                      | Under YOLO in a tainted chat, `payment_prepare_purchase` still returns `Route::Confirm`; `decide_for_turn` and `decide_batch` both refuse a purchase card                                                          |
| Agent changes amount, quantity, currency, URL, merchant, or wallet after approval      | `scope_sha256` hashes all seven scope fields; the host re-reads the live total at handoff                                                                                     | Approve `$10.00`, `qty=1` at `shop-a.test`; handoff for `$10.01`, `qty=2`, `EUR`, `shop-b.test`, another `checkout_url`, another wallet, or a replay all refuse before any handoff                                 |
| Agent invokes payment routes directly or reads a Tier 3 grant                          | `/api/payments/*` routes blocked from `app_callAction`; grants sealed with `SecretCipher::connectors` and never selected in list queries                                      | Agent `app_callAction` against payment routes refuses; a sentinel grant is absent from tool outputs, logs, chat, and the export                                                                                    |
| Watch fires early, prepares twice, overspends, or SSRFs                                | No chat tool fires a watch; host job checks the trigger, claims atomically, fetches only through JS-734 egress, and checks bounds against the live final total before pinging | Job before `run_at` or above `target_price_minor` does nothing; 10 concurrent workers raise one card; `127.0.0.1` / `169.254.169.254` item URLs refuse; a total above `max_amount_minor` goes to `needs_attention` |
| A watch spends without the person (v1)                                                 | The watch job has no spend path; it only raises a Flow A card                                                                                                                 | Fire a watch with no owner action; no handoff starts and no receipt exists                                                                                                                                         |
| Cross-user or admin reads, approves, or stops another person's wallet or watch         | `FORCE ROW LEVEL SECURITY` (`owner-only`) on all four tables; `DataContext` per actor                                                                                         | User B and an admin list, approve, stop, or remove User A's wallets, authorizations, watches, and receipts; all return empty, 403, or 404                                                                          |
| Tier 3 token reused, widened, or sent to the wrong merchant (Phase 4)                  | The wallet binds each token to seller, amount, currency, and lifetime; the host requests exactly the approved scope                                                           | Against a stand-in ACP/UCP endpoint, a replayed, over-amount, or wrong-seller token is rejected                                                                                                                    |

### Known Limits (Stated Honestly)

1. **Link mode is advisory.** When checkout finishes in the person's own browser, Moss cannot see or
   enforce what is paid. The receipt is `owner_reported`.
2. **Saved one-click cards in the persistent agent browser.** Takeover keeps wallet logins out of
   the agent browser. If the owner signs that browser into a store that keeps a one-click card on
   file, click heuristics cannot block every custom store button. Moss's guidance is to keep saved
   cards off store accounts used in the agent browser.
3. **CAPTCHA, 3-D Secure, and bot checks.** Moss never bypasses them. Interactive checkouts pause
   and offer takeover; watches move to `needs_attention` and tell the owner in chat.
4. **No confinement gate for payments.** OS-level agent confinement is enforced on Linux only
   (`rust-spike/agents/src/confine.rs:1-16,107-119`, JS-734 Known Limit 2); on macOS and Windows the
   agent runs as the same OS user as the server. Ben decided on 2026-12-21 not to gate payments on
   it (§10 D2). Tier 1 stores no wallet secret, so there is nothing to read. A Tier 3 grant could be
   read by a hostile agent off Linux; the exposure is whatever that wallet lets the grant do without
   the person. The Phase 0a spike records this per wallet before any Tier 3 adapter ships.
5. **Card details typed by hand during takeover.** If a person types a card number into a store's
   own form during takeover, the keystrokes pass through the JS-740/747 input relay unlogged and go
   to the store. Moss never stores or reads them, but this spec does not claim the relay as a
   card-number boundary.
6. **A card-issuer API wired up by hand.** Nothing stops an owner adding a card-issuing service as a
   generic JS-734 custom connector themselves. Moss does not offer, recommend, or use one, and no
   flow in this spec calls one, but there is no denylist (§10 D2).
7. **Finding the final total reads the page.** The host recognizes the order-review screen and its
   total from the page's structure. An unusual or hand-built checkout may show a subtotal the check
   takes for the final total, or hide the total so the check refuses. The person's wallet always
   shows the real amount before they pay, and refusal is the default when no total is found. Phase 1
   tests the check against several real checkout layouts as well as the refusal path.

---

## 7. App Map Truthfulness Plan

This PR is **design-only**, so it edits no `packages/shared/src/app-map-*.ts` file and no
`tests/unit/app-map-integrity.test.ts`. `scripts/build-app-map.ts:40-43,77-79` (**read in code**)
includes only core entries tagged `runtime: "rust"` in the Rust map, so every new core entry below
carries `runtime: "rust"` and lands in the same PR as the code that ships it (per `CLAUDE.md` and
`docs/DEVELOPMENT_STANDARDS.md` → App Map Truthfulness).

- **Phase 1 PR (purchase card, Tier 1 link handoff, Wallets group):**
  - In `modules/connectors/moss.module.json`, update the Connections setting description
    (`:948-953`) and its `features` metadata to describe the Wallets group (rows, Remove, Watching
    list). If the §5.4 fallback is taken instead, add core screen `rust-wallets`
    (`/settings/wallets`, `runtime: "rust"`, scope `user`) to `app-map-rust-settings.ts`, register
    it in `rust-spike/shell/app/src/shell_routes.rs`, and add it to the expected Rust screen list in
    `tests/unit/app-map-integrity.test.ts`.
  - Update the Rust-tagged approval entries `rust-assistant`
    (`packages/shared/src/app-map-rust-settings.ts:32`), `rust-chat-batched-approvals`
    (`packages/shared/src/app-map-rust-chat.ts:23`), and `rust-chat-acts-through-app`
    (`app-map-rust-chat.ts:37`) (all **read in code**) to say YOLO, "Approve all of these this
    turn", and batch approvals never cover purchases or watches.
  - Add a new `packages/shared/src/app-map-rust-payments.ts`, spread into `CORE_APP_FEATURES`,
    `CORE_APP_ERRORS`, and `CORE_APP_REMEDIATIONS` in `app-map-core.ts`, with feature
    `rust-wallet-checkout` and errors `payment_wallet_not_connected`, `payment_total_not_final`,
    `payment_approval_expired`, `payment_scope_mismatch`, and `payment_origin_mismatch`, each with a
    remediation. Assert them in `tests/unit/app-map-integrity.test.ts` and run
    `pnpm vitest run tests/unit/app-map-integrity.test.ts`.
  - Update `rust-data-export` (`app-map-core.ts:101`) when wallet and receipt rows join
    `rust-spike/host-jobs/src/export_sql.rs`.
- **Phase 2 PR (takeover mode):** update `rust-wallet-checkout` to describe takeover and add error
  `payment_takeover_ended` with a remediation.
- **Phase 3 PR (watches):** add feature `rust-purchase-watches` and errors
  `payment_watch_needs_attention` and `payment_watch_expired`, and update the Connections
  description for the Watching list.
- **Phase 4 PR (Tier 3):** update `rust-wallet-checkout` to list enabled token wallets, add
  `rust-purchase-preapprovals` if unattended purchases ship, and add Connect/Reconnect to the
  Connections description.

---

## 8. Phased Build & Verification Plan

| Phase                                      | Depends on                                      | Deliverables                                                                                                                                                                                                                                                                                                                                                     | Verification gate                                                                                                                                                                                                                                  |
| ------------------------------------------ | ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **0a. Tracking & wallet spike**            | None                                            | GitHub `task` issues on project 2. Spike: which wallets let a self-hosted personal agent obtain delegated tokens today (Stripe `link-cli` / SPT, Shopify UCP, PayPal), and for each, what a stored grant can do without the person (§6 Known Limit 4).                                                                                                           | Spike findings recorded on the tracking issue.                                                                                                                                                                                                     |
| **0b. UI design gate**                     | Phase 0a                                        | Front-end design discussion with Ben producing agreed `@moss/ui` mockups, with empty, loading, tainted, and error states, for: (1) purchase card, (2) watch card and its chat ping, (3) the Wallets group on Connections, including the Watching list.                                                                                                           | Agreed mockups committed in `docs/superpowers/specs/` before product code (`docs/DEVELOPMENT_STANDARDS.md`).                                                                                                                                       |
| **1. Purchase card & Tier 1 link handoff** | Phase 0b + JS-740/747 Phase 2a                  | SQL (`FORCE RLS`, `owner-only`) for `app.wallet_connections`, `app.payment_authorizations`, `app.payment_purchases`; `ApprovalKind::Purchase` (YOLO, turn-grant and batch immune); `payment_list_wallets`, `payment_prepare_purchase`, `payment_list_receipts`; final-total check; link-mode handoff; Wallets group; metadata-only export; app-map updates (§7). | RLS tests (owner, user B, admin); negative controls for YOLO, turn grants, batch, seven-field scope drift, and the final-total rule; live-path UI proof on a dev instance; `app-map-integrity.test.ts`, `check:design-tokens`, `check:ui-classes`. |
| **2. Tier 1 takeover mode**                | Phase 1 + JS-740/747 Phase 3                    | Disposable CDP `BrowserContext` per takeover, one-way merchant-origin cookie copy, full disposal on hand-back, `host_observed` confirmation summary.                                                                                                                                                                                                             | Live-path proof on a local test storefront: cart survives into takeover, owner pays, hand-back wipes the wallet cookie (negative control observed failing without disposal); no keystrokes in logs or agent output.                                |
| **3. Purchase watches**                    | Phase 1 + JS-734 egress + JS-740/747 Phase 2a   | `app.purchase_watches`; watch card; `payment_watch_propose`; host `PurchaseWatchCheck` job (trigger check, atomic claim, no-payment-tool cart prep, live bounds check, chat-message ping with push); Watching list with Stop.                                                                                                                                    | Negative controls for early firing, 10-worker concurrency, expiry, stop, SSRF item URLs, over-bound totals, and "no spend without a tap"; live-path proof where a price drop on a test storefront posts a ready-to-approve card in chat.           |
| **4. Tier 3 delegated tokens**             | Phase 1 + Phase 0a spike showing an open wallet | `DelegatedTokenAdapter` for the first wallet open to self-hosted agents, sealed grant setup, Connect/Reconnect on the Wallets group, optional unattended preapprovals (§5.2 Flow C).                                                                                                                                                                             | Stand-in ACP/UCP checkout proof (approval, scoped token, merchant checkout, receipt) with token scope and replay negative controls; preapproval bound and concurrency tests if preapprovals ship.                                                  |

---

## 9. Alternatives Considered

- **Storing the person's real card encrypted in Moss and filling it in:** Rejected. Moss would
  become a holder of card data, which Ben's framing rules out.
- **A user-owned single-use virtual-card API (such as Privacy.com):** Rejected on 2026-12-21 (§10
  D1). Moss would mint and type raw card numbers and would steer people into opening new financial
  accounts. Removing it also removes the issuer denylist, the extra card-number scrubbing, the
  payment-iframe amendment to JS-740/747, and the confinement gate that existed only to protect it.
- **A dedicated payments settings suite in v1:** Rejected (§10 D4). A small Wallets group beside the
  existing connections covers v1.
- **Running wallet takeover in the agent's persistent browser profile:** Rejected. Wallet cookies
  would outlive the hand-back and let a plain click pay with no card.
- **Unattended watch purchases in v1:** Rejected (§10 D3). Without a wallet-enforced token, the only
  thing bounding an unattended spend would be Moss's own checks.
- **Building checkout inside `modules/finance/`:** Rejected. It breaks module isolation and would
  make every person install Finance to buy anything.

---

## 10. Decisions (resolved 2026-12-21)

Ben settled the direction on 2026-12-21. These replace every earlier JS-735 open question.

- **D1. Wallets only; Tier 2 dropped.** Moss connects only wallets the person already has (Tier 1
  handoff and takeover), plus Tier 3 delegated tokens as each wallet exposes them. The virtual-card
  tier is gone. Moss never touches, sees, stores, or types card numbers and never sets up financial
  infrastructure for anyone.
- **D2. No cross-spec amendments and no confinement gate.** No payment-iframe amendment to
  JS-740/747, no card-issuer denylist or card-number scrubbing added to JS-734, and no Linux-only
  gate on payments. §5.3 and §6 Known Limits 4 and 6 state what follows.
- **D3. Watches prepare and ask.** Scheduled and conditional watches prepare the cart and ping the
  person for one-tap wallet approval. Unattended buying waits for real delegated-token APIs (Phase
  4).
- **D4. No payments settings suite in v1.** Wallets are simple per-person connections beside the
  existing connections.
- **D5. Final total first; receipts stay out of Finance.** The card is raised only at the final
  order-review total with tax and shipping. Receipts stay in `app.payment_purchases` with no
  automatic write to Finance, so Plaid-synced charges are never duplicated.

These follow from the decisions above and are this spec's choices, not separate rulings:

- The Wallets group sits on the existing Connections screen, with `/settings/wallets` as the
  fallback (§5.4), following D4.
- SQL lives in a new `packages/payments/sql/`, because the wallet tables belong to the core host and
  no existing package owns checkout.
- v1 has no "up to" ceiling amount on purchase cards, following D5's final-total rule.

Deferred to the phase that needs them, not resolved:

- **Q1.** Whether watches and Phase 4 preapprovals may recur, and their use and expiry limits.
- **Q2.** Whether to offer a per-wallet spending cap, and whether to add a one-tap "Log in Finance"
  button on a receipt through Finance's declared API.
