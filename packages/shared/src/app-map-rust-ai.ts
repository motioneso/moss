import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_AI_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-ai-settings",
    runtime: "rust",
    label: "Rust Moss - AI settings",
    description:
      "Settings / AI lets an administrator add their own compatible API endpoint and key. Add and check reads that endpoint's model list before saving. Discovered models start disabled; choose a chat-capable model and Save as chat model to enable it and save this account's choice when personal choices are allowed; Use the default clears that choice. Reload models reads the saved list. The screen lists provider metadata available to this account, including administrator connections. If this install cannot store credentials yet, the form says so. Subscription sign-in and API-key chat are not available here yet.",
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
      "Choose an available chat model and save it. Saving a disabled model requires its administrator owner and enables it for chat. Personal choices require the administrator switch and a model allowed for personal choice. The choice applies to chat; other module capabilities keep their existing routes. Unavailable choices fall back to the default. The CLI runner follows the choice on the next turn. API endpoints do not yet serve drawer chat. Adding providers requires administrator access. If a model is unavailable, reload the list and choose again; if settings cannot be read, Retry.",
    path: "/settings/ai",
    scope: "user"
  }
];
