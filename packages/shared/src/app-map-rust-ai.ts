import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_AI_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-ai-settings",
    runtime: "rust",
    label: "Rust Moss - AI settings",
    description:
      "Settings / AI has an AI agents list: the subscription agents and their install or sign-in state, followed by goose, Muse Code and Gemini CLI when the server already has them. Those three show Not signed in and Not tested, with no buttons; signing in to them is not offered yet. Sign in opens a dialog with an approved sign-in page and progress; Cancel stops it. Claude asks for a pasted code. Codex shows a one-time code to enter on the sign-in page and finishes by itself once approved. A connected Codex row offers Sign in again. An administrator can add their own compatible endpoint and key, refresh models, select a model, save it and send a real chat test. An administrator’s compatible API-key chat installs its pinned agent program when it is missing. Members see administrator guidance and no refresh control. Missing credentials, unavailable programs and failed checks show guidance and Try again. Discovered models are enabled when their owner chooses them. With no model, the chat drawer links here. On Linux, agents cannot open local sockets, so they cannot reach Docker, keyrings, the service manager or another account's agent that way; programs listening on network ports stay reachable. An agent tool that needs its own local socket fails. A server that cannot enforce this still runs agents and shows a warning at the top of Settings / AI that one person's agent may be able to reach another person's sign-in. Outside initial setup, an Auto-approve actions section lets an administrator switch the instance master on (with confirmation, also enabling auto-approve for their admin account) or off and allow or remove members. Each allowed person switches their own chat auto-approve on or off in Settings / Assistant under You. When active, chat writes run without asking even after outside content enters the conversation, while destructive actions and outside sends still ask. Only deletes and sends can stop asking, for a person who has turned off Ask before deleting or Ask before sending.",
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
      "Administrators save an owned model as this account's default, enabling it and updating the account's runner configuration. Members' personal choices still require the administrator switch and an allowed model. Use the default clears the saved choice. Module AI requests and chat use the configured model. Provider credentials are stored sealed and omitted from settings responses; the server sends an owning account’s credential only to its own runner. Members can chat through a shared compatible or Claude provider using a model-scoped local relay; the provider secret stays in the server. Each relayed request rechecks the member’s row access. Subscription rows with no usable sealed token, including old sealed CLI markers, show Sign in again; a member is told to ask the owner to reconnect. Shared Codex sign-in is copied into each member’s agent home and is readable by that member; verified newer refreshes of the same signed-in account, including the owner’s own agent copy, are promoted back to a server-owned source outside all agent homes before another launch. Only an owning request can initialize that source from an existing signature-verified login. An administrator connects or replaces the shared Codex sign-in from Settings / AI with a device sign-in. Moss first checks the current shared login with the vendor; a login that still works is kept and nothing is replaced. A new sign-in is checked before it replaces the shared one, whatever account it is for, and a failed or cancelled sign-in leaves the previous one working. Codex models come from the vendor list at sign-in, and Refresh models does not re-read them. Unavailable choices fall back to the default; a failed runner setup refuses the turn, and a persisted failed reply never passes the chat check. Adding providers and connecting agents require administrator access.",
    path: "/settings/ai",
    scope: "user"
  }
];
