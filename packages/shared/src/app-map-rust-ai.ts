import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_AI_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-ai-settings",
    runtime: "rust",
    label: "Rust Moss - AI settings",
    description:
      "Settings / AI lists available subscription agents and their install or sign-in state. Sign in opens a dialog with an approved sign-in page, code field and progress; Cancel stops it. An administrator can add their own compatible endpoint and key, refresh models, select a model, save it and send a real chat test. An administrator’s compatible API-key chat installs its pinned agent program when it is missing. Members see administrator guidance and no refresh control. Missing credentials, unavailable programs and failed checks show guidance and Retry. Discovered models are enabled when their owner chooses them. With no model, the chat drawer links here.",
    path: "/settings/ai",
    scope: "user"
  }
];

export const RUST_AI_SETTINGS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-ai-model-choice",
    runtime: "rust",
    label: "AI model choice",
    description:
      "Administrators save an owned model as this account's default, enabling it and updating the account's runner configuration. Members' personal choices still require the administrator switch and an allowed model. Use the default clears the saved choice. Module AI requests and chat use the configured model. Provider credentials are stored sealed and omitted from settings responses; the server sends an owning account’s credential only to its own runner. Members can chat through a shared compatible or Claude provider using a model-scoped local relay; the provider secret stays in the server. Each relayed request rechecks the member’s row access. Subscription rows with no usable sealed token, including old sealed CLI markers, show Sign in again; a member is told to ask the owner to reconnect. Shared Codex sign-in is copied into each member’s agent home and is readable by that member; verified newer refreshes of the same signed-in account, including the owner’s own agent copy, are promoted back to a server-owned source outside all agent homes before another launch. Only an owning request can initialize that source from an existing signature-verified login. Codex connect, replace and account switching are unavailable in this version; if its existing login fails, choose another connected model or ask an administrator. Unavailable choices fall back to the default; a failed runner setup refuses the turn, and a persisted failed reply never passes the chat check. Adding providers and connecting agents require administrator access.",
    path: "/settings/ai",
    scope: "user"
  }
];
