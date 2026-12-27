-- Moss harness stage 1 P7 (memory):
-- 1. Widen memory_chunks and memory_file_index source_kind CHECKs to admit
--    'agent_chat', keyed per message (<thread id>/<message id>) so automatic
--    main-chat recall (source_kind = 'chat') never mixes in agent chatter.
-- 2. Tag app.memory_facts with agent_space_id so every fact learned from an
--    agent chat records its space from stage 1 onward without backfill.
-- 3. app.memory_episodes.source_kind is unchanged: agent-chat episodes keep
--    'chat' and their thread's surface ('agent') tells them apart.

ALTER TABLE app.memory_chunks DROP CONSTRAINT IF EXISTS memory_chunks_source_kind_check;
ALTER TABLE app.memory_chunks
  ADD CONSTRAINT memory_chunks_source_kind_check
  CHECK (source_kind IN ('vault', 'connector', 'chat', 'notes', 'screen', 'agent_chat'));

ALTER TABLE app.memory_file_index DROP CONSTRAINT IF EXISTS memory_file_index_source_kind_check;
ALTER TABLE app.memory_file_index
  ADD CONSTRAINT memory_file_index_source_kind_check
  CHECK (source_kind IN ('vault', 'connector', 'chat', 'notes', 'agent_chat'));

ALTER TABLE app.memory_facts
  ADD COLUMN IF NOT EXISTS agent_space_id text;
