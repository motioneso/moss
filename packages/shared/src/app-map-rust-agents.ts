import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_AGENTS_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-agents",
    runtime: "rust",
    label: "Rust Moss - Agents",
    description:
      "Agents connects Moss to herdr's local service through a single instance link and opens from the Agents sidebar item at /agents. Shows the linked account name, the Spaces list (name, folder, coordinator status, open task count, per-space Learn facts switch via PUT /api/agents/spaces/{id}), and the chat drawer integration (Moss main chat, side chats, spaces with coordinator and open task rows, board link, steady status dots, coordinator composer for the linked account, read-only Look only task chats, Unmarked senders badge, JS-723 setup-text hiding, and cards for requests agents are waiting on). Stage 1 P7 adds agent memory: per-message embedding under source_kind 'agent_chat' via agents.embed-message, the owner-scoped app_searchAgentChats tool for main Moss (marking the conversation as holding outside content, with optional space filtering and deep links that open the matching agent chat in the drawer), per-space fact extraction gated by learn_facts (storing forced inferred candidates as pending for review without auto-promoting agent text to active memory, with the agent_space_id column ready on memory_facts), daily chat archive per-space task summary sections that leave raw agent threads out of regular chat sections, and agent side tables in account data export. Any signed-in account can read link state, linked account name, admin status and herdr health at GET /api/agents/link. Only the linked account can read GET /api/agents/overview (falling back to stored spaces when unreachable), GET /api/agents/chats/{key}, POST /api/agents/chats/{key}/send (coordinator keys only, refusing task chats and other accounts with 403), and GET /api/agents/threads/{id}/messages; other accounts receive 403. Agent chats, import runs and imported note records live under owner-only row-level security and agent threads cannot be shared.",
    path: "/agents",
    scope: "user"
  },
  {
    id: "rust-agents-space",
    runtime: "rust",
    label: "Rust Moss - Agent space",
    description:
      'Opens a single linked agent space at /agents/space/{space} with Tasks, Chats, and Artifacts tabs. The Tasks tab groups live tasks by status (Needs you, Ready including Merging with its label, Working, Up next, Done) using steady status-dot tokens. The linked account can create a new To do task via the New task dialog and POST /api/agents/spaces/{id}/tasks (title up to 300 characters, optional brief up to 4,000 characters, validated against the live overview, starting no agent, with optional Ask to start sending a fixed coordinator sentence), inspect any live task\'s brief, hold state, summary, progress, and notes in the Task detail dialog via GET /api/agents/tasks/{task_ref} (declared as an outside-content read in the route catalog), and either Accept via POST /api/agents/tasks/{task_ref}/accept or Send back with an optional comment up to 4,000 characters via POST /api/agents/tasks/{task_ref}/send-back on Ready tasks only (validated against the live overview, refusing non-Ready tasks with 409, targets outside the live overview with 404, and other accounts with 403, answering Uncertain backend timeouts with 504 without repeating writes, recording fixed server log entries without private text, and blocking app_callAction under SelfAuthority). A task card whose agent has an open request shows Answer, which opens the coordinator chat; an agent waiting with no request shows "Waiting in its terminal. Answer it in the Herdr window." The coordinator chat shows one card per open request in the space, with who asks, the space and the request as written: Approve and Reject for a permission, Approve and Keep planning (which needs a note) for a plan, and offered choices or a typed answer for every question before Send answer. Secret requests and choices that need extra input say to use the Herdr window, and a cut-short request has no Approve. Approve and Send answer stay off until the request has been on screen from its start in the window in use, with nothing such as the Conversations list over it. While that window is in use and the start is off screen, the card says "Scroll up and read this from the start first." All answer buttons also turn off for a moment when the chat or a card changes. Open permission and plan cards close after a restart or a connection lost for more than about 15 seconds, and with more than 40 busy agents some requests stay at the terminal. The list is read by GET /api/agents/asks (an outside-content read, linked account only) and answered by POST /api/agents/asks/{id}/answer (linked account only, blocked from app_callAction under SelfAuthority; text is limited to 4,000 characters, a late answer says "Already answered." with 409, and a lost reply is 504 and is never repeated). The Chats tab lists the space\'s coordinator and task chats; the Artifacts tab lists space artifacts from Overview.artifacts.',
    path: "/agents/space/{space}",
    scope: "user"
  },
  {
    id: "rust-agents-move",
    runtime: "rust",
    label: "Rust Moss - Move from herdr",
    description:
      "Admin-only card on /agents (never shown to non-admins) showing the linked account name, the Link herdr button via POST /api/agents/link while unlinked (first link wins, posts a link notice in Main chat, later attempts get 409; unlinking is recovery-only via moss-server agents unlink), found spaces/tasks/chats counts, per-space .moss/coordinator-export.jsonl previews via GET /api/agents/import/exports, the Also import notes tick box (importing into Agents/<space>/ without overwriting existing files), and Start/Pause/Resume history import controls via POST /api/agents/import, /pause, /resume and GET /api/agents/import.",
    path: "/agents",
    scope: "admin"
  }
];
