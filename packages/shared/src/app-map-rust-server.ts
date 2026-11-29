import type { CoreAppErrorDeclaration, CoreAppRemediationDeclaration } from "./app-map-core.js";

export const RUST_SERVER_ERRORS: readonly CoreAppErrorDeclaration[] = [
  {
    code: "sign_in_body_timeout",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-sign-in-retry",
    description: "Rust Moss stopped waiting for an incomplete sign-in request after three seconds."
  },
  {
    code: "sign_in_body_too_large",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-sign-in-retry",
    description: "Rust Moss refused a sign-in body larger than sixteen kilobytes."
  },
  {
    code: "host_refused",
    runtime: "rust",
    class: "permission",
    remediationRef: "rust-trusted-address",
    description: "Rust Moss refused an address not listed as a trusted HTTPS authority."
  },
  {
    code: "origin_or_sharing_refused",
    runtime: "rust",
    class: "permission",
    remediationRef: "rust-trusted-address",
    description: "Rust Moss refused a cross-origin request or remote access while sharing is off."
  },
  {
    code: "sign_in_rate_limited",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-sign-in-wait",
    description: "Rust Moss reached its sign-in attempt or concurrent password-check limit."
  },
  {
    code: "app_update_generation_mismatch",
    runtime: "rust",
    class: "permission",
    remediationRef: "rust-update-generation",
    description:
      "This server has not been staged and checked for the selected Moss program version."
  },
  {
    code: "app_update_in_progress",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-update-wait",
    description:
      "Moss is updating this server. Writes and consumer starts are refused until activation is recorded."
  }
];

export const RUST_SERVER_REMEDIATIONS: readonly CoreAppRemediationDeclaration[] = [
  {
    id: "rust-update-generation",
    description:
      "Keep this server's data. Ask the owner to update every server using this copy of Moss before starting it again.",
    scope: "user"
  },
  {
    id: "rust-update-wait",
    description:
      "Wait for this server's update to finish. If it stops, keep both copies and ask the server owner to inspect the update journal before starting it again.",
    scope: "user"
  }
];
