import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import pg from "pg";

import { connectionStrings, resetEmptyFoundationDatabase } from "./test-database.js";

const { Client } = pg;

const owner = "00000000-0000-4000-8000-000000008231";
const admin = "00000000-0000-4000-8000-000000008232";

const clients: pg.Client[] = [];

async function connect(connectionString: string): Promise<pg.Client> {
  const client = new Client({ connectionString });
  await client.connect();
  clients.push(client);
  return client;
}

async function asActor<T>(
  client: pg.Client,
  actorId: string,
  fn: (c: pg.Client) => Promise<T>
): Promise<T> {
  await client.query("BEGIN");
  try {
    await client.query("SELECT set_config('app.actor_user_id', $1, true)", [actorId]);
    const result = await fn(client);
    await client.query("COMMIT");
    return result;
  } catch (error) {
    await client.query("ROLLBACK");
    throw error;
  }
}

/** The account export's own query text, so the test runs what the server runs. */
function exportQuery(name: string): string {
  const source = readFileSync(
    new URL("../../rust-spike/host-jobs/src/export_sql.rs", import.meta.url),
    "utf8"
  );
  const found = new RegExp(`"${name}",\\s*r#"([\\s\\S]*?)"#`).exec(source);
  if (!found?.[1]) throw new Error(`no export query named ${name}`);
  return found[1];
}

let bootstrapClient: pg.Client;
let appClient: pg.Client;
let workerClient: pg.Client;

beforeAll(async () => {
  await resetEmptyFoundationDatabase();

  bootstrapClient = await connect(connectionStrings.bootstrap);
  for (const [id, email, name, isAdmin] of [
    [owner, "devices-owner@example.test", "Owner", false],
    [admin, "devices-admin@example.test", "Admin", true]
  ] as const) {
    await bootstrapClient.query(
      `INSERT INTO app.users (id, email, name, is_instance_admin, is_bootstrap_owner, status)
       VALUES ($1, $2, $3, $4, false, 'active')`,
      [id, email, name, isAdmin]
    );
  }

  appClient = await connect(connectionStrings.app);
  workerClient = await connect(connectionStrings.worker);

  await asActor(appClient, owner, async (c) => {
    await c.query(
      `INSERT INTO app.approved_devices
         (owner_user_id, label, device_kind, token_hash, session_id, state, approved_via, approved_at)
       VALUES ($1, 'Laptop', 'browser', sha256('cookie'), $2, 'approved', 'bootstrap', now())`,
      [owner, randomUUID()]
    );
    await c.query(
      `INSERT INTO app.agent_action_log (owner_user_id, action, target_kind, target_ref, outcome)
       VALUES ($1, 'device_approve', 'device', $2, 'done')`,
      [owner, randomUUID()]
    );
  });
});

afterAll(async () => {
  await Promise.allSettled(clients.map((client) => client.end()));
});

describe("approved devices and the agent action list are owner-only", () => {
  it("enables and forces RLS on both tables", async () => {
    const result = await bootstrapClient.query(
      `SELECT c.relname, c.relrowsecurity, c.relforcerowsecurity
         FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'app' AND c.relname IN ('approved_devices', 'agent_action_log')
        ORDER BY c.relname`
    );
    expect(result.rows).toEqual([
      { relname: "agent_action_log", relrowsecurity: true, relforcerowsecurity: true },
      { relname: "approved_devices", relrowsecurity: true, relforcerowsecurity: true }
    ]);
  });

  it("row 1: the owner reads their rows, and an admin reads and changes none", async () => {
    for (const client of [appClient, workerClient]) {
      for (const [actor, expected] of [
        [owner, 1],
        [admin, 0]
      ] as const) {
        const counts = await asActor(client, actor, async (c) => [
          (await c.query("SELECT id FROM app.approved_devices")).rowCount,
          (await c.query("SELECT id FROM app.agent_action_log")).rowCount
        ]);
        expect(counts).toEqual([expected, expected]);
      }
    }

    const changed = await asActor(appClient, admin, async (c) => [
      (await c.query("UPDATE app.approved_devices SET label = 'Taken'")).rowCount,
      (await c.query("UPDATE app.agent_action_log SET outcome = 'failed'")).rowCount
    ]);
    expect(changed).toEqual([0, 0]);

    await expect(
      asActor(appClient, admin, (c) =>
        c.query(`INSERT INTO app.agent_action_log (owner_user_id, action) VALUES ($1, 'send')`, [
          owner
        ])
      )
    ).rejects.toMatchObject({ code: "42501" });

    await expect(
      asActor(appClient, admin, (c) =>
        c.query(
          `INSERT INTO app.approved_devices
             (owner_user_id, label, device_kind, token_hash, session_id, state, code, expires_at)
           VALUES ($1, 'Planted', 'browser', decode(repeat('ab', 32), 'hex'),
                   gen_random_uuid(), 'pending', '123456', now() + interval '10 minutes')`,
          [owner]
        )
      )
    ).rejects.toMatchObject({ code: "42501" });
  });

  it("lets the app delete neither table and rewrite only an outcome", async () => {
    for (const statement of [
      "DELETE FROM app.approved_devices",
      "DELETE FROM app.agent_action_log",
      "UPDATE app.agent_action_log SET action = 'send'"
    ]) {
      await expect(asActor(appClient, owner, (c) => c.query(statement))).rejects.toMatchObject({
        code: "42501"
      });
    }
  });

  it("keeps message text out of the action list", async () => {
    await expect(
      asActor(appClient, owner, (c) =>
        c.query(
          `INSERT INTO app.agent_action_log (owner_user_id, action, target_kind, target_ref)
           VALUES ($1, 'send', 'chat', 'please restart the server')`,
          [owner]
        )
      )
    ).rejects.toMatchObject({ code: "23514" });
  });

  it("row 2: the worker reads no cookie hash, sign-in or code, and the export has none", async () => {
    for (const column of ["token_hash", "session_id", "code"]) {
      await expect(
        asActor(workerClient, owner, (c) => c.query(`SELECT ${column} FROM app.approved_devices`))
      ).rejects.toMatchObject({ code: "42501" });
    }

    const [devices, actions] = await asActor(workerClient, owner, async (c) => [
      (await c.query(exportQuery("approvedDevices"), [owner])).rows,
      (await c.query(exportQuery("agentActions"), [owner])).rows
    ]);
    expect(devices).toHaveLength(1);
    expect(actions).toHaveLength(1);
    const columns = Object.keys(devices?.[0] ?? {}).join(" ");
    expect(columns).not.toMatch(/token|hash|session|\bcode\b/i);
  });
});
