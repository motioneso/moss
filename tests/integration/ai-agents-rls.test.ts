// Row rules and key rotation for the agent tables (0380). Requires an isolated gate database;
// run via the verify-gate skill.
import { execFileSync } from "node:child_process";

import { createAiSecretCipher } from "@moss/ai";
import { createDatabase } from "@moss/db";
import pg from "pg";
import { afterAll, beforeAll, describe, expect, it } from "vitest";

import { verifyCurrentKeyOnly } from "../../scripts/rewrap-ai-keyring-stores.js";
import { aiAgentUsersQuery } from "../../packages/settings/src/data-export-queries.js";
import { connectionStrings, resetEmptyFoundationDatabase } from "./test-database.js";

const admin = "00000000-0000-4000-8000-000000003801";
const member = "00000000-0000-4000-8000-000000003802";
const left = "00000000-0000-4000-8000-000000003803";

const rotatedEnv: NodeJS.ProcessEnv = {
  JARVIS_AI_SECRET_KEY: "new-ai-secret-for-agent-test-0123456789",
  JARVIS_AI_SECRET_KEY_ID: "v2",
  JARVIS_AI_SECRET_KEYS: JSON.stringify({ v1: "old-ai-secret-for-agent-test-0123456789" })
};
const oldEnv: NodeJS.ProcessEnv = {
  JARVIS_AI_SECRET_KEY: "old-ai-secret-for-agent-test-0123456789",
  JARVIS_AI_SECRET_KEY_ID: "v1"
};

let bootstrap: pg.Client;
let app: pg.Client;

async function asActor<T>(actor: string, fn: () => Promise<T>): Promise<T> {
  await app.query("BEGIN");
  try {
    await app.query("SELECT set_config('app.actor_user_id', $1, true)", [actor]);
    const result = await fn();
    await app.query("COMMIT");
    return result;
  } catch (error) {
    await app.query("ROLLBACK");
    throw error;
  }
}

const addAgent = (id: string) =>
  app.query(
    "INSERT INTO app.ai_agents (id, name, source, program) VALUES ($1, $1, 'built_in', '/x')",
    [id]
  );

beforeAll(async () => {
  await resetEmptyFoundationDatabase();
  bootstrap = new pg.Client({ connectionString: connectionStrings.bootstrap });
  app = new pg.Client({ connectionString: connectionStrings.app });
  await bootstrap.connect();
  await app.connect();
  for (const [id, email, isAdmin, status] of [
    [admin, "agent-admin@example.test", true, "active"],
    [member, "agent-member@example.test", false, "active"],
    [left, "agent-left@example.test", false, "deactivated"]
  ] as const) {
    await bootstrap.query(
      `INSERT INTO app.users (id, email, name, is_instance_admin, is_bootstrap_owner, status)
       VALUES ($1, $2, $2, $3, $3, $4)`,
      [id, email, isAdmin, status]
    );
  }
});

afterAll(async () => {
  await Promise.allSettled([bootstrap.end(), app.end()]);
});

describe("0380 agent tables", () => {
  it("forces row rules on both tables", async () => {
    const result = await bootstrap.query(
      `SELECT relname FROM pg_class
        WHERE relname IN ('ai_agents', 'ai_agent_users')
          AND relrowsecurity AND relforcerowsecurity`
    );
    expect(result.rowCount).toBe(2);
  });

  it("lets administrators write agents and active accounts read them", async () => {
    await asActor(admin, () => addAgent("goose"));
    await expect(asActor(member, () => addAgent("mine"))).rejects.toThrow(/row-level security/);
    await asActor(member, async () => {
      expect((await app.query("SELECT id FROM app.ai_agents")).rowCount).toBe(1);
      expect((await app.query("UPDATE app.ai_agents SET program = '/evil'")).rowCount).toBe(0);
      expect((await app.query("DELETE FROM app.ai_agents")).rowCount).toBe(0);
    });
    await asActor(left, async () => {
      expect((await app.query("SELECT id FROM app.ai_agents")).rowCount).toBe(0);
    });
  });

  it("keeps each person's agent state to that person, administrators included", async () => {
    const insert = (user: string) =>
      app.query("INSERT INTO app.ai_agent_users (agent_id, user_id) VALUES ('goose', $1)", [user]);
    await asActor(member, () => insert(member));
    await expect(asActor(admin, () => insert(left))).rejects.toThrow(/row-level security/);
    await asActor(admin, async () => {
      expect((await app.query("SELECT 1 FROM app.ai_agent_users")).rowCount).toBe(0);
      expect((await app.query("UPDATE app.ai_agent_users SET chosen_model = 'x'")).rowCount).toBe(
        0
      );
      expect((await app.query("DELETE FROM app.ai_agent_users")).rowCount).toBe(0);
    });
    await asActor(member, async () => {
      expect((await app.query("SELECT 1 FROM app.ai_agent_users")).rowCount).toBe(1);
    });
  });

  it("lets the worker read only the acting person's rows, and write nothing", async () => {
    const worker = new pg.Client({ connectionString: connectionStrings.worker });
    await worker.connect();
    try {
      const count = async (actor: string) => {
        await worker.query("BEGIN");
        await worker.query("SELECT set_config('app.actor_user_id', $1, true)", [actor]);
        const result = await worker.query("SELECT 1 FROM app.ai_agent_users");
        await worker.query("COMMIT");
        return result.rowCount;
      };
      expect(await count(member)).toBe(1);
      expect(await count(admin)).toBe(0);
      await expect(worker.query("DELETE FROM app.ai_agent_users")).rejects.toThrow(
        /permission denied/
      );
    } finally {
      await worker.end();
    }
  });

  it("rotates each person's sealed values and leaves them out of exports", async () => {
    const seal = (owner: string) =>
      JSON.stringify(createAiSecretCipher(oldEnv).encryptJson({ owner }));
    await bootstrap.query("DELETE FROM app.ai_agent_users");
    for (const owner of [admin, member]) {
      await bootstrap.query(
        `INSERT INTO app.ai_agent_users (agent_id, user_id, sealed_sign_in, sealed_settings)
         VALUES ('goose', $1, $2::jsonb, $2::jsonb)`,
        [owner, seal(owner)]
      );
    }

    const db = createDatabase({ connectionString: connectionStrings.bootstrap });
    try {
      const before = await verifyCurrentKeyOnly(db, rotatedEnv);
      expect(before.failures).toHaveLength(4);

      execFileSync(
        "pnpm",
        ["tsx", "scripts/rewrap-secrets.ts", "--confirm-owner-email", "agent-admin@example.test"],
        { env: { ...process.env, ...rotatedEnv }, stdio: "pipe" }
      );

      expect((await verifyCurrentKeyOnly(db, rotatedEnv)).failures).toEqual([]);
      const cipher = createAiSecretCipher(rotatedEnv);
      const rows = await bootstrap.query(
        "SELECT user_id, sealed_sign_in, sealed_settings FROM app.ai_agent_users"
      );
      for (const row of rows.rows) {
        for (const stored of [row.sealed_sign_in, row.sealed_settings]) {
          expect(cipher.decryptJson(cipher.parseEnvelope(stored))).toEqual({ owner: row.user_id });
        }
      }

      const exported = (await aiAgentUsersQuery(member).execute(db)).rows;
      expect(exported).toHaveLength(1);
      expect(exported[0]).toMatchObject({ hasSignIn: true, hasSecretSettings: true });
      expect(JSON.stringify(exported)).not.toContain("ciphertext");
    } finally {
      await db.destroy();
    }
  });
});
