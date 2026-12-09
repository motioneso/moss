import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_AI_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-ai-settings",
    runtime: "rust",
    label: "Rust Moss - AI settings",
    description:
      "Settings / AI lists available subscription agents and their install or sign-in state. Sign in opens a dialog with an approved sign-in page, code field and progress; Cancel stops it. An administrator can add their own compatible endpoint and key, refresh models, select a model, save it and send a real chat test. Compatible API-key chat installs its pinned agent program when it is missing. Missing credentials, unavailable programs and failed checks show guidance and Retry. Discovered models are enabled when their owner chooses them. With no model, the chat drawer links here.",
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
      "Administrators save an owned model as this account's default, enabling it and updating the account's runner configuration. Members' personal choices still require the administrator switch and an allowed model. Use the default clears the saved choice. Module AI requests and chat use the configured model. Provider credentials are stored sealed and omitted from settings responses; the server opens them under the requesting account before configuring the runner. Unavailable choices fall back to the default; a failed runner setup refuses the turn. Adding providers and connecting agents require administrator access.",
    path: "/settings/ai",
    scope: "user"
  }
];
