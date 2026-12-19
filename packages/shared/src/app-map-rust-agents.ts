import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_AGENTS_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-agents",
    runtime: "rust",
    label: "Rust Moss - Agents",
    description:
      "Agents connects Moss to herdr's local service through a single instance link. Currently backend API routes only; the Agents screen UI at /agents arrives in stage 1 P6. Any signed-in account can read link state, the linked account's display name and herdr health at GET /api/agents/link. Only an administrator can start linking via POST /api/agents/link while unlinked; the first link binds herdr to that account, posts a link notice in that account's Main chat, and records a fixed entry in the server log, while any later link attempt is refused with 409. Unlinking is recovery-only via moss-server agents unlink on the server. Only the linked account can read live spaces, machines, tasks and artifacts at GET /api/agents/overview (falling back to stored spaces when herdr is unreachable) and toggle per-space fact learning at PUT /api/agents/spaces/{id}; other accounts are refused with 403. Agent chats live on the agent surface under owner-only row-level security and cannot be shared.",
    path: "/agents",
    scope: "user"
  }
];
