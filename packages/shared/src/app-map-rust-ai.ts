import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_AI_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-ai-settings",
    runtime: "rust",
    label: "Rust Moss - AI settings",
    description:
      "Settings / AI lets an administrator add their own compatible API endpoint and key. Add and check reads that endpoint's model list before saving. Choose a model and Save model to pin it for this account; Use the default clears that choice. Reload models reads the saved list. Each account sees only its own providers in this screen. Subscription sign-in and API-key chat are not available here yet.",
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
      "Choose one of this account's saved active chat models and save it. The capability router uses this account's pin and the CLI runner follows it on the next turn. API endpoints do not yet serve drawer chat. Adding providers requires administrator access. If a model is unavailable, reload the list and choose again; if settings cannot be read, Retry.",
    path: "/settings/ai",
    scope: "user"
  }
];
