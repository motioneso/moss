import { afterAll, beforeAll, describe, expect, it } from "vitest";
import pg from "pg";

import { getBuiltInModuleManifests } from "@moss/module-registry";

import { connectionStrings } from "./test-database.js";

const { Client } = pg;

/**
 * #801 Phase A cascade-truth integration test.
 *
 * The registration-time parity assertion (module-registry.test.ts) only checks that every
 * owned table appears in `dataLifecycle.deletion.tables` — it CANNOT verify the declared
 * `strategy: "cascade"` is actually true at the schema level (a declared-but-false cascade is
 * exactly the dangerous case the spec calls out: sports' `app.sports_follows` is the first
 * verified declaration). This test walks the real `pg_constraint` catalog to confirm each
 * declared cascade table has a genuine `ON DELETE CASCADE` foreign-key chain to `app.users`.
 */

let client: pg.Client;

beforeAll(async () => {
  client = new Client({ connectionString: connectionStrings.bootstrap });
  await client.connect();
});

afterAll(async () => {
  await client.end();
});

interface ForeignKeyEdge {
  readonly refSchema: string;
  readonly refTable: string;
  readonly onDeleteCascade: boolean;
}

async function outgoingForeignKeys(
  pgClient: pg.Client,
  schema: string,
  table: string
): Promise<readonly ForeignKeyEdge[]> {
  const result = await pgClient.query<{
    ref_schema: string;
    ref_table: string;
    confdeltype: string;
  }>(
    `SELECT ns2.nspname AS ref_schema, t2.relname AS ref_table, c.confdeltype
     FROM pg_constraint c
     JOIN pg_class t1 ON t1.oid = c.conrelid
     JOIN pg_namespace ns1 ON ns1.oid = t1.relnamespace
     JOIN pg_class t2 ON t2.oid = c.confrelid
     JOIN pg_namespace ns2 ON ns2.oid = t2.relnamespace
     WHERE ns1.nspname = $1 AND t1.relname = $2 AND c.contype = 'f'`,
    [schema, table]
  );
  return result.rows.map((row) => ({
    refSchema: row.ref_schema,
    refTable: row.ref_table,
    onDeleteCascade: row.confdeltype === "c"
  }));
}

/**
 * True iff `schema.table` has a chain of `ON DELETE CASCADE` foreign keys that terminates at
 * `app.users`. A non-cascade edge (RESTRICT/SET NULL/SET DEFAULT/NO ACTION) is not followed —
 * declaring cascade on a table whose only path to app.users is non-cascading must fail.
 */
async function hasCascadeChainToUsers(
  pgClient: pg.Client,
  qualifiedTable: string,
  visited: Set<string> = new Set()
): Promise<boolean> {
  if (visited.has(qualifiedTable)) return false;
  visited.add(qualifiedTable);

  const [schema, table] = qualifiedTable.split(".");
  if (!schema || !table) {
    throw new Error(`Expected "schema.table", got "${qualifiedTable}"`);
  }

  const edges = await outgoingForeignKeys(pgClient, schema, table);
  for (const edge of edges) {
    if (!edge.onDeleteCascade) continue;
    if (edge.refSchema === "app" && edge.refTable === "users") return true;
    const nextQualified = `${edge.refSchema}.${edge.refTable}`;
    if (await hasCascadeChainToUsers(pgClient, nextQualified, visited)) return true;
  }
  return false;
}

describe("dataLifecycle cascade-truth (#801 Phase A)", () => {
  it("every declared cascade table across built-in modules really cascades to app.users", async () => {
    const manifests = getBuiltInModuleManifests();
    const cascadeTables = manifests.flatMap((manifest) =>
      manifest.dataLifecycle?.deletion.strategy === "cascade"
        ? manifest.dataLifecycle.deletion.tables.map((entry) => ({
            moduleId: manifest.id,
            table: entry.table
          }))
        : []
    );

    // Sanity: this test is only meaningful if it actually exercises rows. Phase A migrated
    // wellness (4 tables) + sports (1 table) — fail loudly if that ever regresses to zero.
    expect(cascadeTables.length).toBeGreaterThan(0);

    const failures: string[] = [];
    for (const { moduleId, table } of cascadeTables) {
      const cascades = await hasCascadeChainToUsers(client, table);
      if (!cascades) {
        failures.push(
          `module "${moduleId}": "${table}" has no ON DELETE CASCADE chain to app.users`
        );
      }
    }
    expect(failures).toEqual([]);

    // Pin the concrete Phase A table set so a future refactor can't silently shrink coverage.
    const tableNames = cascadeTables.map((entry) => entry.table).sort();
    expect(tableNames).toEqual(
      [
        "app.agent_action_log",
        "app.agent_import_runs",
        "app.agent_imported_notes",
        "app.agent_links",
        "app.agent_message_sources",
        "app.agent_spaces",
        "app.agent_threads",
        "app.chat_automatic_action_reservations",
        "app.chat_classifier_release_eligibility",
        "app.chat_classifier_shadow_records",
        "app.chat_classifier_shadow_reviews",
        "app.chat_conversation_provenance",
        "app.chat_live_turns",
        "app.chat_messages",
        "app.chat_module_notices",
        "app.chat_module_notice_intents",
        "app.chat_reminder_quiet_allowances",
        "app.chat_reminder_quiet_proposals",
        "app.chat_responsibility_proposals",
        "app.chat_scheduled_reads",
        "app.chat_skills",
        "app.chat_threads",
        "app.chat_unread_messages",
        "app.chat_user_memory_settings",
        "app.chat_voice_requests",
        "app.coordinator_dispatches",
        "app.coordinator_space_state",
        "app.coordinator_task_state",
        "app.heartbeat_allowance_charges",
        "app.heartbeat_findings",
        "app.heartbeat_mutes",
        "app.heartbeat_occurrences",
        "app.heartbeat_settings",
        "app.heartbeat_source_checkpoints",
        "app.meeting_recording_voice_enablements",
        "app.meeting_recording_chunks",
        "app.wellness_checkins",
        "app.medications",
        "app.medication_logs",
        "app.wellness_therapy_notes",
        "app.sports_follows",
        // #1572 custom sports news sources by team and league.
        "app.sports_custom_sources",
        "app.sports_source_assignments",
        "app.sports_espn_source_assignments",
        "app.sports_policy_verdicts",
        "app.sports_headline_prefs",
        "app.notes_managed_actors",
        "app.notes_managed_sources",
        "app.notes_destination_bindings",
        "app.notes_recording_contributions",
        "app.notes_contribution_proposals",
        "app.notes_contribution_operations",
        // #3777 Memory declares its graph, legacy store and recording lineage lifecycle.
        "app.memory_chunks",
        "app.memory_links",
        "app.memory_file_index",
        "app.chat_memory_facts",
        "app.memory_entities",
        "app.memory_facts",
        "app.memory_episodes",
        "app.memory_fact_sources",
        "app.memory_aliases",
        "app.memory_search_documents",
        "app.memory_legacy_fact_migrations",
        "app.memory_conflict_groups",
        "app.memory_candidates",
        "app.memory_recording_fact_versions",
        "app.memory_recording_receipts",
        "app.memory_recording_proposals",
        "app.news_prefs",
        // #953 News Slice 1 personalization tables — all owner-keyed to app.users cascade.
        "app.news_custom_sources",
        "app.news_custom_topics",
        "app.news_source_exclusions",
        "app.news_compilation_snapshots",
        // #958 News Slice 2 owner-scoped refresh coordination and verdict cache.
        "app.news_refresh_state",
        "app.news_policy_verdicts",
        // #2005 News publisher credentials — cascade on the user and on the source.
        "app.news_source_credentials",
        // #2013 workflow run state — every table is owner-keyed and cascades with the user.
        "app.workflow_runs",
        "app.workflow_step_runs",
        "app.workflow_approvals",
        "app.workflow_artifacts",
        // #2162 integrations foundation — owner-keyed connections cascade with the user.
        "app.integration_connections",
        // #2236 scratchpad — one owner-keyed row per user, cascades with the user.
        "app.scratchpads",
        // #2981 meeting drafts and immutable note receipts cascade with their owner.
        "app.meeting_recording_imports",
        "app.meeting_records",
        // #3777 recording identity and manual entry retain the same owner-deletion chain.
        "app.meeting_recording_types",
        "app.meeting_recording_metadata",
        "app.meeting_manual_entries",
        "app.meeting_note_writes",
        "app.meeting_transcript_batches",
        "app.meeting_history_segments",
        "app.meeting_output_requests",
        "app.meeting_output_artifacts",
        "app.meeting_action_candidates",
        "app.meeting_export_receipts",
        "app.meeting_export_requests",
        // #2981 capture links, grants and receipts retain the same owner-deletion chain.
        "app.meeting_capture_links",
        "app.meeting_capture_grants",
        "app.meeting_capture_receipts",
        "app.meeting_capture_connections",
        "app.meeting_capture_start_cancellations",
        "app.meeting_capture_start_limits",
        "app.meeting_stop_summaries",
        // Workshop projects own their durable feed; both cascade with their owner.
        "app.workshop_projects",
        "app.workshop_project_feed",
        // #2638 Backtrack phase 2a — day-memory segments, preferences and the per-day
        // deletion ledger are all owner-keyed and cascade with the user.
        "app.backtrack_segments",
        "app.backtrack_preferences",
        "app.backtrack_deletions"
      ].sort()
    );
  });

  describe("RED: a declared-but-false cascade is caught", () => {
    const restrictTable = "cascade_truth_fixture_restrict";
    const cascadeTable = "cascade_truth_fixture_cascade";

    beforeAll(async () => {
      await client.query(
        `CREATE TABLE app.${cascadeTable} (
           id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
           owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE CASCADE
         )`
      );
      await client.query(
        `CREATE TABLE app.${restrictTable} (
           id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
           owner_user_id uuid NOT NULL REFERENCES app.users(id) ON DELETE RESTRICT
         )`
      );
    });

    afterAll(async () => {
      await client.query(`DROP TABLE IF EXISTS app.${restrictTable}`);
      await client.query(`DROP TABLE IF EXISTS app.${cascadeTable}`);
    });

    it("GREEN: a genuinely cascading fixture table passes", async () => {
      await expect(hasCascadeChainToUsers(client, `app.${cascadeTable}`)).resolves.toBe(true);
    });

    it("RED: a fixture table whose FK is ON DELETE RESTRICT fails the cascade-truth check", async () => {
      await expect(hasCascadeChainToUsers(client, `app.${restrictTable}`)).resolves.toBe(false);
    });
  });
});
