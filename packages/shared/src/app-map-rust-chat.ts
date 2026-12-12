import type { CoreAppRemediationDeclaration } from "./app-map-core.js";

// Approval failures are card states and HTTP statuses, not emitted error codes.
// CORE_APP_FEATURES describes them; keep only their retry action here.
export const RUST_CHAT_REMEDIATIONS: readonly CoreAppRemediationDeclaration[] = [
  {
    id: "rust-chat-ask-again",
    runtime: "rust",
    path: "/",
    scope: "user",
    description: "Ask Moss again and review the new approval card before approving."
  },
  {
    id: "rust-chat-history-unavailable",
    runtime: "rust",
    path: "/",
    scope: "user",
    description:
      "Chat history is unavailable means the saved conversation could not be read or written. Wait a moment and send the message again; if a reply never showed, ask again."
  },
  {
    id: "rust-chat-conversations-retry",
    runtime: "rust",
    path: "/",
    scope: "user",
    description:
      "Could not load conversations: choose Retry in the Conversations list. Switching or starting a side chat is refused while a reply is running, so wait for the reply first."
  }
];
