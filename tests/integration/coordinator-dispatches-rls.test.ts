import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { randomUUID } from "node:crypto";
import pg from "pg";

import { connectionStrings, resetEmptyFoundationDatabase } from "./test-database.js";

const { Client } = pg;

const ownerA = "00000000-0000-4000-8000-000000008321";
const ownerB = "00000000-0000-4000-8000-000000008322";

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

let bootstrapClient: pg.Client;
let appClient: pg.Client;
let workerClient: pg.Client;

beforeAll(async () => {
  await resetEmptyFoundationDatabase();

  bootstrapClient = await connect(connectionStrings.bootstrap);
  for (const [id, email, name] of [
    [ownerA, "coord-rls-a@example.test", "Owner A"],
    [ownerB, "coord-rls-b@example.test", "Owner B"]
  ] as const) {
    await bootstrapClient.query(
      `INSERT INTO app.users (id, email, name, is_instance_admin, is_bootstrap_owner, status)
       VALUES ($1, $2, $3, true, false, 'active')`,
      [id, email, name]
    );
  }

  appClient = await connect(connectionStrings.app);
  workerClient = await connect(connectionStrings.worker);
});

afterAll(async () => {
  await Promise.allSettled(clients.map((client) => client.end()));
});

describe("0384_coordinator_dispatches RLS, dispatch_mode, and constraints", () => {
  const mainThreadA = randomUUID();
  const mainTurnA = randomUUID();
  const dispatchIdA = randomUUID();

  it("enables and forces RLS on all three coordinator tables", async () => {
    const result = await bootstrapClient.query<{
      relname: string;
      relrowsecurity: boolean;
      relforcerowsecurity: boolean;
    }>(
      `SELECT c.relname, c.relrowsecurity, c.relforcerowsecurity
         FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'app'
          AND c.relname IN (
            'coordinator_dispatches',
            'coordinator_task_state',
            'coordinator_space_state'
          )
        ORDER BY c.relname`
    );
    expect(result.rows).toEqual([
      { relname: "coordinator_dispatches", relrowsecurity: true, relforcerowsecurity: true },
      { relname: "coordinator_space_state", relrowsecurity: true, relforcerowsecurity: true },
      { relname: "coordinator_task_state", relrowsecurity: true, relforcerowsecurity: true }
    ]);
  });

  it("adds dispatch_mode to app.agent_spaces defaulting to off and enforces allowed values", async () => {
    const inserted = await asActor(appClient, ownerA, async (c) => {
      const r = await c.query<{ dispatch_mode: string }>(
        `INSERT INTO app.agent_spaces (owner_user_id, space_id, name)
         VALUES ($1, 'moss', 'Moss')
         RETURNING dispatch_mode`,
        [ownerA]
      );
      return r.rows[0]?.dispatch_mode;
    });
    expect(inserted).toBe("off");

    for (const mode of ["ask_first", "on", "off"]) {
      const updated = await asActor(appClient, ownerA, async (c) => {
        const r = await c.query<{ dispatch_mode: string }>(
          `UPDATE app.agent_spaces
              SET dispatch_mode = $2
            WHERE owner_user_id = $1 AND space_id = 'moss'
            RETURNING dispatch_mode`,
          [ownerA, mode]
        );
        return r.rows[0]?.dispatch_mode;
      });
      expect(updated).toBe(mode);
    }

    await expect(
      asActor(appClient, ownerA, async (c) => {
        await c.query(
          `UPDATE app.agent_spaces
              SET dispatch_mode = 'auto'
            WHERE owner_user_id = $1 AND space_id = 'moss'`,
          [ownerA]
        );
      })
    ).rejects.toMatchObject({ code: "23514" });
  });

  it("enforces owner-only RLS on all three tables for app and worker roles", async () => {
    await asActor(appClient, ownerA, async (c) => {
      await c.query(
        `INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at)
         VALUES ($1, $2, 'Main', false, 'drawer', true, now())`,
        [mainThreadA, ownerA]
      );
      await c.query(
        `INSERT INTO app.coordinator_dispatches
           (id, owner_user_id, main_thread_id, main_turn_id, space_id, target_chat_key, dispatch_kind, status)
         VALUES ($1, $2, $3, $4, 'moss', 'p:moss', 'message', 'sending')`,
        [dispatchIdA, ownerA, mainThreadA, mainTurnA]
      );
      await c.query(
        `UPDATE app.coordinator_dispatches
            SET status = 'sent', resolved_at = now()
          WHERE id = $1`,
        [dispatchIdA]
      );
    });

    await asActor(workerClient, ownerA, async (c) => {
      await c.query(
        `INSERT INTO app.coordinator_task_state
           (owner_user_id, space_id, task_ref, last_status, last_activity_at, activity_hash, notice, stall_notice)
         VALUES ($1, 'moss', 'JS-832', 'working', now(), 'abc123', 'none', 'none')`,
        [ownerA]
      );
      await c.query(
        `INSERT INTO app.coordinator_space_state
           (owner_user_id, space_id, offline_since, offline_notice)
         VALUES ($1, 'moss', now(), 'held')`,
        [ownerA]
      );
    });

    // Account B sees zero rows across all three tables on both app and worker roles.
    for (const client of [appClient, workerClient]) {
      const counts = await asActor(client, ownerB, async (c) => {
        const dispatches = await c.query("SELECT * FROM app.coordinator_dispatches");
        const taskState = await c.query("SELECT * FROM app.coordinator_task_state");
        const spaceState = await c.query("SELECT * FROM app.coordinator_space_state");
        return {
          dispatches: dispatches.rows.length,
          taskState: taskState.rows.length,
          spaceState: spaceState.rows.length
        };
      });
      expect(counts).toEqual({ dispatches: 0, taskState: 0, spaceState: 0 });
    }

    // Account B cannot forge rows owned by account A or reference account A's main thread.
    await expect(
      asActor(appClient, ownerB, async (c) => {
        await c.query(
          `INSERT INTO app.coordinator_dispatches
             (id, owner_user_id, main_thread_id, main_turn_id, space_id, dispatch_kind, status)
           VALUES ($1, $2, $3, $4, 'moss', 'message', 'sending')`,
          [randomUUID(), ownerB, mainThreadA, randomUUID()]
        );
      })
    ).rejects.toMatchObject({ code: "42501" });

    await expect(
      asActor(workerClient, ownerB, async (c) => {
        await c.query(
          `INSERT INTO app.coordinator_task_state
             (owner_user_id, space_id, task_ref, last_status, last_activity_at, activity_hash)
           VALUES ($1, 'moss', 'JS-999', 'working', now(), 'forged')`,
          [ownerA]
        );
      })
    ).rejects.toMatchObject({ code: "42501" });

    await expect(
      asActor(workerClient, ownerB, async (c) => {
        await c.query(
          `INSERT INTO app.coordinator_space_state (owner_user_id, space_id, offline_notice)
           VALUES ($1, 'moss', 'posted')`,
          [ownerA]
        );
      })
    ).rejects.toMatchObject({ code: "42501" });

    // Account A sees its own rows on both roles.
    for (const client of [appClient, workerClient]) {
      const counts = await asActor(client, ownerA, async (c) => {
        const dispatches = await c.query("SELECT * FROM app.coordinator_dispatches");
        const taskState = await c.query("SELECT * FROM app.coordinator_task_state");
        const spaceState = await c.query("SELECT * FROM app.coordinator_space_state");
        return {
          dispatches: dispatches.rows.length,
          taskState: taskState.rows.length,
          spaceState: spaceState.rows.length
        };
      });
      expect(counts).toEqual({ dispatches: 1, taskState: 1, spaceState: 1 });
    }
  });

  it("enforces check constraints on dispatch_kind, status, and notice columns", async () => {
    await expect(
      asActor(appClient, ownerA, async (c) => {
        await c.query(
          `INSERT INTO app.coordinator_dispatches
             (id, owner_user_id, main_thread_id, main_turn_id, space_id, dispatch_kind, status)
           VALUES ($1, $2, $3, $4, 'moss', 'delete', 'sending')`,
          [randomUUID(), ownerA, mainThreadA, randomUUID()]
        );
      })
    ).rejects.toMatchObject({ code: "23514" });

    await expect(
      asActor(appClient, ownerA, async (c) => {
        await c.query(
          `INSERT INTO app.coordinator_dispatches
             (id, owner_user_id, main_thread_id, main_turn_id, space_id, dispatch_kind, status)
           VALUES ($1, $2, $3, $4, 'moss', 'message', 'queued')`,
          [randomUUID(), ownerA, mainThreadA, randomUUID()]
        );
      })
    ).rejects.toMatchObject({ code: "23514" });

    await expect(
      asActor(workerClient, ownerA, async (c) => {
        await c.query(
          `INSERT INTO app.coordinator_task_state
             (owner_user_id, space_id, task_ref, last_status, last_activity_at, activity_hash, notice)
           VALUES ($1, 'moss', 'JS-2', 'ready', now(), 'h', 'sent')`,
          [ownerA]
        );
      })
    ).rejects.toMatchObject({ code: "23514" });

    await expect(
      asActor(workerClient, ownerA, async (c) => {
        await c.query(
          `INSERT INTO app.coordinator_space_state (owner_user_id, space_id, offline_notice)
           VALUES ($1, 'other', 'sent')`,
          [ownerA]
        );
      })
    ).rejects.toMatchObject({ code: "23514" });
  });

  it("cascades deletion when the owner user is removed", async () => {
    const tempUser = randomUUID();
    const tempThread = randomUUID();
    await bootstrapClient.query(
      `INSERT INTO app.users (id, email, name, is_instance_admin, is_bootstrap_owner, status)
       VALUES ($1, $2, 'Temp User', false, false, 'active')`,
      [tempUser, `coord-cascade-${tempUser}@example.test`]
    );
    await asActor(appClient, tempUser, async (c) => {
      await c.query(
        `INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at)
         VALUES ($1, $2, 'Main', false, 'drawer', true, now())`,
        [tempThread, tempUser]
      );
      await c.query(
        `INSERT INTO app.coordinator_dispatches
           (id, owner_user_id, main_thread_id, main_turn_id, space_id, dispatch_kind, status)
         VALUES ($1, $2, $3, $4, 'moss', 'stop', 'sent')`,
        [randomUUID(), tempUser, tempThread, randomUUID()]
      );
      await c.query(
        `INSERT INTO app.coordinator_task_state
           (owner_user_id, space_id, task_ref, last_status, last_activity_at, activity_hash)
         VALUES ($1, 'moss', 'JS-3', 'ready', now(), 'h3')`,
        [tempUser]
      );
      await c.query(
        `INSERT INTO app.coordinator_space_state (owner_user_id, space_id, offline_notice)
         VALUES ($1, 'moss', 'none')`,
        [tempUser]
      );
    });

    await bootstrapClient.query("DELETE FROM app.users WHERE id = $1", [tempUser]);

    for (const table of [
      "app.coordinator_dispatches",
      "app.coordinator_task_state",
      "app.coordinator_space_state"
    ]) {
      const r = await bootstrapClient.query<{ n: string }>(
        `SELECT count(*)::text AS n FROM ${table} WHERE owner_user_id = $1`,
        [tempUser]
      );
      expect(r.rows[0]?.n).toBe("0");
    }
  });

  it("proves negative controls: dropping the owner filter leaks to account B, and removing FORCE fails the catalog check", async () => {
    // Control 1: drop the owner policy and replace with an open policy -> account B reads account A's row.
    await bootstrapClient.query("BEGIN");
    try {
      await bootstrapClient.query(
        "DROP POLICY coordinator_dispatches_app ON app.coordinator_dispatches"
      );
      await bootstrapClient.query(
        "CREATE POLICY coordinator_dispatches_app ON app.coordinator_dispatches FOR ALL TO jarvis_app_runtime USING (true) WITH CHECK (true)"
      );
      await bootstrapClient.query("SET LOCAL ROLE jarvis_app_runtime");
      await bootstrapClient.query("SELECT set_config('app.actor_user_id', $1, true)", [ownerB]);
      const leaked = await bootstrapClient.query(
        "SELECT id FROM app.coordinator_dispatches WHERE id = $1",
        [dispatchIdA]
      );
      expect(leaked.rowCount).toBe(1);
    } finally {
      await bootstrapClient.query("ROLLBACK");
    }

    // Control 2: remove FORCE ROW LEVEL SECURITY -> pg_class reports relforcerowsecurity = false.
    await bootstrapClient.query("BEGIN");
    try {
      await bootstrapClient.query(
        "ALTER TABLE app.coordinator_dispatches NO FORCE ROW LEVEL SECURITY"
      );
      const r = await bootstrapClient.query<{ relforcerowsecurity: boolean }>(
        `SELECT c.relforcerowsecurity
           FROM pg_class c
           JOIN pg_namespace n ON n.oid = c.relnamespace
          WHERE n.nspname = 'app' AND c.relname = 'coordinator_dispatches'`
      );
      expect(r.rows[0]?.relforcerowsecurity).toBe(false);
    } finally {
      await bootstrapClient.query("ROLLBACK");
    }
  });
});
