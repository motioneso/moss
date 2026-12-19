import { fileURLToPath } from "node:url";

import type { MossModuleManifest, ToolExecute } from "@moss/module-sdk";
import {
  outlookCalendarStatusSchema,
  outlookCalendarActionRouteSchema,
  calendarListLiveEventsInputSchema,
  calendarListLiveEventsResponseSchema,
  createConnectorAccountRequestSchema,
  createConnectorAccountResponseSchema,
  featureGrantsResponseSchema,
  emailRefreshStatusResponseSchema,
  gmailGetLiveMessageInputSchema,
  gmailGetLiveMessageResponseSchema,
  gmailSearchLiveInputSchema,
  gmailSearchLiveResponseSchema,
  googleSyncResponseSchema,
  updateFeatureGrantsRequestSchema,
  listAdminConnectorAccountsResponseSchema,
  listConnectorAccountsResponseSchema,
  listConnectorProvidersResponseSchema,
  revokeConnectorAccountResponseSchema,
  requestEmailRefreshRequestSchema,
  requestEmailRefreshResponseSchema,
  updateConnectorAccountRequestSchema,
  updateConnectorAccountResponseSchema
} from "@moss/shared";

import {
  calendarListLiveEventsExecute,
  gmailGetLiveMessageExecute,
  gmailSearchLiveExecute
} from "./live-tools.js";

export const CONNECTORS_MODULE_ID = "connectors";
export const connectorsModuleSqlMigrationDirectory = fileURLToPath(
  new URL("../sql", import.meta.url)
);

export const connectorsModuleManifest = {
  id: CONNECTORS_MODULE_ID,
  name: "Connectors",
  version: "0.1.0",
  publisher: "Moss",
  lifecycle: "required",
  compatibility: {
    jarv1s: ">=0.0.0"
  },
  availability: {
    defaultEnabled: true,
    required: true
  },
  database: {
    migrations: [
      "sql/0009_connectors_module.sql",
      "sql/0010_connector_admin_safe_metadata.sql",
      "sql/0022_connectors_owner_only.sql",
      "sql/0043_connector_google_enum.sql",
      "sql/0044_google_unified_connection.sql",
      "sql/0069_connector_worker_runtime_grants.sql",
      "sql/0099_connector_health_metadata.sql",
      "sql/0100_connector_admin_safe_metadata_health.sql",
      "sql/0130_connector_imap_enum.sql",
      "sql/0131_connector_imap_definitions.sql",
      "sql/0144_google_sync_sweep_accounts.sql",
      "sql/0215_connector_sync_previous_run.sql",
      "sql/0244_email_refresh.sql",
      "sql/0248_connector_email_history_id.sql",
      "sql/0331_outlook_browser_calendar.sql",
      "sql/0332_connector_imap_gmail.sql",
      "sql/0376_connector_account_delete.sql"
    ],
    migrationDirectories: ["packages/connectors/sql"],
    ownedTables: [
      "app.connector_definitions",
      "app.connector_accounts",
      "app.connector_oauth_pending",
      "app.connector_email_refreshes",
      "app.connector_email_refresh_keys",
      "app.connector_email_refresh_accounts"
    ]
  },
  settings: [
    {
      id: "connectors.user-settings",
      label: "Connectors",
      description: "Connect and manage external accounts used by Moss.",
      path: "/settings?section=connections",
      scope: "user",
      order: 30,
      permissionId: "connectors.manage"
    },
    {
      id: "connectors.admin-settings",
      label: "Connector Accounts",
      description: "View safe connector account metadata across the instance.",
      path: "/settings?section=oversight",
      scope: "admin",
      order: 30,
      permissionId: "connectors.admin"
    }
  ],
  permissions: [
    {
      id: "connectors.view",
      label: "View connectors",
      description: "View configured connector providers and safe account metadata.",
      scope: "user",
      actions: ["view"]
    },
    {
      id: "connectors.manage",
      label: "Manage connector accounts",
      description: "Create, update, and revoke connector authorizations owned by the active actor.",
      scope: "user",
      actions: ["create", "update", "manage"]
    },
    {
      id: "connectors.admin",
      label: "View connector account metadata",
      description: "View safe connector account metadata without token or secret material.",
      scope: "admin",
      actions: ["view"]
    }
  ],
  featureFlags: [
    {
      id: "connectors.module",
      label: "Connectors module",
      description: "Enables the built-in connector account and encrypted secret foundation.",
      scope: "system",
      defaultEnabled: true
    }
  ],
  routes: [
    {
      method: "GET",
      path: "/api/connectors/outlook-calendar",
      permissionId: "connectors.view",
      responseSchema: outlookCalendarStatusSchema,
      chat: { access: "read" }
    },
    {
      method: "POST",
      path: "/api/connectors/outlook-calendar/connect",
      requestSchema: outlookCalendarActionRouteSchema.body,
      responseSchema: outlookCalendarStatusSchema,
      chat: { access: "blocked", blockedBecause: "self_authority" },
      permissionId: "connectors.manage"
    },
    {
      method: "POST",
      path: "/api/connectors/outlook-calendar/refresh",
      requestSchema: outlookCalendarActionRouteSchema.body,
      responseSchema: outlookCalendarStatusSchema,
      chat: { access: "blocked", blockedBecause: "self_authority" },
      permissionId: "connectors.manage"
    },
    {
      method: "POST",
      path: "/api/connectors/outlook-calendar/disconnect",
      requestSchema: outlookCalendarActionRouteSchema.body,
      responseSchema: outlookCalendarStatusSchema,
      chat: { access: "blocked", blockedBecause: "self_authority" },
      permissionId: "connectors.manage"
    },
    {
      method: "GET",
      path: "/api/connectors/providers",
      chat: { access: "read" },
      responseSchema: listConnectorProvidersResponseSchema,
      permissionId: "connectors.view"
    },
    {
      method: "GET",
      path: "/api/connectors/accounts",
      chat: { access: "read" },
      responseSchema: listConnectorAccountsResponseSchema,
      permissionId: "connectors.view"
    },
    {
      method: "POST",
      path: "/api/connectors/accounts",
      chat: { access: "blocked", blockedBecause: "secrets" },
      requestSchema: createConnectorAccountRequestSchema,
      responseSchema: createConnectorAccountResponseSchema,
      permissionId: "connectors.manage"
    },
    {
      method: "PATCH",
      path: "/api/connectors/accounts/:id",
      chat: { access: "blocked", blockedBecause: "secrets" },
      requestSchema: updateConnectorAccountRequestSchema,
      responseSchema: updateConnectorAccountResponseSchema,
      permissionId: "connectors.manage"
    },
    {
      method: "POST",
      path: "/api/connectors/accounts/:id/revoke",
      chat: { access: "blocked", blockedBecause: "external_effect" },
      responseSchema: revokeConnectorAccountResponseSchema,
      permissionId: "connectors.manage"
    },
    {
      method: "GET",
      path: "/api/connectors/accounts/:id/feature-grants",
      chat: { access: "blocked", blockedBecause: "self_authority" },
      responseSchema: featureGrantsResponseSchema,
      permissionId: "connectors.manage"
    },
    {
      method: "PUT",
      path: "/api/connectors/accounts/:id/feature-grants",
      chat: { access: "blocked", blockedBecause: "self_authority" },
      requestSchema: updateFeatureGrantsRequestSchema,
      responseSchema: featureGrantsResponseSchema,
      permissionId: "connectors.manage"
    },
    {
      method: "GET",
      path: "/api/admin/connectors/accounts",
      chat: { access: "blocked", blockedBecause: "self_authority" },
      responseSchema: listAdminConnectorAccountsResponseSchema,
      permissionId: "connectors.admin"
    },
    {
      method: "POST",
      path: "/api/connectors/google/authorize",
      chat: { access: "blocked", blockedBecause: "secrets" },
      permissionId: "connectors.manage"
    },
    {
      method: "POST",
      path: "/api/connectors/google/complete",
      chat: { access: "blocked", blockedBecause: "secrets" },
      permissionId: "connectors.manage"
    },
    {
      method: "POST",
      path: "/api/connectors/google/sync",
      chat: { access: "blocked", blockedBecause: "external_effect" },
      responseSchema: googleSyncResponseSchema,
      permissionId: "connectors.manage"
    },
    {
      method: "POST",
      path: "/api/connectors/email-refresh",
      chat: { access: "blocked", blockedBecause: "external_effect" },
      requestSchema: requestEmailRefreshRequestSchema,
      responseSchema: requestEmailRefreshResponseSchema,
      permissionId: "connectors.manage"
    },
    {
      method: "GET",
      path: "/api/connectors/email-refresh/:refreshId",
      chat: { access: "read" },
      responseSchema: emailRefreshStatusResponseSchema,
      permissionId: "connectors.view"
    },
    {
      method: "POST",
      path: "/api/connectors/imap/connect",
      chat: { access: "blocked", blockedBecause: "secrets" },
      permissionId: "connectors.manage"
    },
    {
      method: "POST",
      path: "/api/connectors/imap/test-connection",
      chat: { access: "blocked", blockedBecause: "secrets" },
      permissionId: "connectors.manage"
    }
  ],
  assistantTools: [
    {
      name: "connectors.startGoogleGuidance",
      description:
        "Explain, step by step, how the user connects their Google account (Gmail + Calendar). Read-only guidance; the user completes the secret-entry steps in Settings.",
      permissionId: "connectors.view",
      risk: "read",
      content: "user_authored",
      inputSchema: { type: "object", additionalProperties: false, properties: {} },
      outputSchema: {
        type: "object",
        properties: {
          steps: { type: "array", items: { type: "string" } },
          settingsUrl: { type: "string" }
        }
      },
      execute: (async (_scopedDb, _input, _ctx) => ({
        data: {
          steps: [
            "In Google Cloud Console, create a project and enable the Gmail API and Google Calendar API.",
            "Configure the OAuth consent screen and add yourself as a test user.",
            "Create an OAuth client of type 'Desktop app' and copy the client ID and secret.",
            "Open Jarv1s Settings → Connect Google, paste the client ID and secret, and start authorization.",
            "Approve in the browser. The http://localhost:1 page will fail to load (expected). Copy the full address-bar URL and paste it back in Settings to finish."
          ],
          settingsUrl: "/settings"
        }
      })) as ToolExecute
    },
    {
      name: "gmail.searchLive",
      description:
        "Search the user's live Gmail through the Jarv1s Google connector. Returns bounded message metadata and snippets, not full bodies.",
      permissionId: "connectors.view",
      risk: "read",
      content: "outside",
      inputSchema: gmailSearchLiveInputSchema,
      outputSchema: gmailSearchLiveResponseSchema,
      externalContent: true,
      execute: gmailSearchLiveExecute
    },
    {
      name: "gmail.getLiveMessage",
      description:
        "Fetch one live Gmail message by id through the Jarv1s Google connector. Returns capped plain-text body content.",
      permissionId: "connectors.view",
      risk: "read",
      content: "outside",
      inputSchema: gmailGetLiveMessageInputSchema,
      outputSchema: gmailGetLiveMessageResponseSchema,
      externalContent: true,
      execute: gmailGetLiveMessageExecute
    },
    {
      name: "calendar.listLiveEvents",
      description:
        "List live primary-calendar events through the Jarv1s Google connector for a bounded time window.",
      permissionId: "connectors.view",
      risk: "read",
      content: "outside",
      inputSchema: calendarListLiveEventsInputSchema,
      outputSchema: calendarListLiveEventsResponseSchema,
      externalContent: true,
      execute: calendarListLiveEventsExecute
    }
  ],
  features: [
    {
      id: "connectors.imap_connect",
      description:
        "Add an email account over IMAP from Accounts in Settings, Connections. Type the email address, confirm the mail service (Yahoo Mail, Proton Mail, iCloud or Fastmail, picked automatically when recognised) and paste an app password.",
      remediations: [
        {
          id: "connectors.imap_connect.use_app_password",
          description:
            "If the mail server rejects the login, make an app password for this connection at the mail service (the form links its setup guide) and enter that instead of the normal password.",
          path: "/settings?section=connections"
        }
      ]
    },
    {
      id: "connectors.imap_connect_test",
      description:
        "In the IMAP form, Test connection checks the login and reports whether it works, was rejected, had no secure connection or could not reach the server. Connect saves the account and starts syncing."
    },
    {
      id: "connectors.outlook_browser_coverage",
      description:
        "Calendar shows the last complete refresh and covered dates. Missing meetings remain reserved. Calendar creation requires a current complete source with no unconfirmed meetings and coverage of the requested window."
    },
    {
      id: "connectors.outlook_browser_read_only",
      description:
        "Outlook browser events support reading only. Change meetings in Outlook. Email, invites, RSVP, deletion and rescheduling are unavailable through this connection."
    },
    {
      id: "connectors.outlook_browser_calendar",
      description:
        "Read-only Outlook primary calendar, yesterday through the next 30 days, refreshed every five minutes. Requires an operator-bound dedicated browser and human sign-in. Connect, retry or disconnect in Connections settings.",
      errors: [
        {
          code: "connectors.outlook.availability_unverified",
          class: "prerequisite",
          remediationRef: "connectors.outlook.inspect_browser",
          description:
            "Calendar creation requires a current complete Outlook refresh with no unconfirmed meetings and coverage of the requested window. Sync or reconnect, then retry within covered dates."
        },
        {
          code: "connectors.outlook.sign_in_needed",
          class: "prerequisite",
          remediationRef: "connectors.outlook.inspect_browser",
          description: "Sign in to Outlook in the dedicated browser, then choose Sync now."
        },
        {
          code: "connectors.outlook.partial",
          class: "transient",
          description:
            "Coverage is incomplete or stale; the last complete checkpoint and cached meetings remain available. Retry is bounded; choose Sync now after inspecting the browser."
        },
        {
          code: "connectors.outlook.source_changed",
          class: "prerequisite",
          remediationRef: "connectors.outlook.inspect_browser",
          description:
            "Account mismatch or unsupported calendar layout or identity pauses collection for repair."
        }
      ],
      remediations: [
        {
          id: "connectors.outlook.inspect_browser",
          description:
            "Inspect the dedicated Outlook browser, sign in or repair the collector, then use Sync now in Connections. Reconnect when disconnected.",
          path: "/settings?section=connections"
        }
      ]
    },
    {
      // #2956: the Activity history line title for this module's structured calls.
      id: "structured.connectors.email-sort",
      description: "Sorted new email"
    },
    {
      // #2956: the Activity history line title for this module's structured calls.
      id: "structured.connectors.email-extract",
      description: "Checked new email for follow-ups"
    },
    {
      id: "connectors.work_mail_processing",
      description:
        "Fixture-only mail processing uses memory preferences and sender context to append findings " +
        "to non-private notes in the linked folder or private vault, keeping hashed last-read state. " +
        "No mailbox reader is enabled.",
      errors: [
        {
          code: "connectors.work_mail.processing_unavailable",
          class: "prerequisite",
          description: "Processing stops without advancing past an AI or vault failure.",
          remediationRef: "connectors.work_mail.check_configuration"
        }
      ],
      remediations: [
        {
          id: "connectors.work_mail.check_configuration",
          description:
            "Check the work-mail AI task binding and access to the selected notes folder before retrying.",
          path: "/settings?section=aiproviders"
        }
      ]
    },
    {
      id: "structured.connectors.work-mail",
      description: "Checked work mail for note context"
    },
    {
      id: "connectors.google_sync",
      description:
        "A connected Google account keeps its calendar and email in Moss: a background sync " +
        "brings in new mail on every run, even during a longer catch-up, for Today and " +
        "briefings. Mail Moss already sorted is not re-read.",
      errors: [
        {
          code: "connectors.google.auth_failed",
          class: "prerequisite",
          remediationRef: "connectors.reconnect_account",
          description:
            "Access to the Google account expired or was taken away, so sync stopped for now. " +
            "Moss marks the run failed rather than retrying blindly."
        }
      ],
      remediations: [
        {
          id: "connectors.reconnect_account",
          description: "Reconnect the account under Connections in Settings.",
          path: "/settings?section=connections"
        }
      ]
    },
    {
      id: "connectors.imap_sync",
      description:
        "An email account connected directly (IMAP) is checked on a schedule and its newer " +
        "messages are brought into Moss, where the same next actions are drawn from them as " +
        "from Google mail.",
      errors: [
        {
          code: "connectors.imap.auth_failed",
          class: "prerequisite",
          remediationRef: "connectors.reconnect_imap",
          description:
            "The mail service refused the saved sign-in, for example after the app password was " +
            "changed or taken away. Nothing is synced until the account is connected again."
        }
      ],
      remediations: [
        {
          id: "connectors.reconnect_imap",
          description:
            "Connect the account again under Connections in Settings using a fresh app " +
            "password; the connection is tested before it is saved.",
          path: "/settings?section=connections"
        }
      ]
    },
    {
      id: "connectors.email_refresh",
      description:
        "Refreshes email from active, email-enabled Google and IMAP accounts and reports durable per-account completion so a briefing can use messages saved by this refresh.",
      errors: [
        {
          code: "connectors.email_refresh.no_eligible_accounts",
          class: "prerequisite",
          remediationRef: "connectors.connect_email_account",
          description: "No active email-enabled account is available for this refresh."
        },
        {
          code: "connectors.email_refresh.failed",
          class: "transient",
          description: "Email could not be refreshed for this briefing."
        }
      ],
      remediations: [
        {
          id: "connectors.connect_email_account",
          description: "Connect an email account under Connections in Settings.",
          path: "/settings?section=connections"
        },
        {
          id: "connectors.retry_email_refresh",
          description: "Retry the email refresh when the connection is available.",
          path: "/settings?section=connections"
        }
      ]
    }
  ]
} satisfies MossModuleManifest;
