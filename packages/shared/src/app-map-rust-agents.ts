import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_AGENTS_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-agents",
    runtime: "rust",
    label: "Rust Moss - Agents",
    description:
      "Agents connects Moss to herdr's local service through a single instance link. Currently backend API routes and background jobs; the Agents screen UI at /agents arrives in stage 1 P6. Any signed-in account can read link state, the linked account's display name and herdr health at GET /api/agents/link. Only an administrator can start linking via POST /api/agents/link while unlinked; the first link binds herdr to that account, posts a link notice in that account's Main chat, and records a fixed entry in the server log, while any later link attempt is refused with 409. Unlinking is recovery-only via moss-server agents unlink on the server. Only the linked account can read live spaces, machines, tasks and artifacts at GET /api/agents/overview (falling back to stored spaces when herdr is unreachable), toggle per-space fact learning at PUT /api/agents/spaces/{id}, read stored agent thread messages at GET /api/agents/threads/{id}/messages, and inspect history import progress at GET /api/agents/import; other accounts are refused with 403. The linked admin can start, pause and resume history import at POST /api/agents/import, POST /api/agents/import/pause and POST /api/agents/import/resume, recording fixed server log entries, keeping live chats via agents.keep-chat (throttled to at most once every two seconds per chat), reading each local space's .moss/coordinator-export.jsonl export file, and optionally importing notes into the owner's private vault under Agents/<space>/ without overwriting existing files. Agent chats, import runs and imported note records live under owner-only row-level security and agent threads cannot be shared.",
    path: "/agents",
    scope: "user"
  }
];
