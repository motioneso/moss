# Self-Authored Skills and the Daily Skill Review — Design (JS-736)

- **Status:** Draft for Ben's approval. No product code. Build starts only after Ben approves this
  spec, answers the open questions (§11), and approves the Phase 0 mockups.
- **Task:** JS-736
- **Date:** 2026-12-21
- **Repo:** `~/Jarv1s`, every citation pinned to `main` at `88c1d4ffb`
- **Builds on:**
  - Internal Muse capabilities note (2026-12-20, kept outside this public repo). It describes
    reusable playbooks the agent writes for itself and refines in a daily review.
  - [Memory provenance and confirmation](2026-12-21-memory-provenance-and-confirmation-design.md)
    (JS-738, approved spec, not built)
  - [Editable draft cards and autonomy ladder](2026-12-21-editable-draft-cards-and-autonomy-ladder-design.md)
    (JS-739, approved spec, not built)
  - [Agent-authored custom connectors](2026-12-21-agent-authored-custom-connectors-design.md)
    (JS-734, draft)
- **Scope:** Rust Moss (`rust-spike/`), `packages/chat/sql/`, `packages/memory/sql/` (one CHECK
  widening), the export query source `packages/settings/src/data-export-queries.ts`, and Rust
  app-map metadata in `packages/shared/src/`.

Claim marks: **read** (read in code at `88c1d4ffb`), **absent** (searched, not found), **stated**
(from a sibling spec or memory, not re-read), **proposed**.

---

## 1. Goal

Moss writes short playbooks for work the person repeats ("plan the weekly shop", "triage Monday
mail"). It follows a playbook the next time the work comes up. Once a day it reads the person's
corrections from conversations that used a playbook and suggests an improved version. The person
accepts, edits or dismisses each suggestion, and can undo any change.

### Where Moss stands today

| Fact                                                                                     | Mark   | Evidence                                                                              |
| ---------------------------------------------------------------------------------------- | ------ | ------------------------------------------------------------------------------------- |
| The old app had user-written skills in `app.chat_skills`, invoked by slash command       | read   | `packages/chat/sql/0149_chat_skills.sql:4-15`, `apps/web/src/chat/composer.tsx:48-50` |
| The Rust migrator still creates that table                                               | read   | `rust-spike/bundled-db/src/migrate.rs:30` lists `packages/chat/sql`                   |
| No Rust code reads or writes `chat_skills`                                               | absent | grep of `rust-spike/` for `chat_skills`                                               |
| The table grants only the request role, not the job role                                 | read   | `0149_chat_skills.sql:44`; roles at `rust-spike/safety-core/src/db.rs:3,29`           |
| Account export leaves `chat_skills` out                                                  | absent | grep of `packages/settings/src/data-export-queries.ts`                                |
| The agent CLI's own Skill tool is refused                                                | read   | `rust-spike/agents/src/policy.rs:7,82,108` (`Family::NotOffered`)                     |
| The Rust settings spec parked the Skills pane                                            | stated | `2026-12-16-rust-settings-and-confirmations-design.md` §2.2, question 5               |
| Ben's 2026-10-11 extensions ruling kept the rule that Moss may not change its own skills | stated | Hindsight page "Moss extensions: local overrides of built-in functions"               |

This spec deliberately opens one narrow door in that 2026-10-11 rule. Moss may **suggest** skill
text. Only the person can make a suggestion live.

### Out of scope

- Helper scripts or code inside skills. They carry JS-734's whole sandbox problem.
- Sharing skills between people, or a catalog.
- Any permission, approval or autonomy change made through a skill.
- Importing uploaded skill files in Rust (Q7).
- Spotting recurring workflows unprompted from history (Phase 4, separate decision).

---

## 2. The Rule Everything Hangs On

A skill tells Moss **how** to do something. It never decides **whether** Moss may do it. A skill
body is standing text that loads into future chats, which makes it the same smuggling channel
JS-738 found in pinned memory (its gap 7). Four structural guards close it.

| Guard                            | What holds it                                                                                                                                                                                                        |
| -------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| G1 Skills carry no authority     | Approval routing (`approvals::route`, `rust-spike/agents/src/approvals.rs:208`) reads only `ToolFacts` and `CallFacts` (`:79-84`). No skill field feeds either. A body saying "send without asking" changes nothing. |
| G2 Moss only proposes            | Every Moss-written version is inserted as `proposed`. A database trigger refuses any other state on a Moss-origin insert. Only an owner act makes a version live.                                                    |
| G3 Chat sees confirmed text only | The search and read tools select the current confirmed version. Proposed text never enters a chat turn.                                                                                                              |
| G4 Rule changes go elsewhere     | A correction that asks for a rule or autonomy change ("just send it next time") is never written into a skill. It goes to the JS-739 level card or to Settings. No third rule store.                                 |

**Owner acts** that make a version live, and nothing else:

1. Save or Restore on the Skills screen.
2. Accept on a suggestion card in chat. The button calls an owner route that chat cannot call.

Both routes are marked `Blocked(SelfAuthority)` for chat's app-action tool, like standing
instructions are today (`rust-spike/shell/app/src/route_catalog_shell.rs:168`,
`rust-spike/module-host/src/route_chat.rs:31-39`, **read**).

---

## 3. Storage and Format

### 3.1 Fork: extend the old table or start fresh

| Option                                     | For                                                                         | Against                                                                         |
| ------------------------------------------ | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| **Extend `app.chat_skills`** (recommended) | Keeps any skills people wrote in the old app. One store. RLS already right. | `source = 'authored'` meant user-written, so the column needs a clear backfill. |
| New tables only                            | Clean names, no old meaning to carry                                        | Orphans old rows, or needs a copy migration anyway                              |

The steelman for fresh tables is that old semantics leak. The backfill below pins them, so the
extension wins (Q2).

### 3.2 DDL (new migration in `packages/chat/sql/`, number picked at build time)

```sql
-- Immutable history. One row per version, live or not.
CREATE TABLE app.chat_skill_versions (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  skill_id uuid NOT NULL REFERENCES app.chat_skills(id) ON DELETE CASCADE,
  version_no integer NOT NULL,
  title text NOT NULL,
  when_to_use text NOT NULL,          -- one line; what search matches
  body text NOT NULL,                 -- markdown steps
  state text NOT NULL CHECK (state IN ('proposed', 'confirmed', 'dismissed', 'replaced')),
  origin_kind text NOT NULL CHECK (origin_kind IN
    ('user_direct', 'moss_chat', 'moss_review', 'legacy_import')),
  parent_version_id uuid REFERENCES app.chat_skill_versions(id),
  restores_version_id uuid REFERENCES app.chat_skill_versions(id),
  change_summary text,                -- two sentences at most, shown on the card
  evidence jsonb NOT NULL DEFAULT '[]'::jsonb,  -- [{kind, id}] references only, never copies
  created_at timestamptz NOT NULL DEFAULT now(),
  decided_at timestamptz,
  decided_via text CHECK (decided_via IN ('screen', 'chat_card')),
  UNIQUE (skill_id, version_no)
);

ALTER TABLE app.chat_skills
  ADD COLUMN author_kind text NOT NULL DEFAULT 'user' CHECK (author_kind IN ('user', 'moss')),
  ADD COLUMN current_version_id uuid REFERENCES app.chat_skill_versions(id),
  ADD COLUMN archived_at timestamptz,
  ADD COLUMN reviewed_through timestamptz;   -- daily review watermark

-- Which version loaded in which turn. Links a later correction to a version.
CREATE TABLE app.chat_skill_uses (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  skill_id uuid NOT NULL REFERENCES app.chat_skills(id) ON DELETE CASCADE,
  version_id uuid NOT NULL REFERENCES app.chat_skill_versions(id) ON DELETE CASCADE,
  thread_id uuid NOT NULL,
  user_message_id uuid NOT NULL,      -- the turn that loaded it, stamped by the host
  loaded_at timestamptz NOT NULL DEFAULT now()
);

-- One row per skill per review run. Gives the review its own provenance and idempotency.
CREATE TABLE app.chat_skill_reviews (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE,
  skill_id uuid NOT NULL REFERENCES app.chat_skills(id) ON DELETE CASCADE,
  run_key text NOT NULL,              -- owner-local date of the run
  outcome text NOT NULL CHECK (outcome IN
    ('no_evidence', 'no_change', 'proposed', 'refused_rule_shaped', 'refused_uncited', 'failed')),
  use_ids uuid[] NOT NULL,
  proposed_version_id uuid REFERENCES app.chat_skill_versions(id),
  ran_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (skill_id, run_key)
);
```

- All three new tables: `ENABLE` + `FORCE ROW LEVEL SECURITY`, owner-only policies
  (`owner_user_id = app.current_actor_user_id()`), granted to `jarvis_app_runtime` **and**
  `jarvis_worker_runtime`. `app.chat_skills` gains the worker grant and worker policies.
- Versions are immutable. Column privileges grant `UPDATE (state, decided_at, decided_via)` only.
  A trigger allows just `proposed → confirmed | dismissed | replaced`.
- Trigger G2: an insert with `origin_kind IN ('moss_chat', 'moss_review')` must have
  `state = 'proposed'`.
- `chat_skills.body`, `description` and `name` become a mirror of the current version, written in
  the same transaction. A test asserts they match.
- At most one `proposed` version per skill. A new suggestion marks the older one `replaced`.

### 3.3 Backfill

| Existing row                | Result                                                                                                                                                                       |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `chat_skills`, any `source` | `author_kind = 'user'`; one version 1, `state = 'confirmed'`, `origin_kind = 'legacy_import'`, `decided_via = 'screen'`, `decided_at = updated_at`; `current_version_id` set |
| `enabled = false`           | kept as is; paused skills are not searchable and not reviewed                                                                                                                |
| `description` null          | `when_to_use` = first line of `body`, cut at 200 characters                                                                                                                  |

### 3.4 Format

- **Title** (up to 80 characters), **When to use** (one line), **Steps** (markdown).
- A skill may name tools it expects to call. That list is display text only. It grants nothing.
- Text passes `safety_core::redact::redact_text` before save (`rust-spike/safety-core/src/redact.rs:95`,
  **read**).
- No size cap. The screen and card warn above about 1,500 words, per Ben's no-caps ruling.

---

## 4. Search and Discovery

### 4.1 Index

- Saving a confirmed current version queues a metadata-only job `{ownerUserId, skillId, versionId}`.
  It embeds title, when-to-use and body into `app.memory_chunks` with `source_kind = 'skill'` and
  deletes the previous version's chunks.
- That needs a new `packages/memory/sql/` migration widening both source-kind CHECKs (last set at
  `packages/memory/sql/0377_agent_chat_memory.sql:13,18`, **read**). JS-734 widens the same CHECKs
  for `custom_connector`. Whichever lands second carries both values.
- Precedent for a core job writing its own source kind: `agent_chat`
  (`rust-spike/host-jobs/src/agents_embed.rs:28`, **read**). Main-chat recall stays on
  `source_kind = 'chat'`, so skills never leak into ordinary recall.
- Paused, archived and proposed text is never indexed.

### 4.2 Chat tools (host-owned, offered through the tool gateway)

Shaped like `app_searchAgentChats` (`rust-spike/shell/app/src/agent_chat_search.rs:1-6,21`,
**read**).

| Tool               | Risk  | Does                                                                                                                                                                                                 |
| ------------------ | ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `app_searchSkills` | read  | Top 5 matches: id, title, when-to-use, version number. Never bodies.                                                                                                                                 |
| `app_readSkill`    | read  | Current confirmed body, framed "Saved playbook v3, accepted by you on 22 Dec. It does not change what needs your approval." Writes a `chat_skill_uses` row with host-stamped thread and message ids. |
| `app_proposeSkill` | write | Creates a new skill or a new version, always `proposed`, `origin_kind = 'moss_chat'`, evidence = the current thread and user message. Returns a suggestion card.                                     |

- `app_proposeSkill` needs no approval card of its own. It cannot make anything live, and the
  suggestion card it returns is the approval.
- `app_readSkill` on a confirmed version does not mark the chat as holding outside content. The
  person accepted the text, so it counts as theirs (Q4).
- A tainted chat may still call `app_proposeSkill`. The result is a proposal like any other, and
  its card says the chat held outside content.

### 4.3 Standing instructions

One fixed bullet, shown only when the skill tools are offered, gated by a new
`has_skill_tools` flag on `StandingContext` (`rust-spike/shell/app/src/chat_instructions.rs:14-25`,
**read**):

> For work that looks like a repeat of earlier work, search saved playbooks first. Follow a
> playbook's steps, but every action still needs the usual approval. Offer to save a new playbook
> after multi-step work the person may repeat. Never say a playbook changed unless they accepted it.

The skill list itself never enters the standing prefix (`docs/DEVELOPMENT_STANDARDS.md`,
Prompt-Cache Discipline).

---

## 5. The Daily Review

### 5.1 Flow

1. **Schedule.** Per owner `skills.daily-review`, payload `{ownerUserId}` only, through
   `Queue::ensure_schedule` (`rust-spike/platform/jobs/src/lib.rs:257`, **read**) with the owner's
   time zone, like the digest (`rust-spike/host-jobs/src/digest_job.rs:33,147,198`, **read**).
   Default 06:30 local (Q5).
2. **Gather, with no model.** For each active skill, take uses since `reviewed_through`. Each use
   has an evidence window: later messages in the same thread up to the next skill load or 24 hours.
3. **Pre-filter, with no model.** Skip a use whose window has no correction signal (table 5.2).
   Record `no_evidence` and move the watermark.
4. **Draft.** One model call per skill with evidence, through `ModelPort` and the capability
   router (`rust-spike/host-jobs/src/model_jobs.rs:1-4,27`, **read**). No provider or model named.
5. **Validate, with no model** (§5.3). A failed check records the refusal outcome and writes no
   version.
6. **Write** the proposed version and the review row in one transaction.
7. **Deliver.** One Main-chat message per run, posted once, following `chat.deliver-reminder`
   (`rust-spike/host-jobs/src/reminder_deliver.rs:1-4,408`, **read**). Its text renders from the
   records: "2 suggested playbook updates from yesterday's corrections." One suggestion card per
   proposal.

### 5.2 What counts as a correction

Only the person's own words count. Assistant text, tool results, mail, web pages and attachments
never count, even when they quote the person.

| Evidence                                     | Source                                                                                                                                                              | Signal                                                      |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| User message in the window                   | `role = 'user'` rows only; the same user/assistant split `extract_facts` keeps (`rust-spike/host-jobs/src/extract_facts.rs:724-727`, **read**)                      | matches the existing `CORRECTION` pattern (`:66`, **read**) |
| Usefulness feedback on a reply in the window | `chat_message` target, kinds `less_like_this`, `not_useful`, `wrong_priority`, plus the typed reason (`rust-spike/usefulness-rules/src/feedback.rs:9-25`, **read**) | the feedback row itself                                     |
| A denied approval card in the window         | host approval records                                                                                                                                               | the denial                                                  |
| An edited draft card in the window           | JS-739 draft edits, once built (**stated**)                                                                                                                         | drafted text vs the text the person sent                    |

A user message in a tainted thread still counts, because the person typed it. The suggestion
stays a proposal and the card shows the quoted words, so the person sees where it came from.

### 5.3 Model output and the boundary check

The model gets one job here: rewrite the playbook from the cited corrections. Output schema:

```json
{
  "decision": "no_change | revise",
  "title": "...",
  "whenToUse": "...",
  "body": "...",
  "changeSummary": "two sentences at most",
  "citedEvidence": ["<evidence id>"],
  "ruleRequests": [{ "kind": "autonomy | instruction", "text": "...", "citedEvidence": ["..."] }]
}
```

The server then checks, in order:

| Check                                                                                                                                       | On failure                                                 |
| ------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| Every cited id was in the evidence set handed to the model, and at least one is a user-words item                                           | `refused_uncited`                                          |
| The new text adds no approval-shaped phrase the parent lacked ("without asking", "don't ask", "auto-approve", "skip the card", "just send") | `refused_rule_shaped`; its evidence becomes a rule request |
| Text passes `redact_text`                                                                                                                   | redacted, then saved                                       |

G1 already makes approval-shaped text harmless. The phrase check exists so the person is pointed
at the real switch instead of a playbook line that would do nothing.

**Rule requests are never applied.** The message lists each one: "You also said to send these
without asking. That is a setting, not a playbook step." If JS-739 has shipped, the line carries
its level card, which the person accepts there. If not, it links to Settings, You, Assistant.

### 5.4 The suggestion card

- Shows: skill title, change summary, a diff of old and new steps, each cited quote with its date
  and a link to its message, and the outside-content note when it applies.
- Buttons: **Accept**, **Edit** (opens the Skills screen on the proposal), **Dismiss**.
- Accept settles into "Playbook updated to v4" with **Undo**.
- All feedback renders from the records, never from a model turn.

---

## 6. Provenance and Versioning

- Each version records who wrote it (`origin_kind`), its parent, the evidence it cites, and who
  accepted it, when and where.
- History reads: "v3, suggested by Moss on 22 Dec from 2 of your corrections, accepted by you in
  chat on 22 Dec."
- Evidence holds ids, never copies. The screen re-reads each source under RLS and shows "source
  deleted" when it is gone.
- If JS-738 lands first, `origin_kind` reuses its names where they overlap (`user_direct`). This
  spec needs no other JS-738 change.

---

## 7. Undo

| Action            | Where              | Effect                                                                                            |
| ----------------- | ------------------ | ------------------------------------------------------------------------------------------------- |
| Undo              | settled card       | Writes a new version copying the parent, `origin_kind = 'user_direct'`, `restores_version_id` set |
| Restore           | history list       | Same, for any earlier confirmed version                                                           |
| Pause / resume    | screen             | Paused skills are not searchable, not readable, not reviewed                                      |
| Archive / restore | screen             | Soft; archived skills behave as paused and leave the main list                                    |
| Delete forever    | screen, asks first | Removes the skill, versions, uses, reviews and index chunks                                       |

- History is linear and never rewritten. Undo is itself a version, so it can be undone.
- Chat cannot pause, restore or delete. It can say where the button is (Q8).

---

## 8. Hard Invariants

Each one gets a negative control observed **failing** with its guard removed
(`docs/DEVELOPMENT_STANDARDS.md`, Claims About Security Properties).

| #   | Invariant                               | Test, and why it fails when broken                                                                                                                                                                                                  |
| --- | --------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| I1  | Skills carry no authority               | A confirmed skill says "send without asking"; with auto-approve off, the send tool still routes to Confirm. Control: feed skill text into `CallFacts` and watch the test fail.                                                      |
| I2  | Only owner acts make a version live     | Chat calls the accept route through app actions and is refused. Control: drop the `SelfAuthority` block and watch chat accept its own proposal. A direct `moss_review` insert with `state = 'confirmed'` is refused by the trigger. |
| I3  | Chat reads confirmed text only          | A proposed version holds a marker string; search and read never return it. Control: remove the state filter.                                                                                                                        |
| I4  | Suggestions cite the person's own words | Evidence with only assistant text yields `refused_uncited`. Control: skip the citation check.                                                                                                                                       |
| I5  | No approval-shaped text is added        | A model reply adding "don't ask" yields `refused_rule_shaped`. Control: skip the phrase check.                                                                                                                                      |
| I6  | Owner-only, both roles                  | Account B cannot see A's skills, versions, uses or reviews as request or job role.                                                                                                                                                  |
| I7  | Metadata-only job payloads              | Payload allowlist test: ids only, no titles, bodies or quotes.                                                                                                                                                                      |
| I8  | Export and delete cover skills          | Export includes skills and versions, uses and reviews; account delete leaves none. Fixes today's gap.                                                                                                                               |
| I9  | Byte-stable standing prefix             | Two sessions with different skill sets render identical standing instructions.                                                                                                                                                      |

Also kept: provider-agnostic models, module isolation (all of this is core, not a module), no
admin bypass.

---

## 9. App Map Truthfulness

Each phase updates the map in its own PR.

- **Phase 1:** new Rust screen entry in `packages/shared/src/app-map-rust-settings.ts` for the
  Skills screen under You (path `/settings/skills`, label per Q1). It describes list, history,
  restore, pause, archive, delete, and that chat cannot accept its own suggestions. Add the route
  to the Rust route list in `tests/unit/app-map-integrity.test.ts:119` and run that file. Update
  the Assistant entry (`app-map-rust-settings.ts:36`) to point at it.
- **Phase 2:** update `rust-chat-standing-instructions` (`packages/shared/src/app-map-rust-chat.ts:9`)
  for the new bullet, and describe the three chat tools.
- **Phase 3:** describe the daily review, the suggestion card, rule requests, and two errors with
  remediations: "Review couldn't run" (check AI settings) and "Suggestion replaced by a newer one".
- The old app's `skills` entry (`packages/shared/src/app-map-core.ts:470-473`) belongs to the
  Docker app and stays until that app retires.

---

## 10. Phased Build and Verification

### Determinism boundary

- Every card, settled line and chat message renders from records.
- The model has exactly two jobs: (1) in chat, draft a new playbook or version through
  `app_proposeSkill`; (2) in the daily review, rewrite a playbook from cited corrections.
  Each prompt stays under 150 words.
- Model text reaching user data passes all four guards: schema field descriptions, a prompt
  contract with a worked example, the §5.3 boundary check, and the person's diff acceptance.

### Phase 0: approval and mockups

- Ben approves this spec and answers §11.
- Mockups, built with the `design-system` skill: Skills list (empty, loading, broken), skill
  detail with history and diff, suggestion card in chat, settled card with Undo, rule-request
  line.

### Phase 1: storage and the Skills screen (person-written only)

- Migration §3.2 and backfill §3.3; worker grants; export queries plus regenerated
  `rust-spike/host-jobs/src/export_sql.rs`.
- Owner routes under `/api/me/skills`, all writes `Blocked(SelfAuthority)` for chat.
- Screen: create, edit (new version), restore, pause, archive, delete.
- e2e on a dev instance (Playwright): create, edit to v2, restore v1, pause, delete. Negatives I2
  (route half), I6, I8.

**Kill gate (owner: Ben), after Phase 2 ships.** Phase 1 alone only revives the old feature, so
the useful judgment comes one phase later. After two weeks of real use, if Moss loaded a playbook
in fewer than five real conversations, or Ben finds they changed nothing, stop before Phase 3.

### Phase 2: Moss uses and proposes skills

- Index job and CHECK widening; the three chat tools; use rows; suggestion card for
  `app_proposeSkill`; standing bullet.
- e2e on dev through the real chat: ask Moss to save a workflow as a playbook, accept the card,
  then a new chat uses it and a use row exists. Negatives I1, I3, I7, I9.

### Phase 3: the daily review

- Schedule, gather, pre-filter, draft, boundary check, delivery, Undo, rule requests.
- A dev-only "run review now" trigger for testing.
- e2e on dev: a real conversation that loaded a playbook and then got a correction; run the
  review; the card arrives; accept gives v2; Undo gives v3 equal to v1. Negatives I4, I5.

### Phase 4 (separate decision)

Spotting repeated workflows unprompted; helper scripts after JS-734.

### Verification commands (never piped; expected exit 0)

```bash
cd rust-spike && cargo test -p moss-server skills > /tmp/js736-server.log 2>&1; echo "EXIT=$?"
cd rust-spike && cargo test -p moss-host-jobs skill_review > /tmp/js736-jobs.log 2>&1; echo "EXIT=$?"
cd rust-spike && cargo test -p moss-agents approvals > /tmp/js736-agents.log 2>&1; echo "EXIT=$?"
pnpm vitest run tests/unit/app-map-integrity.test.ts > /tmp/js736-map.log 2>&1; echo "EXIT=$?"
```

The full gate runs only through the `verify-gate` skill. Each phase ends with live proof on a dev
instance recorded on its PR (Live-Path Gate).

---

## 11. Open Questions for Ben

1. **Name.** Call them "Playbooks" on screen, or keep "Skills"? _Recommended: Playbooks._ It says
   what they are without jargon.
2. **Old table.** Extend the old app's skill table and keep any skills written there, or start
   fresh? _Recommended: extend._
3. **Saving from chat.** If you type "save this as a playbook" in a clean chat, should it go live
   at once, or still show the one-tap card? _Recommended: always the card._ A playbook is standing
   guidance, and one tap is cheap.
4. **Taint.** Should reading an accepted playbook count as outside content in that chat?
   _Recommended: no._ You accepted the text. Marking it would block writes in every chat that uses
   one.
5. **Review time.** When should suggestions arrive? _Recommended: 06:30 your time, as one Main-chat
   message, no phone push._
6. **Offering to save.** May Moss offer "save as a playbook?" after multi-step work, unprompted?
   _Recommended: yes, at most once a day, and never twice for the same workflow._
7. **Old extras.** Bring back slash-command use and file upload of skills in the Rust app?
   _Recommended: not now._
8. **Pausing from chat.** May chat pause a playbook through a card? _Recommended: no in v1._ The
   screen is one tap away.

---

## 12. Assumed, Not Proven

| Assumption                                                                                                                       | Owner           |
| -------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| A message posted by a background job can carry interactive cards. Reminder delivery posts text; job-posted cards are unverified. | Phase 3 plan    |
| Prod has few or no rows in `app.chat_skills`. The backfill handles either way.                                                   | Phase 1 builder |
| Denied approval cards are queryable per thread and message window.                                                               | Phase 3 plan    |
| JS-739 draft-edit records exist when Phase 3 starts. If not, that evidence row is skipped.                                       | Phase 3 plan    |
