import type { CoreAppErrorDeclaration, CoreAppRemediationDeclaration } from "./app-map-core.js";

export const RUST_SERVER_ERRORS: readonly CoreAppErrorDeclaration[] = [
  {
    code: "app_update_failed_rolled_back",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-update-rolled-back",
    description:
      "The update failed before activation, for example when the new version could not build its modules or did not pass its trial start on a copy of your data within 60 seconds. The previous version is running on its original data."
  },
  {
    code: "app_update_recovery_needed",
    runtime: "rust",
    class: "transient",
    remediationRef: "rust-update-recovery",
    description:
      "Moss could not safely finish update recovery. Keep both clusters for the owner to decide."
  },
  {
    code: "app_update_verify_failed",
    runtime: "rust",
    class: "validation",
    remediationRef: "rust-update-verify",
    description: "Moss refused an update before changing the active program or data."
  },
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
    code: "registration_disabled",
    runtime: "rust",
    class: "permission",
    remediationRef: "rust-sign-up-closed",
    description:
      "Rust Moss refused a sign-up because an administrator has not allowed new sign-ups."
  },
  {
    code: "account_pending_approval",
    runtime: "rust",
    class: "permission",
    remediationRef: "rust-sign-up-waiting",
    description: "Rust Moss refused a request from an account that is still waiting for approval."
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
  },
  {
    code: "app_import_rolled_back",
    runtime: "rust",
    class: "prerequisite",
    remediationRef: "rust-import-rolled-back",
    description:
      "This copy of Moss was rolled back to the old app after an import, so it refuses to start again. Use the old app, or import again into a new folder."
  }
];

export const RUST_SERVER_REMEDIATIONS: readonly CoreAppRemediationDeclaration[] = [
  {
    id: "rust-sign-up-closed",
    runtime: "rust",
    description:
      "Ask an administrator to turn on New sign-ups in People, then create the account again.",
    path: "/sign-up",
    scope: "user"
  },
  {
    id: "rust-sign-up-waiting",
    runtime: "rust",
    description: "Wait for an administrator to approve the account in People, then sign in again.",
    path: "/sign-in",
    scope: "user"
  },
  {
    id: "rust-update-rolled-back",
    runtime: "rust",
    description:
      "Your previous version is running. Before the switch, Moss builds the new version's modules and starts it once on a copy of your data, and keeps the old one if either fails. Building takes longer after some updates. Check the update source and available disk space before trying again.",
    scope: "system"
  },
  {
    id: "rust-update-recovery",
    runtime: "rust",
    description:
      "Keep the update journal, both program versions and both clusters. Ask the server owner to choose recovery; do not restore an older copy over newer changes. The desktop app offers Restore last backup, which makes a new server beside the existing ones and never overwrites them.",
    scope: "system"
  },
  {
    id: "rust-update-verify",
    runtime: "rust",
    description:
      "Keep using your current version. Ask the owner to check the trusted update feed and try a compatible verified build.",
    scope: "system"
  },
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
  },
  {
    id: "rust-import-rolled-back",
    description:
      "Keep using the old app. This copy was rolled back and will not start again. To move to Moss later, export from the old app and import into a new folder.",
    scope: "user"
  }
];
