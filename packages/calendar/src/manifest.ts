import { fileURLToPath } from "node:url";

import type { MossModuleManifest, ToolRequiresConfirmation } from "@moss/module-sdk";
import { authorizeCalendarHeartbeatRead, calendarHeartbeatWindowExecute } from "./heartbeat.js";
import { calendarMonitorProvider } from "./monitor-provider.js";
import {
  DAY_PLAN_DENIED_CODE,
  DAY_PLAN_DENIED_REMEDIATION_REF,
  applyDayPlanRequestSchema,
  applyExecutionReportSchema,
  confirmDayPlanApplyRequestSchema,
  createDayPlanRequestSchema,
  createDayPlanResponseSchema,
  dayPlanApplyStatusResponseSchema,
  getCalendarBriefingSettingsResponseSchema,
  getDayPlanResponseSchema,
  previewDayPlanRequestSchema,
  previewDayPlanResponseSchema,
  recoverDayPlanApplyRequestSchema,
  retryDayPlanApplyRequestSchema,
  saveDayPlanRequestSchema,
  saveDayPlanResponseSchema,
  getCalendarEventResponseSchema,
  listCalendarEventsResponseSchema,
  updateCalendarBriefingSettingsRequestSchema,
  deleteCalendarEventResponseSchema,
  heartbeatSourceReadInputSchema
} from "@moss/shared";

import { requiresCalendarConfirmation } from "./confirmation-policy.js";
import {
  createDayPlanPresentation,
  saveDayPlanPresentation,
  dayPlanDraftPresentation
} from "./day-plan-approval-presentation.js";
import {
  calendarCreatePresentation,
  calendarDeletePresentation,
  calendarReschedulePresentation
} from "./approval-presentation.js";
import { CALENDAR_CLASSIFIER_WINDOWS } from "./classifier-window.js";
import { dayPlanDraftExecute, summarizeDayPlanDraft } from "./day-plan-chat-tool.js";
import { resolveCalendarEventRef } from "./event-resolver.js";
import { CalendarRepository } from "./repository.js";
import {
  calendarListVisibleEventsExecute,
  calendarToolEventsOutputSchema,
  calendarProposeFocusBlockExecute,
  summarizeProposeFocusBlock,
  calendarDeleteEventExecute,
  summarizeDeleteEvent,
  calendarRescheduleEventExecute,
  summarizeRescheduleEvent
} from "./tools.js";

const calendarConfirmationRepository = new CalendarRepository();

// Resolves the event independently of the tool's own eventId handling so the confirmation
// decision is provenance-based (spec decision 1), never defaulted from tier alone. A ref that
// fails to resolve (bad id, RLS mismatch, DB error) fails closed to true — we can't verify
// provenance, so we ask.
async function resolveProvenanceConfirmation(scopedDb: unknown, ref: string | undefined) {
  if (!ref) return true;

  const resolved = await resolveCalendarEventRef(
    scopedDb as never,
    calendarConfirmationRepository,
    undefined,
    ref
  );
  if (!resolved.found) return true;

  const md = resolved.event.external_metadata;
  const jarvisCreated =
    md != null && typeof md === "object" && (md as Record<string, unknown>).jarvisCreated === true;
  return requiresCalendarConfirmation({ jarvisCreated });
}

const deleteEventRequiresConfirmation: ToolRequiresConfirmation = async (scopedDb, input) => {
  const eventId = typeof input.eventId === "string" ? input.eventId : undefined;
  return resolveProvenanceConfirmation(scopedDb, eventId);
};

const rescheduleEventRequiresConfirmation: ToolRequiresConfirmation = async (scopedDb, input) => {
  const eventRef = typeof input.eventRef === "string" ? input.eventRef : undefined;
  return resolveProvenanceConfirmation(scopedDb, eventRef);
};

export const CALENDAR_MODULE_ID = "calendar";
export const calendarModuleSqlMigrationDirectory = fileURLToPath(
  new URL("../sql", import.meta.url)
);

export const calendarModuleManifest = {
  id: CALENDAR_MODULE_ID,
  name: "Calendar",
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
      "sql/0011_calendar_module.sql",
      "sql/0066_calendar_worker_grants_and_google_insert.sql",
      "sql/0087_calendar_events_update_connector_scope.sql",
      "sql/0113_worker_calendar_events_delete.sql",
      "sql/0126_app_runtime_calendar_events_delete.sql"
    ],
    migrationDirectories: ["packages/calendar/sql"],
    ownedTables: ["app.calendar_events"]
  },
  navigation: [
    {
      id: "calendar",
      label: "Calendar",
      description:
        "Day/Week/Month use your timezone and time format; view choice persists. Week/Month open on today and bring it into view. Month fits the screen; Week can scroll sideways. Retry failed reads; failed refreshes retain events.",
      path: "/calendar",
      icon: "calendar-days",
      order: 35,
      permissionId: "calendar.view"
    }
  ],
  settings: [
    {
      id: "calendar.module-settings",
      label: "Calendar",
      description:
        "Choose calendar briefing and scheduling preferences. Unknown settings stay unavailable with load-error Retry. Failed refreshes retain confirmed values; failed saves keep the previous choices.",
      path: "/settings?section=modules&module=calendar",
      scope: "user",
      order: 35,
      permissionId: "calendar.manage",
      entry: "./settings"
    }
  ],
  permissions: [
    {
      id: "calendar.view",
      label: "View calendar",
      description:
        "Read calendar events owned by or shared with you, and your own saved day-plan snapshots.",
      scope: "user",
      actions: ["view"]
    },
    {
      id: "calendar.manage",
      label: "Manage calendar module",
      description:
        "Manage Calendar module settings, connector-backed cache behavior, and your own saved day plans.",
      scope: "user",
      actions: ["manage"]
    }
  ],
  featureFlags: [
    {
      id: "calendar.module",
      label: "Calendar module",
      description: "Enables the built-in connector-backed Calendar read surface.",
      scope: "system",
      defaultEnabled: true
    }
  ],
  sourceBehaviors: [
    {
      id: "calendar",
      name: "Calendar",
      description:
        "What your assistant is allowed to do with your calendar — independent of whichever service powers it.",
      behaviors: [
        {
          id: "calendar.briefings",
          name: "Include in briefings",
          description: "Surface today's events in the morning reading.",
          default: "default-on"
        },
        {
          id: "calendar.planning",
          name: "Use for planning",
          description:
            "Let scheduled briefings turn your meetings into saved day-plan blocks automatically.",
          default: "default-on"
        },
        {
          id: "calendar.detect-commitments",
          name: "Detect commitments",
          description: "Turn meeting language into a tracked commitment.",
          default: "coming-soon"
        },
        {
          id: "calendar.writeback",
          name: "Write events back",
          description:
            "Let saved day-plan additions write to your calendar when applied or scheduled.",
          default: "default-on"
        }
      ]
    }
  ],
  routes: [
    {
      method: "GET",
      path: "/api/calendar/day-plan",
      chat: { access: "read" },
      responseSchema: getDayPlanResponseSchema,
      permissionId: "calendar.view"
    },
    {
      method: "POST",
      path: "/api/calendar/day-plans",
      chat: {
        access: "write",
        title: "Create day-plan draft",
        presentation: createDayPlanPresentation
      },
      requestSchema: createDayPlanRequestSchema,
      responseSchema: createDayPlanResponseSchema,
      permissionId: "calendar.manage"
    },
    {
      method: "PATCH",
      path: "/api/calendar/day-plans/:id/draft",
      chat: {
        access: "write",
        title: "Save day-plan draft",
        presentation: saveDayPlanPresentation
      },
      requestSchema: saveDayPlanRequestSchema,
      responseSchema: saveDayPlanResponseSchema,
      permissionId: "calendar.manage"
    },
    {
      method: "POST",
      path: "/api/calendar/day-plans/:id/preview",
      // Preview consults live connector-backed calendar context.
      chat: { access: "blocked", blockedBecause: "external_effect" },
      requestSchema: previewDayPlanRequestSchema,
      responseSchema: previewDayPlanResponseSchema,
      permissionId: "calendar.view"
    },
    {
      method: "POST",
      path: "/api/calendar/day-plans/:id/apply",
      chat: { access: "blocked", blockedBecause: "external_effect" },
      requestSchema: applyDayPlanRequestSchema,
      responseSchema: applyExecutionReportSchema,
      permissionId: "calendar.manage"
    },
    {
      method: "GET",
      path: "/api/calendar/day-plans/:id/operations/:operationId",
      chat: { access: "read" },
      responseSchema: dayPlanApplyStatusResponseSchema,
      permissionId: "calendar.view"
    },
    {
      method: "POST",
      path: "/api/calendar/day-plans/:id/operations/:operationId/retry",
      chat: { access: "blocked", blockedBecause: "external_effect" },
      requestSchema: retryDayPlanApplyRequestSchema,
      responseSchema: applyExecutionReportSchema,
      permissionId: "calendar.manage"
    },
    {
      method: "POST",
      path: "/api/calendar/day-plans/:id/operations/:operationId/recover",
      chat: { access: "blocked", blockedBecause: "external_effect" },
      requestSchema: recoverDayPlanApplyRequestSchema,
      responseSchema: applyExecutionReportSchema,
      permissionId: "calendar.manage"
    },
    {
      method: "POST",
      path: "/api/calendar/day-plans/:id/operations/:operationId/confirm",
      // This resolves a pending assistant approval before executing calendar changes.
      chat: { access: "blocked", blockedBecause: "self_authority" },
      requestSchema: confirmDayPlanApplyRequestSchema,
      responseSchema: applyExecutionReportSchema,
      permissionId: "calendar.manage"
    },
    {
      method: "GET",
      path: "/api/calendar/events",
      chat: { access: "read", coveredBy: "calendar.listVisibleEvents" },
      responseSchema: listCalendarEventsResponseSchema,
      permissionId: "calendar.view"
    },
    {
      method: "GET",
      path: "/api/calendar/events/:id",
      chat: { access: "read" },
      responseSchema: getCalendarEventResponseSchema,
      permissionId: "calendar.view"
    },
    {
      method: "GET",
      path: "/api/calendar/briefing-settings",
      chat: { access: "read", content: "user_authored" },
      responseSchema: getCalendarBriefingSettingsResponseSchema,
      permissionId: "calendar.manage"
    },
    {
      method: "PATCH",
      path: "/api/calendar/briefing-settings",
      // timeBlockMode can promote calendar_writeback to trusted_auto.
      chat: { access: "blocked", blockedBecause: "self_authority" },
      requestSchema: updateCalendarBriefingSettingsRequestSchema,
      responseSchema: getCalendarBriefingSettingsResponseSchema,
      permissionId: "calendar.manage"
    }
  ],
  assistantActionFamilies: [
    {
      id: "calendar_day_plan",
      label: "Day-plan drafts",
      description:
        "Save evening chat edits to the actor's day-plan draft for review. " +
        "The Plan tomorrow dialog and its review stay the only path to the calendar.",
      defaultTier: "ask_each_time",
      allowedTiers: ["ask_each_time", "trusted_auto", "always_confirm"]
    },
    {
      id: "calendar_writeback",
      label: "Calendar writeback",
      description: "Create and move Moss-owned events on the user's calendar.",
      defaultTier: "ask_each_time",
      allowedTiers: ["ask_each_time", "trusted_auto", "always_confirm"]
    },
    {
      id: "calendar_management",
      label: "Delete calendar events",
      description: "Let your assistant delete events from your calendar.",
      defaultTier: "always_confirm",
      allowedTiers: ["always_confirm", "trusted_auto"]
    }
  ],
  assistantTools: [
    {
      name: "calendar.heartbeatWindow",
      description:
        "Background heartbeat read. Lists the actor's cached calendar events in a short window with a change revision. Never contacts the calendar provider.",
      permissionId: "calendar.view",
      risk: "read",
      content: "outside",
      inputSchema: heartbeatSourceReadInputSchema,
      authorizeBackgroundRead: authorizeCalendarHeartbeatRead,
      execute: calendarHeartbeatWindowExecute
    },
    {
      name: "calendar.listVisibleEvents",
      description:
        "List the actor's upcoming calendar events, read live from each connected account with " +
        "planning flags (conflict, early, late, has_location, prep_attendees); falls back to " +
        "cache only on transient provider failures, with source and gap metadata.",
      permissionId: "calendar.view",
      risk: "read",
      content: "outside",
      inputSchema: {
        type: "object",
        properties: {
          window: {
            type: "string",
            enum: [...CALENDAR_CLASSIFIER_WINDOWS],
            description:
              "A named day resolved in the user's timezone; when set it wins over startsAfter/startsBefore"
          },
          startsAfter: {
            type: "string",
            description: "ISO 8601 instant; window start (defaults to now)"
          },
          startsBefore: {
            type: "string",
            description: "ISO 8601 instant; window end (defaults to 48h after the window start)"
          },
          limit: {
            type: "number",
            description: "Maximum number of events to return (hard max 20 for cross-tool use)"
          }
        }
      },
      outputSchema: calendarToolEventsOutputSchema,
      execute: calendarListVisibleEventsExecute,
      // Classifier opt-in (plan 2.3, #2883). The classifier picks only a named window; the handler
      // resolves it to instants in the actor's timezone and writes the reply `summary` in code. No
      // execution is activated here — the gate is unreleased and routes nothing live.
      classifier: {
        description:
          "Read the user's calendar for today (or tomorrow) and answer with a short list.",
        arguments: { window: { kind: "enum" } },
        replyTemplate: "{summary}"
      }
    },
    {
      name: "calendar.createEvent",
      actionLabel: "Create calendar event",
      approvalPresentation: calendarCreatePresentation,
      approvalContent: "user_authored",
      description:
        "Create a calendar event on the user's primary Google Calendar at a time you name (or a " +
        "part of the day, e.g. tomorrow morning), conflict-checked live against their availability. " +
        "Works for any event, not just focus time — 'Focus time' is only the default title when none is given.",
      permissionId: "calendar.manage",
      risk: "write",
      executionPolicy: "auto",
      // Wired for auto-run, but NOT granted at install: scheduled briefings compose
      // block_time intents, the generation transaction reserves an apply batch, and the
      // calendar apply worker executes it through the gated execution service (same gate
      // as this tool). Granting trusted_auto at install would arm unattended background
      // calendar writes the moment the module is enabled. Fable's security review on
      // PR #1268 caught this; the user must promote calendar_writeback to trusted_auto
      // themselves (#1263).
      selfOperationGrant: "user_promotable",
      actionFamilyId: "calendar_writeback",
      requiresServices: ["calendarWrite"],
      // NOTE: the gateway's validateToolInput (input-validation.ts) enforces type + enum +
      // required + string minLength/maxLength/pattern (NOT format/minimum/maximum/
      // additionalProperties — see its docstring and issue #133). So the `enum` below IS enforced,
      // and a `pattern` here WOULD be too (that changed in #1265; it used to be decorative).
      // date/start FORMAT and duration BOUNDS are
      // enforced in the HANDLER: resolveWindow rejects a malformed start/date and clampDuration
      // bounds duration to 15..480 (Codex MED #5). Unknown extra keys are NOT rejected — readInput
      // simply ignores them, which is safe (only the known fields drive the write; an extra key
      // cannot change the resolved window). Descriptions document intent for a future ajv swap.
      inputSchema: {
        type: "object",
        properties: {
          date: { type: "string", description: "local calendar date yyyy-mm-dd" },
          partOfDay: { type: "string", enum: ["morning", "afternoon", "evening"] },
          start: {
            type: "string",
            description: "explicit RFC3339 instant; if set, wins over date/partOfDay"
          },
          durationMinutes: {
            type: "number",
            description: "event length in minutes; clamped to 15..480 by the handler"
          },
          title: { type: "string", description: "event title; defaults to 'Focus time'" }
        }
      },
      execute: calendarProposeFocusBlockExecute,
      summarize: summarizeProposeFocusBlock
    },
    {
      name: "calendar.deleteEvent",
      actionLabel: "Delete calendar event",
      approvalPresentation: calendarDeletePresentation,
      description:
        "Delete a single calendar event the user owns. Asks for confirmation by default, unless the " +
        "user has allowed automatic calendar deletions in settings. On approval (or automatically, " +
        "once allowed) the event is removed from the user's Google Calendar and attendees are " +
        "notified of the cancellation. One event at a time; cannot delete recurring series.",
      permissionId: "calendar.manage",
      risk: "write",
      // Wired for auto-run (write risk, actionFamilyId, executionPolicy: auto), but the family's
      // always_confirm default keeps it asking until the user promotes calendar_management
      // themselves — deleting emails a cancellation to every attendee and can't be un-sent.
      executionPolicy: "auto",
      selfOperationGrant: "user_promotable",
      actionFamilyId: "calendar_management",
      requiresServices: ["calendarWrite"],
      inputSchema: {
        type: "object",
        required: ["eventId"],
        properties: {
          eventId: {
            type: "string",
            description: "Moss calendar event id (uuid) from listVisibleEvents"
          },
          displayTitle: {
            type: "string",
            description: "Card preview only; the eventId is authoritative"
          },
          displayWhen: {
            type: "string",
            description: "Card preview only, e.g. 'Fri Jun 28, 14:00–15:00'"
          }
        }
      },
      outputSchema: deleteCalendarEventResponseSchema,
      requiresConfirmation: deleteEventRequiresConfirmation,
      execute: calendarDeleteEventExecute,
      summarize: summarizeDeleteEvent
    },
    {
      name: "calendar.rescheduleEvent",
      actionLabel: "Reschedule calendar event",
      approvalPresentation: calendarReschedulePresentation,
      description:
        "Move a single calendar event the user owns to a new start/end time, keeping the same " +
        "event id (never delete-then-create). Refuses outright, regardless of settings, if the " +
        "event has any attendees — those moves need to go through Google Calendar directly so " +
        "attendees are notified correctly. Asks for confirmation by default, unless the user has " +
        "allowed automatic calendar changes in settings.",
      permissionId: "calendar.manage",
      risk: "write",
      executionPolicy: "auto",
      selfOperationGrant: "user_promotable",
      actionFamilyId: "calendar_management",
      requiresServices: ["calendarWrite"],
      inputSchema: {
        type: "object",
        required: ["eventRef", "newStart", "newEnd"],
        properties: {
          eventRef: {
            type: "string",
            description: "Moss calendar event id (uuid) or provider event id from listVisibleEvents"
          },
          newStart: { type: "string", description: "New start, RFC3339 instant" },
          newEnd: { type: "string", description: "New end, RFC3339 instant" },
          displayTitle: {
            type: "string",
            description: "Card preview only; eventRef is authoritative"
          },
          displayWhen: {
            type: "string",
            description: "Card preview only, e.g. 'Fri Jun 28, 14:00–15:00'"
          }
        }
      },
      requiresConfirmation: rescheduleEventRequiresConfirmation,
      execute: calendarRescheduleEventExecute,
      summarize: summarizeRescheduleEvent
    },
    {
      name: "calendar.dayPlanDraft",
      actionLabel: "Save day-plan draft",
      approvalPresentation: dayPlanDraftPresentation,
      description:
        "Save the evening interview's typed intent and untimed task additions to the " +
        "actor's day-plan draft for tomorrow. Additions land as dateless proposals that " +
        "only the Plan tomorrow dialog and its review can schedule; this tool never " +
        "previews, applies, moves or removes anything on the calendar.",
      permissionId: "calendar.manage",
      risk: "write",
      executionPolicy: "auto",
      selfOperationGrant: "granted_at_install",
      actionFamilyId: "calendar_day_plan",
      inputSchema: {
        type: "object",
        required: ["planId", "expectedRevision"],
        properties: {
          planId: { type: "string", description: "Day-plan id from the interview seed" },
          expectedRevision: {
            type: "number",
            description: "Plan revision the edits apply to"
          },
          eveningIntent: {
            type: "object",
            description: "Intent patch: priorityTaskIds, capacity, notes, corrections, commitments"
          },
          additions: {
            type: "array",
            description: "New tasks as { taskId, title? }; dateless proposals only",
            items: { type: "object" }
          }
        }
      },
      execute: dayPlanDraftExecute,
      summarize: summarizeDayPlanDraft
    }
  ],
  features: [
    {
      id: "calendar.heartbeat_source",
      description:
        "Calendar events starting in the next day can appear in Moss check-ins. Check-ins read saved calendar data only and skip Calendar when access is revoked.",
      errors: [
        {
          code: "calendar_heartbeat_source_unavailable",
          class: "transient",
          description:
            "Calendar could not be read for a check-in. Briefings settings shows Calendar as unavailable and the next check tries again."
        }
      ]
    },
    {
      id: "calendar.preview_recovery",
      description:
        "An unavailable task-block preview retains selected choices and leaves Save changes available to recheck. No calendar apply follows that unavailable preview.",
      errors: [
        {
          code: "calendar.preview_unavailable",
          class: "transient",
          description:
            "The preview could not read calendar availability. Selected changes stay in the review and are not applied. Press Save changes to recheck."
        }
      ],
      remediations: [
        {
          id: "calendar.saved_day_plan_preview_retry",
          description:
            "Press Save changes again in task-block review to recheck calendar availability while keeping your choices.",
          path: "/today"
        }
      ]
    },
    {
      id: "calendar.month_navigation",
      description:
        "Previous and Next in Month select the adjacent month without carrying an overflowing day into another month. Day and Week retain their one-day and seven-day steps."
    },
    {
      id: "calendar.chat_app_actions",
      description:
        "App actions read calendar data and create or edit day-plan drafts. Provider writes, plan execution and settings that expand automatic authority stay unavailable through generic actions."
    },
    {
      id: "calendar.saved_day_plan_read",
      description:
        "Read your saved day plan for a date and timezone, with actor-visible tasks, unavailable " +
        "references, pending changes, and source-run summary. Reading does not change the plan or " +
        "refresh calendar facts. An unsaved day returns no plan.",
      errors: [
        {
          code: "day_plan_invalid",
          class: "validation",
          description: "Use a real YYYY-MM-DD date and a valid IANA timezone."
        }
      ],
      remediations: [
        {
          id: "calendar.saved_day_plan_timezone",
          description:
            "Check your timezone in profile settings, or request the plan's saved timezone.",
          path: "/settings?section=profile"
        }
      ]
    },
    {
      id: "calendar.saved_day_plan_create",
      description:
        "Create your saved day plan for a date and timezone, with an optional actor-owned briefing run as provenance. Creation starts from an empty plan and never schedules or changes an event.",
      errors: [
        {
          code: "day_plan_invalid",
          class: "validation",
          description:
            "Use a real YYYY-MM-DD date, a valid IANA timezone, and a well-formed briefing-run id when one is supplied."
        },
        {
          code: "briefing_run_not_available",
          class: "validation",
          description:
            "The named briefing run is missing or owned by someone else; both cases look the same so runs cannot be probed."
        }
      ],
      remediations: [
        {
          id: "calendar.saved_day_plan_timezone",
          description:
            "Check your timezone in profile settings, or request the plan's saved timezone.",
          path: "/settings?section=profile"
        }
      ]
    },
    {
      id: "calendar.draft_removal_disclosure",
      description:
        "Draft approval separates list changes from an empty block list. Every omitted block is identified; if its task is gone and it has no title, its kind and position identify it without exposing internal IDs."
    },
    {
      id: "calendar.saved_day_plan_draft",
      description:
        "Save evening intent and draft blocks. Approval lists every omitted block that the replacement removes from the draft. Placed blocks require pending removal. Draft saves never schedule or write calendar events.",
      errors: [
        {
          code: "day_plan_invalid",
          class: "validation",
          description:
            "Use a real date, valid timezone, positive revision and writable draft fields."
        },
        {
          code: "day_plan_conflict",
          class: "transient",
          description: "Read the latest plan revision and retry the draft."
        },
        {
          code: "day_plan_not_available",
          class: "validation",
          description: "The plan, block or task is unavailable to this actor."
        }
      ],
      remediations: [
        {
          id: "calendar.saved_day_plan_refresh",
          description: "Read the latest saved day plan before retrying the draft.",
          path: "/calendar"
        }
      ]
    },
    {
      id: "calendar.saved_day_plan_apply",
      description:
        "Apply reserved blocks: reviewed additions write at once; moves and removals ask first " +
        "unless automatic changes are on. Scheduled planning books only its own blocks.",
      errors: [
        {
          code: "day_plan_invalid",
          class: "validation",
          description:
            "Use a positive integer revision, non-empty idempotency key, and only block ids that belong to this plan."
        },
        {
          code: "day_plan_conflict",
          class: "transient",
          description:
            "Read the latest plan revision and retry the apply, or reuse the key exactly to replay."
        },
        {
          code: "day_plan_not_available",
          class: "validation",
          description: "The plan is unavailable to this actor."
        }
      ],
      remediations: [
        {
          id: "calendar.saved_day_plan_refresh",
          description: "Read the latest saved day plan before retrying the apply.",
          path: "/calendar"
        },
        {
          id: "calendar.saved_day_plan_reconnect",
          description:
            "Reconnect or fix a calendar account so additions are written against real commitments again.",
          path: "/settings?section=connections"
        }
      ]
    },
    {
      id: "calendar.saved_day_plan_apply_status",
      description:
        "Read one apply operation with its durable per-item outcomes. Database-only. " +
        "Pending while any item is pending or unknown, completed once all are settled.",
      errors: [
        {
          code: "day_plan_not_available",
          class: "validation",
          description: "The plan or operation is unavailable to this actor."
        },
        {
          code: DAY_PLAN_DENIED_CODE,
          class: "prerequisite",
          description:
            "An apply item was denied by the access gate; automatic planning is off in settings.",
          remediationRef: DAY_PLAN_DENIED_REMEDIATION_REF
        }
      ],
      remediations: [
        {
          id: "calendar.saved_day_plan_refresh",
          description: "Read the latest saved day plan before checking the operation again.",
          path: "/calendar"
        },
        {
          id: DAY_PLAN_DENIED_REMEDIATION_REF,
          description: "Turn automatic planning back on in calendar settings, then retry.",
          path: "/settings?section=modules&module=calendar"
        }
      ]
    },
    {
      id: "calendar.saved_day_plan_apply_retry",
      description:
        "Retry only selected failed or unknown items of one operation, once each. " +
        "The selection validates atomically first; unselected items keep stored results.",
      errors: [
        {
          code: "day_plan_invalid",
          class: "validation",
          description: "Retry needs a non-empty list of unique item ids."
        },
        {
          code: "day_plan_conflict",
          class: "transient",
          description:
            "Only failed or unknown items can be retried; applied, pending, missing, " +
            "or stale selections reject the whole retry."
        },
        {
          code: "day_plan_not_available",
          class: "validation",
          description: "The plan, operation, or item is unavailable to this actor."
        }
      ],
      remediations: [
        {
          id: "calendar.saved_day_plan_refresh",
          description: "Read the latest operation status before retrying.",
          path: "/calendar"
        }
      ]
    },
    {
      id: "calendar.saved_day_plan_apply_recover",
      description:
        "Resume one interrupted apply by operation id. Pending and unknown items " +
        "reconcile by provider identity; applied and failed items stay stored.",
      errors: [
        {
          code: "day_plan_invalid",
          class: "validation",
          description: "Recover takes no selection: send no body or an empty object."
        },
        {
          code: "day_plan_conflict",
          class: "transient",
          description: "A stale selection is rejected; read the latest operation status first."
        },
        {
          code: "day_plan_not_available",
          class: "validation",
          description: "The plan or operation is unavailable to this actor."
        }
      ],
      remediations: [
        {
          id: "calendar.saved_day_plan_refresh",
          description: "Read the latest operation status before recovering.",
          path: "/calendar"
        }
      ]
    },
    {
      id: "calendar.saved_day_plan_apply_confirm",
      description:
        "Confirm one reserved move/removal batch: validates the bound approval once, " +
        "then runs the same execution. Anything else stops at 409 with no writes.",
      errors: [
        {
          code: "day_plan_invalid",
          class: "validation",
          description: "Confirm needs the pending approval id bound to this operation."
        },
        {
          code: "day_plan_conflict",
          class: "transient",
          description:
            "Only the pending approval bound to this exact operation, revision and " +
            "change set may confirm; replays and foreign approvals stop at 409."
        },
        {
          code: "day_plan_not_available",
          class: "validation",
          description: "The plan or operation is unavailable to this actor."
        }
      ],
      remediations: [
        {
          id: "calendar.saved_day_plan_refresh",
          description: "Read the latest operation status before confirming.",
          path: "/calendar"
        }
      ]
    },
    {
      id: "calendar.saved_day_plan_preview",
      description:
        "Preview selected pending changes: timing, eligibility, conflicts, deadline risk. " +
        "Read-only. Conflicts use a live calendar read, else the last synced state; if no read " +
        "is possible, outside conflicts are skipped rather than assumed clear.",
      errors: [
        {
          code: "day_plan_invalid",
          class: "validation",
          description:
            "Use a positive integer revision and only change ids that belong to this plan and have a saved pending change."
        },
        {
          code: "day_plan_conflict",
          class: "transient",
          description: "Read the latest plan revision and retry the preview."
        },
        {
          code: "day_plan_not_available",
          class: "validation",
          description: "The plan is unavailable to this actor."
        }
      ],
      remediations: [
        {
          id: "calendar.saved_day_plan_refresh",
          description: "Read the latest saved day plan before retrying the preview.",
          path: "/calendar"
        },
        {
          id: "calendar.saved_day_plan_reconnect",
          description:
            "Reconnect or fix a calendar account so conflicts are checked against real commitments again.",
          path: "/settings?section=connections"
        }
      ]
    },
    {
      id: "calendar.delete_event_confirmation",
      description:
        "Deleting a calendar event asks for confirmation first, then removes it from Google " +
        "Calendar and notifies attendees. Skips confirmation if automatic deletions are turned " +
        "on in Calendar settings. One event at a time, not a recurring series."
    },
    {
      id: "calendar.focus_block_scheduling",
      description:
        "Holding focus time checks the primary Google Calendar for a free slot and proposes a " +
        "block for approval. All-day entries like reminders or holidays don't count as conflicts, " +
        "so they won't block a free day from getting a focus block."
    },
    {
      id: "calendar.list_visible_events_classifier",
      description:
        "While the classifier gate is On, it can answer today's or tomorrow's calendar instead of the " +
        "main model, with a bounded event list. It declines when the list is cut short or any account " +
        "used cached or unavailable data.",
      errors: [
        {
          code: "classifier_gate_not_released",
          class: "prerequisite",
          description: "The classifier gate is not On, so it never answers a message.",
          remediationRef: "calendar.classifier_gate_unavailable"
        }
      ],
      remediations: [
        {
          id: "calendar.classifier_gate_unavailable",
          description:
            "Nothing to do; the main model answers messages as usual until an admin turns the gate On.",
          path: "/settings?section=aiproviders"
        }
      ]
    }
  ],
  proactiveMonitor: calendarMonitorProvider
} satisfies MossModuleManifest;
