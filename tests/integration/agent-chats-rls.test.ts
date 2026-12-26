import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { randomUUID } from "node:crypto";
import pg from "pg";

import { connectionStrings, resetEmptyFoundationDatabase } from "./test-database.js";

const { Client } = pg;

const ownerA = "00000000-0000-4000-8000-000000007241";
const ownerB = "00000000-0000-4000-8000-000000007242";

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
  for (const [id, email, name, isAdmin] of [
    [ownerA, "agent-rls-a@example.test", "Owner A", true],
    [ownerB, "agent-rls-b@example.test", "Owner B", true]
  ] as const) {
    await bootstrapClient.query(
      `INSERT INTO app.users (id, email, name, is_instance_admin, is_bootstrap_owner, status)
       VALUES ($1, $2, $3, $4, false, 'active')`,
      [id, email, name, isAdmin]
    );
  }

  appClient = await connect(connectionStrings.app);
  workerClient = await connect(connectionStrings.worker);
});

afterAll(async () => {
  await Promise.allSettled(clients.map((client) => client.end()));
});

describe("0374_agent_chats RLS, link lookup, share guard and worker inserts", () => {
  const agentThreadA = randomUUID();
  const agentMessageA = randomUUID();
  const drawerThreadA = randomUUID();

  it("enables and forces RLS on all four agent tables", async () => {
    const result = await bootstrapClient.query<{
      relname: string;
      relrowsecurity: boolean;
      relforcerowsecurity: boolean;
    }>(
      `SELECT c.relname, c.relrowsecurity, c.relforcerowsecurity
         FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'app'
          AND c.relname IN ('agent_links', 'agent_spaces', 'agent_threads', 'agent_message_sources')
        ORDER BY c.relname`
    );
    expect(result.rows).toEqual([
      { relname: "agent_links", relrowsecurity: true, relforcerowsecurity: true },
      { relname: "agent_message_sources", relrowsecurity: true, relforcerowsecurity: true },
      { relname: "agent_spaces", relrowsecurity: true, relforcerowsecurity: true },
      { relname: "agent_threads", relrowsecurity: true, relforcerowsecurity: true }
    ]);
  });

  it("stores one link, exposes it via app.agent_link_owner() to app runtime only, and blocks a second link", async () => {
    await asActor(appClient, ownerA, async (c) => {
      await c.query(
        `INSERT INTO app.agent_links (owner_user_id, backend, backend_version)
         VALUES ($1, 'herdr-service', '3.1.0')`,
        [ownerA]
      );
    });

    // App role sees ownerA through app.agent_link_owner() even when acting as another user.
    const lookup = await asActor(appClient, ownerB, async (c) => {
      const r = await c.query<{ owner: string | null }>("SELECT app.agent_link_owner() AS owner");
      return r.rows[0]?.owner ?? null;
    });
    expect(lookup).toBe(ownerA);

    // Worker role cannot execute app.agent_link_owner().
    await expect(
      asActor(workerClient, ownerA, async (c) => {
        await c.query("SELECT app.agent_link_owner()");
      })
    ).rejects.toThrow(/permission denied/i);

    // A second account's insert violates agent_links_single (23505) and leaves the link unchanged.
    await expect(
      asActor(appClient, ownerB, async (c) => {
        await c.query(
          `INSERT INTO app.agent_links (owner_user_id, backend, backend_version)
           VALUES ($1, 'herdr-service', '3.1.0')`,
          [ownerB]
        );
      })
    ).rejects.toMatchObject({ code: "23505" });

    const stillOwnerA = await asActor(appClient, ownerA, async (c) => {
      const r = await c.query<{ owner: string | null }>("SELECT app.agent_link_owner() AS owner");
      return r.rows[0]?.owner ?? null;
    });
    expect(stillOwnerA).toBe(ownerA);
  });

  it("lets the worker insert agent threads and messages for its actor, and refuses another owner", async () => {
    await asActor(workerClient, ownerA, async (c) => {
      await c.query(
        `INSERT INTO app.agent_spaces (owner_user_id, space_id, name, learn_facts)
         VALUES ($1, 'space-a', 'Space A', false)`,
        [ownerA]
      );
      await c.query(
        `INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at)
         VALUES ($1, $2, 'Coordinator', false, 'agent', false, now())`,
        [agentThreadA, ownerA]
      );
      await c.query(
        `INSERT INTO app.agent_threads (thread_id, owner_user_id, chat_key, space_id, task_ref, kind)
         VALUES ($1, $2, 'p:space-a', 'space-a', NULL, 'coordinator')`,
        [agentThreadA, ownerA]
      );
      await c.query(
        `INSERT INTO app.chat_messages (id, thread_id, owner_user_id, role, status, body, model_metadata)
         VALUES ($1, $2, $3, 'assistant', 'stored', 'Ready to help.', '{"origin":{"version":1,"kind":"coordinator"}}'::jsonb)`,
        [agentMessageA, agentThreadA, ownerA]
      );
      await c.query(
        `INSERT INTO app.agent_message_sources (owner_user_id, thread_id, source, source_id, message_id)
         VALUES ($1, $2, 'service', 'msg-1', $3)`,
        [ownerA, agentThreadA, agentMessageA]
      );
    });

    // Worker acting as ownerB cannot insert an agent thread or message owned by ownerA.
    await expect(
      asActor(workerClient, ownerB, async (c) => {
        await c.query(
          `INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at)
           VALUES ($1, $2, 'Forged', false, 'agent', false, now())`,
          [randomUUID(), ownerA]
        );
      })
    ).rejects.toMatchObject({ code: "42501" });

    // Worker acting as ownerB cannot see ownerA's thread (RLS hides it in trigger check).
    await expect(
      asActor(workerClient, ownerB, async (c) => {
        await c.query(
          `INSERT INTO app.chat_messages (id, thread_id, owner_user_id, role, status, body, model_metadata)
           VALUES ($1, $2, $3, 'assistant', 'stored', 'Forged', '{"origin":{"version":1,"kind":"agent"}}'::jsonb)`,
          [randomUUID(), agentThreadA, ownerB]
        );
      })
    ).rejects.toThrow(/chat message thread does not exist|row-level security/i);

    // Worker acting as ownerB cannot insert a message stamped with ownerA even on its own agent thread.
    const agentThreadB = randomUUID();
    await asActor(workerClient, ownerB, async (c) => {
      await c.query(
        `INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at)
         VALUES ($1, $2, 'Own Agent Thread', false, 'agent', false, now())`,
        [agentThreadB, ownerB]
      );
    });
    await expect(
      asActor(workerClient, ownerB, async (c) => {
        await c.query(
          `INSERT INTO app.chat_messages (id, thread_id, owner_user_id, role, status, body, model_metadata)
           VALUES ($1, $2, $3, 'assistant', 'stored', 'Forged owner', '{"origin":{"version":1,"kind":"agent"}}'::jsonb)`,
          [randomUUID(), agentThreadB, ownerA]
        );
      })
    ).rejects.toMatchObject({ code: "42501" });

    // Worker cannot insert an agent message with an unlisted origin kind.
    await expect(
      asActor(workerClient, ownerA, async (c) => {
        await c.query(
          `INSERT INTO app.chat_messages (id, thread_id, owner_user_id, role, status, body, model_metadata)
           VALUES ($1, $2, $3, 'assistant', 'stored', 'Bad origin', '{"origin":{"version":1,"kind":"forged"}}'::jsonb)`,
          [randomUUID(), agentThreadA, ownerA]
        );
      })
    ).rejects.toMatchObject({ code: "42501" });
  });

  it("hides all of account A's agent rows from account B under RLS", async () => {
    for (const client of [appClient, workerClient]) {
      const counts = await asActor(client, ownerB, async (c) => {
        const links = await c.query("SELECT * FROM app.agent_links");
        const spaces = await c.query("SELECT * FROM app.agent_spaces");
        const threads = await c.query("SELECT * FROM app.agent_threads");
        const sources = await c.query("SELECT * FROM app.agent_message_sources");
        return {
          links: links.rows.length,
          spaces: spaces.rows.length,
          threads: threads.rows.length,
          sources: sources.rows.length
        };
      });
      expect(counts).toEqual({ links: 0, spaces: 0, threads: 0, sources: 0 });
    }

    // Account A sees its own rows.
    const countsA = await asActor(appClient, ownerA, async (c) => {
      const links = await c.query("SELECT * FROM app.agent_links");
      const spaces = await c.query("SELECT * FROM app.agent_spaces");
      const threads = await c.query("SELECT * FROM app.agent_threads");
      const sources = await c.query("SELECT * FROM app.agent_message_sources");
      return {
        links: links.rows.length,
        spaces: spaces.rows.length,
        threads: threads.rows.length,
        sources: sources.rows.length
      };
    });
    expect(countsA).toEqual({ links: 1, spaces: 1, threads: 1, sources: 1 });
  });

  it("refuses any share insert or retarget update against an agent thread", async () => {
    // Owner A tries to share their own agent thread -> refused by trigger.
    await expect(
      asActor(appClient, ownerA, async (c) => {
        await c.query(
          `INSERT INTO app.shares (resource_type, resource_id, owner_user_id, grantee_user_id, level)
           VALUES ('chat_thread', $1, $2, $3, 'view')`,
          [agentThreadA, ownerA, ownerB]
        );
      })
    ).rejects.toThrow(/agent chat threads cannot be shared/i);

    // Owner B tries to forge a share targeting Owner A's agent thread -> refused by SECURITY DEFINER trigger.
    await expect(
      asActor(appClient, ownerB, async (c) => {
        await c.query(
          `INSERT INTO app.shares (resource_type, resource_id, owner_user_id, grantee_user_id, level)
           VALUES ('chat_thread', $1, $2, $3, 'view')`,
          [agentThreadA, ownerB, ownerA]
        );
      })
    ).rejects.toThrow(/agent chat threads cannot be shared/i);

    // Sharing a normal drawer thread still succeeds, and retargeting it to an agent thread raises.
    const shareId = await asActor(appClient, ownerA, async (c) => {
      await c.query(
        `INSERT INTO app.chat_threads (id, owner_user_id, title, incognito, surface, is_main, last_active_at)
         VALUES ($1, $2, 'Drawer', false, 'drawer', false, now())`,
        [drawerThreadA, ownerA]
      );
      const inserted = await c.query<{ id: string }>(
        `INSERT INTO app.shares (resource_type, resource_id, owner_user_id, grantee_user_id, level)
         VALUES ('chat_thread', $1, $2, $3, 'view')
         RETURNING id`,
        [drawerThreadA, ownerA, ownerB]
      );
      return inserted.rows[0]!.id;
    });

    await expect(
      asActor(appClient, ownerA, async (c) => {
        await c.query(`UPDATE app.shares SET resource_id = $1 WHERE id = $2`, [
          agentThreadA,
          shareId
        ]);
      })
    ).rejects.toThrow(/agent chat threads cannot be shared/i);
  });
});

describe("0375_agent_import RLS and owner isolation", () => {
  it("enables and forces RLS on agent_import_runs and agent_imported_notes", async () => {
    const result = await bootstrapClient.query<{
      relname: string;
      relrowsecurity: boolean;
      relforcerowsecurity: boolean;
    }>(
      `SELECT c.relname, c.relrowsecurity, c.relforcerowsecurity
         FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'app'
          AND c.relname IN ('agent_import_runs', 'agent_imported_notes')
        ORDER BY c.relname`
    );
    expect(result.rows).toEqual([
      { relname: "agent_import_runs", relrowsecurity: true, relforcerowsecurity: true },
      { relname: "agent_imported_notes", relrowsecurity: true, relforcerowsecurity: true }
    ]);
  });

  it("isolates import runs and imported notes per owner for both app and worker roles", async () => {
    const runIdA = await asActor(appClient, ownerA, async (c) => {
      const inserted = await c.query<{ id: string }>(
        `INSERT INTO app.agent_import_runs (owner_user_id, state, import_notes, counts)
         VALUES ($1, 'running', true, '{"chats":1}'::jsonb)
         RETURNING id`,
        [ownerA]
      );
      return inserted.rows[0]!.id;
    });

    await asActor(workerClient, ownerA, async (c) => {
      await c.query(
        `UPDATE app.agent_import_runs
         SET state = 'done', counts = '{"chats":1,"notes":1}'::jsonb, finished_at = now()
         WHERE id = $1`,
        [runIdA]
      );
      await c.query(
        `INSERT INTO app.agent_imported_notes (owner_user_id, space_id, note_id, vault_path)
         VALUES ($1, 'space-a', 'note-1', 'Agents/space-a/note-1.md')`,
        [ownerA]
      );
    });

    // Account B sees zero rows for both roles.
    for (const client of [appClient, workerClient]) {
      const counts = await asActor(client, ownerB, async (c) => {
        const runs = await c.query("SELECT * FROM app.agent_import_runs");
        const notes = await c.query("SELECT * FROM app.agent_imported_notes");
        return { runs: runs.rows.length, notes: notes.rows.length };
      });
      expect(counts).toEqual({ runs: 0, notes: 0 });
    }

    // Account B cannot insert or update rows owned by Account A under either role.
    for (const client of [appClient, workerClient]) {
      await expect(
        asActor(client, ownerB, async (c) => {
          await c.query(
            `INSERT INTO app.agent_import_runs (owner_user_id, state, import_notes)
             VALUES ($1, 'running', false)`,
            [ownerA]
          );
        })
      ).rejects.toMatchObject({ code: "42501" });

      await expect(
        asActor(client, ownerB, async (c) => {
          await c.query(
            `INSERT INTO app.agent_imported_notes (owner_user_id, space_id, note_id, vault_path)
             VALUES ($1, 'space-a', 'forged', 'Agents/space-a/forged.md')`,
            [ownerA]
          );
        })
      ).rejects.toMatchObject({ code: "42501" });

      const updated = await asActor(client, ownerB, async (c) => {
        const r = await c.query(`UPDATE app.agent_import_runs SET state = 'paused' WHERE id = $1`, [
          runIdA
        ]);
        return r.rowCount ?? 0;
      });
      expect(updated).toBe(0);
    }

    // Account A sees its own rows.
    const countsA = await asActor(appClient, ownerA, async (c) => {
      const runs = await c.query("SELECT * FROM app.agent_import_runs");
      const notes = await c.query("SELECT * FROM app.agent_imported_notes");
      return { runs: runs.rows.length, notes: notes.rows.length };
    });
    expect(countsA).toEqual({ runs: 1, notes: 1 });

    // Only one active (running or paused) import run per owner is allowed at the DB level.
    const activeRunId = await asActor(appClient, ownerA, async (c) => {
      const r = await c.query<{ id: string }>(
        `INSERT INTO app.agent_import_runs (owner_user_id, state, import_notes)
         VALUES ($1, 'running', false)
         RETURNING id`,
        [ownerA]
      );
      return r.rows[0]!.id;
    });
    await expect(
      asActor(appClient, ownerA, async (c) => {
        await c.query(
          `INSERT INTO app.agent_import_runs (owner_user_id, state, import_notes)
           VALUES ($1, 'running', false)`,
          [ownerA]
        );
      })
    ).rejects.toMatchObject({ code: "23505" });
    await asActor(appClient, ownerA, async (c) => {
      await c.query(`UPDATE app.agent_import_runs SET state = 'paused' WHERE id = $1`, [
        activeRunId
      ]);
    });
    await expect(
      asActor(appClient, ownerA, async (c) => {
        await c.query(
          `INSERT INTO app.agent_import_runs (owner_user_id, state, import_notes)
           VALUES ($1, 'running', false)`,
          [ownerA]
        );
      })
    ).rejects.toMatchObject({ code: "23505" });
    await asActor(appClient, ownerA, async (c) => {
      await c.query(
        `UPDATE app.agent_import_runs SET state = 'failed', finished_at = now() WHERE id = $1`,
        [activeRunId]
      );
    });
    // Once failed, a fresh running import succeeds.
    await asActor(appClient, ownerA, async (c) => {
      await c.query(
        `INSERT INTO app.agent_import_runs (owner_user_id, state, import_notes)
         VALUES ($1, 'running', false)`,
        [ownerA]
      );
    });
  });
});
