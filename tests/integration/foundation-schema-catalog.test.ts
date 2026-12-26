import { beforeAll, describe, expect, it } from "vitest";
import pg from "pg";

import { connectionStrings, resetFoundationDatabase } from "./test-database.js";

const { Client } = pg;

// Split out of foundation.test.ts (News Slice 1, issue #953): that file sat at the exact
// 1000-line check:file-size cap, and the migration ledger below grows with every migration.
// These are pure schema/catalog assertions (migration ledger + role/grant/policy inspection)
// that need only a pg Client against a migrated database — no DataContext, pg-boss worker,
// or probe-share seeds. Test bodies are preserved byte-for-byte from foundation.test.ts.
describe("MVP foundation schema catalog", () => {
  beforeAll(async () => {
    await resetFoundationDatabase();
  });

  it("applies versioned SQL migrations from an empty database", async () => {
    const client = new Client({ connectionString: connectionStrings.migration });

    await client.connect();
    try {
      const migrations = await client.query<{ version: string; name: string }>(
        `
          SELECT version, name
          FROM app.schema_migrations
          ORDER BY version
        `
      );

      expect(migrations.rows).toEqual([
        { version: "0001", name: "0001_app_schema.sql" },
        { version: "0002", name: "0002_app_rls.sql" },
        { version: "0003", name: "0003_tasks_module.sql" },
        { version: "0004", name: "0004_auth_workspaces_settings.sql" },
        { version: "0005", name: "0005_admin_audit_events.sql" },
        { version: "0006", name: "0006_tasks_drop_workspace_grants.sql" },
        { version: "0008", name: "0008_notifications_module.sql" },
        { version: "0009", name: "0009_connectors_module.sql" },
        { version: "0010", name: "0010_connector_admin_safe_metadata.sql" },
        { version: "0011", name: "0011_calendar_module.sql" },
        { version: "0012", name: "0012_email_module.sql" },
        { version: "0013", name: "0013_ai_module.sql" },
        { version: "0014", name: "0014_chat_module.sql" },
        { version: "0015", name: "0015_briefings_module.sql" },
        { version: "0016", name: "0016_ai_assistant_actions.sql" },
        { version: "0017", name: "0017_shares.sql" },
        { version: "0018", name: "0018_probe_owner_or_share.sql" },
        { version: "0019", name: "0019_tasks_owner_or_share.sql" },
        { version: "0020", name: "0020_calendar_owner_or_share.sql" },
        { version: "0021", name: "0021_email_owner_or_share.sql" },
        { version: "0022", name: "0022_connectors_owner_only.sql" },
        { version: "0023", name: "0023_ai_action_requests_owner_only.sql" },
        { version: "0024", name: "0024_notifications_owner_only.sql" },
        { version: "0025", name: "0025_chat_owner_or_share.sql" },
        { version: "0026", name: "0026_briefings_owner_or_share.sql" },
        { version: "0027", name: "0027_notes_teardown.sql" },
        { version: "0028", name: "0028_workspace_teardown.sql" },
        { version: "0029", name: "0029_fix_notifications_insert_policy.sql" },
        { version: "0030", name: "0030_memory_index.sql" },
        { version: "0031", name: "0031_structured_state.sql" },
        { version: "0032", name: "0032_memory_embedding_768.sql" },
        { version: "0033", name: "0033_ai_auth_method.sql" },
        { version: "0034", name: "0034_chat_status_activity.sql" },
        { version: "0035", name: "0035_chat_messages_update_grant.sql" },
        { version: "0036", name: "0036_chat_worker_runtime_grants.sql" },
        { version: "0037", name: "0037_ai_worker_read_grants.sql" },
        { version: "0038", name: "0038_chat_live_runtime.sql" },
        { version: "0039", name: "0039_tasks_foundation.sql" },
        { version: "0040", name: "0040_memory_chat_source.sql" },
        { version: "0041", name: "0041_memory_facts.sql" },
        { version: "0042", name: "0042_chat_memory_settings.sql" },
        { version: "0043", name: "0043_connector_google_enum.sql" },
        { version: "0044", name: "0044_google_unified_connection.sql" },
        { version: "0045", name: "0045_auth_secret_rls.sql" },
        { version: "0046", name: "0046_auth_sessions_rls.sql" },
        { version: "0047", name: "0047_users_rls_tighten.sql" },
        { version: "0048", name: "0048_ai_model_tier.sql" },
        { version: "0049", name: "0049_chat_conversation_summary.sql" },
        { version: "0050", name: "0050_multi_user_accounts.sql" },
        { version: "0051", name: "0051_fix_current_actor_user_id_grant.sql" },
        { version: "0052", name: "0052_fix_admin_select_policy.sql" },
        { version: "0053", name: "0053_users_guard_admin_flag.sql" },
        { version: "0054", name: "0054_worker_memory_rls.sql" },
        { version: "0055", name: "0055_users_guard_admin_flag_v2.sql" },
        { version: "0056", name: "0056_drop_dead_workspace_subsystem.sql" },
        { version: "0057", name: "0057_revoke_app_runtime_chat_update.sql" },
        { version: "0058", name: "0058_chat_threads_incognito_immutable.sql" },
        { version: "0059", name: "0059_admin_tables_rls.sql" },
        { version: "0060", name: "0060_chat_memory_settings_to_role.sql" },
        { version: "0061", name: "0061_memory_facts_to_role.sql" },
        { version: "0062", name: "0062_task_tag_assignments_ownership.sql" },
        { version: "0063", name: "0063_tasks_fk_indexes.sql" },
        { version: "0064", name: "0064_chat_memory_facts_source_thread_idx.sql" },
        { version: "0065", name: "0065_module_enablement.sql" },
        { version: "0066", name: "0066_calendar_worker_grants_and_google_insert.sql" },
        { version: "0067", name: "0067_email_summary_signals_columns.sql" },
        { version: "0068", name: "0068_email_worker_grants_and_google_insert.sql" },
        { version: "0069", name: "0069_connector_worker_runtime_grants.sql" },
        { version: "0070", name: "0070_commitments_worker_grant.sql" },
        { version: "0071", name: "0071_notifications_worker_insert_grant.sql" },
        { version: "0075", name: "0075_tasks_worker_recurrence_grant.sql" },
        { version: "0079", name: "0079_member_onboarding.sql" },
        { version: "0082", name: "0082_wellness_checkins.sql" },
        { version: "0083", name: "0083_wellness_medications.sql" },
        { version: "0084", name: "0084_wellness_medication_logs.sql" },
        { version: "0085", name: "0085_briefing_runs_owner_only_select.sql" },
        {
          version: "0086",
          name: "0086_module_enablement_instance_select_actor_guard.sql"
        },
        {
          version: "0087",
          name: "0087_calendar_events_update_connector_scope.sql"
        },
        { version: "0088", name: "0088_wellness_emotion_taxonomy.sql" },
        { version: "0089", name: "0089_wellness_therapy_notes.sql" },
        { version: "0090", name: "0090_chat_memory_facts_provenance.sql" },
        { version: "0091", name: "0091_chat_model_override.sql" },
        { version: "0092", name: "0092_inferred_patterns_suppression.sql" },
        { version: "0093", name: "0093_preferences_worker_runtime_grants.sql" },
        { version: "0094", name: "0094_chat_memory_facts_rls_roles.sql" },
        { version: "0095", name: "0095_bootstrap_audit_security_definer.sql" },
        { version: "0096", name: "0096_chat_memory_corrections_log.sql" },
        { version: "0097", name: "0097_chat_memory_corrections_update_grant.sql" },
        { version: "0098", name: "0098_ai_cancel_stale_assistant_actions.sql" },
        { version: "0099", name: "0099_connector_health_metadata.sql" },
        {
          version: "0100",
          name: "0100_connector_admin_safe_metadata_health.sql"
        },
        {
          version: "0101",
          name: "0101_notifications_metadata_size_check.sql"
        },
        {
          version: "0102",
          name: "0102_notifications_defense_in_depth_comments.sql"
        },
        {
          version: "0103",
          name: "0103_provider_install_state.sql"
        },
        {
          version: "0104",
          name: "0104_wellness_medication_logs_prn_reason_optional.sql"
        },
        {
          version: "0105",
          name: "0105_notifications_urgency_deferral.sql"
        },
        {
          version: "0106",
          name: "0106_memory_notes_source_kind.sql"
        },
        {
          version: "0107",
          name: "0107_wellness_checkins_temporal.sql"
        },
        {
          version: "0108",
          name: "0108_data_export_jobs.sql"
        },
        {
          version: "0109",
          name: "0109_instance_settings_delete_grant.sql"
        },
        {
          version: "0110",
          name: "0110_memory_links_worker_write.sql"
        },
        {
          version: "0111",
          name: "0111_preferences_worker_write.sql"
        },
        {
          version: "0112",
          name: "0112_data_export_cleanup_function.sql"
        },
        {
          version: "0113",
          name: "0113_worker_calendar_events_delete.sql"
        },
        {
          version: "0114",
          name: "0114_data_export_jobs_format_and_params.sql"
        },
        {
          version: "0115",
          name: "0115_list_expired_data_export_jobs_format.sql"
        },
        {
          version: "0116",
          name: "0116_briefing_type.sql"
        },
        {
          version: "0117",
          name: "0117_provider_execution_mode.sql"
        },
        {
          version: "0118",
          name: "0118_memory_graph_substrate.sql"
        },
        {
          version: "0119",
          name: "0119_memory_candidates.sql"
        },
        {
          version: "0120",
          name: "0120_usefulness_feedback_signals.sql"
        },
        {
          version: "0121",
          name: "0121_confidence_aware_memory_records.sql"
        },
        {
          version: "0122",
          name: "0122_proactive_monitoring.sql"
        },
        { version: "0123", name: "0123_long_running_goals.sql" },
        { version: "0124", name: "0124_scheduled_recurring_briefings.sql" },
        { version: "0125", name: "0125_commitment_candidates.sql" },
        { version: "0126", name: "0126_app_runtime_calendar_events_delete.sql" },
        { version: "0127", name: "0127_jarvis_action_audit_log.sql" },
        { version: "0128", name: "0128_person_context.sql" },
        { version: "0129", name: "0129_yolo_action_audit_mode.sql" },
        { version: "0130", name: "0130_connector_imap_enum.sql" },
        { version: "0131", name: "0131_connector_imap_definitions.sql" },
        { version: "0132", name: "0132_email_imap_insert.sql" },
        { version: "0133", name: "0133_sports_follows.sql" },
        { version: "0134", name: "0134_data_export_jobs_worker_select_grant.sql" },
        { version: "0135", name: "0135_wellness_worker_read_grants.sql" },
        { version: "0136", name: "0136_admin_audit_events_worker_insert.sql" },
        { version: "0137", name: "0137_data_export_jobs_worker_bounded_functions.sql" },
        { version: "0138", name: "0138_worker_get_data_export_job.sql" },
        { version: "0139", name: "0139_wellness_worker_read_policies.sql" },
        { version: "0140", name: "0140_task_status_suggested.sql" },
        { version: "0141", name: "0141_email_triage_feedback.sql" },
        { version: "0142", name: "0142_notifications_module_id.sql" },
        { version: "0143", name: "0143_wellness_checkins_local_date_backfill.sql" },
        { version: "0144", name: "0144_google_sync_sweep_accounts.sql" },
        { version: "0145", name: "0145_jarvis_error_log.sql" },
        // Merge-up (#876): reconciles #744 (chat 0146) with #870 Slice-1 (ai 0147/0148).
        // Global migration order is strictly numeric across modules, so 0146→0147→0148→0149.
        { version: "0146", name: "0146_private_chat_cleanup.sql" },
        // #870/H1 — instance-default provider flag.
        { version: "0147", name: "0147_ai_provider_instance_default.sql" },
        // #870 Fable HIGH-1 — worker INSERT grant/policy for jarvis_error_log (H3 observability).
        { version: "0148", name: "0148_jarvis_error_log_worker_insert.sql" },
        // #760 Task 1 — personal chat_skills library table, owner-only RLS. Renumbered
        // 0147->0149 during rebase to resolve collision with merged #870 (0147/0148).
        { version: "0149", name: "0149_chat_skills.sql" },
        // #874 — `purpose` discriminator + one-voice partial unique index for the Voice(STT)
        // endpoint. Renumbered 0149->0150: chat's 0149_chat_skills (#889) landed on main
        // first, and migrations are global by landing order, so this takes the next free slot.
        { version: "0150", name: "0150_ai_provider_purpose.sql" },
        // #897 — news module prefs (sources / excludes / topics), owner-only RLS.
        { version: "0151", name: "0151_news_prefs.sql" },
        // #917 (epic #860) — external module enablement state; instance-global, admin-managed.
        { version: "0152", name: "0152_external_modules.sql" },
        // #918 (epic #860) — module credential secrets; FORCE RLS, no app_runtime DELETE.
        { version: "0153", name: "0153_module_credentials.sql" },
        // #918 (epic #860) — module KV storage; FORCE RLS, scope-shaped policies.
        { version: "0154", name: "0154_module_kv.sql" },
        // #914 Slice 1 — per-module applied-migration ledger, instance bookkeeping.
        { version: "0155", name: "0155_module_schema_migrations.sql" },
        // #914 Slice 2 — per-module install-state journal, instance metadata.
        { version: "0156", name: "0156_module_installs.sql" },
        // #919 (epic #860) — actor + module scoped worker RPC access for credentials/KV.
        { version: "0157", name: "0157_module_worker_runtime_access.sql" },
        { version: "0158", name: "0158_external_module_active_users.sql" },
        // #953 (epic #954) News Slice 1 — personalization tables (custom sources/topics,
        // domain exclusions, compilation snapshot); owner-only FORCE RLS, no worker grants.
        { version: "0159", name: "0159_news_personalization.sql" },
        { version: "0160", name: "0160_news_discovery.sql" },
        // #975 (epic #954) News Slice 4 — column-scoped worker UPDATE grants so the
        // revalidation worker can persist validation outcomes; RLS keeps writes owner-scoped.
        { version: "0161", name: "0161_news_revalidation.sql" },
        // #964 module distribution — staged-download intent, purge marks, last install error.
        { version: "0162", name: "0162_external_module_distribution.sql" },
        // #982/#869 D6 — admin-only hard reconcile of CLI concrete model rows.
        { version: "0163", name: "0163_ai_cli_model_reconcile_delete.sql" },
        // #985 — bounded key-name metadata for native-YOLO audit rows.
        { version: "0164", name: "0164_action_audit_input_summary.sql" },
        // #1059 — owner-terminal step-up password (scrypt hash only), admin-only FORCE RLS.
        { version: "0165", name: "0165_ai_terminal_password.sql" },
        // #1077 export worker grants — 4 confirmed export-gap tables get worker_runtime
        // SELECT-only + exact-mirror worker SELECT policy (no narrowing/widening, no writes).
        { version: "0166", name: "0166_worker_notification_reads_grant.sql" },
        { version: "0167", name: "0167_worker_entities_grant.sql" },
        { version: "0168", name: "0168_worker_action_requests_grant.sql" },
        { version: "0169", name: "0169_worker_audit_log_grant.sql" },
        // #1077 follow-up — 0166 must never be edited post-apply, so the COMMENT ON POLICY
        // it dropped (via DROP POLICY/CREATE POLICY) is restated in its own migration.
        { version: "0170", name: "0170_notification_reads_worker_policy_comment.sql" },
        // FIN-00 #1145 — worker-written user-scope credentials (auth.setCredential RPC):
        // INSERT+UPDATE grants for jarvis_worker_runtime, RLS owner+module-bound, user scope only.
        { version: "0171", name: "0171_module_credentials_worker_write.sql" },
        // #1238/#1239 — default execution_mode flips 'interactive' → 'non_interactive'
        // (one-shot engine default for all providers); interactive stays a per-provider fallback.
        { version: "0172", name: "0172_default_execution_mode_non_interactive.sql" },
        // #1238/#1239 — re-run 0172's backfill under a DISABLE/ENABLE+FORCE toggle: 0172's
        // UPDATE hit 0 rows because the migration owner is NOBYPASSRLS on this FORCE-RLS table.
        { version: "0173", name: "0173_backfill_execution_mode_under_force_rls.sql" },
        // JS-00 #1231 — surface-scoped live chat thread lineage and cleanup identity.
        // Renumbered 0172→0174 on integration: P-02a (#1239) landed 0172/0173 first.
        { version: "0174", name: "0174_chat_surface.sql" },
        // #1264 — optimistic-concurrency revision column for assistant self-operation writes.
        { version: "0175", name: "0175_preferences_revision.sql" },
        // #1264 — forward infra: same CAS revision column on core-owned app.instance_settings,
        // no consumer yet.
        { version: "0176", name: "0176_instance_settings_revision.sql" },
        // #1264 — widen audit outcome CHECK for settings CAS-conflict/validation-error tools.
        { version: "0177", name: "0177_audit_outcome_widen.sql" },
        { version: "0178", name: "0178_task_suggestion_metadata.sql" },
        { version: "0179", name: "0179_email_action_suppression.sql" },
        { version: "0180", name: "0180_email_action_suppression_evidence.sql" },
        // Task 2b #1283 — ctx.notify keyed upsert: event_key/href/updated_at columns, the
        // partial unique index that makes a re-fired key update its row in place, and the
        // UPDATE-on-notifications + DELETE-on-notification_reads grant/policy pairs (both
        // runtime roles) the keyed upsert and its return-to-unread clear actually need.
        // Never applied under either earlier branch-local number.
        { version: "0181", name: "0181_notification_event_keys.sql" },
        // #1444 — the app.jarvis_* -> app.moss_* table rename, split by owning module. Every
        // renamed object belongs to the goals or ai module, so both files live in those modules'
        // own sql/ directories: scripts/migrate.ts drains the core directory before any module
        // directory, so a core migration would run before 0123/0127/0145 had created the tables
        // and abort 42P01 on a fresh database. Versions stay globally unique.
        { version: "0182", name: "0182_moss_rename_goals.sql" },
        { version: "0183", name: "0183_moss_rename_ai.sql" },
        // #1383 — narrow audit-insert grant for the sanctioned admin-reset-password CLI.
        { version: "0184", name: "0184_admin_reset_password_audit_insert.sql" },
        { version: "0185", name: "0185_sports_whole_league_dedupe.sql" },
        { version: "0186", name: "0186_sports_whole_league_unique.sql" },
        // #1753 — draft status + owner on external_modules, and the fan-out that gives a
        // draft's owner alone an active row from list_active_external_module_users.
        { version: "0187", name: "0187_external_modules_draft_owner.sql" },
        { version: "0188", name: "0188_list_active_external_module_users_draft.sql" },
        // #1754 — module build records and the queue worker's continuation state.
        { version: "0189", name: "0189_module_builds.sql" },
        // #1572 — custom sports news sources by team and league.
        { version: "0190", name: "0190_sports_custom_sources.sql" },
        { version: "0191", name: "0191_sports_public_source_runtime.sql" },
        { version: "0192", name: "0192_sports_legacy_feed_assignments_verified.sql" },
        { version: "0193", name: "0193_sports_legacy_feed_assignment_repair.sql" },
        // #1959 — store all six medication schedule types and a real time zone.
        { version: "0194", name: "0194_wellness_medication_schedule_v2.sql" },
        // Module-build jobs execute as jarvis_worker_runtime and need owner-scoped read/write.
        { version: "0195", name: "0195_module_builds_worker_runtime.sql" },
        // #1961 — assign ESPN and custom sports news sources by sport, league, or team.
        { version: "0196", name: "0196_sports_news_source_scopes.sql" },
        // #1968 — a start date for every medication schedule type, plus a reminder toggle.
        { version: "0197", name: "0197_wellness_medication_start_date_reminders.sql" },
        // #1949 — track the files a module build has written, for the Workshop build-progress view.
        { version: "0198", name: "0198_module_builds_written_files.sql" },
        // #1949 — let the owner-scoped worker persist an admin-owned generated-module draft.
        { version: "0199", name: "0199_external_modules_worker_draft_write.sql" },
        // #2005 (part of #950) News publisher credentials — owner-only FORCE RLS, no
        // admin branch, no worker grant; revoke is an UPDATE that scrubs the envelope.
        { version: "0200", name: "0200_news_source_credentials.sql" },
        // #2016 — story-level relevance feedback: News/Sports targets, a bounded reason,
        // revisions, and the superseded lifecycle state.
        { version: "0201", name: "0201_story_relevance_feedback.sql" },
        // #2013 (819-B) Workflow run state — four owner-only FORCE RLS tables, worker
        // grants land now for the queue slice (#2014) so no second grants-only migration.
        { version: "0202", name: "0202_workflow_runs.sql" },
        // #2030 (part of #1586) News refresh history — columns added to the existing
        // owner-only FORCE-RLS refresh-state table; no new grant, no new policy.
        { version: "0203", name: "0203_news_refresh_history.sql" },
        { version: "0204", name: "0204_news_source_health_states.sql" },
        { version: "0205", name: "0205_news_credential_status_worker_grant.sql" },
        { version: "0206", name: "0206_outbound_action_risk.sql" },
        // #2162 integrations foundation — owner-only connections with encrypted credential.
        { version: "0207", name: "0207_integration_connections.sql" },
        // #2175 Task 3 — per-connection in-burst duplicate-call suppression memory table.
        { version: "0208", name: "0208_integration_unsuppressed_tools.sql" },
        // #2175 Task 5 — one-time grandfathering for pre-existing over-threshold connections.
        { version: "0209", name: "0209_integration_group_derivation_grandfather.sql" },
        // #2175 Task 7 — call duration on the action audit log.
        { version: "0210", name: "0210_moss_audit_log_duration_ms.sql" },
        // #2175 Task 7 — audit outcome widened to record suppressed/refused calls.
        { version: "0211", name: "0211_moss_audit_log_outcome_widen_suppressed_refused.sql" },
        // #2208 — model rows record whether discovery or a person added them.
        { version: "0212", name: "0212_ai_configured_models_origin.sql" },
        { version: "0213", name: "0213_sports_reddit_sources.sql" },
        // 0214 — a model row records its provider release date, so the tier ladder can prefer it.
        { version: "0214", name: "0214_ai_configured_models_released_at.sql" },
        // #2239 — connector sync status slice 1: previous-run snapshot and trigger source.
        { version: "0215", name: "0215_connector_sync_previous_run.sql" },
        // #2236 slice 1 — the scratchpad's single owner-only table.
        { version: "0216", name: "0216_scratchpads.sql" },
        { version: "0217", name: "0217_sports_follows_source_team_id.sql" },
        // #2282 — News subreddit sources, fetch-host allowlist, workaround failure count.
        { version: "0218", name: "0218_news_source_kinds.sql" },
        // #2274 — the email thread judgement reads a whole thread by owner and thread id.
        { version: "0219", name: "0219_email_thread_lookup.sql" },
        // #2274 — email candidates carry proposed actions; one judgement record per thread.
        { version: "0220", name: "0220_commitment_email_items.sql" },
        // #2237 slice 2 — per-source photo rule and photo status on app.sports_custom_sources.
        { version: "0222", name: "0222_sports_source_photos.sql" },
        // Workshop projects own their durable feed; both arrive together.
        { version: "0223", name: "0223_workshop_projects.sql" },
        { version: "0224", name: "0224_workshop_project_feed.sql" },
        // #743 web push: subscriptions, delivery ledger, per-user push settings.
        { version: "0225", name: "0225_push_notifications.sql" },
        // #2267 — lets an owner invoke their own module draft's worker jobs.
        { version: "0226", name: "0226_module_kv_worker_owner_draft.sql" },
        // #2349 — the Workshop assistant replies to a saved project message.
        { version: "0227", name: "0227_workshop_project_feed_reply.sql" },
        // #2362 — Workshop projects rename in place and delete with their feed.
        { version: "0228", name: "0228_workshop_project_rename_delete.sql" },
        // #2453 R2.2-T01 — Calendar owns one saved day plan per actor and day.
        { version: "0229", name: "0229_day_plans.sql" },
        { version: "0229a", name: "0229a_day_plan_preserve_legacy.sql" },
        // #2453 R2.2-T01 correction — actual vs proposed placement, full intent,
        // idempotent operations, and composite ownership constraints.
        { version: "0230", name: "0230_day_plan_ownership.sql" },
        { version: "0231", name: "0231_day_plan_reconcile_storage.sql" },
        { version: "0232", name: "0232_day_plan_blank_legacy_notes.sql" },
        // R2.2-T03-R3 — a deleted task must stay distinguishable from "no task" in preview,
        // so the block keeps the task id as history instead of it being nulled out.
        {
          version: "0233",
          name: "0233_day_plan_block_task_soft_reference.sql"
        },
        // R2.2-T04A — one durable apply batch per actor, plan and idempotency key:
        // batch snapshot column, per-item records, and the batch header kind.
        {
          version: "0234",
          name: "0234_day_plan_apply_batch.sql"
        },
        // R2.2-T04B — one typed execution result per reserved apply item.
        {
          version: "0235",
          name: "0235_day_plan_apply_item_result.sql"
        },
        // R2.3-T06 — the scheduled briefing worker reserves automatic apply
        // batches: worker role INSERT and UPDATE on the four day-plan tables.
        {
          version: "0236",
          name: "0236_day_plan_worker_apply_grants.sql"
        },
        // R3.1-T08 — briefing definitions allow an explicit empty selected-tool list.
        {
          version: "0237",
          name: "0237_briefing_selected_tool_names_allow_empty.sql"
        },
        // #2560 — companion pair attempts and linked Mac devices.
        {
          version: "0238",
          name: "0238_companion_devices.sql"
        },
        // #2560 — a linked Mac remembers the pairing request that minted it, so a cancel
        // can take the credential with it.
        {
          version: "0239",
          name: "0239_companion_device_pair_attempt.sql"
        },
        // #2570 — Trail Marker focus judgments (platform table, owner-only).
        {
          version: "0240",
          name: "0240_focus_judgments.sql"
        },
        // #2586 — System One provider kind, so Jev can judge focus.
        {
          version: "0241",
          name: "0241_ai_provider_kind_system_one.sql"
        },
        // Briefings worker reads followed teams for the morning sports section.
        {
          version: "0242",
          name: "0242_sports_follows_worker_select.sql"
        },
        // #2636 — remembered sorting-model relevance answers (owner-only, seven-day TTL).
        {
          version: "0243",
          name: "0243_story_relevance_answer_cache.sql"
        },
        {
          version: "0244",
          name: "0244_email_refresh.sql"
        },
        // #2682 — the nightly worker-run purge job had no EXECUTE grant on the purge function.
        {
          version: "0245",
          name: "0245_moss_action_audit_purge_worker_grant.sql"
        },
        // #2716 — persist an ACP identity for CLI providers while retaining unsupported legacy rows.
        {
          version: "0246",
          name: "0246_ai_provider_acp_agent_id.sql"
        },
        // #2804 — count failed email analysis attempts so a poison message stops re-sending.
        {
          version: "0247",
          name: "0247_email_analysis_attempts.sql"
        },
        // #2804 — remember the Gmail change-history position so the backlog walk reads only changes.
        {
          version: "0248",
          name: "0248_connector_email_history_id.sql"
        },
        // #2804 — stamp when a thread judgement was last requested so unchanged mail is not re-sent.
        {
          version: "0249",
          name: "0249_email_judgement_requested_at.sql"
        },
        // #2844 — mark admin-created AI providers and models so other admins keep seeing them.
        {
          version: "0250",
          name: "0250_ai_admin_created_visibility.sql"
        },
        // #2868 — owner-only classifier shadow records with a fixed 7-day purge function.
        {
          version: "0251",
          name: "0251_chat_classifier_shadow_records.sql"
        },
        // #2881 — approved tool release eligibility gating the classifier gate's `on` state.
        {
          version: "0252",
          name: "0252_chat_classifier_release_eligibility.sql"
        },
        // #2884 classifier gate 2b.2 — owner storage for connected-tool classifier opt-in.
        {
          version: "0253",
          name: "0253_integration_classifier_settings.sql"
        },
        // #2889 — plan 3.6a: the admin-only, append-only model activity log.
        {
          version: "0254",
          name: "0254_moss_model_activity_log.sql"
        },
        // #2908 — keep shadow records forever; owner-only delete on request, no admin bypass.
        {
          version: "0255",
          name: "0255_chat_classifier_shadow_retention.sql"
        },
        // #2966 — app runtime reads proactive monitor state for the manual refresh cooldown.
        {
          version: "0256",
          name: "0256_proactive_monitor_state_app_read.sql"
        },
        // #2637 — 30-day focus judgment purge: age-bound maintenance policies and a worker-only
        // no-argument purge function.
        {
          version: "0257",
          name: "0257_focus_judgments_retention.sql"
        },
        // #2956 — owner lines, owner-only detail with 30-day expiry, purge function.
        {
          version: "0258",
          name: "0258_activity_owner_lines.sql"
        },
        // #2956 — turn link on the action audit log for the per-turn step join.
        {
          version: "0259",
          name: "0259_audit_log_turn_id.sql"
        },
        // #2956 round 3 — a detail row can never move to another line: the
        // immutability trigger also freezes activity_id.
        {
          version: "0260",
          name: "0260_activity_detail_no_reparent.sql"
        },
        // #2984 R2.1 — per-tool sort records and keep-out list on connected services.
        {
          version: "0268",
          name: "0268_integration_classifier_sort.sql"
        },
        // #2984 R2.1 — one-time conversion of old opt-in and reviewed-risk settings.
        {
          version: "0269",
          name: "0269_integration_classifier_sort_convert.sql"
        },
        // #2984 R2.2 — the sorting worker writes sort results; start-up sweep lists ids only.
        {
          version: "0270",
          name: "0270_integration_classifier_sort_worker.sql"
        },
        // #2984 R2.4 — one admin shadow review per classifier selection, kept as a record only.
        {
          version: "0271",
          name: "0271_chat_classifier_shadow_reviews.sql"
        },
        // #2984 R2.4 — the preparation worker writes prepared tools for its owner only.
        {
          version: "0272",
          name: "0272_integration_classifier_prepare_worker.sql"
        },
        // #2981 — unapplied Meetings branch sequence, kept in original dependency order.
        { version: "0273", name: "0273_meeting_records.sql" },
        { version: "0274", name: "0274_meeting_draft_delete.sql" },
        { version: "0275", name: "0275_meeting_transcript_batches.sql" },
        { version: "0276", name: "0276_meeting_chat_cleanup.sql" },
        { version: "0277", name: "0277_chat_surface_immutable.sql" },
        { version: "0278", name: "0278_meeting_outputs.sql" },
        { version: "0279", name: "0279_meeting_exports.sql" },
        { version: "0280", name: "0280_meeting_history.sql" },
        { version: "0281", name: "0281_memory_screen_source_kind.sql" },
        { version: "0282", name: "0282_backtrack_segments.sql" },
        { version: "0283", name: "0283_meeting_account_export.sql" },
        { version: "0284", name: "0284_meeting_capture.sql" },
        { version: "0287", name: "0287_companion_recording_capabilities.sql" },
        { version: "0288", name: "0288_meeting_recording_connections.sql" },
        { version: "0289", name: "0289_ai_read_action_approval.sql" },
        { version: "0291", name: "0291_chat_conversation_provenance.sql" },
        { version: "0292", name: "0292_meeting_minimal.sql" },
        { version: "0293", name: "0293_chat_automatic_action_reservations.sql" },
        { version: "0294", name: "0294_external_module_descriptor_approval.sql" },
        { version: "0295", name: "0295_meeting_capture_start_limits.sql" },
        { version: "0296", name: "0296_ai_action_origin_and_timeout.sql" },
        { version: "0297", name: "0297_chat_action_history_permissions.sql" },
        { version: "0298", name: "0298_ai_action_outcome_delivery.sql" },
        { version: "0299", name: "0299_main_chat.sql" },
        { version: "0300", name: "0300_goals_id_defaults.sql" },
        { version: "0301", name: "0301_superseded_by_set_null_on_delete.sql" },
        { version: "0302", name: "0302_module_kv_worker_export_select.sql" },
        { version: "0303", name: "0303_upgrade_check_worker_functions.sql" },
        { version: "0304", name: "0304_module_enablement_worker_user_select.sql" },
        { version: "0305", name: "0305_chat_summary_frontier.sql" },
        { version: "0306", name: "0306_chat_relative_reminders.sql" },
        { version: "0307", name: "0307_chat_summary_worker_publish.sql" },
        { version: "0308", name: "0308_chat_reminder_cancel.sql" },
        { version: "0309", name: "0309_chat_reminder_context_acknowledged.sql" },
        { version: "0310", name: "0310_chat_live_turns.sql" },
        { version: "0311", name: "0311_chat_local_clock_reminders.sql" },
        // #3146 — once-per-finding accounting for unsolicited email alerts.
        { version: "0312", name: "0312_proactive_email_finding_charges.sql" },
        { version: "0313", name: "0313_chat_reminder_controls.sql" },
        { version: "0314", name: "0314_chat_quiet_hours_allowances.sql" },
        { version: "0315", name: "0315_activity_fact_images.sql" },
        { version: "0316", name: "0316_clef_models_vision.sql" },
        { version: "0317", name: "0317_chat_reminder_edits.sql" },
        { version: "0318", name: "0318_chat_scheduled_reads.sql" },
        { version: "0319", name: "0319_chat_repeating_reminders.sql" },
        { version: "0320", name: "0320_chat_reminder_destinations.sql" },
        { version: "0321", name: "0321_chat_repeating_reads.sql" },
        { version: "0322", name: "0322_chat_responsibility_agreements.sql" },
        { version: "0323", name: "0323_chat_unread_messages.sql" },
        { version: "0324", name: "0324_chat_scheduled_read_attempts.sql" },
        { version: "0325", name: "0325_meeting_recording_imports.sql" },
        { version: "0326", name: "0326_meeting_import_summaries.sql" },
        { version: "0327", name: "0327_chat_voice_requests.sql" },
        { version: "0328", name: "0328_meeting_voice_recordings.sql" },
        { version: "0329", name: "0329_meeting_recording_uploads.sql" },
        { version: "0330", name: "0330_android_companion_linking.sql" },
        { version: "0331", name: "0331_outlook_browser_calendar.sql" },
        { version: "0332", name: "0332_connector_imap_gmail.sql" },
        { version: "0333", name: "0333_chat_automatic_voice_inputs.sql" },
        { version: "0334", name: "0334_module_page_confirmations.sql" },
        { version: "0335", name: "0335_meeting_recording_identity.sql" },
        { version: "0336", name: "0336_notes_managed_source_lifecycle.sql" },
        { version: "0337", name: "0337_notes_recording_contributions.sql" },
        { version: "0338", name: "0338_memory_managed_note_snapshots.sql" },
        { version: "0339", name: "0339_memory_recording_lineage.sql" },
        { version: "0340", name: "0340_notes_recording_cleanup.sql" },
        { version: "0341", name: "0341_memory_recording_cleanup.sql" },
        { version: "0342", name: "0342_chat_module_notices.sql" },
        { version: "0343", name: "0343_chat_heartbeat.sql" },
        { version: "0344", name: "0344_chat_heartbeat_unavailable_sources.sql" },
        { version: "0345", name: "0345_chat_heartbeat_worker_publish.sql" },
        { version: "0352", name: "0352_meeting_output_reservation_expiry.sql" },
        { version: "0353", name: "0353_integration_classifier_scan.sql" },
        { version: "0356", name: "0356_module_page_activity_surface.sql" },
        { version: "0357", name: "0357_diagnostic_log_records.sql" },
        { version: "0358", name: "0358_diagnostic_log_platform_text.sql" },
        { version: "0359", name: "0359_push_delivery_claims.sql" },
        { version: "0361", name: "0361_desktop_notification_receipts.sql" },
        { version: "0362", name: "0362_desktop_notifier_devices.sql" },
        { version: "0374", name: "0374_agent_chats.sql" },
        { version: "0375", name: "0375_agent_import.sql" },
        { version: "0376", name: "0376_connector_account_delete.sql" },
        { version: "0377", name: "0377_agent_chat_memory.sql" },
        { version: "0379", name: "0379_sign_up_owner_audit.sql" }
      ]);
    } finally {
      await client.end();
    }
  });

  it("exposes only the narrow bootstrap audit SECURITY DEFINER helper to app and auth runtime", async () => {
    const client = new Client({ connectionString: connectionStrings.bootstrap });

    await client.connect();
    try {
      const result = await client.query<{
        proname: string;
        prosecdef: boolean;
        owner: string;
        app_can_execute: boolean;
        auth_can_execute: boolean;
        worker_can_execute: boolean;
      }>(`
        SELECT p.proname,
               p.prosecdef,
               pg_get_userbyid(p.proowner) AS owner,
               has_function_privilege(
                 'jarvis_app_runtime',
                 p.oid,
                 'EXECUTE'
               ) AS app_can_execute,
               has_function_privilege(
                 'jarvis_auth_runtime',
                 p.oid,
                 'EXECUTE'
               ) AS auth_can_execute,
               has_function_privilege(
                 'jarvis_worker_runtime',
                 p.oid,
                 'EXECUTE'
               ) AS worker_can_execute
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'app'
          AND p.proname = 'record_bootstrap_owner_audit_event'
      `);

      expect(result.rows).toEqual([
        {
          proname: "record_bootstrap_owner_audit_event",
          prosecdef: true,
          owner: "jarvis_migration_owner",
          app_can_execute: true,
          auth_can_execute: true,
          worker_can_execute: false
        }
      ]);
    } finally {
      await client.end();
    }
  });

  it("keeps runtime roles from owning protected tables or bypassing RLS", async () => {
    const client = new Client({ connectionString: connectionStrings.bootstrap });

    await client.connect();
    try {
      const roles = await client.query<{
        rolname: string;
        rolsuper: boolean;
        rolbypassrls: boolean;
      }>(
        `
          SELECT rolname, rolsuper, rolbypassrls
          FROM pg_roles
          WHERE rolname IN ('jarvis_app_runtime', 'jarvis_worker_runtime')
          ORDER BY rolname
        `
      );

      const owner = await client.query<{ tableowner: string }>(
        `
          SELECT tableowner
          FROM pg_tables
          WHERE schemaname = 'app'
            AND tablename = 'rls_probe_items'
        `
      );

      expect(roles.rows).toEqual([
        { rolname: "jarvis_app_runtime", rolsuper: false, rolbypassrls: false },
        { rolname: "jarvis_worker_runtime", rolsuper: false, rolbypassrls: false }
      ]);
      expect(owner.rows[0]?.tableowner).toBe("jarvis_migration_owner");
    } finally {
      await client.end();
    }
  });

  it("confirms workspace/grant tables are absent after DROP migration", async () => {
    const client = new Client({ connectionString: connectionStrings.migration });
    await client.connect();
    try {
      const result = await client.query<{ table_name: string }>(
        `SELECT table_name FROM information_schema.tables
         WHERE table_schema = 'app'
           AND table_name IN ('workspaces','workspace_memberships','resource_grants')`
      );
      expect(result.rows).toHaveLength(0);
    } finally {
      await client.end();
    }
  });
});

describe("pgboss narrowed grants (#174)", () => {
  beforeAll(async () => {
    await resetFoundationDatabase();
  });

  it("jarvis_app_runtime cannot UPDATE pgboss.job after narrowing", async () => {
    const client = new Client({ connectionString: connectionStrings.bootstrap });
    await client.connect();
    try {
      const result = await client.query<{ has_privilege: boolean }>(
        `SELECT has_table_privilege('jarvis_app_runtime', 'pgboss.job', 'update') AS has_privilege`
      );
      expect(result.rows[0]?.has_privilege).toBe(false);
    } finally {
      await client.end();
    }
  });

  it("jarvis_worker_runtime can UPDATE pgboss.job after narrowing", async () => {
    const client = new Client({ connectionString: connectionStrings.bootstrap });
    await client.connect();
    try {
      const result = await client.query<{ has_privilege: boolean }>(
        `SELECT has_table_privilege('jarvis_worker_runtime', 'pgboss.job', 'update') AS has_privilege`
      );
      expect(result.rows[0]?.has_privilege).toBe(true);
    } finally {
      await client.end();
    }
  });

  it("jarvis_app_runtime can SELECT pgboss.queue (required for boss.send)", async () => {
    const client = new Client({ connectionString: connectionStrings.bootstrap });
    await client.connect();
    try {
      const result = await client.query<{ has_privilege: boolean }>(
        `SELECT has_table_privilege('jarvis_app_runtime', 'pgboss.queue', 'select') AS has_privilege`
      );
      expect(result.rows[0]?.has_privilege).toBe(true);
    } finally {
      await client.end();
    }
  });

  it("jarvis_app_runtime cannot DELETE from pgboss.job", async () => {
    const client = new Client({ connectionString: connectionStrings.bootstrap });
    await client.connect();
    try {
      const result = await client.query<{ has_privilege: boolean }>(
        `SELECT has_table_privilege('jarvis_app_runtime', 'pgboss.job', 'delete') AS has_privilege`
      );
      expect(result.rows[0]?.has_privilege).toBe(false);
    } finally {
      await client.end();
    }
  });
});

describe("chat_messages UPDATE grant revoked + policy narrowed (#134)", () => {
  beforeAll(async () => {
    await resetFoundationDatabase();
  });

  it("jarvis_app_runtime cannot UPDATE app.chat_messages after migration", async () => {
    const client = new Client({ connectionString: connectionStrings.bootstrap });
    await client.connect();
    try {
      const result = await client.query<{ has_privilege: boolean }>(
        `SELECT has_table_privilege('jarvis_app_runtime', 'app.chat_messages', 'update') AS has_privilege`
      );
      expect(result.rows[0]?.has_privilege).toBe(false);
    } finally {
      await client.end();
    }
  });

  it("never grants app DELETE or a synthetic-row deletion policy on chat messages", async () => {
    const client = new Client({ connectionString: connectionStrings.app });
    await client.connect();
    try {
      const privilege = await client.query<{ role: string; has_privilege: boolean }>(
        `SELECT current_user AS role,
                has_table_privilege(current_user, 'app.chat_messages', 'DELETE') AS has_privilege`
      );
      expect(privilege.rows).toEqual([{ role: "jarvis_app_runtime", has_privilege: false }]);
      const policy = await client.query<{ policyname: string }>(
        `SELECT policyname FROM pg_policies
         WHERE schemaname = 'app'
           AND tablename = 'chat_messages'
           AND policyname = 'chat_messages_action_history_delete'`
      );
      expect(policy.rows).toEqual([]);
    } finally {
      await client.end();
    }
  });

  it("limits app UPDATE to action metadata columns without restoring the former table grant", async () => {
    const client = new Client({ connectionString: connectionStrings.bootstrap });
    await client.connect();
    try {
      const columns = [
        "tool_metadata",
        "updated_at",
        "body",
        "role",
        "status",
        "model_metadata",
        "id",
        "thread_id",
        "owner_user_id",
        "created_at"
      ];
      const result = await client.query<{ column_name: string; allowed: boolean }>(
        `SELECT column_name, has_column_privilege('jarvis_app_runtime', 'app.chat_messages', column_name, 'UPDATE') AS allowed
         FROM unnest($1::text[]) WITH ORDINALITY AS column_list(column_name, position) ORDER BY position`,
        [columns]
      );
      expect(result.rows).toEqual(
        columns.map((column_name) => ({
          column_name,
          allowed: column_name === "tool_metadata" || column_name === "updated_at"
        }))
      );
    } finally {
      await client.end();
    }
  });

  it("chat_messages_update policy targets only jarvis_worker_runtime and keeps owner scoping", async () => {
    const client = new Client({ connectionString: connectionStrings.bootstrap });
    await client.connect();
    try {
      const result = await client.query<{
        roles: string[];
        qual: string | null;
        with_check: string | null;
      }>(
        `SELECT roles, qual, with_check
           FROM pg_policies
          WHERE schemaname = 'app'
            AND tablename = 'chat_messages'
            AND policyname = 'chat_messages_update'`
      );
      const policy = result.rows[0];
      expect(policy).toBeDefined();
      expect(policy?.roles).toContain("jarvis_worker_runtime");
      expect(policy?.roles).not.toContain("jarvis_app_runtime");
      // Postgres may print qualified form (app.current_actor_user_id) or unqualified.
      // The invariant: predicate is owner-scoped, NOT simply `true`.
      expect(policy?.qual).toContain("owner_user_id");
      expect(policy?.qual).toContain("current_actor_user_id()");
      expect(policy?.with_check).toContain("owner_user_id");
      expect(policy?.with_check).toContain("current_actor_user_id()");
    } finally {
      await client.end();
    }
  });
});
