import { heartbeatSourceReadInputSchema } from "@moss/shared";

import { authorizeCommitmentsHeartbeatRead, commitmentsHeartbeatOpenExecute } from "./heartbeat.js";
import { commitmentPresentation, commitmentRoutePresentation } from "./approval-presentation.js";
import { fileURLToPath } from "node:url";
import type { MossModuleManifest } from "@moss/module-sdk";
import {
  commitmentListExecute,
  commitmentThreadJudgementsExecute,
  commitmentGetExecute,
  commitmentAcceptExecute,
  commitmentRejectExecute,
  commitmentSnoozeExecute
} from "./tools.js";

export const COMMITMENTS_MODULE_ID = "jarvis.commitments";
export const COMMITMENT_EXTRACTION_QUEUE = "commitment-extraction";
/** One job per (owner, email thread): the second pass of email as chief of staff. */
export const COMMITMENT_EMAIL_JUDGEMENT_QUEUE = "commitment-email-judgement";

export const commitmentsModuleSqlMigrationDirectory = fileURLToPath(
  new URL("../sql", import.meta.url)
);

export const commitmentsModuleManifest: MossModuleManifest = {
  id: COMMITMENTS_MODULE_ID,
  name: "Commitments",
  publisher: "Moss",
  version: "1.0.0",
  // #996/#860: Commitments (and People/Goals) moved from user-toggleable to required —
  // spec 2026-07-12-module-management-admin-ux.md decided core productivity modules
  // should never be turned off; only Wellness/Sports/News stay user-toggleable.
  lifecycle: "required",
  availability: { defaultEnabled: true, required: true },
  compatibility: { jarv1s: ">=0.0.0" },
  database: {
    migrations: ["0125_commitment_candidates.sql", "0220_commitment_email_items.sql"],
    ownedTables: [
      "app.commitment_candidates",
      "app.commitment_candidate_sources",
      "app.commitment_candidate_events",
      "app.commitment_extraction_state",
      "app.commitment_email_thread_judgements"
    ]
  },
  routes: [
    {
      method: "GET",
      path: "/api/commitments/candidates",
      chat: { access: "read" },
      permissionId: "commitments.view"
    },
    {
      method: "GET",
      path: "/api/commitments/candidates/:id",
      chat: { access: "read", coveredBy: "commitments.get" },
      permissionId: "commitments.view"
    },
    {
      method: "PATCH",
      path: "/api/commitments/candidates/:id/status",
      chat: {
        access: "write",
        title: "Update commitment status",
        presentation: commitmentRoutePresentation("status")
      },
      permissionId: "commitments.update"
    },
    {
      method: "POST",
      path: "/api/commitments/candidates/:id/resolve",
      chat: { access: "write", title: "Resolve commitment" },
      permissionId: "commitments.update"
    },
    {
      method: "POST",
      path: "/api/commitments/candidates/:id/suppress",
      chat: {
        access: "write",
        title: "Suppress commitment",
        presentation: commitmentRoutePresentation("suppress")
      },
      permissionId: "commitments.update"
    },
    {
      method: "POST",
      path: "/api/commitments/extract",
      chat: { access: "blocked", blockedBecause: "external_effect" },
      permissionId: "commitments.extract"
    },
    {
      method: "GET",
      path: "/api/commitments/extraction-state",
      chat: { access: "read" },
      permissionId: "commitments.view"
    }
  ],
  jobs: [
    { queueName: COMMITMENT_EXTRACTION_QUEUE, metadataOnly: true },
    { queueName: COMMITMENT_EMAIL_JUDGEMENT_QUEUE, metadataOnly: true }
  ],
  features: [
    {
      id: "commitments.where-to-find",
      description:
        "Commitments has no screen, navigation entry or settings pane. Moss finds commitment candidates from your chats, notes and email in the background."
    },
    {
      id: "commitments.review-in-chat",
      description:
        "You review commitments by asking Moss in chat: list candidates, show the evidence for one, then accept it, reject it or snooze it. Accepted commitments with a due date can show up in Moss check-ins."
    },
    {
      id: "commitments.heartbeat_source",
      description:
        "Accepted commitments with a due date can appear in Moss check-ins (the Memory source). Check-ins read saved commitments only.",
      errors: [
        {
          code: "commitments_heartbeat_source_unavailable",
          class: "transient",
          description:
            "Memory could not be read for a check-in. Briefings settings shows Memory as unavailable and the next check tries again."
        }
      ]
    },
    {
      id: "commitments.chat_app_actions",
      description:
        "App actions read candidates, change their status or suppress them. Extraction remains unavailable through this path; candidate resolution currently returns unavailable rather than creating tasks or events."
    },
    {
      // #2956: the Activity history line title for this module's structured calls.
      id: "structured.commitments.email-judgement",
      description: "Checked what new email asks of you"
    },
    {
      id: "commitments.email-owner-participation",
      description:
        "Email suggests commitments only when you wrote in the conversation. Separate-message mailboxes cannot prove this. Unanswered questions remain eligible; answered threads leave Today. Chat and notes extraction are unchanged."
    }
  ],
  assistantActionFamilies: [
    {
      id: "commitment_review",
      label: "Commitment review",
      description: "Accept, reject, or snooze commitment candidates extracted from your messages.",
      defaultTier: "ask_each_time",
      allowedTiers: ["ask_each_time", "trusted_auto", "always_confirm"]
    }
  ],
  assistantTools: [
    {
      name: "commitments.heartbeatOpen",
      description:
        "Background heartbeat read. Lists the actor's accepted commitments that are due soon or recently overdue, with a change revision.",
      permissionId: "commitments.view",
      risk: "read",
      content: "outside",
      inputSchema: heartbeatSourceReadInputSchema,
      authorizeBackgroundRead: authorizeCommitmentsHeartbeatRead,
      execute: commitmentsHeartbeatOpenExecute
    },
    {
      name: "commitments.list",
      description: "List commitment candidates extracted from your chats, notes, and email.",
      permissionId: "commitments.view",
      risk: "read",
      content: "outside",
      inputSchema: {
        type: "object",
        properties: {
          status: {
            type: "string",
            enum: [
              "pending_review",
              "accepted",
              "rejected",
              "snoozed",
              "expired",
              "explicit_non_action"
            ]
          }
        }
      },
      execute: commitmentListExecute
    },
    {
      name: "commitments.threadJudgements",
      description:
        "Check when email threads were judged and whether each outcome was item or no_item. Missing outcomes are unknown.",
      permissionId: "commitments.view",
      risk: "read",
      content: "outside",
      inputSchema: {
        type: "object",
        required: ["threadRefs"],
        properties: {
          threadRefs: { type: "array", items: { type: "string" }, maxItems: 50 }
        }
      },
      execute: commitmentThreadJudgementsExecute
    },
    {
      name: "commitments.get",
      description: "Get details and evidence for a specific commitment candidate.",
      permissionId: "commitments.view",
      risk: "read",
      content: "outside",
      inputSchema: {
        type: "object",
        required: ["candidateId"],
        properties: { candidateId: { type: "string" } }
      },
      execute: commitmentGetExecute
    },
    {
      name: "commitments.accept",
      actionLabel: "Accept commitment",
      approvalPresentation: commitmentPresentation("accept"),
      description: "Accept a commitment candidate as a real commitment.",
      permissionId: "commitments.update",
      risk: "write",
      content: "user_authored",
      executionPolicy: "auto",
      actionFamilyId: "commitment_review",
      selfOperationGrant: "granted_at_install",
      inputSchema: {
        type: "object",
        required: ["candidateId"],
        properties: { candidateId: { type: "string" } }
      },
      execute: commitmentAcceptExecute
    },
    {
      name: "commitments.reject",
      actionLabel: "Reject commitment",
      approvalPresentation: commitmentPresentation("reject"),
      description: "Reject a commitment candidate as not a real commitment.",
      permissionId: "commitments.update",
      risk: "write",
      content: "user_authored",
      executionPolicy: "auto",
      actionFamilyId: "commitment_review",
      selfOperationGrant: "granted_at_install",
      inputSchema: {
        type: "object",
        required: ["candidateId"],
        properties: { candidateId: { type: "string" } }
      },
      execute: commitmentRejectExecute
    },
    {
      name: "commitments.snooze",
      actionLabel: "Snooze commitment",
      approvalPresentation: commitmentPresentation("snooze"),
      description:
        "Snooze a commitment candidate until a later date; it returns to pending review once that date passes.",
      permissionId: "commitments.update",
      risk: "write",
      content: "user_authored",
      executionPolicy: "auto",
      actionFamilyId: "commitment_review",
      selfOperationGrant: "granted_at_install",
      inputSchema: {
        type: "object",
        required: ["candidateId", "snoozedUntil"],
        properties: {
          candidateId: { type: "string" },
          snoozedUntil: { type: "string", format: "date-time" }
        }
      },
      execute: commitmentSnoozeExecute
    }
  ]
};
