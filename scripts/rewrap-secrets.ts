/**
 * Operator script: re-encrypt every secret sealed with the connector or AI keyring (connector
 * and AI credentials, family keys, Brave key, push records) with the current key, then verify
 * that every row opens with the current keys alone.
 *
 * IMPORTANT: Stop the API and worker processes before running this script.
 * A concurrent token-refresh or credential-update can overwrite a rewrapped row
 * with stale plaintext if the application is running during the rewrap.
 *
 * Run this after rotating JARVIS_*_SECRET_KEY_ID to force-rewrap every row so
 * the old key can be retired from the keyring promptly. Safe to run multiple
 * times — it is idempotent (already-current envelopes get re-encrypted with
 * the same key, which is a no-op in practice).
 *
 * Usage:
 *   JARVIS_CONNECTOR_SECRET_KEY=... JARVIS_AI_SECRET_KEY=... \
 *   JARVIS_CONNECTOR_SECRET_KEYS='{"v1":"old"}' JARVIS_AI_SECRET_KEYS='{"v1":"old"}' \
 *   JARVIS_CONNECTOR_SECRET_KEY_ID=v2 JARVIS_AI_SECRET_KEY_ID=v2 \
 *   pnpm tsx scripts/rewrap-secrets.ts --confirm-owner-email <target's bootstrap owner email>
 *
 * --confirm-owner-email proves this run is pointed at the instance the operator thinks it is
 * (#1383) — the target's actual bootstrap-owner email, not a hardcoded fingerprint.
 *
 * See docs/operations/secret-key-rotation.md for the full runbook.
 */
import { randomUUID } from "node:crypto";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { createConnectorSecretCipher } from "@moss/connectors";
import {
  assertOperatorConfirmsTargetOwner,
  DataContextRunner,
  createDatabase,
  getMossDatabaseUrls,
  type MossDatabase
} from "@moss/db";
import type { Kysely } from "kysely";
import { createAiSecretCipher } from "@moss/ai";

import { rewrapAiKeyringStores, verifyCurrentKeyOnly } from "./rewrap-ai-keyring-stores.js";

export async function assertRewrapTargetIdentity(
  db: Kysely<MossDatabase>,
  confirmOwnerEmail: string | undefined
): Promise<void> {
  await assertOperatorConfirmsTargetOwner(db, confirmOwnerEmail);
}

function parseArgs(args: readonly string[]): { readonly confirmOwnerEmail?: string } {
  return { confirmOwnerEmail: readFlag(args, "--confirm-owner-email") };
}

function readFlag(args: readonly string[], name: string): string | undefined {
  const index = args.indexOf(name);

  if (index === -1) {
    return undefined;
  }

  const value = args[index + 1];
  if (!value) {
    throw new Error(`${name} requires a value`);
  }

  return value;
}

async function main(): Promise<void> {
  const args = parseArgs(process.argv.slice(2));
  const db = createDatabase({ connectionString: getMossDatabaseUrls().bootstrap });
  await assertRewrapTargetIdentity(db, args.confirmOwnerEmail);
  const connectorCipher = createConnectorSecretCipher();
  const aiCipher = createAiSecretCipher();
  const dataContext = new DataContextRunner(db);

  // Enumerate distinct owner user ids from both tables (root query, no RLS)
  const connectorOwners = await db
    .selectFrom("app.connector_accounts")
    .select("owner_user_id")
    .distinct()
    .execute();

  const connectorPendingOwners = await db
    .selectFrom("app.connector_oauth_pending")
    .select("owner_user_id")
    .distinct()
    .execute();

  const aiOwners = await db
    .selectFrom("app.ai_provider_configs")
    .select("owner_user_id")
    .distinct()
    .execute();

  const agentOwners = await db
    .selectFrom("app.ai_agent_users")
    .select("user_id")
    .distinct()
    .execute();

  const allUserIds = new Set<string>([
    ...connectorOwners.map((r) => r.owner_user_id),
    ...connectorPendingOwners.map((r) => r.owner_user_id),
    ...aiOwners.map((r) => r.owner_user_id),
    ...agentOwners.map((r) => r.user_id)
  ]);

  console.log(`Rewrapping secrets for ${allUserIds.size} user(s)…`);

  let connectorRewrapped = 0;
  let connectorPendingRewrapped = 0;
  let aiRewrapped = 0;
  let skipped = 0;

  for (const userId of allUserIds) {
    const accessContext = { actorUserId: userId, requestId: randomUUID() };

    await dataContext.withDataContext(accessContext, async (scopedDb) => {
      // Rewrap connector_accounts — FOR UPDATE locks rows against concurrent writes
      const connectorRows = await scopedDb.db
        .selectFrom("app.connector_accounts")
        .select(["id", "encrypted_secret"])
        .forUpdate()
        .execute();

      for (const row of connectorRows) {
        try {
          const envelope = connectorCipher.parseEnvelope(row.encrypted_secret);
          const plaintext = connectorCipher.decryptJson(envelope);
          const rewrapped = connectorCipher.encryptJson(plaintext);
          await scopedDb.db
            .updateTable("app.connector_accounts")
            .set({ encrypted_secret: rewrapped })
            .where("id", "=", row.id)
            .execute();
          connectorRewrapped++;
          console.log(`  connector_accounts row ${row.id} — rewrapped → keyId:${rewrapped.keyId}`);
        } catch (err) {
          skipped++;
          console.error(
            `  connector_accounts row ${row.id} SKIPPED: ${err instanceof Error ? err.message : String(err)}`
          );
        }
      }

      // Rewrap connector_oauth_pending
      const pendingRows = await scopedDb.db
        .selectFrom("app.connector_oauth_pending")
        .select(["id", "encrypted_secret"])
        .forUpdate()
        .execute();

      for (const row of pendingRows) {
        try {
          const envelope = connectorCipher.parseEnvelope(row.encrypted_secret);
          const plaintext = connectorCipher.decryptJson(envelope);
          const rewrapped = connectorCipher.encryptJson(plaintext);
          await scopedDb.db
            .updateTable("app.connector_oauth_pending")
            .set({ encrypted_secret: rewrapped })
            .where("id", "=", row.id)
            .execute();
          connectorPendingRewrapped++;
          console.log(
            `  connector_oauth_pending row ${row.id} — rewrapped → keyId:${rewrapped.keyId}`
          );
        } catch (err) {
          skipped++;
          console.error(
            `  connector_oauth_pending row ${row.id} SKIPPED: ${err instanceof Error ? err.message : String(err)}`
          );
        }
      }

      // Rewrap each person's agent sign-ins and secret settings
      for (const column of ["sealed_sign_in", "sealed_settings"] as const) {
        const agentRows = await scopedDb.db
          .selectFrom("app.ai_agent_users")
          .select(["user_id", "agent_id", column])
          .where(column, "is not", null)
          .forUpdate()
          .execute();

        for (const row of agentRows) {
          const stored = row[column];
          if (!stored) continue;
          try {
            const rewrapped = aiCipher.encryptJson(
              aiCipher.decryptJson(aiCipher.parseEnvelope(stored))
            );
            await scopedDb.db
              .updateTable("app.ai_agent_users")
              .set({ [column]: rewrapped })
              // Both halves of the key, because this connection is not limited to one owner.
              .where("user_id", "=", row.user_id)
              .where("agent_id", "=", row.agent_id)
              .execute();
            aiRewrapped++;
            console.log(`  ai_agent_users ${column} rewrapped → keyId:${rewrapped.keyId}`);
          } catch (err) {
            skipped++;
            console.error(
              `  ai_agent_users ${column} SKIPPED: ${err instanceof Error ? err.message : String(err)}`
            );
          }
        }
      }

      // Rewrap ai_provider_configs
      const aiRows = await scopedDb.db
        .selectFrom("app.ai_provider_configs")
        .select(["id", "encrypted_credential"])
        .where("encrypted_credential", "is not", null)
        .forUpdate()
        .execute();

      for (const row of aiRows) {
        if (!row.encrypted_credential) continue;
        try {
          const envelope = aiCipher.parseEnvelope(row.encrypted_credential);
          const plaintext = aiCipher.decryptJson(envelope);
          const rewrapped = aiCipher.encryptJson(plaintext);
          await scopedDb.db
            .updateTable("app.ai_provider_configs")
            .set({ encrypted_credential: rewrapped })
            .where("id", "=", row.id)
            .execute();
          aiRewrapped++;
          console.log(`  ai_provider_configs row ${row.id} — rewrapped → keyId:${rewrapped.keyId}`);
        } catch (err) {
          skipped++;
          console.error(
            `  ai_provider_configs row ${row.id} SKIPPED: ${err instanceof Error ? err.message : String(err)}`
          );
        }
      }
    });
  }

  const skippedSuffix = skipped > 0 ? ` — ${skipped} row(s) SKIPPED (check errors above)` : "";
  console.log(
    `Done. Rewrapped: ${connectorRewrapped} connector_accounts, ` +
      `${connectorPendingRewrapped} connector_oauth_pending, ` +
      `${aiRewrapped} ai_provider_configs${skippedSuffix}.`
  );

  // Instance-wide stores sealed with the AI keyring (family keys, Brave key, push records).
  for (const result of await rewrapAiKeyringStores(db, aiCipher)) {
    console.log(`  ${result.store}: ${result.rewrapped} rewrapped`);
    for (const failure of result.failures) {
      skipped++;
      console.error(`  SKIPPED ${failure}`);
    }
  }
  if (skipped > 0) process.exit(1);

  // A rewrapped count is not proof. Require every sealed row to open with the current keys alone.
  const verification = await verifyCurrentKeyOnly(db);
  if (verification.failures.length > 0) {
    for (const failure of verification.failures) console.error(`  NOT READABLE ${failure}`);
    console.error(
      `${verification.failures.length} of ${verification.checked} row(s) do not open with the ` +
        `current keys alone. DO NOT retire the old keys.`
    );
    process.exit(1);
  }
  console.log(
    `Verified: all ${verification.checked} sealed row(s) open with the current keys alone. ` +
      `The old keys can be retired.`
  );

  await db.destroy();
}

// Run only when executed directly (`tsx scripts/rewrap-secrets.ts`) — mirrors the guard
// convention of the other operator scripts. Without this, importing assertRewrapTargetIdentity
// for tests would also trigger a live rewrap run as a side effect of module evaluation.
const isThisModuleEntry =
  import.meta.url.endsWith("rewrap-secrets.ts") || import.meta.url.endsWith("rewrap-secrets.js");
if (
  isThisModuleEntry &&
  process.argv[1] &&
  fileURLToPath(import.meta.url) === resolve(process.argv[1])
) {
  await main().catch((err: unknown) => {
    console.error("rewrap-secrets failed:", err instanceof Error ? err.message : err);
    process.exit(1);
  });
}
