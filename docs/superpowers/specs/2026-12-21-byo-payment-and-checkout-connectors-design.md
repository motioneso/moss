# Bring-Your-Own Payment and Checkout Connectors

- **Status:** Draft for Ben's approval. No product code written. No implementation starts until Ben
  approves this spec (Phase 0a), settles the open questions (§10), and approves the screen mockups
  (Phase 0b).
- **Task:** JS-735
- **Date:** 2026-12-21
- **Scope:** Core Rust host (`rust-spike/`), owning-package Postgres SQL (`packages/payments/sql/`
  or unified under `packages/integrations/sql/` per §10 Q2), shared app-map metadata
  (`packages/shared/` and `tests/unit/app-map-integrity.test.ts`). Design-only in this PR.
- **Builds on:** Internal payments & parity backlog note (2026-12-20, item 10, kept outside this
  public repo),
  [Agent-authored custom connectors with surrogate-token vault](2026-12-21-agent-authored-custom-connectors-design.md)
  (JS-734),
  [Guided Google setup, masked sign-in and browser takeover](2026-12-20-guided-google-setup-and-browser-handoff-design.md)
  (JS-740/JS-747, §7–§8),
  [Rust Moss Settings and confirmation on every action](2026-12-16-rust-settings-and-confirmations-design.md).

Every security statement below carries a verification mark per `docs/DEVELOPMENT_STANDARDS.md`:
**read in code** (verified in `~/Jarv1s` on 2026-12-21), **verified in provider docs (2026-12-21)**,
**searched, not found**, or **proposed**.

---

## 1. Framing, Problem & Goal

**Explicit framing (Ben, 2026-12-20):** Moss is **not** a wallet, card issuer, or payment service,
and Moss **never** custodies funds or holds a user's permanent payment card numbers. Instead, Moss
connects to payment and checkout services the user already has or chooses to set up (such as Stripe
Link, Shop Pay, PayPal, or user-owned single-use virtual card APIs like Privacy.com) via the
easiest secure setup path.

**Problem:** Today Moss can research products and navigate websites (once JS-740/747's Option A
agent browser ships), and JS-734 lets Moss call authenticated HTTP/MCP services via a surrogate
vault, but Moss has no safe purchasing boundary:

- Passing a payment API key to JS-734's generic `custom_connector_call` would return raw single-use
  card numbers (`pan`/`cvv`) directly into the agent's tool result — violating the core payment
  invariant.
- Existing chat approval cards (`rust-spike/shell/app/src/chat_approvals.rs`) have no purchase-bound
  authorization primitive, allow turn-level grants on non-danger actions, and have no way to bind an
  optional preapproval to a scheduled or conditional purchase.
- Consumer checkout wallets (Stripe Link, Shop Pay, PayPal) and virtual-card issuers (Privacy.com)
  sit at very different points on the **setup friction vs. security vs. automation** curve.

**Goal:** Give Moss one unified, non-custodial **Payment & Checkout Coordinator** in the Rust host
that supports three progressive connector tiers behind one invariant-enforcing purchase boundary:

1. **Tier 1 — Zero-Setup Wallet Checkout Handoff** (Stripe Link, Shop Pay, PayPal, Apple/Google
   Pay): zero API setup, works globally on day one via checkout-link handoff or JS-740/747 live
   browser takeover.
2. **Tier 2 — User-Owned Single-Use Virtual Card API** (Privacy.com first): layers on JS-734's
   sealed credential entry and SSRF-guarded egress, mints an issuer-capped single-use card strictly
   inside Rust host `Secret` memory, injects it into verified checkout fields without the agent ever
   seeing PAN/CVV, and unlocks unattended tightly-bound preapprovals.
3. **Tier 3 — Native Agentic One-Time Token Protocols** (Stripe Link Shared Payment Tokens / ACP,
   Shopify UCP / Shop Pay, PayPal Agent Ready): adapter slot ready behind the same host trait once
   consumer/self-hosted token issuance and merchant adoption mature.

---

## 2. Hard Invariants

1. **Non-custodial, zero permanent card storage.** Moss holds no funds, operates no wallet, and
   never stores permanent credit/debit card numbers (PANs) or CVVs on disk or in Postgres. Only the
   user's chosen connector's sealed API key / OAuth token (Tier 2/3) or non-secret display metadata
   (Tier 1) is persisted (**proposed**).
2. **Agent never sees, receives, or types raw card numbers.** Neither permanent nor ephemeral
   single-use PANs, CVVs, or expiries ever enter a model prompt, chat turn, tool argument, tool
   result, `CONNECTOR.md`, helper script, command line (`argv`), server log, pg-boss job payload,
   screenshot/DOM snapshot visible to the agent, or user data export. Payment connectors are **never**
   exposed through JS-734's raw-response `custom_connector_call` or `custom_connector_exec` tools;
   host-minted single-use card details live only in `safety_core::secret::Secret` (zeroized on drop,
   no `Debug`/`Display`/`Serialize`/`Clone`, **read in code** at `rust-spike/safety-core/src/secret.rs:18-66`)
   and are typed directly by the host browser service while the agent is frozen (**proposed**).
3. **Exact-scope approval card on every purchase — YOLO and turn-grant immune.** Every purchase
   raises a dedicated, ungrouped approval card (`ApprovalKind::Purchase`) showing host-verified
   **merchant** (name + HTTPS origin), **item(s)** (summary + quantity), **amount** (exact total or
   hard ceiling in minor units), **currency** (ISO 4217), and **source** (connected provider +
   funding label). Purchase execution tools set `risk: Risk::Destructive`,
   `confirm_under_yolo: true`, and `CallFacts.force_confirm = true` so neither YOLO mode
   (`rust-spike/agents/src/approvals.rs:208-238`, **read in code**) nor `turn_grants` /
   `decide_batch` (`rust-spike/shell/app/src/chat_approvals.rs:106-143,234-294`, **read in code**)
   can ever auto-approve or bundle a purchase. Approval mints a single-use, short-lived (5-minute
   TTL) host authorization record bound to the exact canonical hash of those five fields; any drift
   between approval and checkout aborts execution (**proposed**).
4. **Tightly-bound optional preapprovals only.** Preapprovals are opt-in and never open-ended
   spending allowances. A preapproval must be explicitly approved by the owner on an
   `ApprovalKind::PurchasePreapproval` card (never inferred from email, web pages, or agent text),
   requires **all** hard bounds — exact `merchant_origin`, specific `item_spec` + `max_quantity`,
   hard `max_amount_minor` + `currency`, specific unattended-capable `connector_id`, `max_uses`
   (default `1`), and required `expires_at` — is revocable immediately from `/settings/payments`,
   and is executed only by a deterministic host job (`rust-spike/host-jobs/`) that atomically
   consumes the row in Postgres before spending (**proposed**).
5. **Owner-only isolation, no admin bypass.** Payment connectors, setup sessions, purchase
   authorizations, preapprovals, and purchase receipts use PostgreSQL `FORCE ROW LEVEL SECURITY`
   (`owner_user_id = app.current_actor_user_id()`). Admins cannot inspect, edit, approve, revoke, or
   invoke another person's payment connectors or purchase history (**proposed**, matching
   `CLAUDE.md`).
6. **Zero new required deployment config & strict module isolation.** BYO payment connector
   credentials seal with `SecretCipher::connectors` (`connector-key`, already in keystore custody at
   `rust-spike/keystore/src/database_secrets.rs:6-15`, **read in code**), adding zero required env
   vars. Payment connectors live in the core Rust host, never importing `modules/finance/` internals
   or querying `app.finance_*` tables (**proposed**).
7. **Outside-content tainting & prompt-cache discipline.** All merchant pages, catalog responses,
   and payment API responses mark the chat thread tainted (`OutsideSource::Web` /
   `OutsideSource::ConnectedService`, **read in code** at
   `rust-spike/shell/app/src/chat_provenance.rs:20-41`), surfaced visibly on the Purchase Approval
   Card. Static chat standing instructions remain byte-stable per user; connected payment sources
   are discovered via an owner-scoped read tool, never interpolated into the prompt prefix
   (**proposed**).

---

## 3. Setup Friction vs. Security Comparison

| Rail / Approach                                                                                   | Examples                                                                                                                         | User Setup Friction                                                                                                                                                                                                                                                                                                                                                                       | Security & Blast Radius                                                                                                                                                                                                                                                                        | Merchant Coverage                                                          | Supports Unattended Preapproval?                                            | Self-Hosted Viability Today                                                                                                                              |
| ------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- | --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Tier 1: Wallet Checkout Handoff** (checkout link in user's browser or JS-740/747 live takeover) | Stripe Link, Shop Pay, PayPal, Apple/Google Pay                                                                                  | **Zero** — uses wallets the user already has; no API keys, no KYC, no new account                                                                                                                                                                                                                                                                                                         | **Highest** — Moss sees zero credentials, zero PANs, zero PCI scope; wallet enforces SCA / passkey / 2FA directly with the user                                                                                                                                                                | **Universal** (every web store supporting those wallets or guest checkout) | **No** (can watch & alert with a ready cart, but user clicks Pay)           | **Ready immediately** (checkout link needs no browser; live takeover layers on JS-740/747 Phase 3)                                                       |
| **Tier 2: User-Owned Single-Use Virtual Card API**                                                | Privacy.com personal Developer API (`api.privacy.com`)                                                                           | **Medium** — requires a US Privacy.com account, bank link, CIP identity verification with Privacy, and pasting an Issuing API key on Moss's sealed page (**verified in provider docs, 2026-12-21**)                                                                                                                                                                                       | **Very High** — issuer enforces hard per-card `SINGLE_USE` + `spend_limit` (cents) + merchant lock; API key sealed via JS-734; ephemeral PAN/CVV stay strictly in host `Secret` memory and are closed on abort. Higher complexity than Tier 1/3 because host must inject into checkout iframes | **Near-universal** (any merchant accepting Visa/Mastercard online)         | **Yes** — host job mints exact-capped single-use card only when bounds hold | **Ready for US users** (Privacy personal API remains active and distinct from B2B Lithic; US-only limitation, **verified in provider docs, 2026-12-21**) |
| **Tier 3: Native One-Time Payment Token / Agentic Checkout APIs**                                 | Stripe Link Shared Payment Tokens (`spt_...`) + ACP; Shopify UCP (`/.well-known/ucp`) + Shop Pay; PayPal Agent Ready / Orders v2 | **Low once open** (OAuth/Link sign-in, no new bank KYC), **High/Blocked today** for arbitrary self-hosted personal agents: PayPal REST Orders v2 mandates Business accounts; Shop Pay forbids third-party checkout token injection; Stripe SPT consumer issuance (`link-cli` / Link vault) and ACP/UCP merchant support are still rolling out (**verified in provider docs, 2026-12-21**) | **Highest for API checkout** — token cryptographically bound to seller ID, exact max amount, currency, and short TTL; zero PANs even in host memory; zero browser form-fill fragility                                                                                                          | **Narrow today** (only ACP/UCP-enabled merchants)                          | **Yes** (where protocol permits pre-authorized scoped tokens)               | **Adapter-ready, deferred to Phase 5** (track Stripe SPT / Shopify UCP via a Phase 0a/5 spike; do not block v1 on partner-gated APIs)                    |

**Recommended path:** Ship **Tier 1 first** (zero setup friction, works for every user worldwide,
proves the exact-scope Purchase Approval Card and receipt ledger with zero PCI exposure), layer
**Tier 2 (Privacy.com)** next on top of JS-734's sealed credential vault + JS-740/747's per-person
Chromium browser for universal automated checkout and tightly-bound preapprovals, and keep **Tier 3**
behind the same host `PaymentConnector` trait as an additive Phase 5 adapter as open consumer token
APIs stabilize.

---

## 4. Audit of Existing Rust Seams

All file paths and line numbers below were **read in code** in `~/Jarv1s` on 2026-12-21.

| Seam                                                   | Verified Location                                                                                                                                   | What It Already Gives                                                                                                                                                                                                                                                       | Gaps for Payment & Checkout Connectors                                                                                                                                                                                                                                                   |
| ------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Policy & YOLO gate**                                 | `rust-spike/agents/src/approvals.rs:34-48,167-189,208-246`; `rust-spike/agents/src/gateway.rs:34-50`                                                | `ToolHost::resolve` supplies per-call `ToolFacts` + `CallFacts`; `call.force_confirm = true` (`:209`) returns `Route::Confirm` _before_ YOLO (`:225`) and _before_ switched tools (`:215`); `confirm_under_yolo` (`:168`) and `Risk::Destructive` also block YOLO auto-run. | No payment tool family or host-verified checkout resolver wired into `ToolHost::resolve` yet (**searched, not found**).                                                                                                                                                                  |
| **Chat approval cards & turn grants**                  | `rust-spike/shell/contract/src/lib.rs:236-306`; `rust-spike/shell/app/src/chat_approvals.rs:18-45,70-170,234-294,340-460`                           | Typed `ApprovalView` + `CardField` (raw tool params stay server-side); `Book::consume` (`:338-355`) matches exact `(actor, turn, module, tool, parameters)` once and marks `Used`; `allow_for_turn` (`:427-434`) already blocks `danger` / `tainted` / `content`.           | `ApprovalKind` (`lib.rs:238-241`) only has `Action` and `Permission`; `Book` is in-memory per turn (no durable Postgres authorization or multi-day preapproval table); `group_key` (`:441-456`) can batch identical `(turn, kind, module, tool)` calls unless `Purchase` returns `None`. |
| **Conversation taint / provenance**                    | `rust-spike/shell/app/src/chat_provenance.rs:20-47,76-120`                                                                                          | `PgProvenance` durably records `OutsideSource::Web` and `OutsideSource::ConnectedService` in `app.chat_conversation_provenance` and caches tainted threads in memory.                                                                                                       | Approval cards do not yet surface a purchase-specific taint banner naming which outside source influenced the cart.                                                                                                                                                                      |
| **Secrets, keystore & safety rules**                   | `rust-spike/safety-core/src/secret.rs:18-70,122`; `rust-spike/keystore/src/database_secrets.rs:6-15`; `rust-spike/tools/check-safety-rules.sh:1-68` | Zeroized non-printable `Secret`, `SecretCipher::connectors` (AES-256-GCM under keystore-managed `connector-key`, zero new env vars), and static rule checker for `std::fs` and `expose_secret`.                                                                             | `check-safety-rules.sh` scans only `safety-core/src` and `tasks/src`; new payment crate must be added to both the scan and Rule 3's narrow allowlist.                                                                                                                                    |
| **Redaction & export leak guards**                     | `rust-spike/safety-core/src/redact.rs:7-205`; `rust-spike/shell/app/src/chat_steps.rs:449-500`; `rust-spike/host-jobs/src/export_sql.rs:180-198`    | Marker-based JSON/text/query redaction (`redact.rs`), PEM + provider-prefix regexes (`chat_steps.rs:474-500`), and `hasCredential` boolean-only projection in data exports (`export_sql.rs:190`).                                                                           | **No Luhn-validated PAN or CVV-context redaction** in `redact.rs` or `chat_steps.rs` (**read in code**); no value-aware ephemeral card scrubber during active checkout.                                                                                                                  |
| **Custom connector vault & egress (JS-734)**           | Spec `2026-12-21-agent-authored-custom-connectors-design.md` §4.2–§4.3 (planned `rust-spike/connector-broker/`)                                     | Sealed owner-only credential setup page, `SecretCipher::connectors` storage, DNS-pinned SSRF-guarded egress (`no_proxy`, `Policy::none`, 3-hop cap, metadata IPs blocked), owner-only event log.                                                                            | Not yet built (JS-734 Phase 1–3 dependency for Tier 2/3). Generic `custom_connector_call` returns response bodies to the agent and must be **blocked** from payment credentials.                                                                                                         |
| **Agent browser, masked fill & takeover (JS-740/747)** | `rust-spike/module-host/src/browser/{cdp.rs,launch.rs,mod.rs}`; Spec `2026-12-20-guided-google-setup-and-browser-handoff-design.md` §7–§8           | Existing offline CDP client (`cdp.rs`); JS-740/747 Phase 2–3 adds per-person networked Chromium, no agent JS-eval tool, `http`/`https`-only navigation, freeze/unfreeze secure entry, and live takeover.                                                                    | JS-740/747 §11 explicitly marks payments out of scope; its password vault requires same-origin `<input type="password">`, whereas real checkouts use cross-origin payment processor iframes (`js.stripe.com`, Shopify, Adyen) that need dedicated frame-origin verification (§5.3).      |
| **Host scheduled jobs**                                | `rust-spike/host-jobs/src/lib.rs:42-90`, `scheduled_read.rs:1-70`                                                                                   | Metadata-only job params (`Uuid`, `Int`, `Enum` — no free text or secrets), leases, retries with backoff, watchdog recovery pattern (`scheduled_read.rs`).                                                                                                                  | No `PaymentPreapprovalCheck` or `PaymentCardReconcile` job kind yet (**searched, not found**).                                                                                                                                                                                           |
| **Finance module**                                     | `modules/finance/moss.module.json:1-160`                                                                                                            | Owner-only bank sync (Plaid) and manual transaction ledger (`finance.manual.entry-create`, `card: prepareChatAction`).                                                                                                                                                      | Separate Wasm module; payment connectors stay in core host to honour `CLAUDE.md` module isolation (optional opt-in receipt recording via public API only in a later slice).                                                                                                              |

---

## 5. Architecture

```text
  Owner Browser (HTTPS + session cookie)                 Agent Process (Confinement + Tool Gateway)
         │  1. Sealed connector setup (/settings/payments)         │  • payment_list_sources (Read)
         │  2. Exact-scope Purchase Approval Card                  │  • payment_prepare_purchase (Always Confirm)
         │  3. Tier 1: Open checkout link / live takeover          │  • payment_propose_preapproval (Always Confirm)
         │  4. Revoke preapproval / view receipts                  │  (NEVER receives raw API keys, PAN, CVV, or SPT)
         ▼                                                         ▼
  ┌──────────────────────────────────────────────────────────────────────────────────────────────────┐
  │ Moss Rust Host — Payment & Checkout Coordinator (owner-scoped DataContext + FORCE RLS)           │
  │                                                                                                  │
  │  • Payment Connector Store (app.payment_connectors, SecretCipher::connectors — JS-734 pattern)   │
  │  • Authorization & Preapproval Ledger (app.payment_authorizations, app.payment_preapprovals)     │
  │      - Atomic single-use claim + exact scope hash (merchant, item, max_amount, currency, source) │
  │      - Immune to YOLO, turn_grants, and decide_batch                                             │
  │  • Host Payment Connector Adapters (reuses JS-734 SSRF-guarded egress; NEVER raw agent proxy)    │
  │      - Tier 1: WalletHandoffAdapter (checkout URL / JS-740/747 live takeover; zero creds)        │
  │      - Tier 2: PrivacyVirtualCardAdapter (host-only POST /v1/card -> Secret<PAN,CVV,Exp>)        │
  │      - Tier 3: NativeTokenAdapter slot (Stripe SPT/ACP, Shopify UCP, PayPal Agentic — Phase 5)   │
  │  • Host Checkout Injector (extends JS-740/747 browser service; frozen agent; verified top-level  │
  │      merchant origin + curated HTTPS payment-iframe allowlist; closes card on abort/failure)     │
  │  • Preapproval & Card-Close Reconciler Jobs (rust-spike/host-jobs/, metadata-only payloads)      │
  └──────────────────────────────────────────────────────────────────────────────────────────────────┘
```

### 5.1 Data Model (Postgres, `FORCE ROW LEVEL SECURITY`, `owner-only`)

New SQL files live in the owning package's `sql/` directory (`packages/payments/sql/`, or
`packages/integrations/sql/` if co-located per §10 Q2) — never in `infra/postgres/migrations/` and
never editing applied migrations. **No table ever has a PAN, CVV, or full card-expiry column.**

1. **`app.payment_connectors`**
   - `id uuid primary key`, `owner_user_id uuid not null`, `slug text not null` (unique per owner),
     `display_name text not null`, `tier text not null` (`wallet_handoff` | `virtual_card_api` |
     `token_api`), `provider text not null` (`stripe_link` | `shop_pay` | `paypal` | `browser_wallet`
     | `privacy_com` | `stripe_spt` | `shopify_ucp`).
   - `status text not null` (`pending_setup` | `active` | `needs_reauth` | `disabled`).
   - `funding_label text` (non-secret display string, e.g., `"Privacy.com · Personal"` or
     `"Shop Pay (browser wallet)"`), `supported_currencies text[] not null default '{USD}'`,
     `supports_preapproval boolean not null default false`, `per_purchase_cap_minor bigint`
     (optional owner-set safety ceiling across all purchases on this source).
   - `allowed_hosts jsonb not null` (fixed per first-party provider adapter, e.g.,
     `["https://api.privacy.com:443"]` — immutable by agent tools).
   - `encrypted_credential jsonb` (`NULL` for Tier 1; `SecretCipher::connectors` AES-256-GCM
     envelope for Tier 2/3, never selected in list queries, projected only as
     `encrypted_credential IS NOT NULL AS "hasCredential"` in `export_sql.rs`).
   - `created_at`, `updated_at`, `last_used_at`.
2. **`app.payment_authorizations`** (single-use exact-scope approvals)
   - `id uuid primary key`, `owner_user_id uuid not null`, `connector_id uuid not null`,
     `thread_id uuid`, `turn_id text`, `preapproval_id uuid` (nullable; set when minted from a
     preapproval job).
   - Exact approved scope: `merchant_name text not null`, `merchant_origin text not null`
     (`https://host[:port]`), `checkout_url text`, `item_summary text not null`,
     `quantity int not null default 1`, `amount_minor bigint not null`, `currency char(3) not null`,
     `amount_is_ceiling boolean not null default false`, `scope_sha256 text not null`.
   - `tainted_at_proposal boolean not null`, `status text not null` (`pending` | `approved` |
     `executing` | `completed` | `declined` | `expired` | `failed` | `aborted`), `expires_at`
     (5 min after approval), `consumed_at`, `idempotency_key uuid not null unique`.
3. **`app.payment_preapprovals`** (optional tightly-bound scheduled/conditional purchases)
   - `id uuid primary key`, `owner_user_id uuid not null`, `connector_id uuid not null` (must have
     `supports_preapproval = true`).
   - Hard immutable bounds (all `NOT NULL`, `CHECK` constraints enforcing `max_amount_minor > 0`,
     `max_quantity >= 1`, `max_uses >= 1`, `expires_at > created_at`): `merchant_name`,
     `merchant_origin`, `item_url`, `item_title`, `item_sku`, `max_quantity`, `max_amount_minor`,
     `currency`, `trigger_kind` (`scheduled` | `price_drop` | `back_in_stock`),
     `trigger_spec jsonb not null` (e.g., `run_at` or `target_price_minor` + check interval),
     `max_uses int not null default 1`, `uses_consumed int not null default 0`,
     `expires_at timestamptz not null`.
   - `status text not null` (`pending_approval` | `active` | `executing` | `fulfilled` | `revoked` |
     `expired` | `failed`), `approved_at`, `revoked_at`, `last_checked_at`, `last_error_code`.
4. **`app.payment_purchases`** (owner-only receipt & audit ledger)
   - `id uuid primary key`, `owner_user_id uuid not null`, `authorization_id uuid not null unique`,
     `connector_id uuid not null`, `merchant_name`, `merchant_origin`, `item_summary`,
     `amount_minor`, `currency`, `status` (`completed` | `uncertain` | `failed` | `aborted`),
     `provider_reference text` (e.g., opaque Privacy card token ID — **never** PAN/CVV),
     `card_last4 char(4)` (optional, non-sensitive display suffix), `card_closed_at timestamptz`
     (tracks explicit closure of Tier 2 single-use cards on failure/abort), `merchant_order_ref text`,
     `created_at`.
   - Separate from `app.admin_audit_events` so admins never see another member's purchases.

### 5.2 Purchase Execution Flows

#### Flow A — Tier 1: Zero-Setup Wallet Checkout Handoff (v1 default)

1. Agent researches items and reaches the merchant's cart/checkout page (or builds a merchant
   checkout URL).
2. Agent calls `payment_prepare_purchase` naming the connector, merchant, item(s), amount, currency,
   and checkout URL (or active agent-browser tab).
3. Host verifies the URL/tab uses `https://`, checks that the active browser tab's origin matches
   `merchant_origin` (if browser-backed), checks any owner `per_purchase_cap_minor`, computes
   `scope_sha256`, inserts a `pending` row in `app.payment_authorizations`, and raises an
   `ApprovalKind::Purchase` card (`force_confirm = true`, `allow_for_turn = false`, ungrouped).
4. Owner reviews **Merchant, Item(s), Amount, Currency, Source** (plus taint warning if outside
   content entered the chat) and clicks **Approve & pay**:
   - **Checkout-link mode (easiest):** Opens the verified `https://` checkout URL in the owner's own
     browser, where Stripe Link, Shop Pay, PayPal, or Apple/Google Pay completes payment natively.
   - **Browser-takeover mode (when cart lives in the agent browser session):** Hands the per-person
     Chromium tab directly to the owner via JS-740/747 Part C live takeover (`agent frozen` until
     the owner completes payment and presses **Hand back to Moss**).
5. Owner marks complete (or host observes order confirmation page after hand-back); host records the
   receipt in `app.payment_purchases` and returns only `{ status, merchant_order_ref }` to the agent.

#### Flow B — Tier 2: User-Owned Single-Use Virtual Card (Privacy.com)

1. **Setup (reuses JS-734 sealed page):** Owner opens `/settings/payments` → **Add Privacy.com**,
   sees the fixed host (`https://api.privacy.com:443`) and clear note that Privacy.com is a separate
   US bank-funded service they control directly, pastes their Privacy Issuing API key into a
   write-only password box, and optionally sets a global `per_purchase_cap_minor`. Server verifies
   the key with a read-only `GET /v1/card?page_size=1` through the SSRF-guarded egress client and
   seals it via `SecretCipher::connectors`.
2. **Approval:** Same exact-scope `ApprovalKind::Purchase` card as Flow A, clearly naming
   `Privacy.com (single-use card capped at $XX.XX)`.
3. **Host-side mint & frozen browser injection (zero agent visibility):**
   - Upon owner approval, the host atomically claims `app.payment_authorizations`
     (`approved -> executing`, verifying `expires_at > now()` and `scope_sha256`).
   - Host **freezes** the owner's agent browser (JS-740/747 §7.2: screenshots, snapshots, DOM reads,
     and clicks return `"payment entry in progress"`).
   - Host re-verifies directly via CDP that: (a) the top-level tab is `https://` and matches
     `merchant_origin`, (b) if checkout total is parseable, it is `<= amount_minor` and matches
     `currency` (otherwise aborts before minting), and (c) every target card input (`pan`, `exp`,
     `cvv`) lives either in `merchant_origin` or in a frame whose verified HTTPS origin is on the
     host-curated **Payment Processor Iframe Allowlist** (§5.3).
   - Only after all checks pass does the host call `POST https://api.privacy.com/v1/card` with
     `type: "SINGLE_USE"`, `spend_limit: amount_minor`, `spend_limit_duration: "TRANSACTION"`, and
     `memo: "Moss: <merchant> (<short_id>)"`, using an idempotency key.
   - The response's `pan`, `cvv`, `exp_month`, `exp_year` deserialize directly into
     `safety_core::secret::Secret` fields (never logged, never stored in Postgres, zeroized on drop).
     Only the opaque `token` (provider reference) and `last_four` are persisted to
     `app.payment_purchases`.
   - The browser service types the `Secret` values directly into the verified CDP nodes, submits
     checkout, and waits for card inputs to clear or navigate away before unfreezing the agent (same
     unfreeze rule as JS-740/747 §7.2).
   - **Abort / failure cleanup:** If injection, validation, or submission fails (or origin changes
     mid-flight), the host **immediately** calls `PUT https://api.privacy.com/v1/card` with
     `state: "CLOSED"` and records `card_closed_at`. If that close call hits a transient error, the
     host enqueues a metadata-only `PaymentCardReconcile` retry job (`{ ownerUserId, purchaseId }`)
     so no orphaned card stays open.
   - **Agent result:** Returns only `{ status, purchase_id, merchant_order_ref, card_last4 }` —
     never the card token secret, PAN, CVV, or raw Privacy API response.

#### Flow C — Optional Preapproval for Scheduled / Conditional Purchases

1. Agent calls `payment_propose_preapproval` with all mandatory bounds (§2 Invariant 4). Host
   refuses immediately if the chosen connector has `supports_preapproval = false` (e.g., Tier 1
   wallet handoff — suggesting a "watch and alert me" reminder instead), if `max_amount_minor`
   exceeds the connector's `per_purchase_cap_minor`, or if any required bound is missing/wildcarded.
2. Host raises an ungrouped `ApprovalKind::PurchasePreapproval` card (`force_confirm = true`,
   `allow_for_turn = false`) displaying every bound and an explicit confirmation action.
3. Once approved, `rust-spike/host-jobs/` schedules a metadata-only job
   (`{ ownerUserId, preapprovalId }`):
   - Checks trigger condition (`scheduled_at` reached, or read-only price/stock check on exact
     `item_url`).
   - When satisfied, atomically claims the preapproval (`active -> executing`, verifying
     `expires_at > now()`, `uses_consumed < max_uses`, and `revoked_at IS NULL`), mints a linked
     `app.payment_authorizations` row capped at `min(live_total, max_amount_minor)`, and executes
     Flow B (or Flow D in Phase 5) strictly inside the host — zero LLM prompt in the spend path.
   - Posts an immediate owner notification + chat receipt message with merchant, item, actual
     amount, currency, source, and status.

#### Flow D — Tier 3: Native Token Checkout Adapter (Phase 5)

Behind the same `PaymentConnector` Rust trait: after the exact-scope approval card (or preapproval
claim), the host requests a merchant-bound, amount-capped, short-TTL token (e.g., Stripe `spt_...`
via Link, or Shopify UCP / PayPal Agentic checkout token) and submits it directly over HTTPS to the
merchant's ACP/UCP checkout endpoint — zero PANs even in host memory, zero browser form-fill.

### 5.3 Cross-Origin Payment Iframe Policy (Tier 2 Browser Injection)

Unlike password fields (which JS-740/747 §7.1 rightly restricts to same-origin), real online stores
embed card inputs in PCI-isolated cross-origin iframes (Stripe Elements, Shopify Payments, Adyen,
Braintree). To prevent malicious iframe harvesting while supporting real checkouts:

- **Top-level origin check:** Must be `https://` with valid TLS and exact-match `merchant_origin`
  from the approved `app.payment_authorizations` row.
- **Target frame check (host-verified via CDP, never agent-supplied):** Card fields (`pan`, `exp`,
  `cvv`) are injected **only** into a visible, interactive `<input>` inside either:
  1. The exact approved `merchant_origin`, **or**
  2. A frame whose verified `https://` origin matches a host-owned, versioned **Payment Processor
     Iframe Allowlist** (initial set verified against processor docs: `js.stripe.com`,
     `elements.stripe.com`, `checkout.stripe.com`, `deposit.us.shopifycs.com`,
     `checkoutshopper-live.adyen.com`, `assets.braintreegateway.com`).
- **Fallback on unknown processor iframe:** If a merchant embeds an unrecognized third-party payment
  iframe, the host **refuses automatic card injection** (`payment_unrecognized_iframe`) without
  minting a card and falls back cleanly to Tier 1 live takeover so the user decides directly.

---

## 6. Threat Model & Verification Matrix

Per `docs/DEVELOPMENT_STANDARDS.md` → _Claims About Security Properties_, every guard below must
have a test observed **failing** when the guard is removed.

| Attack / Leak Vector                                                                  | Guard                                                                                                                                                                                                     | Negative-Control Test (Must Fail Without Guard)                                                                                                                                                      |
| ------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Agent extracts Privacy.com API key or calls `/v1/card` directly                       | Payment connectors are stored in `app.payment_connectors` and never registered with `custom_connector_call` / `custom_connector_exec`; key sealed with `SecretCipher::connectors`                         | Agent attempts `custom_connector_call` / `app_callAction` against payment routes or connector slug → refused; sentinel API key absent from tool outputs, logs, chat, and exports                     |
| Ephemeral single-use PAN or CVV leaks to agent, logs, DB, or export                   | Host deserializes into `Secret` (zeroized on drop); never written to Postgres/disk; browser frozen during fill; Luhn PAN + active-value scrubber in `safety-core/src/redact.rs` & `chat_steps.rs`         | Stand-in Privacy server returns test Luhn sentinel PAN + CVV; scan Postgres tables, server logs, agent screenshots/snapshots, chat history, tool outputs, and data export archive → zero occurrences |
| Prompt injection triggers unapproved purchase or abuses YOLO / turn grants / batching | `ApprovalKind::Purchase` sets `force_confirm = true`, `confirm_under_yolo = true`, `Risk::Destructive`, `allow_for_turn = false`, and `group_key = None`                                                  | Under YOLO + tainted chat, `payment_prepare_purchase` still returns `Route::Confirm`; `decide_for_turn` and `decide_batch` both refuse `ApprovalKind::Purchase`                                      |
| Agent tampers with amount, currency, merchant, or item after approval                 | Approval hashes `(merchant_origin, item_summary, amount_minor, currency, connector_id)` into `scope_sha256`; execution atomically consumes row and rejects any mismatch or replay                         | Approve `$10.00` at `shop-a.test`; attempt execution for `$10.01`, `EUR`, `shop-b.test`, or replay the same authorization ID → all fail with `payment_scope_mismatch` / closed                       |
| Checkout page navigates or embeds rogue iframe during Tier 2 card fill                | CDP re-verifies top-level `merchant_origin` and Payment Processor Iframe Allowlist immediately before minting and before typing; aborts and closes card on drift                                          | Test checkout redirects to `evil.test` or places card input inside `https://evil-iframe.test`; host refuses before minting (and closes card if drift happens post-mint)                              |
| Failed/aborted Tier 2 checkout leaves an open virtual card                            | Immediate `PUT /v1/card` (`state: CLOSED`) on any error/abort + persistent `PaymentCardReconcile` retry job until `card_closed_at` is set                                                                 | Inject network timeout after card mint; verify card-close call fires immediately and reconciler closes it after stand-in recovers                                                                    |
| Preapproval overspends, runs after expiry/revocation, or double-buys on job retry     | Postgres atomic claim (`status = 'active'`, `expires_at > now()`, `uses_consumed < max_uses`, `revoked_at IS NULL`) + unique `idempotency_key` + issuer `spend_limit = min(live_total, max_amount_minor)` | Concurrent job workers and retry run for one `max_uses = 1` preapproval issue at most one card; revoked, expired, or price-above-cap preapprovals refuse without calling issuer                      |
| Cross-user or admin reads/approves/uses another person's connector or preapproval     | `FORCE ROW LEVEL SECURITY` (`owner-only`) on all four tables; `DataContext` opened per actor; all `/api/payments/*` routes blocked from `app.callAction`                                                  | User B and Admin query/seal/approve/revoke/list User A's connectors, authorizations, preapprovals, and receipts → all return empty/403/404                                                           |

### Known Limits (Stated Honestly)

1. **Compromised merchant checkout scripts (Tier 2):** Once a single-use virtual card is typed into
   an approved merchant's checkout form, the merchant's own checkout code receives that card number
   to process the charge (that is how card checkout works). Blast radius is bounded by the issuer's
   exact-cent `spend_limit` and `SINGLE_USE` closure, not by hiding the card from the merchant
   itself. Tier 1 (wallet handoff) and Tier 3 (SPT/UCP tokens) eliminate even host-memory PANs.
2. **Dynamic shipping/tax totals:** Some stores only calculate tax and shipping on the final
   checkout step. When the exact final total is known before approval, the card shows the exact
   amount; when only a pre-tax subtotal is visible, either the agent navigates to the final review
   step _before_ raising the Purchase Approval Card (recommended default), or the card explicitly
   displays a hard **Maximum ceiling** (`amount_is_ceiling = true`) that the host enforces strictly.
3. **Privacy.com regional and KYC limits:** Privacy.com personal API accounts are US-only and
   require the user to complete bank linking and CIP verification directly with Privacy.com. Non-US
   users rely on Tier 1 wallet handoff until a non-US single-use virtual card API or open Tier 3
   token rail is added.
4. **Non-Linux host confinement (macOS / Windows):** Same caveat as JS-734 Known Limit 2 —
   `rust-spike/agents/src/confine.rs:10-16,101-114` (**read in code**) enforces OS-level agent
   confinement on Linux only today. Keeping payment API calls and `Secret` PANs strictly inside the
   Rust server process (never in agent env or child helper processes) isolates them from the agent's
   tool surface on all OSes, though same-OS-user process inspection remains a platform-level limit on
   macOS/Windows until Seatbelt/AppContainer confinement lands.
5. **CAPTCHA / 3DS / bot checks at checkout:** Moss never bypasses CAPTCHAs, 3-D Secure challenges,
   or anti-bot gates. If a checkout triggers one (even during Tier 2), the host pauses and hands
   control to the owner via Tier 1 live takeover (or marks a background preapproval `needs_attention`
   and alerts the owner).

---

## 7. App Map Truthfulness Plan

This PR is **design-only** (zero product code or UI shipped), so it makes **no** edits to
`packages/shared/src/app-map-*.ts` or `tests/unit/app-map-integrity.test.ts`. Each implementation PR
must update the app map in the **same PR** (per `CLAUDE.md` and `AGENTS.md`):

- **Phase 1 PR (Purchase Approval Cards, Tier 1 Wallet Handoff & `/settings/payments`):**
  - Add `rust-payments` (`/settings/payments`, scope `user`) to
    `packages/shared/src/app-map-rust-settings.ts` (included in `RUST_APP_SCREENS` via
    `packages/shared/src/app-map-core.ts`) and update `rust-settings` description to list Payments
    under `You`.
  - Register `/settings/payments` in `rust-spike/shell/app/src/shell_routes.rs` and add
    `rust-payments` to the expected Rust screen list in `tests/unit/app-map-integrity.test.ts`
    (`"builds a separate Rust map"`), running `pnpm vitest run tests/unit/app-map-integrity.test.ts`.
  - Declare core feature `rust-payment-connectors`, errors (`payment_connector_not_configured`,
    `payment_approval_expired`, `payment_scope_mismatch`, `payment_origin_mismatch`,
    `payment_amount_exceeded`), and remediations in `packages/shared/src/app-map-core.ts`.
  - Update `rust-data-export` description in `app-map-core.ts` when metadata-only connector and
    purchase receipt rows (explicitly omitting credentials and card numbers) are added to
    `rust-spike/host-jobs/src/export_sql.rs`.
- **Phase 3 PR (Tier 2 Privacy.com Sealed Setup & Host Virtual-Card Fill):**
  - Add `rust-payment-setup` (`/settings/payments/setup/{id}`, scope `user`) to
    `app-map-rust-settings.ts` and `tests/unit/app-map-integrity.test.ts`.
  - Add errors `payment_card_issue_failed`, `payment_card_close_failed`, and
    `payment_unrecognized_iframe` with remediations to `app-map-core.ts`.
- **Phase 4 PR (Tightly-Bound Preapprovals):**
  - Add core feature `rust-payment-preapprovals` and errors `payment_preapproval_revoked`,
    `payment_preapproval_expired`, `payment_preapproval_unsupported_source`, and
    `payment_preapproval_needs_attention` to `app-map-core.ts`.
- **Phase 5 PR (Tier 3 Native Token Adapters):**
  - Update `rust-payment-connectors` description to list enabled token adapters (e.g., Stripe Link
    SPT / Shopify UCP) and any provider-specific re-auth remediation.

---

## 8. Phased Build & Verification Plan

| Phase                                                                            | Dependencies                                                                                    | Deliverables                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Verification Gate                                                                                                                                                                                                                                                                                                                                                                                                |
| -------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **0a. Spec Approval & Rail Spike**                                               | None                                                                                            | Ben approves this spec and settles §10 open questions; open GitHub tracking issue(s) on project 2; optional 1-day research check on current Privacy.com personal Issuing API key creation and Stripe `link-cli` / SPT self-hosted eligibility.                                                                                                                                                                                                                                                                                                                                    | Approved spec committed in `docs/superpowers/specs/`; spike findings recorded on tracking issue.                                                                                                                                                                                                                                                                                                                 |
| **0b. UI Design Gate**                                                           | Phase 0a                                                                                        | Front-end design discussion with Ben producing agreed mockups using `@moss/ui` / `jds-*` primitives (including empty, loading, tainted-warning, unrecognized-iframe, and error states) for: (1) Purchase Approval Card, (2) Preapproval Proposal Card, (3) `/settings/payments` pane (sources, spend caps, active preapprovals, receipts), and (4) sealed Privacy.com setup page.                                                                                                                                                                                                 | Agreed mockups committed in `docs/superpowers/specs/` before any product code (`docs/DEVELOPMENT_STANDARDS.md`).                                                                                                                                                                                                                                                                                                 |
| **1. Core Ledger, Approval Card & Tier 1 Wallet Handoff**                        | Phase 0b                                                                                        | Postgres SQL (`FORCE RLS`, `owner-only`) for `app.payment_connectors`, `app.payment_authorizations`, `app.payment_purchases`; `ApprovalKind::Purchase` in `shell/contract` + `chat_approvals.rs` (YOLO/turn-grant/batch immune); `payment_list_sources` & `payment_prepare_purchase` tools; Tier 1 checkout-link handoff; `/settings/payments` UI (sources, per-purchase cap, receipts); Luhn PAN + CVV redaction in `safety-core/src/redact.rs` & `chat_steps.rs`; `check-safety-rules.sh` scan expansion; `export_sql.rs` metadata-only export; App Map updates in the same PR. | Postgres RLS tests (owner vs user B vs admin); unit/negative-control tests for YOLO immunity, `turn_grants`/`decide_batch` refusal, `scope_sha256` drift refusal, Luhn redaction; live-path UI proof on real dev instance (owner adds Tier 1 source → agent proposes purchase → approval card → checkout link opens → receipt recorded); `app-map-integrity.test.ts`, `check:design-tokens`, `check:ui-classes`. |
| **2. Tier 1 Live Takeover Integration**                                          | Phase 1 + JS-740/747 Phase 3                                                                    | Connect Tier 1 Purchase Approval Card to JS-740/747 Option A per-person Chromium live takeover so carts built inside the agent browser hand straight to the owner for Stripe Link / Shop Pay / PayPal click-through, then resume cleanly after **Hand back to Moss**.                                                                                                                                                                                                                                                                                                             | Live-path proof against a local test storefront: agent builds cart → exact-scope Purchase Approval Card → owner takes over, completes checkout, hands back → receipt logged; zero owner keystrokes in server logs or agent outputs.                                                                                                                                                                              |
| **3. Tier 2 Privacy.com Single-Use Virtual Card Connector**                      | Phase 1 + JS-734 Phase 1–2 (sealed store + SSRF egress) + JS-740/747 Phase 2 (Option A browser) | Sealed Privacy.com API-key setup (`/settings/payments/setup/{id}`, `SecretCipher::connectors`); host-only `PrivacyVirtualCardAdapter` (`POST /v1/card` single-use + `PUT /v1/card` close + `PaymentCardReconcile` job); host browser injector with top-level `merchant_origin` check, Payment Processor Iframe Allowlist, agent freeze/unfreeze, and active-value scrubbing; App Map update.                                                                                                                                                                                      | Negative-control suite against local stand-in Privacy API + local test storefront (same-origin + allowlisted-iframe + rogue-iframe + origin-drift + post-mint failure close): every §6 guard observed failing with guard removed; zero sentinel PAN/CVV/API-key bytes in DB, logs, chat, screenshots, snapshots, or export; live-path UI proof.                                                                  |
| **4. Tightly-Bound Preapprovals (Scheduled & Conditional)**                      | Phase 3                                                                                         | `app.payment_preapprovals` table (`FORCE RLS`); `ApprovalKind::PurchasePreapproval` card; `payment_propose_preapproval` tool; `PaymentPreapprovalCheck` host job (atomic claim, idempotency key, live price/origin re-verification, Tier 2 spend, immediate owner receipt/alert); `/settings/payments` active preapprovals list with one-click Revoke; App Map update.                                                                                                                                                                                                            | Concurrency/retry double-spend test (10 parallel workers → 1 card); negative-control tests for expiry, revocation, price > cap, and origin mismatch; live-path proof on local test storefront with price drop triggering exact-capped single-use purchase + notification.                                                                                                                                        |
| **5. Tier 3 Native Token Checkout Adapters (Stripe SPT / Shopify UCP / PayPal)** | Phase 1 + Phase 0a/5 spike confirming open self-hosted buyer auth                               | Implement `NativeTokenAdapter` behind `PaymentConnector` trait for the highest-coverage open token protocol (likely Stripe Link SPT/ACP or Shopify UCP), reusing JS-734 OAuth/PKCE sealed setup and the exact same approval card, preapproval engine, and receipt ledger; App Map update.                                                                                                                                                                                                                                                                                         | Local stand-in ACP/UCP checkout proof (approval → scoped token mint → merchant checkout → receipt) with zero PANs anywhere and negative-control token scope/replay tests.                                                                                                                                                                                                                                        |

---

## 9. Alternatives Considered

- **Storing the user's real credit card encrypted in Moss and autofilling it:** Rejected. Violates
  Ben's explicit framing ("Moss is NOT a wallet/payment service"), drags Moss into PCI-DSS cardholder
  data storage risk, and removes issuer-enforced per-purchase spend caps (a compromised merchant
  could charge arbitrary amounts).
- **Routing Privacy.com through JS-734's generic `custom_connector_call`:** Rejected. Generic
  custom connectors return HTTP response bodies to the agent, which would expose single-use PANs
  and CVVs directly in agent tool results and chat context, violating Invariant 2.
- **Waiting for Stripe SPT / Shopify UCP / PayPal Agentic before shipping anything:** Rejected.
  Self-hosted consumer token issuance and merchant adoption are still uneven today; shipping Tier 1
  (zero-setup wallet handoff) + Tier 2 (Privacy.com) delivers immediate real-world purchasing while
  keeping the adapter seam ready for Tier 3.
- **Building payment connectors inside `modules/finance/`:** Rejected. Violates module isolation
  (buying things needs core chat approval cards, JS-734's broker/egress, and JS-740/747's core
  browser service) and would force every user to install Finance just to connect checkout.

---

## 10. Open Questions for Ben

1. **Tier rollout order: Tier 1 (wallet handoff) first, then Tier 2 (Privacy.com), then Tier 3
   (Stripe SPT / Shopify UCP)?**
   _Recommendation:_ **Yes** — Tier 1 ships zero-friction, zero-PCI-scope purchasing globally right
   away while proving the exact-scope approval card; Tier 2 adds universal automated checkout and
   preapprovals for US users on Privacy.com; Tier 3 plugs into the same trait once open self-hosted
   buyer token flows mature.
2. **Settings home & SQL package: dedicated `/settings/payments` under `You` (with its own
   `packages/payments/sql/`), or a Payments tab inside `/settings/custom-connectors`?**
   _Recommendation:_ **Dedicated `/settings/payments` under `You`** (with `packages/payments/sql/`),
   cross-linked from Custom Connectors. Payments have distinct safety objects (spend caps, active
   preapprovals, purchase receipts) that deserve a calm, dedicated screen rather than mixing with
   homelab APIs.
3. **Final-total rule when shipping/tax is unknown until late checkout:**
   _Recommendation:_ Require the agent to reach the **final order-review total (including tax &
   shipping)** before raising the Purchase Approval Card by default; allow an explicit **Hard max
   ceiling** mode (`amount_is_ceiling = true`, clearly labeled `"Up to $XX.XX"`) only for
   preapprovals or stores where final tax cannot be previewed before payment entry.
4. **Preapproval scope for v1 of Phase 4: strictly single-use (`max_uses = 1`, max 30-day window),
   or also allow bounded recurring preapprovals (e.g., monthly refill up to $X)?**
   _Recommendation:_ **Strictly single-use (`max_uses = 1`) and max 30-day expiry in Phase 4** to
   keep the initial blast radius minimal; evaluate recurring preapprovals only after live usage.
5. **Non-US virtual card providers in Tier 2:**
   _Recommendation:_ Start Tier 2 with **Privacy.com** (best-documented personal single-use card API
   for US users), keeping the `VirtualCardProvider` adapter trait provider-agnostic so international
   options (e.g., Revolut / Wise / regional issuers if they open personal single-use card APIs) can
   plug in later without schema changes.
6. **Optional Finance ledger handoff:**
   _Recommendation:_ Keep Phase 1–4 strictly isolated in `app.payment_purchases` (no automatic write
   into `modules/finance/`), and optionally offer a one-click **"Log in Finance"** button on a
   receipt row later via Finance's declared API (note: bank-linked Privacy.com or card charges will
   already sync into Finance automatically via Plaid, so auto-writing would risk duplicate entries).
