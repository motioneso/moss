import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_AGENTS_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-agents",
    runtime: "rust",
    label: "Rust Moss - Agents",
    description:
      "Agents connects Moss to herdr's local service through a single instance link and opens from the Agents sidebar item at /agents. Shows the linked account name, the Spaces list (name, folder, coordinator status, open task count, per-space Learn facts switch via PUT /api/agents/spaces/{id}), and the chat drawer integration (Moss main chat, side chats, spaces with coordinator and open task rows, board link, steady status dots, coordinator composer for the linked account, read-only Look only task chats, Unmarked senders badge, and JS-723 setup-text hiding). Stage 1 P7 adds agent memory: per-message embedding under source_kind 'agent_chat' via agents.embed-message, the owner-scoped app_searchAgentChats tool for main Moss (marking the conversation as holding outside content, with optional space filtering and deep links that open the matching agent chat in the drawer), per-space fact extraction gated by learn_facts (storing forced inferred candidates as pending for review without auto-promoting agent text to active memory, with the agent_space_id column ready on memory_facts), daily chat archive per-space task summary sections that leave raw agent threads out of regular chat sections, and agent side tables in account data export. Any signed-in account can read link state, linked account name, admin status and herdr health at GET /api/agents/link. Only the linked account can read GET /api/agents/overview (falling back to stored spaces when unreachable), GET /api/agents/chats/{key}, POST /api/agents/chats/{key}/send (coordinator keys only, refusing task chats and other accounts with 403), and GET /api/agents/threads/{id}/messages; other accounts receive 403. Agent chats, import runs and imported note records live under owner-only row-level security and agent threads cannot be shared.",
    path: "/agents",
    scope: "user"
  },
  {
    id: "rust-agents-space",
    runtime: "rust",
    label: "Rust Moss - Agent space",
    description:
      "Opens a single linked agent space at /agents/space/{space} with Tasks, Chats, and Artifacts tabs. The Tasks tab groups live tasks by status (Needs you, Ready including Merging with its label, Working, Up next, Done) using steady status-dot tokens. The linked account can create a new To do task via the New task dialog and POST /api/agents/spaces/{id}/tasks (title up to 300 characters, optional brief up to 4,000 characters, validated against the live overview, starting no agent, with optional Ask to start sending a fixed coordinator sentence), inspect any live task's brief, hold state, summary, progress, and notes in the Task detail dialog via GET /api/agents/tasks/{task_ref} (declared as an outside-content read in the route catalog), and either Accept via POST /api/agents/tasks/{task_ref}/accept or Send back with an optional comment up to 4,000 characters via POST /api/agents/tasks/{task_ref}/send-back on Ready tasks only (validated against the live overview, refusing non-Ready tasks with 409, targets outside the live overview with 404, and other accounts with 403, answering Uncertain backend timeouts with 504 without repeating writes, recording fixed server log entries without private text, and blocking app_callAction under SelfAuthority). The linked account also gets Controls in the Task detail dialog, depending on the task's state: Hold or Release (not on done tasks), Move to top or Move to bottom (To do tasks only), Edit brief (up to 4,000 characters), Add note (up to 1,000 characters), Comment (Ready tasks only), Resume (once the task's agent has ended, and not while on hold), Close task (asks first; nothing is deleted) and Stop (working tasks whose agent is running). When there are more than three, the three most common show as buttons and the rest, always including Close task and the move controls, sit under a More button. Longer text is refused and stays in the box. These use POST /api/agents/tasks/{task_ref}/change and POST /api/agents/chats/{key}/stop; the agent chat also shows Stop while the agent is working. An Autopilot switch beside the space name uses PUT /api/agents/spaces/{id}/autopilot; a space on another machine is refused with a message to change it in the Herdr window there. All three routes are linked account only (403 for others), checked against the live overview, never repeated after a 504, and blocked for app_callAction under SelfAuthority. There is no delete. The Chats tab lists the space's coordinator and task chats; the Artifacts tab lists space artifacts from Overview.artifacts, each title opening the artifact viewer. Cards in Ready, Merging and Done have a Proof button for the linked account that reads GET /api/agents/tasks/{task_ref}/evidence (an outside-content read) and opens the proof in the viewer, or says the task has no proof.",
    path: "/agents/space/{space}",
    scope: "user"
  },
  {
    id: "rust-agents-artifact",
    runtime: "rust",
    label: "Rust Moss - Artifact and proof viewer",
    description:
      "Opens one agent artifact or task proof at /agents/space/{space}/artifacts/{id}, from the Proof button on a task card or a title in the space's Artifacts tab, with an Open in new window link. Moss draws the recipe itself from GET /api/agents/artifacts/{id}/versions/{v} (an outside-content read): headings, text, lists, tables, charts, stats, pictures, before and after pairs, code, callouts, columns, tabs, details, dividers, choices, forms and buttons; a part it does not know says Can't show this part, and an older artifact with no recipe says Open this one in the Herdr window. Recipe text is never run as HTML and links open only for http and https. Pictures load through Moss's own route and only PNG, JPEG, GIF and WebP are shown. A choice, form or button sends one reply to the agent that keeps the artifact via POST /api/agents/artifacts/{id}/versions/{v}/reply (blocked for app_callAction) and runs nothing in Moss; if Herdr does not reply, the screen says the result is unknown and does not send again. When opened from a task's Proof button, the task sits beside the proof with Accept and Send back while it is Ready, and a button for its chat. Only the linked account can open it; other accounts receive 403.",
    path: "/agents/space/{space}/artifacts/{id}",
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
