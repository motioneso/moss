# Bring-Your-Own Payment and Checkout Connectors

- **Status:** Draft for Ben's approval. No product code written. No implementation starts until Ben
  approves this spec (Phase 0a), settles the open questions (§10), approves the matching amendments
  to JS-740/747 (§7.3 & §11) and JS-734 (card-issuer host denylist), and approves the screen
  mockups (Phase 0b).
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

Every security and provider statement below carries a verification mark per
`docs/DEVELOPMENT_STANDARDS.md`: **read in code** (verified in `~/Jarv1s` on 2026-12-21),
**verified in provider docs (2026-12-21)**, **searched, not found**, or **proposed**.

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

- Passing a payment API key to JS-734's generic `custom_connector_call` — or letting a
  prompt-injected agent propose `api.privacy.com` as an ordinary custom connector — would return raw
  single-use card numbers (`pan`/`cvv`) directly into the agent's tool result, violating the core
  payment invariant.
- Existing chat approval cards (`rust-spike/shell/app/src/chat_approvals.rs`) have no purchase-bound
  authorization primitive, allow turn-level grants on non-danger actions, and have no way to bind an
  optional preapproval to a scheduled or conditional purchase.
- Signing into a wallet (PayPal, Shop Pay, Stripe Link) inside a persistent agent browser profile
  would leave wallet cookies behind after hand-back, letting the agent click "Pay now" later with no
  approval card.
- Consumer checkout wallets (Stripe Link, Shop Pay, PayPal) and virtual-card issuers (Privacy.com)
  sit at very different points on the **setup friction vs. security vs. automation** curve.

**Goal:** Give Moss one unified, non-custodial **Payment & Checkout Coordinator** in the Rust host
that supports three progressive connector tiers behind one invariant-enforcing purchase boundary:

1. **Tier 1 — Zero-Setup Wallet Checkout Handoff** (Stripe Link, Shop Pay, PayPal, Apple/Google
   Pay): zero API setup, works globally on day one via shareable checkout-link handoff or an
   **ephemeral, wiped-on-hand-back** live takeover context in the JS-740/747 browser.
2. **Tier 2 — User-Owned Single-Use Virtual Card API** (Privacy.com first, gated on Phase 0a API
   verification and host confinement per §10 Q4): layers on JS-734's sealed credential pattern and
   SSRF-guarded egress, mints an issuer-capped single-use card inside the Rust host (never persisted
   and never returned to the agent), injects it into verified checkout fields while the agent is
   frozen, and unlocks tightly-bound preapprovals.
3. **Tier 3 — Native Agentic One-Time Token Protocols** (Stripe Link Shared Payment Tokens / ACP,
   Shopify UCP / Shop Pay, PayPal Agent Ready): adapter slot ready behind the same host trait once
   self-hosted consumer token issuance and merchant adoption mature.

---

## 2. Hard Invariants

1. **Non-custodial, zero permanent card storage.** Moss holds no funds, operates no wallet, and
   never stores permanent credit/debit card numbers (PANs) or CVVs on disk or in Postgres. Only the
   user's chosen connector's sealed API key / OAuth token (Tier 2/3) or non-secret display metadata
   (Tier 1) is persisted (**proposed**).
2. **Agent never sees, receives, or types raw card numbers (enforced on confined hosts).** Neither
   permanent nor ephemeral single-use PANs, CVVs, or expiries are ever persisted to Postgres/disk or
   sent to a model prompt, chat turn, tool argument, tool result, `CONNECTOR.md`, helper script,
   command line (`argv`), server log, pg-boss job payload, agent-visible screenshot/DOM snapshot, or
   user data export. Payment connectors are **never** exposed through JS-734's raw-response
   `custom_connector_call` or `custom_connector_exec` tools, **and** JS-734 enforces a host-owned
   **Card-Issuer API Host Denylist** (`api.privacy.com`, `sandbox.privacy.com`, plus any later
   issuers) at proposal time, on the sealed setup page, and in the broker — plus Luhn PAN scrubbing
   over generic `custom_connector_call` / `custom_connector_exec` outputs as defense-in-depth
   (**proposed**). Host-minted ephemeral card values are held briefly in host process memory only —
   decoded into a plain `EphemeralCard` struct of `safety_core::secret::Secret` fields (each field
   zeroized in its own `Drop` impl, no `Debug`/`Display`/`Serialize`/`Clone`, **read in code** at
   `rust-spike/safety-core/src/secret.rs:18-66`), with the raw HTTP response buffer zeroized
   immediately after parse — and typed directly by the host browser service while the agent is
   frozen (**proposed**; transient buffer and non-Linux OS confinement limits stated explicitly in
   §6 Known Limits 4–5).
3. **Exact-scope approval card on every purchase — YOLO, turn-grant, batch, and click-through
   guarded.** Every purchase raises a dedicated, ungrouped approval card (`ApprovalKind::Purchase`)
   showing host-verified **merchant** (name + HTTPS origin), **item(s)** (summary + quantity),
   **amount** (exact total or explicit hard ceiling in minor units), **currency** (ISO 4217), and
   **source** (connected provider + funding label). Purchase execution tools set
   `risk: Risk::Destructive`, `confirm_under_yolo: true`, and `CallFacts.force_confirm = true` so
   neither YOLO mode (`rust-spike/agents/src/approvals.rs:208-238`, where `:209` runs before
   switched tools at `:217` and YOLO at `:227`, **read in code**) nor `turn_grants` / `decide_batch`
   (`rust-spike/shell/app/src/chat_approvals.rs:106-170,234-294`, **read in code**) can ever
   auto-approve or bundle a purchase. Approving a card mints a single-use, short-lived (5-minute
   TTL) host authorization record bound to the canonical SHA-256 hash of
   `(merchant_origin, checkout_url_normalized, item_summary, quantity, amount_minor, currency, amount_is_ceiling, connector_id)`
   (**proposed**). For Tier 1 takeover, wallet checkout runs in a **disposable browser context wiped
   on hand-back** so signed-in PayPal/Shop Pay/Link sessions never persist into the agent's browser
   profile where a plain click could pay unasked (**proposed**).
4. **Tightly-bound optional preapprovals only — host-job execution only.** Preapprovals are opt-in
   and never open-ended spending allowances. A preapproval must be explicitly approved by the owner
   on an `ApprovalKind::PurchasePreapproval` card (never inferred from email, web pages, or agent
   text), requires **all** hard bounds — exact `merchant_origin`, specific `item_url` + `item_title`
   (optional `item_sku`) + `max_quantity`, hard `max_amount_minor` + `currency`, specific
   unattended-capable `connector_id`, `max_uses` (default `1`), and required `expires_at` — and is
   revocable immediately from `/settings/payments`. **No chat agent ever receives a
   preapproval-execution tool**: only the host `PaymentPreapprovalCheck` background job can execute
   a preapproval, and only after atomically verifying **both** the bounds **and** the trigger
   condition (`scheduled_at` or host-verified `price_drop` / `back_in_stock`) inside Postgres before
   spending (**proposed**).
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

| Rail / Approach                                                                                                                                                 | Examples                                                                                                                         | User Setup Friction                                                                                                                                                                                                                                                                                                                                                                        | Security & Blast Radius                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Merchant Coverage                                                                                                                                                                                                                     | Supports Unattended Preapproval?                                       | Self-Hosted Viability Today                                                                                                        |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| **Tier 1: Wallet Checkout Handoff** (shareable checkout link in user's own browser, or **ephemeral wiped-on-hand-back** takeover context in JS-740/747 browser) | Stripe Link, Shop Pay, PayPal, Apple/Google Pay                                                                                  | **Zero** — uses wallets the user already has; no API keys, no KYC, no new account                                                                                                                                                                                                                                                                                                          | **Highest** — Moss sees zero credentials, zero PANs, zero PCI scope; wallet enforces SCA / passkey / 2FA directly with the user. Approval card is advisory in link mode (user clicks Pay in their own browser); disposable context with one-way merchant-cookie copy prevents post-takeover wallet cookie persistence                                                                                                                                                                         | **Broad** (link mode works where the store supports shareable cart URLs; ephemeral takeover with one-way merchant-cookie copy covers cookie-backed web carts, excluding stores with strict device-bound localStorage/IndexedDB carts) | **No** (can watch & alert with a ready cart, but user clicks Pay)      | **Ready immediately** (shareable checkout links need no browser; ephemeral takeover layers on JS-740/747 Phase 3)                  |
| **Tier 2: User-Owned Single-Use Virtual Card API**                                                                                                              | Privacy.com Developer API (`api.privacy.com`)                                                                                    | **Medium** — requires a Privacy.com account passing identity verification (CIP) and an Issuing API key for card creation (**verified in provider docs, 2026-12-21**); US availability, bank-account funding, and personal-account full-PAN Issuing API access are **proposed / to verify in Phase 0a**                                                                                     | **Very High on confined Linux hosts** — `SINGLE_USE` card closes shortly after the first transaction with a whole-dollar `spend_limit` (`TRANSACTION`, **verified in provider docs, 2026-12-21**; up to $0.99 issuer rounding gap above exact host check, see §6 Known Limit 1). API key sealed via `SecretCipher::connectors`; PAN/CVV never persisted or returned to agent; closed via `PATCH` on abort. Not enforced as a hostile-agent boundary on macOS/Windows today (§6 Known Limit 4) | **Broad** (merchants accepting Visa/Mastercard via same-origin or allowlisted embedded payment iframes; full-page hosted redirects fall back to Tier 1)                                                                               | **Yes** — host job verifies bounds + trigger and mints single-use card | **Gated on Phase 0a kill gate** (verify personal account Issuing API key + full PAN/CVV retrieval before Phase 3 starts)           |
| **Tier 3: Native One-Time Payment Token / Agentic Checkout APIs**                                                                                               | Stripe Link Shared Payment Tokens (`spt_...`) + ACP; Shopify UCP (`/.well-known/ucp`) + Shop Pay; PayPal Agent Ready / Orders v2 | **Low once open** (OAuth/Link sign-in, no new bank KYC), **High/Blocked today** for arbitrary self-hosted personal agents: PayPal REST Orders v2 mandates Business accounts; Shop Pay forbids third-party checkout token injection; Stripe SPT consumer issuance (`link-cli` / Link vault) and ACP/UCP merchant adoption are still rolling out (**verified in provider docs, 2026-12-21**) | **Highest for API checkout** — token cryptographically bound to seller ID, exact max amount, currency, and short TTL; zero PANs even in host memory; zero browser form-fill fragility                                                                                                                                                                                                                                                                                                         | **Narrow today** (only ACP/UCP-enabled merchants)                                                                                                                                                                                     | **Yes** (where protocol permits pre-authorized scoped tokens)          | **Adapter-ready, deferred to Phase 5** (probe Stripe SPT / Shopify UCP in Phase 0a/5 spike; do not block v1 on partner-gated APIs) |

**Recommended path:** Ship **Tier 1 first** (zero setup friction, works for every user worldwide,
proves the exact-scope Purchase Approval Card and receipt ledger with zero PCI exposure), verify
Privacy.com personal Issuing API access in **Phase 0a** and layer **Tier 2** next on top of
JS-734's sealed vault + JS-740/747's browser for automated checkout and tightly-bound preapprovals,
and keep **Tier 3** behind the same host `PaymentConnector` trait as an additive Phase 5 adapter.

---

## 4. Audit of Existing Rust Seams

All file paths and line numbers below were **read in code** in `~/Jarv1s` on 2026-12-21.

| Seam                                                   | Verified Location                                                                                                                                   | What It Already Gives                                                                                                                                                                                                                                                       | Gaps for Payment & Checkout Connectors                                                                                                                                                                                                                                                                                                                                                            |
| ------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Policy & YOLO gate**                                 | `rust-spike/agents/src/approvals.rs:34-48,167-189,208-246`; `rust-spike/agents/src/gateway.rs:34-50`                                                | `ToolHost::resolve` supplies per-call `ToolFacts` + `CallFacts`; `call.force_confirm = true` (`:209`) returns `Route::Confirm` _before_ switched tools (`:217`) and _before_ YOLO (`:227`); `confirm_under_yolo` (`:168`) and `Risk::Destructive` also block YOLO auto-run. | No payment tool family or host-verified checkout resolver wired into `ToolHost::resolve` yet (**searched, not found**).                                                                                                                                                                                                                                                                           |
| **Chat approval cards & turn grants**                  | `rust-spike/shell/contract/src/lib.rs:245-306`; `rust-spike/shell/app/src/chat_approvals.rs:18-45,70-170,234-294,336-353,432-458`                   | Typed `ApprovalView` + `CardField` (raw tool params stay server-side); `Book::consume` (`:336-353`) matches exact `(actor, turn, module, tool, parameters)` once and marks `Used`; `allow_for_turn` (`:432-437`) already blocks `danger` / `tainted` / `content`.           | `ApprovalKind` (`lib.rs:245-248`) only has `Action` and `Permission`; `Book` is in-memory per turn (no durable Postgres authorization or multi-day preapproval table); `group_key` (`:444-458`) groups identical `(turn, kind, module, tool)` calls unless `Purchase` / `PurchasePreapproval` return `None`.                                                                                      |
| **Conversation taint / provenance**                    | `rust-spike/shell/app/src/chat_provenance.rs:20-47,76-120`                                                                                          | `PgProvenance` durably records `OutsideSource::Web` and `OutsideSource::ConnectedService` in `app.chat_conversation_provenance` and caches tainted threads in memory.                                                                                                       | Approval cards do not yet surface a purchase-specific taint banner naming which outside source influenced the cart.                                                                                                                                                                                                                                                                               |
| **Secrets, keystore & safety rules**                   | `rust-spike/safety-core/src/secret.rs:18-70,122`; `rust-spike/keystore/src/database_secrets.rs:6-15`; `rust-spike/tools/check-safety-rules.sh:1-68` | Zeroized non-printable single-string `Secret` (wiped in its own `Drop` impl, `:40-44`), `SecretCipher::connectors` (AES-256-GCM under keystore-managed `connector-key`, zero new env vars), and static rule checker for `std::fs` and `expose_secret`.                      | `Secret` wraps one `String` (needs a plain `EphemeralCard` struct holding four `Secret` fields); `check-safety-rules.sh` scans only `safety-core/src` and `tasks/src` and must be expanded for the new payment crate.                                                                                                                                                                             |
| **Redaction & export leak guards**                     | `rust-spike/safety-core/src/redact.rs:7-205`; `rust-spike/shell/app/src/chat_steps.rs:449-500`; `rust-spike/host-jobs/src/export_sql.rs:180-198`    | Marker-based JSON/text/query redaction (`redact.rs`), PEM + provider-prefix regexes (`chat_steps.rs:474-500`), and `hasCredential` boolean-only projection in data exports (`export_sql.rs:190`).                                                                           | **No Luhn-validated PAN or CVV-context redaction** in `redact.rs` or `chat_steps.rs` (**read in code**); no active-value scrubber for live ephemeral card digits during checkout.                                                                                                                                                                                                                 |
| **Agent confinement**                                  | `rust-spike/agents/src/confine.rs:10-16,86-120`                                                                                                     | Linux Landlock confinement (`status().enforced == true`); reports `enforced: false` honestly on macOS and Windows.                                                                                                                                                          | Off Linux, the agent runs as the same OS user as the Moss server and can read server files/keys directly (§6 Known Limit 4, §10 Q4).                                                                                                                                                                                                                                                              |
| **Rust app-map builder**                               | `scripts/build-app-map.ts:40-43,77-79`; `packages/shared/src/app-map-rust-settings.ts:32`; `packages/shared/src/app-map-rust-chat.ts:23,37`         | `buildAppMap({ runtime: "rust" })` includes **only** screens, settings, features, errors, and remediations tagged `runtime: "rust"` (`belongs` filter at `:40-43,77-79`).                                                                                                   | Every new payment screen, feature, error, and remediation — plus updates to approval/YOLO wording — must carry `runtime: "rust"` or update the Rust-tagged entries (`rust-assistant`, `rust-chat-batched-approvals`, `rust-chat-acts-through-app`).                                                                                                                                               |
| **Custom connector vault & egress (JS-734)**           | Spec `2026-12-21-agent-authored-custom-connectors-design.md` §4.2–§4.3 (planned `rust-spike/connector-broker/`)                                     | Sealed owner-only credential setup pattern, `SecretCipher::connectors` storage, DNS-pinned SSRF-guarded egress (`no_proxy`, `Policy::none`, 3-hop cap, metadata IPs blocked), owner-only event log.                                                                         | Not yet built (JS-734 Phases 1–2 dependency for Tier 2/3 egress). Needs a matching amendment adding a **Card-Issuer API Host Denylist** (`api.privacy.com`, `sandbox.privacy.com`) across proposal, sealed page, and broker so an agent cannot bypass payment isolation (§10 Q1).                                                                                                                 |
| **Agent browser, masked fill & takeover (JS-740/747)** | `rust-spike/module-host/src/browser/{cdp.rs,launch.rs,mod.rs}`; Spec `2026-12-20-guided-google-setup-and-browser-handoff-design.md` §7–§8, §11      | Existing offline CDP client (`cdp.rs`); JS-740/747 Phases 2a–3 add per-person networked Chromium, no agent JS-eval tool, `http`/`https`-only navigation, freeze/unfreeze secure entry (Phase 2b), and live takeover (Phase 3).                                              | **Scope & rule dependencies:** JS-740/747 §11 (line 486) marks `"Payments in the agent browser"` out of scope and §7.3 (line 384) refuses cross-origin form targets. Approving this spec requires a matching amendment to JS-740/747 §11 & §7.3 (§10 Q1) covering ephemeral takeover contexts and Tier 2 allowlisted payment iframes (while keeping same-origin strictly enforced for passwords). |
| **Host scheduled jobs**                                | `rust-spike/host-jobs/src/lib.rs:42-90`, `scheduled_read.rs:1-70`                                                                                   | Metadata-only job params (`Uuid`, `Int`, `Enum` — no free text or secrets), leases, retries with backoff, watchdog recovery pattern (`scheduled_read.rs`).                                                                                                                  | No `PaymentPreapprovalCheck` or `PaymentCardReconcile` job kind yet (**searched, not found**).                                                                                                                                                                                                                                                                                                    |
| **Finance module**                                     | `modules/finance/moss.module.json:1-160`                                                                                                            | Owner-only bank sync (Plaid) and manual transaction ledger (`finance.manual.entry-create`, `card: prepareChatAction`).                                                                                                                                                      | Separate Wasm module; payment connectors stay in core host to honour `CLAUDE.md` module isolation (optional opt-in receipt recording via public API only in a later slice).                                                                                                                                                                                                                       |

---

## 5. Architecture

```text
  Owner Browser (HTTPS + session cookie)                 Agent Process (Confinement + Tool Gateway)
         │  1. Sealed connector setup (/settings/payments)         │  • payment_list_sources (Read)
         │  2. Exact-scope Purchase Approval Card                  │  • payment_prepare_purchase (Always Confirm)
         │  3. Tier 1: Shareable link / ephemeral takeover         │  • payment_propose_preapproval (Always Confirm)
         │  4. Revoke preapproval / view receipts                  │  (NO preapproval-execute tool; NEVER sees keys/PAN/CVV/SPT)
         ▼                                                         ▼
  ┌──────────────────────────────────────────────────────────────────────────────────────────────────┐
  │ Moss Rust Host — Payment & Checkout Coordinator (owner-scoped DataContext + FORCE RLS)           │
  │                                                                                                  │
  │  • Payment Connector Store (app.payment_connectors, SecretCipher::connectors)                    │
  │  • Card-Issuer API Host Denylist (shared with JS-734 proposal/sealed-page/broker)                │
  │  • Authorization & Preapproval Ledger (app.payment_authorizations, app.payment_preapprovals)     │
  │      - Atomic single-use claim + exact scope_sha256 (8 fields) + atomic trigger verification     │
  │      - Immune to YOLO, turn_grants, and decide_batch                                             │
  │  • Host Payment Connector Adapters (reuses JS-734 SSRF-guarded egress; NEVER raw agent proxy)    │
  │      - Tier 1: WalletHandoffAdapter (shareable URL / wiped ephemeral takeover context)           │
  │      - Tier 2: PrivacyVirtualCardAdapter (POST /v1/cards -> EphemeralCard { 4 Secret fields })   │
  │      - Tier 3: NativeTokenAdapter slot (Stripe SPT/ACP, Shopify UCP, PayPal Agentic — Phase 5)   │
  │  • Host Checkout Injector (extends JS-740/747 Phase 2b browser; frozen agent; verified top-level │
  │      merchant origin + curated HTTPS embedded-iframe allowlist; PATCH state=CLOSED on abort)     │
  │  • Host-Only Preapproval & Card-Close Reconciler Jobs (rust-spike/host-jobs/, metadata-only)     │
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
     (optional owner-set **per-single-purchase** maximum ceiling on this source, not a cumulative
     running total).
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
   - Exact approved scope (all eight fields hashed into `scope_sha256`):
     `merchant_name text not null`, `merchant_origin text not null` (`https://host[:port]`),
     `checkout_url text not null`, `item_summary text not null`, `quantity int not null default 1`,
     `amount_minor bigint not null`, `currency char(3) not null`,
     `amount_is_ceiling boolean not null default false`, `scope_sha256 text not null`.
   - `tainted_at_proposal boolean not null`, `status text not null` (`pending` | `approved` |
     `executing` | `completed` | `declined` | `expired` | `failed` | `aborted`), `expires_at`
     (5 min after approval), `consumed_at`, `idempotency_key uuid not null unique`.
3. **`app.payment_preapprovals`** (optional tightly-bound scheduled/conditional purchases)
   - `id uuid primary key`, `owner_user_id uuid not null`, `connector_id uuid not null` (must have
     `supports_preapproval = true`).
   - Hard immutable bounds (`CHECK` constraints enforcing `max_amount_minor > 0`,
     `max_quantity >= 1`, `max_uses >= 1`, `expires_at > created_at`): `merchant_name text not null`,
     `merchant_origin text not null`, `item_url text not null`, `item_title text not null`,
     `item_sku text` (nullable — many stores have no stable SKU), `max_quantity int not null`,
     `max_amount_minor bigint not null`, `currency char(3) not null`,
     `trigger_kind text not null` (`scheduled` | `price_drop` | `back_in_stock`),
     `trigger_spec jsonb not null` (e.g., `run_at` or `target_price_minor` + check interval),
     `max_uses int not null default 1`, `uses_consumed int not null default 0`,
     `expires_at timestamptz not null`.
   - `status text not null` (`pending_approval` | `active` | `executing` | `fulfilled` |
     `needs_attention` | `revoked` | `expired` | `failed`), `approved_at`, `revoked_at`,
     `last_checked_at`, `last_error_code`.
4. **`app.payment_purchases`** (owner-only receipt & audit ledger)
   - `id uuid primary key`, `owner_user_id uuid not null`, `authorization_id uuid not null unique`,
     `connector_id uuid not null`, `merchant_name`, `merchant_origin`, `item_summary`, `quantity`,
     `amount_minor`, `currency`, `status` (`completed` | `uncertain` | `failed` | `aborted`),
     `verification_source text not null` (`owner_reported` | `host_observed` | `provider_confirmed`),
     `provider_reference text` (e.g., opaque Privacy `card_token` — **never** PAN/CVV),
     `card_last4 char(4)` (optional display suffix), `card_closed_at timestamptz` (tracks explicit
     closure of Tier 2 single-use cards on failure/abort), `merchant_order_ref text`, `created_at`.
   - Separate from `app.admin_audit_events` so admins never see another member's purchases.

### 5.2 Purchase Execution Flows

#### Flow A — Tier 1: Zero-Setup Wallet Checkout Handoff (v1 default)

1. Agent researches items and reaches checkout (or obtains a shareable merchant cart/checkout URL).
2. Agent calls `payment_prepare_purchase` naming the connector, merchant, item summary, quantity,
   amount, currency, ceiling flag, and checkout URL (or active agent-browser tab).
3. Host verifies `https://`, checks that the active browser tab's origin matches `merchant_origin`
   (if browser-backed), checks any owner `per_purchase_cap_minor`, computes `scope_sha256`, inserts
   a `pending` row in `app.payment_authorizations`, and raises an ungrouped
   `ApprovalKind::Purchase` card (`force_confirm = true`, `allow_for_turn = false`).
4. Owner reviews **Merchant, Item(s) & Quantity, Amount, Currency, Source** (plus taint notice if
   outside content entered the chat) and clicks **Approve & pay**:
   - **Shareable checkout-link mode (stores with stateless/shareable cart links):** Opens the
     verified `https://` checkout URL in the owner's own browser, where Stripe Link, Shop Pay,
     PayPal, or Apple/Google Pay completes payment natively. Because payment finishes outside Moss,
     the approval card is **advisory** (the 5-minute TTL and `scope_sha256` govern Moss's handoff
     only, not the user's browser) and the resulting receipt is marked
     `verification_source = 'owner_reported'`.
   - **Ephemeral live-takeover mode (cookie-backed carts in the agent browser or full-page hosted
     payment redirects like `checkout.stripe.com`, `pay.shopify.com`,
     `www.paypal.com/checkoutnow`):** The host creates a **disposable CDP `BrowserContext`**
     (`Target.createBrowserContext`), performs a **strictly one-way copy of `merchant_origin`
     cookies only** (never wallet-provider cookies, and never copying anything back to the agent
     profile) so cookie-backed shopping carts survive the handoff, freezes agent browser tools, and
     gives the owner live takeover (JS-740/747 Part C) to sign into Stripe Link / Shop Pay / PayPal
     and pay. On **Hand back to Moss** (or timeout/abort), the host captures only the non-sensitive
     order-confirmation summary (if on a confirmation screen) and **immediately disposes the entire
     ephemeral `BrowserContext`** (wiping all wallet cookies, localStorage, and sessions) so the
     agent can never later click "Pay now" using a lingering wallet login.
5. Host records the receipt in `app.payment_purchases` (`owner_reported` for link mode,
   `host_observed` when confirmation is observed at hand-back) and returns only
   `{ status, merchant_order_ref }` to the agent.

#### Flow B — Tier 2: User-Owned Single-Use Virtual Card (Privacy.com)

_(Enabled only after Phase 0a confirms personal Issuing API key access + full PAN/CVV return, and
subject to §10 Q4 confinement gating.)_

1. **Setup (dedicated payment setup page following JS-734's sealed write-only pattern, independent
   of JS-734 Phase 3 UI):** Owner opens `/settings/payments/setup/{id}`, sees the fixed host
   (`https://api.privacy.com:443`) and clear disclosure that Privacy.com is a separate service they
   control directly, pastes their Privacy Issuing API key into a write-only password box, and
   optionally sets a `per_purchase_cap_minor`. Server verifies the key with
   `GET https://api.privacy.com/v1/cards?page_size=1` through JS-734's SSRF-guarded egress client
   and seals it via `SecretCipher::connectors`.
2. **Approval:** Same exact-scope `ApprovalKind::Purchase` card as Flow A, clearly naming
   `Privacy.com (single-use card)` and showing both the exact approved amount and the whole-dollar
   issuer ceiling (e.g., `"Approved $10.25 · issuer cap $11.00"`).
3. **Host-side mint & frozen browser injection (zero agent visibility):**
   - Upon owner approval, the host atomically claims `app.payment_authorizations`
     (`approved -> executing`, verifying `expires_at > now()`, `scope_sha256`, and unique
     `idempotency_key`).
   - Host **freezes** the owner's agent browser (reusing JS-740/747 Phase 2b §7.2 freeze mechanics;
     agent browser tools return `"secure entry in progress"` or **proposed**
     `"payment entry in progress"` until unfrozen).
   - Host re-verifies directly via CDP that: (a) the top-level tab is `https://` and matches
     `merchant_origin` (if the store redirected to a full-page hosted checkout like
     `checkout.stripe.com`, abort before minting and route to Tier 1 ephemeral takeover per §5.3),
     (b) the live checkout total matches the exact approved `amount_minor` (or `<= amount_minor`
     when `amount_is_ceiling = true`) and `currency` — **refusing before minting** on any even-1-cent
     mismatch, and (c) every target card input (`pan`, `exp`, `cvv`) lives in `merchant_origin` or
     in an allowlisted embedded HTTPS payment iframe (§5.3).
   - Only after all checks pass does the host call `POST https://api.privacy.com/v1/cards` with:
     - `type: "SINGLE_USE"`
     - `spend_limit: ceil_to_whole_dollar_cents(amount_minor)` (whole dollars in cents, **verified
       in provider docs, 2026-12-21**)
     - `spend_limit_duration: "TRANSACTION"`
     - `memo: "Moss:<authorization_id_short> <merchant>"`
     - _(Provider-side idempotency header: **searched, not found** in Privacy.com docs. Duplicate
       prevention relies on the host's atomic `app.payment_authorizations.idempotency_key` transition;
       if `POST /v1/cards` times out ambiguously, reconciliation lists cards via
       `GET /v1/cards?begin=<window_start>&end=<window_end>&page_size=50` — since `GET /v1/cards`
       has no server-side memo filter — matches the unique `memo` locally on the host, and closes or
       reports `uncertain` instead of blind-retrying `POST`.)_
   - **Host memory decode path:** The HTTP response body is read into a `Zeroizing<Vec<u8>>` buffer,
     deserialized into a plain non-`Debug`/`Display`/`Serialize`/`Clone` struct
     `EphemeralCard { pan: Secret, cvv: Secret, exp_month: Secret, exp_year: Secret }` (each
     `safety_core::secret::Secret` field wipes itself in its own `Drop` impl, **read in code** at
     `rust-spike/safety-core/src/secret.rs:18-46`), and the raw response buffer is immediately
     dropped/zeroized. Only opaque `card_token` (`provider_reference`) and `last_four` are written
     to `app.payment_purchases` — never PAN, CVV, or expiry.
   - The browser service types the `Secret` values directly into the verified CDP nodes, submits
     checkout, and waits for card inputs to clear or navigate away before unfreezing the agent
     (JS-740/747 §7.2).
   - **Abort / failure cleanup:** If injection, validation, or submission fails (or origin drifts
     mid-flight), the host immediately calls
     `PATCH https://api.privacy.com/v1/cards/{card_token}` with `{ "state": "CLOSED" }` (**verified
     in provider docs, 2026-12-21**) and records `card_closed_at`. If that `PATCH` hits a transient
     network error, the host enqueues a metadata-only `PaymentCardReconcile` retry job
     (`{ ownerUserId, purchaseId }`) until closed.
   - **Agent result:** Returns only `{ status, purchase_id, merchant_order_ref, card_last4 }`.

#### Flow C — Optional Preapproval for Scheduled / Conditional Purchases

1. Agent calls `payment_propose_preapproval` with all mandatory bounds (§2 Invariant 4). Host
   refuses immediately if the chosen connector has `supports_preapproval = false` (suggesting a
   "watch and alert me" reminder instead), if `max_amount_minor` exceeds `per_purchase_cap_minor`,
   or if any required bound is missing/wildcarded.
2. Host raises an ungrouped `ApprovalKind::PurchasePreapproval` card (`force_confirm = true`,
   `allow_for_turn = false`) displaying every bound.
3. Once approved, **no chat agent ever receives any preapproval-execution tool**. Execution is owned
   exclusively by the `PaymentPreapprovalCheck` background job in `rust-spike/host-jobs/`
   (metadata-only payload `{ ownerUserId, preapprovalId }`):
   - **Step 1 — Host trigger check:** For `scheduled`, verify `now() >= run_at`. For `price_drop` /
     `back_in_stock`, fetch `item_url` strictly through **JS-734's SSRF-guarded, DNS-pinned egress
     client** (`https://`-only, private and metadata IPs blocked, 3-hop redirect cap — never raw
     `reqwest`) and verify the condition holds (e.g., `observed_price_minor <= target_price_minor`
     or `in_stock == true`). If the trigger is not met, exit cleanly without preparing a cart or
     spending.
   - **Step 2 — Checkout preparation (§10 Q5):**
     - _Deterministic API / Tier 3 path:_ Host builds checkout directly over the merchant's API
       without an LLM.
     - _Web-store cart-prep path (when browser navigation is needed to reach final review):_ The
       host job launches an isolated cart-prep session with **zero payment tools and zero payment
       credentials** (navigation and cart actions only) scoped to `merchant_origin`, which stops
       once the final checkout review screen is reached and returns control to the host job (it has
       no tool to trigger spending).
   - **Step 3 — Atomic host spend gate:** Back inside the host job (using its single-run internal
     execution lease), the host freezes the browser, reads the live DOM/API checkout state directly,
     and executes one atomic Postgres claim (`UPDATE app.payment_preapprovals SET status = 'executing' ...`)
     that re-checks **every bound AND the trigger condition** (`expires_at > now()`,
     `uses_consumed < max_uses`, `revoked_at IS NULL`, `scheduled_at <= now()` or
     `live_total <= target_price_minor`, `live_total <= max_amount_minor`, `merchant_origin`,
     `quantity <= max_quantity`, `currency`). Only if the atomic claim succeeds does the host mint
     and inject the single-use card capped at `ceil_to_whole_dollar_cents(live_total)` and send an
     immediate owner receipt notification. If a CAPTCHA, 3DS challenge, sign-in wall, or
     unrecognized checkout layout blocks execution, the host transitions the preapproval to
     `status = 'needs_attention'` without minting a card and alerts the owner.

#### Flow D — Tier 3: Native Token Checkout Adapter (Phase 5)

Behind the same `PaymentConnector` Rust trait: after the exact-scope approval card (or preapproval
claim), the host requests a merchant-bound, exact-amount, short-TTL token (e.g., Stripe `spt_...`
via Link, or Shopify UCP / PayPal Agentic checkout token) and submits it directly over HTTPS to the
merchant's ACP/UCP checkout endpoint — zero PANs even in host memory, zero browser form-fill.

### 5.3 Embedded Payment Iframe & Hosted-Checkout Policy (Tier 2)

Unlike password fields (which JS-740/747 §7.1 & §7.3 line 384 strictly restrict to same-origin),
many stores embed card inputs in PCI-isolated cross-origin iframes (Stripe Elements, Shopify
Payments, Adyen, Braintree), while others redirect the entire browser tab to a hosted checkout page
(Stripe Checkout, Shop Pay, PayPal).

- **Embedded payment iframes (eligible for Tier 2 host fill, subject to §10 Q1 amendment of
  JS-740/747 §7.3 line 384):**
  1. Top-level document origin must be `https://` with valid TLS and exact-match `merchant_origin`
     from `app.payment_authorizations`.
  2. Target card inputs (`pan`, `exp`, `cvv`) must be visible, interactive `<input>` nodes inside
     either `merchant_origin` **or** a frame whose CDP-verified `https://` origin matches a
     host-owned, versioned **Embedded Payment Iframe Allowlist** — **proposed** initial entries to
     verify against live processor docs and test checkouts in Phase 0a/3: `js.stripe.com`,
     `elements.stripe.com`, `deposit.us.shopifycs.com`, `checkoutshopper-live.adyen.com`,
     `assets.braintreegateway.com`. Password vault fills keep JS-740/747's strict same-origin rule
     unchanged.
- **Full-page hosted checkouts (e.g., `checkout.stripe.com`, `pay.shopify.com`,
  `www.paypal.com/checkoutnow`):** Because the top-level origin changes away from `merchant_origin`,
  Tier 2 does **not** auto-fill them (preventing confused-deputy checkout redirects); they route
  cleanly to **Tier 1 ephemeral live takeover** where the user completes checkout directly.
- **Unrecognized iframe fallback:** Any unrecognized third-party payment iframe aborts before card
  minting (`payment_unrecognized_iframe`) and offers Tier 1 ephemeral live takeover.

---

## 6. Threat Model & Verification Matrix

Per `docs/DEVELOPMENT_STANDARDS.md` → _Claims About Security Properties_, every guard below must
have a test observed **failing** when the guard is removed.

| Attack / Leak Vector                                                                                                     | Guard                                                                                                                                                                                                                                                                     | Negative-Control Test (Must Fail Without Guard)                                                                                                                                                                                                                                                                            |
| ------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Agent clicks "Pay now" after Tier 1 takeover using lingering wallet cookies                                              | Tier 1 takeover runs in a disposable CDP `BrowserContext` (one-way merchant-origin cookie copy only; never copied back) wiped completely on hand-back/abort                                                                                                               | Complete a Tier 1 takeover on a test storefront setting a wallet auth cookie; after hand-back, assert agent browser context has zero wallet cookies and cannot pay (observed surviving when context disposal is removed)                                                                                                   |
| Agent bypasses payment isolation by adding `api.privacy.com` as a generic JS-734 custom connector                        | Host-owned **Card-Issuer API Host Denylist** (`api.privacy.com`, `sandbox.privacy.com`) enforced at JS-734 `custom_connector_propose_setup`, sealed setup page, and broker egress; Luhn PAN scrubber runs on generic `custom_connector_call` / `exec` outputs             | Agent calls `custom_connector_propose_setup` (and direct broker setup) for `api.privacy.com` → refused (observed succeeding when denylist is removed); stand-in generic endpoint returning a Luhn sentinel PAN is scrubbed                                                                                                 |
| Agent extracts sealed Privacy.com API key or invokes payment routes directly                                             | Payment connectors live in `app.payment_connectors` and are never exposed to `custom_connector_call` / `exec`; `/api/payments/*` routes blocked from `app_callAction`; key sealed with `SecretCipher::connectors`                                                         | Agent attempts `custom_connector_call` / `app_callAction` against payment routes or connector slug → refused; sentinel API key absent from tool outputs, logs, chat, and exports                                                                                                                                           |
| Ephemeral single-use PAN or CVV leaks to agent, logs, DB, or export                                                      | Host decodes into `EphemeralCard` (`Secret` fields wiped on drop), zeroizes raw response buffer, never writes PAN/CVV to Postgres/disk, freezes agent browser during fill, and applies Luhn PAN + active-value scrubbing in `safety-core/src/redact.rs` & `chat_steps.rs` | Stand-in Privacy server returns test Luhn sentinel PAN + CVV; scan Postgres tables, server logs, agent screenshots/snapshots, chat history, tool outputs, and data export archive → zero occurrences                                                                                                                       |
| Prompt injection triggers unapproved purchase or abuses YOLO / turn grants / batching                                    | `ApprovalKind::Purchase` & `PurchasePreapproval` set `force_confirm = true`, `confirm_under_yolo = true`, `Risk::Destructive`, `allow_for_turn = false`, and `group_key = None`                                                                                           | Under YOLO + tainted chat, `payment_prepare_purchase` still returns `Route::Confirm`; `decide_for_turn` and `decide_batch` both refuse `ApprovalKind::Purchase`                                                                                                                                                            |
| Agent tampers with amount, quantity, ceiling flag, currency, URL, or merchant after approval                             | `scope_sha256` hashes all 8 fields (`merchant_origin`, `checkout_url_normalized`, `item_summary`, `quantity`, `amount_minor`, `currency`, `amount_is_ceiling`, `connector_id`); host also verifies exact live checkout total before minting                               | Approve `$10.00` exact (`qty=1`) at `shop-a.test`; attempt execution for `$10.01`, `qty=2`, `amount_is_ceiling=true`, `EUR`, `shop-b.test`, different `checkout_url`, or replay → all refuse **before** calling `POST /v1/cards`                                                                                           |
| Checkout page navigates or embeds rogue iframe during Tier 2 card fill                                                   | CDP re-verifies top-level `merchant_origin` and Embedded Payment Iframe Allowlist immediately before minting and before typing; aborts and closes card on drift                                                                                                           | Test checkout redirects to `evil.test` or embeds `https://evil-iframe.test`; host refuses before minting (and calls `PATCH /v1/cards/{token}` `CLOSED` if drift occurs post-mint)                                                                                                                                          |
| Failed/aborted Tier 2 checkout leaves an open virtual card, or timeout double-mints                                      | Immediate `PATCH /v1/cards/{token}` (`state: CLOSED`) + `PaymentCardReconcile` retry job; host `idempotency_key` prevents blind `POST /v1/cards` retries, reconciling by listing `GET /v1/cards` over the creation time window and matching `memo` locally                | Inject failure post-mint → card closed automatically; inject timeout on `POST /v1/cards` → reconciler lists window, matches memo, and closes/reports instead of issuing a second card                                                                                                                                      |
| Chat agent triggers preapproval early, or preapproval overspends / runs after expiry or revocation / SSRFs / double-buys | **Zero preapproval-execute tools in chat agent catalogs**; host job atomically re-checks bounds **and** trigger condition (`scheduled_at` or `target_price_minor`) inside Postgres claim + `idempotency_key`; item fetch uses JS-734 SSRF-guarded egress                  | Assert chat tool list has no preapproval-execute tool; attempt host job execution before `scheduled_at` or above `target_price_minor` (even `<= max_amount_minor`) → refused; 10 concurrent workers issue at most 1 card; revoked/expired/SSRF (`127.0.0.1`, `169.254.169.254`) preapprovals refuse without calling issuer |
| Cross-user or admin reads/approves/uses another person's connector or preapproval                                        | `FORCE ROW LEVEL SECURITY` (`owner-only`) on all four tables; `DataContext` opened per actor; all `/api/payments/*` routes blocked from `app.callAction`                                                                                                                  | User B and Admin query/seal/approve/revoke/list User A's connectors, authorizations, preapprovals, and receipts → all return empty/403/404                                                                                                                                                                                 |

### Known Limits (Stated Honestly)

1. **Whole-dollar Privacy.com issuer cap ($0.99 rounding gap) & compromised merchant scripts (Tier
   2):** Privacy.com's `spend_limit` accepts whole dollars only (in cents, **verified in provider
   docs, 2026-12-21**). For an approved `$10.25` checkout, the host verifies the exact `$10.25`
   checkout total before minting, but the issuer-level cap must round up to `$11.00`, leaving up to
   a `$0.99` margin if a malicious merchant overcharges after receiving the single-use card. Also,
   once a card is typed into an approved merchant's checkout form, that merchant's own checkout
   code sees the card to process it. Tier 1 wallet handoff and Tier 3 exact-amount tokens avoid
   both limits.
2. **Pre-existing 1-click saved cards in the persistent agent browser:** Ephemeral takeover prevents
   wallet logins (PayPal/Shop Pay/Link) from leaking into the agent browser, but if the owner
   separately signs the _persistent_ agent browser into a merchant account that already keeps a
   1-click card on file (e.g., Amazon 1-Click), DOM click heuristics alone cannot guarantee blocking
   every custom merchant button. Moss's guidance is to keep saved cards off merchant accounts used
   in the agent browser and rely on Tier 1 ephemeral takeover or Tier 2 single-use cards.
3. **Privacy.com eligibility & API verification:** Privacy.com requires identity verification (CIP)
   and an Issuing API key for card creation (**verified in provider docs, 2026-12-21**). US-only
   availability, bank-account funding rules, and whether personal accounts can obtain an Issuing API
   key returning full PAN/CVV are **to be confirmed in Phase 0a** before Phase 3 begins.
4. **Non-Linux host confinement (macOS / Windows):** Per `rust-spike/agents/src/confine.rs:10-16`
   (**read in code**) and JS-734 Known Limit 2, OS-level agent confinement is enforced on Linux only
   today (`confine::status().enforced == false` on macOS/Windows). On macOS and Windows, the agent
   runs as the **same OS user** as the Moss server and can read the server's data folder and any
   headless key file on disk and open direct outbound network connections — meaning a hostile agent
   could unseal the stored Privacy API key and create cards directly. Therefore Invariant 2's
   hostile-agent boundary holds **only on confined Linux hosts** until Seatbelt / AppContainer
   confinement lands (§10 Q4 proposes gating Tier 2 & preapprovals on `enforced == true`).
5. **Transient host-memory copies (Tier 2):** Even on Linux, ephemeral PAN/CVV bytes briefly pass
   through TLS/HTTP receive buffers, JSON parser scratch allocations, and the loopback CDP input
   message sent to Chromium before best-effort zeroization; they are never persisted or exposed to
   the agent process.
6. **CAPTCHA / 3DS / bot checks at checkout:** Moss never bypasses CAPTCHAs, 3-D Secure challenges,
   or anti-bot gates. Interactive checkouts pause and offer Tier 1 ephemeral live takeover;
   background preapprovals transition to `needs_attention` and alert the owner without minting a
   card.

---

## 7. App Map Truthfulness Plan

This PR is **design-only** (zero product code or UI shipped), so it makes **no** edits to
`packages/shared/src/app-map-*.ts` or `tests/unit/app-map-integrity.test.ts`. Because
`scripts/build-app-map.ts:40-43,77-79` (**read in code**) includes only entries tagged
`runtime: "rust"` in the Rust app map, every new payment screen, feature, error, and remediation
below **must** carry `runtime: "rust"` and land in the same PR as the code that ships it (per
`CLAUDE.md` and `AGENTS.md`):

- **Phase 1 PR (Purchase Approval Cards, Tier 1 Wallet Handoff & `/settings/payments`):**
  - Add `rust-payments` (`/settings/payments`, `runtime: "rust"`, scope `user`) to
    `packages/shared/src/app-map-rust-settings.ts` (included in `RUST_APP_SCREENS` via
    `packages/shared/src/app-map-core.ts`) and update `rust-settings` description to list Payments
    under `You`.
  - Update the **Rust-tagged** approval/auto-approve entries — `rust-assistant`
    (`packages/shared/src/app-map-rust-settings.ts:32`, **read in code**),
    `rust-chat-batched-approvals` (`packages/shared/src/app-map-rust-chat.ts:23`, **read in code**),
    and `rust-chat-acts-through-app` (`packages/shared/src/app-map-rust-chat.ts:37`, **read in
    code**) — to state explicitly that Auto-approve actions (YOLO), "Approve all of these this
    turn", and batch approvals never cover purchases or purchase preapprovals.
  - Register `/settings/payments` in `rust-spike/shell/app/src/shell_routes.rs` and add
    `rust-payments` to the expected Rust screen list in `tests/unit/app-map-integrity.test.ts`
    (`"builds a separate Rust map"`).
  - Declare `runtime: "rust"` core feature `rust-payment-connectors`, errors
    (`payment_connector_not_configured`, `payment_approval_expired`, `payment_scope_mismatch`,
    `payment_origin_mismatch`, `payment_amount_exceeded`), and remediations (in a new
    `packages/shared/src/app-map-rust-payments.ts` spread into `CORE_APP_FEATURES`,
    `CORE_APP_ERRORS`, and `CORE_APP_REMEDIATIONS` in `app-map-core.ts`). Add a dedicated assertion
    in `tests/unit/app-map-integrity.test.ts` verifying that `rustMap.features`, `rustMap.errors`,
    and `rustMap.remediations` contain these Rust-tagged payment entries, and run
    `pnpm vitest run tests/unit/app-map-integrity.test.ts`.
  - Update `rust-data-export` (`runtime: "rust"`, `app-map-core.ts`) description when metadata-only
    connector and purchase receipt rows (explicitly omitting credentials and card numbers) are added
    to `rust-spike/host-jobs/src/export_sql.rs`.
- **Phase 3 PR (Tier 2 Privacy.com Sealed Setup & Host Virtual-Card Fill):**
  - Add `rust-payment-setup` (`/settings/payments/setup/{id}`, `runtime: "rust"`, scope `user`) to
    `app-map-rust-settings.ts` and `tests/unit/app-map-integrity.test.ts`.
  - Add `runtime: "rust"` errors `payment_card_issue_failed`, `payment_card_close_failed`,
    `payment_unrecognized_iframe`, `payment_issuer_host_blocked`, and `payment_confinement_required`
    (if §10 Q4 gates off-Linux) with remediations to `app-map-rust-payments.ts` and assert them in
    `app-map-integrity.test.ts`.
- **Phase 4 PR (Tightly-Bound Preapprovals):**
  - Add `runtime: "rust"` feature `rust-payment-preapprovals` and errors
    `payment_preapproval_revoked`, `payment_preapproval_expired`,
    `payment_preapproval_unsupported_source`, and `payment_preapproval_needs_attention` to
    `app-map-rust-payments.ts` and assert them in `app-map-integrity.test.ts`.
- **Phase 5 PR (Tier 3 Native Token Adapters):**
  - Update `rust-payment-connectors` description to list enabled token adapters (e.g., Stripe Link
    SPT / Shopify UCP) and any provider-specific re-auth remediation.

---

## 8. Phased Build & Verification Plan

| Phase                                                                            | Dependencies                                                                                            | Deliverables                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Verification Gate                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **0a. Spec Approval, Cross-Spec Amendments & Rail Spike**                        | None                                                                                                    | Ben approves this spec and settles §10 open questions; land matching amendments to (1) JS-740/747 §11 line 486 & §7.3 line 384 (lifting payments out-of-scope and allowing host-minted Tier 2 card fill in allowlisted payment iframes while keeping passwords same-origin) and (2) JS-734 (adding the Card-Issuer API Host Denylist + Luhn scrubbing on generic connector outputs); open GitHub tracking issue(s) on project 2. **Kill-gate spike (blocks Phase 3):** test on a real personal Privacy.com account whether a personal user can obtain an **Issuing API key**, call `POST /v1/cards` (`SINGLE_USE`) and `PATCH /v1/cards/{token}` (`CLOSED`), and receive full PAN/CVV/expiry; verify US/funding rules and real embedded iframe hostnames for Stripe Elements / Shopify / Adyen / Braintree; check Stripe `link-cli` / SPT self-hosted eligibility. | Approved spec + JS-740 & JS-734 amendments committed in `docs/superpowers/specs/`; Phase 0a kill-gate findings recorded on tracking issue.                                                                                                                                                                                                                                                                                                                                          |
| **0b. UI Design Gate**                                                           | Phase 0a                                                                                                | Front-end design discussion with Ben producing agreed mockups using `@moss/ui` / `jds-*` primitives (including empty, loading, tainted-warning, unrecognized-iframe, and error states) for: (1) Purchase Approval Card, (2) Preapproval Proposal Card, (3) `/settings/payments` pane (sources, per-purchase caps, active preapprovals, receipts), and (4) sealed Privacy.com setup page.                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Agreed mockups committed in `docs/superpowers/specs/` before any product code (`docs/DEVELOPMENT_STANDARDS.md`).                                                                                                                                                                                                                                                                                                                                                                    |
| **1. Core Ledger, Approval Card & Tier 1 Shareable-Link Handoff**                | Phase 0b                                                                                                | Postgres SQL (`FORCE RLS`, `owner-only`) for `app.payment_connectors`, `app.payment_authorizations`, `app.payment_purchases`; `ApprovalKind::Purchase` in `shell/contract` + `chat_approvals.rs` (YOLO/turn-grant/batch immune); `payment_list_sources` & `payment_prepare_purchase` tools; Tier 1 shareable checkout-link handoff (`owner_reported` receipt); `/settings/payments` UI; Luhn PAN + CVV redaction in `safety-core/src/redact.rs` & `chat_steps.rs`; `check-safety-rules.sh` scan expansion; `export_sql.rs` metadata-only export; Rust-tagged App Map updates (`rust-payments`, `rust-assistant`, `rust-chat-batched-approvals`, `rust-chat-acts-through-app`, `app-map-rust-payments.ts`) + `app-map-integrity.test.ts` assertions in the same PR.                                                                                                 | Postgres RLS tests (owner vs user B vs admin); negative-control tests for YOLO immunity, `turn_grants`/`decide_batch` refusal, 8-field `scope_sha256` drift refusal, Luhn redaction; live-path UI proof on real dev instance; `app-map-integrity.test.ts`, `check:design-tokens`, `check:ui-classes`.                                                                                                                                                                               |
| **2. Tier 1 Ephemeral Live Takeover**                                            | Phase 1 + JS-740/747 Phase 3                                                                            | Connect Tier 1 Purchase Approval Card to JS-740/747 Option A Chromium using a **disposable CDP `BrowserContext`** with one-way `merchant_origin` cookie copy and complete disposal on hand-back so Stripe Link / Shop Pay / PayPal sessions never persist in the agent's profile; capture `host_observed` confirmation summary on hand-back.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Live-path proof against local test storefront (cookie-backed cart + mock wallet cookie): agent builds cart → Purchase Approval Card → cart survives into ephemeral takeover → owner pays → hand-back wipes wallet cookie completely (negative-control test observed failing without context disposal); zero keystrokes in logs/agent output.                                                                                                                                        |
| **3. Tier 2 Privacy.com Single-Use Virtual Card Connector**                      | Phase 0a kill gate + Phase 1 + JS-734 Phases 1–2 (egress + issuer denylist) + JS-740/747 Phases 2a & 2b | Dedicated sealed Privacy.com setup page (`/settings/payments/setup/{id}`, `SecretCipher::connectors`, following JS-734's write-only pattern); enforce Card-Issuer API Host Denylist across JS-734; host-only `PrivacyVirtualCardAdapter` (`POST /v1/cards`, `PATCH /v1/cards/{token}` `CLOSED`, `GET /v1/cards` time-window local-memo reconciliation + `PaymentCardReconcile` job, plain `EphemeralCard` struct with 4 `Secret` fields, whole-dollar ceiling rounding); host browser injector with exact-cent pre-mint check, top-level `merchant_origin` + verified embedded-iframe allowlist, full-page hosted-checkout fallback to Tier 1, agent freeze/unfreeze, active-value scrubbing; Rust-tagged App Map update.                                                                                                                                          | Negative-control suite against local stand-in Privacy API + local test storefront (same-origin, allowlisted iframe, hosted redirect fallback, rogue iframe, `$10.01` pre-mint refusal, origin drift, post-mint `PATCH` close, `POST` timeout time-window memo dedupe, JS-734 `api.privacy.com` denylist refusal): every §6 guard observed failing with guard removed; zero sentinel PAN/CVV/API-key bytes in DB, logs, chat, screenshots, snapshots, or export; live-path UI proof. |
| **4. Tightly-Bound Preapprovals (Scheduled & Conditional)**                      | Phase 3                                                                                                 | `app.payment_preapprovals` table (`FORCE RLS`); `ApprovalKind::PurchasePreapproval` card; `payment_propose_preapproval` tool (zero execute tools in chat); host-only `PaymentPreapprovalCheck` job (JS-734 SSRF-guarded `item_url` fetch, host trigger verification, deterministic API or zero-payment-tool cart-prep pass, atomic Postgres claim re-checking bounds + trigger, `needs_attention` handling, immediate owner receipt/alert); `/settings/payments` active preapprovals list with one-click Revoke; Rust-tagged App Map update.                                                                                                                                                                                                                                                                                                                       | Assert chat tool catalogs contain no preapproval-execute tool; negative-control tests for early execution before `scheduled_at` or above `target_price_minor`, concurrency/retry double-spend (10 workers → 1 card), expiry, revocation, SSRF `item_url`, over-cap price, and origin mismatch; live-path proof on local test storefront with price drop triggering exact-capped single-use purchase + notification.                                                                 |
| **5. Tier 3 Native Token Checkout Adapters (Stripe SPT / Shopify UCP / PayPal)** | Phase 1 + Phase 0a/5 spike confirming open self-hosted buyer auth                                       | Implement `NativeTokenAdapter` behind `PaymentConnector` trait for the highest-coverage open token protocol (likely Stripe Link SPT/ACP or Shopify UCP), reusing JS-734 OAuth/PKCE sealed setup and the exact same approval card, preapproval engine, and receipt ledger; Rust-tagged App Map update.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Local stand-in ACP/UCP checkout proof (approval → scoped token mint → merchant checkout → receipt) with zero PANs anywhere and negative-control token scope/replay tests.                                                                                                                                                                                                                                                                                                           |

---

## 9. Alternatives Considered

- **Storing the user's real credit card encrypted in Moss and autofilling it:** Rejected. Violates
  Ben's explicit framing ("Moss is NOT a wallet/payment service"), drags Moss into PCI-DSS cardholder
  data storage risk, and removes issuer-enforced per-purchase spend caps.
- **Routing Privacy.com through JS-734's generic `custom_connector_call`:** Rejected. Generic
  custom connectors return HTTP response bodies to the agent, which would expose single-use PANs
  and CVVs directly in agent tool results and chat context, violating Invariant 2 (and motivates
  adding the Card-Issuer API Host Denylist to JS-734).
- **Running Tier 1 wallet takeover inside the agent's persistent browser profile:** Rejected. Leaves
  signed-in Stripe Link, Shop Pay, or PayPal cookies in the agent's profile after hand-back,
  breaking the "every purchase gets an approval card" invariant.
- **Exposing a `payment_execute_preapproval` tool to chat agents:** Rejected. A prompt-injected chat
  session that learned a preapproval ID could attempt to trigger a purchase before its scheduled
  time or price condition fired; keeping execution exclusively inside the host job eliminates that
  entire attack surface.
- **Waiting for Stripe SPT / Shopify UCP / PayPal Agentic before shipping anything:** Rejected.
  Self-hosted consumer token issuance and merchant adoption are still uneven today; shipping Tier 1
  (zero-setup wallet handoff) + Tier 2 (Privacy.com) delivers immediate real-world purchasing while
  keeping the adapter seam ready for Tier 3.
- **Building payment connectors inside `modules/finance/`:** Rejected. Violates module isolation
  (buying things needs core chat approval cards, JS-734's broker/egress, and JS-740/747's core
  browser service) and would force every user to install Finance just to connect checkout.

---

## 10. Open Questions for Ben

1. **Approve the two cross-spec amendments alongside JS-735?**
   - **JS-740/747 (`2026-12-20-guided-google-setup-and-browser-handoff-design.md`):** lift §11 line
     486 (`"Payments in the agent browser"`) and narrow §7.3 line 384 (same-origin form-target rule)
     solely for host-minted Tier 2 card fills targeting the curated Embedded Payment Iframe
     Allowlist (keeping passwords strictly same-origin).
   - **JS-734 (`2026-12-21-agent-authored-custom-connectors-design.md`):** add the host-owned
     Card-Issuer API Host Denylist (`api.privacy.com`, `sandbox.privacy.com`) and Luhn PAN
     scrubbing on generic connector outputs so a prompt-injected agent cannot register a virtual
     card issuer as an ordinary custom connector.
     _Recommendation:_ **Yes** to both.
2. **Settings home & SQL package: dedicated `/settings/payments` under `You` (with its own
   `packages/payments/sql/`), or a Payments tab inside `/settings/custom-connectors`?**
   _Recommendation:_ **Dedicated `/settings/payments` under `You`** (with `packages/payments/sql/`),
   cross-linked from Custom Connectors. Payments have distinct safety objects (per-purchase caps,
   active preapprovals, purchase receipts) that deserve a calm, dedicated screen.
3. **Tier rollout order: Tier 1 (wallet handoff) first, then Tier 2 (Privacy.com, gated on Phase 0a
   personal Issuing API verification), then Tier 3 (Stripe SPT / Shopify UCP)?**
   _Recommendation:_ **Yes** — Tier 1 ships zero-friction, zero-PCI-scope purchasing globally right
   away while proving the exact-scope approval card; Tier 2 adds automated checkout and preapprovals
   for US users; Tier 3 plugs into the same trait once open self-hosted buyer token flows mature.
4. **Tier 2 & preapprovals on macOS and Windows before OS-level agent confinement lands:**
   _Recommendation:_ **Gate Tier 2 virtual cards and Phase 4 preapprovals behind
   `confine::status().enforced == true`** (Linux-only until Seatbelt / AppContainer ships) so
   Invariant 2 remains a hard boundary everywhere it is enabled, keeping Tier 1 wallet handoff
   available on all OSes. Alternative: allow opt-in Tier 2 on macOS/Windows behind an explicit
   warning banner stating the same-OS-user key-read limit.
5. **How Phase 4 preapprovals prepare web-store carts before the host spend gate:**
   _Recommendation:_ Support **both** deterministic API/Tier-3 checkouts and an isolated,
   **zero-payment-tool cart-prep pass** triggered exclusively by the host `PaymentPreapprovalCheck`
   job after host trigger verification (returning control to the host job for atomic bounds +
   trigger claim before minting). Alternative: restrict Phase 4 v1 to deterministic/API stores only.
6. **Final-total rule & preapproval recurrence for v1:**
   _Recommendation:_ Require reaching the **final order-review total (including tax & shipping)**
   before raising a Purchase Approval Card by default (allowing `amount_is_ceiling = true` only for
   preapprovals or stores that hide final tax until payment entry), and keep Phase 4 preapprovals
   **strictly single-use (`max_uses = 1`, max 30-day expiry)** in v1.
7. **Optional Finance ledger handoff:**
   _Recommendation:_ Keep Phase 1–4 strictly isolated in `app.payment_purchases` (no automatic write
   into `modules/finance/`), and optionally offer a one-click **"Log in Finance"** button on a
   receipt row later via Finance's declared API (bank-linked Privacy.com or card charges already
   sync via Plaid, so auto-writing would risk duplicates).
