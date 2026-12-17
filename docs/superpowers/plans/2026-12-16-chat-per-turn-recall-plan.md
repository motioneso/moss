# F122: Moss chat step 3, memory recall on every message - plan

Tracking: Herdr task JS-690. Spec: `docs/superpowers/specs/2026-12-16-moss-chat-like-claude-code-design.md`
(1.3, 2 "Remember", 3.5, 3.6 option 5). Ben approved answer 2a (recall on every message) on 2026-12-16.

## Today

- `Pg::memory_seed` (`shell/app/src/chat_saved.rs`) runs only inside `replay`, so once per agent session.
- It embeds the fixed words "past conversations", not the question.
- `recall_candidates` (`chat-store`) is already owner-filtered in SQL (`c.owner_user_id = current actor`) and RLS applies.

## Design

1. **New store call `recall_for_turn(thread, question) -> Recall`** on `ChatStore`
   (default: empty). `Recall` holds the block text and a count of items found.
   - Honours `memory_settings` (recall off: empty; facts off: no facts).
   - Embeds the question text itself (`embed_query`), searches `recall_candidates`, ranks with
     `rank_candidates`, adds active facts, and builds the block with the existing
     `chat_replay::memory_seed`, which keeps the ~1,500 token cap.
   - Facts stay as today (all active facts), inside the same cap, so the cap alone bounds the block.
   - A failed embedding or search leaves out the passages only, as today.
2. **Call it on every message** in `runner_start.rs`, after the question is neutralised and before the
   question is saved, and prepend the block to the message text. The fresh-session replay no longer
   adds its own memory block (it would duplicate).
3. **Session budget.** The block's estimated tokens are added to the session counters, so the existing
   64,000-token roll-over still holds. The replay-fit check keeps counting a zero-size seed.
4. **Privacy and safety.**
   - Owner filter stays in the SQL; a test inserts another user's chunk and fact and asserts neither
     comes back, then is observed failing with the owner filter removed.
   - Every passage and fact goes through `safety_core::redact::redact_text` before it enters the block.
   - Passages from conversations marked as holding outside content (`chat_conversation_provenance.tainted_at`)
     are left out, so outside content does not re-enter through recall.
   - Recall marks the conversation only for a passage from a chat of unknown history (coordinator ruling). The old per-session
     seed is replaced by per-message recall. Chats with no provenance row are recalled too, and a passage from one marks the chat (RecalledMemory). Known-clean chats never mark; known-marked chats stay excluded.
   - Passages and facts that look like credentials are dropped in SQL, because the redactor misses bare tokens.
5. **Live step.** New `LiveTurn::push_done` adds a finished step "Recalled N memories" (singular for 1)
   when `count > 0`, shown as in mockup 1; nothing when empty. It is saved with the turn's steps.
6. **Docs.** App map entry for the chat memory behaviour (`packages/shared/src/app-map-core.ts` and the
   Rust equivalent if present), release note (Changed): "Moss now looks through your saved notes and past
   chats for every message you send, not only when a chat starts."

## Tests

- Fact saved earlier is recalled for a later message in the same chat (store-level, scratch database).
- Block never exceeds the cap with many/large facts and passages.
- Another user's passages and facts never returned (negative control: owner filter removed, test fails).
- A secret-looking value in a passage is redacted; a passage from a marked conversation is excluded.
- No recall found: no step emitted. Recall found: one finished step.
- Recall off in settings: empty block, no step.

## Proof

Throwaway Moss instance (port from devports), real chat, screenshot of the "Recalled" step on a later
message. Output under the work folder, deleted at the end.

## Out of scope

Background jobs, diagnostics, changing the embedding model, Backups settings code (JS-689).
