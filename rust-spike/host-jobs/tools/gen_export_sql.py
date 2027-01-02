#!/usr/bin/env python3
"""Writes src/export_sql.rs from the TypeScript export queries (the old server's own text).

Run from the repository root: python3 -I rust-spike/host-jobs/tools/gen_export_sql.py
Every query reads one owner, bound as $1. Column lists are copied as written, so a secret column
that the old export never selected is never selected here either.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
PKG = ROOT / "packages"
OUT = ROOT / "rust-spike/host-jobs/src/export_sql.rs"
VARS = ["ctx.actorUserId", "ownerUserId", "userId", "owner"]


def templates(path):
    text = (PKG / path).read_text()
    found = []
    for m in re.finditer(r"`([^`]*)`", text):
        body = m.group(1)
        if re.search(r"\bSELECT\b", body, re.I) and "FROM app." in body.replace("from app.", "FROM app."):
            found.append(body)
    return found


def clean(body):
    for v in VARS:
        body = body.replace("${" + v + "}", "$1")
    if "${" in body:
        sys.exit("unhandled interpolation: " + body[:120])
    return body.strip()


def named_functions(path):
    text = (PKG / path).read_text()
    out = {}
    for m in re.finditer(r"export function (\w+)Query\([^)]*\)\s*\{(.*?)\n\}", text, re.S):
        t = re.search(r"`([^`]*)`", m.group(2))
        out[m.group(1)] = clean(t.group(1))
    return out


def ordered(path, names):
    found = [clean(t) for t in templates(path)]
    if len(found) != len(names):
        sys.exit(f"{path}: expected {len(names)} queries, found {len(found)}")
    return dict(zip(names, found))


queries = {}
# The old archive never wrote these three row sets, so they are left out here too.
EXCLUDED = {"moduleCredentials", "memorySearchDocuments", "memoryLegacyFactMigrations"}
for k, v in named_functions("settings/src/data-export-queries.ts").items():
    if k not in EXCLUDED:
        if k == "preferences":
            needle = "WHERE owner_user_id = $1::uuid\n    ORDER BY key, id"
            if needle not in v:
                sys.exit("preferencesQuery changed shape; update internal-key exclusion patch")
            v = v.replace(
                needle,
                "WHERE owner_user_id = $1::uuid\n"
                "      AND key NOT LIKE 'chat.active\\_job:%' ESCAPE '\\'\n"
                "      AND key NOT LIKE 'chat.queued\\_msg:%' ESCAPE '\\'\n"
                "    ORDER BY key, id",
            )
        queries[k] = v
queries.update(ordered("wellness/src/data-lifecycle.ts", ["wellnessCheckins", "wellnessTherapyNotes"]))
queries.update(ordered("news/src/data-lifecycle.ts", ["newsCustomSources", "newsCustomTopics", "newsSourceExclusions"]))
queries.update(
    ordered(
        "sports/src/data-lifecycle.ts",
        ["sportsSources", "sportsAssignments", "sportsEspnAssignments", "sportsFollows", "sportsHeadlinePreferences"],
    )
)
queries.update(ordered("backtrack/src/data-lifecycle.ts", ["backtrackSegments"]))
queries.update(
    ordered(
        "memory/src/recording-memory-export.ts",
        ["recordingFactVersions", "recordingReceipts", "recordingProposals"],
    )
)
queries.update(ordered("chat/src/voice-request-export.ts", ["chatVoiceRequests"]))
queries.update(
    ordered(
        "meetings/src/data-lifecycle.ts",
        [
            "meetingsRecordingImports",
            "meetingsRecordingTypes",
            "meetingsRecordingMetadata",
            "meetingsManualEntries",
            "meetingsVoiceEnablements",
            "meetingsRecords",
            "meetingsNoteWrites",
            "meetingsTranscriptBatches",
            "meetingsOutputRequests",
            "meetingsOutputArtifacts",
            "meetingsActionCandidates",
            "meetingsExportReceipts",
            "meetingsExportRequests",
            "meetingsCaptureConnections",
            "meetingsCaptureStartCancellations",
            "meetingsCaptureStartLimits",
            "meetingsStopSummaries",
            "meetingsCaptureGrants",
        ],
    )
)

# Managed notes read through row security alone, with no owner column to bind.
notes = [clean(t) for t in templates("notes/src/managed-source-export.ts")]
if len(notes) != 6:
    sys.exit("notes: expected 6 queries")
for name, body in zip(["notesActors", "notesSources", "notesBindings", "notesContributions", "notesProposals", "notesOperations"], notes):
    queries[name] = body

# Harness stage 1 agent side tables (owner-only under RLS; no secrets).
queries["agentLinks"] = """SELECT
      owner_user_id::text AS "ownerUserId",
      backend,
      backend_version AS "backendVersion",
      linked_at AS "linkedAt"
    FROM app.agent_links
    WHERE owner_user_id = $1::uuid
    ORDER BY linked_at, owner_user_id"""

queries["agentSpaces"] = """SELECT
      owner_user_id::text AS "ownerUserId",
      space_id AS "spaceId",
      name,
      learn_facts AS "learnFacts",
      dispatch_mode AS "dispatchMode"
    FROM app.agent_spaces
    WHERE owner_user_id = $1::uuid
    ORDER BY name, space_id"""

queries["agentThreads"] = """SELECT
      thread_id::text AS "threadId",
      owner_user_id::text AS "ownerUserId",
      chat_key AS "chatKey",
      space_id AS "spaceId",
      task_ref AS "taskRef",
      kind
    FROM app.agent_threads
    WHERE owner_user_id = $1::uuid
    ORDER BY space_id, kind, chat_key, thread_id"""

queries["agentMessageSources"] = """SELECT
      owner_user_id::text AS "ownerUserId",
      thread_id::text AS "threadId",
      source,
      source_id AS "sourceId",
      message_id::text AS "messageId"
    FROM app.agent_message_sources
    WHERE owner_user_id = $1::uuid
    ORDER BY thread_id, source, source_id"""

queries["agentImportRuns"] = """SELECT
      id::text AS id,
      owner_user_id::text AS "ownerUserId",
      state,
      import_notes AS "importNotes",
      counts,
      started_at AS "startedAt",
      finished_at AS "finishedAt"
    FROM app.agent_import_runs
    WHERE owner_user_id = $1::uuid
    ORDER BY started_at, id"""

queries["agentImportedNotes"] = """SELECT
      owner_user_id::text AS "ownerUserId",
      space_id AS "spaceId",
      note_id AS "noteId",
      vault_path AS "vaultPath"
    FROM app.agent_imported_notes
    WHERE owner_user_id = $1::uuid
    ORDER BY space_id, note_id"""

# Approved devices and the agent action list (owner-only; the token hash, sign-in and code stay out).
queries["approvedDevices"] = """SELECT
      id::text AS "id",
      owner_user_id::text AS "ownerUserId",
      label,
      device_kind AS "deviceKind",
      state,
      approved_via AS "approvedVia",
      approved_by_device_id::text AS "approvedByDeviceId",
      created_at AS "createdAt",
      approved_at AS "approvedAt",
      last_seen_at AS "lastSeenAt",
      revoked_at AS "revokedAt",
      expires_at AS "expiresAt"
    FROM app.approved_devices
    WHERE owner_user_id = $1::uuid
    ORDER BY created_at, id"""

queries["agentActions"] = """SELECT
      id::text AS "id",
      owner_user_id::text AS "ownerUserId",
      at,
      action,
      target_kind AS "targetKind",
      target_ref AS "targetRef",
      device_id::text AS "deviceId",
      outcome
    FROM app.agent_action_log
    WHERE owner_user_id = $1::uuid
    ORDER BY at, id"""

# Coordinator dispatch and relay state tables (owner-only under RLS; no message text or secrets).
queries["coordinatorDispatches"] = """SELECT
      id::text AS id,
      owner_user_id::text AS "ownerUserId",
      main_thread_id::text AS "mainThreadId",
      main_turn_id::text AS "mainTurnId",
      space_id AS "spaceId",
      target_chat_key AS "targetChatKey",
      task_ref AS "taskRef",
      dispatch_kind AS "dispatchKind",
      status,
      created_at AS "createdAt",
      resolved_at AS "resolvedAt"
    FROM app.coordinator_dispatches
    WHERE owner_user_id = $1::uuid
    ORDER BY created_at, id"""

queries["coordinatorTaskState"] = """SELECT
      owner_user_id::text AS "ownerUserId",
      space_id AS "spaceId",
      task_ref AS "taskRef",
      last_status AS "lastStatus",
      last_activity_at AS "lastActivityAt",
      activity_hash AS "activityHash",
      notice,
      stall_notice AS "stallNotice"
    FROM app.coordinator_task_state
    WHERE owner_user_id = $1::uuid
    ORDER BY space_id, task_ref"""

queries["coordinatorSpaceState"] = """SELECT
      owner_user_id::text AS "ownerUserId",
      space_id AS "spaceId",
      offline_since AS "offlineSince",
      offline_notice AS "offlineNotice"
    FROM app.coordinator_space_state
    WHERE owner_user_id = $1::uuid
    ORDER BY space_id"""

# Model router rows the owner alone can read (ids, enums, counts and fixed codes).
queries["aiRoutingPolicies"] = """SELECT
      id::text AS id,
      owner_user_id::text AS "ownerUserId",
      space_id AS "spaceId",
      task_type AS "taskType",
      max_privacy AS "maxPrivacy",
      min_effort AS "minEffort",
      pin_provider AS "pinProvider",
      pin_route_source AS "pinRouteSource",
      pin_route_id::text AS "pinRouteId",
      pin_logical_model_id AS "pinLogicalModelId",
      pin_effort AS "pinEffort",
      updated_at AS "updatedAt"
    FROM app.ai_routing_policies
    WHERE owner_user_id = $1::uuid
    ORDER BY space_id, task_type, id"""

queries["aiDecisionReceipts"] = """SELECT
      decision_id::text AS "decisionId",
      parent_decision_id::text AS "parentDecisionId",
      retry_reason AS "retryReason",
      owner_user_id::text AS "ownerUserId",
      space_id AS "spaceId",
      task_type AS "taskType",
      invocation_mode AS "invocationMode",
      policy_version AS "policyVersion",
      effective_privacy_class AS "effectivePrivacyClass",
      chosen_route_source AS "chosenRouteSource",
      chosen_route_id::text AS "chosenRouteId",
      chosen_logical_model_id AS "chosenLogicalModelId",
      chosen_provider_model_id AS "chosenProviderModelId",
      chosen_effort AS "chosenEffort",
      effort_clamped AS "effortClamped",
      diversity_skipped AS "diversitySkipped",
      shadow_choice_json AS "shadowChoiceJson",
      ab_experiment_id::text AS "abExperimentId",
      ab_arm AS "abArm",
      usage_snapshot_json AS "usageSnapshotJson",
      candidates_json AS "candidatesJson",
      rejected_counts_json AS "rejectedCountsJson",
      created_at AS "createdAt"
    FROM app.ai_decision_receipts
    WHERE owner_user_id = $1::uuid
    ORDER BY created_at, decision_id"""

queries["aiSpendLedger"] = """SELECT
      id::text AS id,
      owner_user_id::text AS "ownerUserId",
      decision_id::text AS "decisionId",
      route_source AS "routeSource",
      route_id::text AS "routeId",
      logical_model_id AS "logicalModelId",
      tokens_in_fresh AS "tokensInFresh",
      tokens_in_cached AS "tokensInCached",
      tokens_out AS "tokensOut",
      tokens_reasoning AS "tokensReasoning",
      estimated_usd::text AS "estimatedUsd",
      source,
      external_call_id AS "externalCallId",
      occurred_at AS "occurredAt"
    FROM app.ai_spend_ledger
    WHERE owner_user_id = $1::uuid
    ORDER BY occurred_at, id"""

queries["aiTaskOutcomes"] = """SELECT
      id::text AS id,
      owner_user_id::text AS "ownerUserId",
      decision_id::text AS "decisionId",
      logical_model_id AS "logicalModelId",
      route_source AS "routeSource",
      route_id::text AS "routeId",
      task_type AS "taskType",
      effort,
      outcome,
      failure_code AS "failureCode",
      duration_ms AS "durationMs",
      review_rounds AS "reviewRounds",
      gate_passed AS "gatePassed",
      tokens,
      user_signal AS "userSignal",
      created_at AS "createdAt"
    FROM app.ai_task_outcomes
    WHERE owner_user_id = $1::uuid
    ORDER BY created_at, id"""

queries["aiTaskRoutes"] = """SELECT
      owner_user_id::text AS "ownerUserId",
      task_ref AS "taskRef",
      space_id AS "spaceId",
      decision_id::text AS "decisionId",
      reviewer_decision_id::text AS "reviewerDecisionId",
      send_backs AS "sendBacks",
      created_at AS "createdAt"
    FROM app.ai_task_routes
    WHERE owner_user_id = $1::uuid
    ORDER BY created_at, task_ref"""

lines = [
    "//! Generated by tools/gen_export_sql.py from the old export queries. Do not edit by hand.",
    "//! Each query takes one bound owner id as $1 (a uuid) and selects named columns only.",
    "",
    "pub const QUERIES: &[(&str, &str)] = &[",
]
for name, body in queries.items():
    if "$1" not in body and not name.startswith("notes"):
        sys.exit("query without an owner: " + name)
    assert '"#' not in body
    lines.append("    (")
    lines.append(f'        "{name}",')
    lines.append(f'        r#"{body}"#,')
    lines.append("    ),")
lines.append("];")
lines.append("")
OUT.write_text("\n".join(lines))
print(len(queries), "queries")
