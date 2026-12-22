import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { randomUUID } from "node:crypto";
import pg from "pg";

import { connectionStrings, resetEmptyFoundationDatabase } from "./test-database.js";

const { Client } = pg;

const adminA = "00000000-0000-4000-8000-000000007631";
const memberB = "00000000-0000-4000-8000-000000007632";
const memberC = "00000000-0000-4000-8000-000000007633";
const adminD = "00000000-0000-4000-8000-000000007634";

const sharedRoute = randomUUID();
const privateRoute = randomUUID();

const ownerOnlyTables = [
  "ai_routing_policies",
  "ai_decision_receipts",
  "ai_spend_ledger",
  "ai_task_outcomes"
];

const clients: pg.Client[] = [];

async function connect(connectionString: string): Promise<pg.Client> {
  const client = new Client({ connectionString });
  await client.connect();
  clients.push(client);
  return client;
}

async function asActor(
  client: pg.Client,
  actorId: string,
  sql: string,
  values: unknown[] = []
): Promise<pg.QueryResult> {
  await client.query("BEGIN");
  try {
    await client.query("SELECT set_config('app.actor_user_id', $1, true)", [actorId]);
    const result = await client.query(sql, values);
    await client.query("COMMIT");
    return result;
  } catch (error) {
    await client.query("ROLLBACK");
    throw error;
  }
}

let bootstrap: pg.Client;
let app: pg.Client;
let worker: pg.Client;

async function addProvider(
  id: string,
  owner: string,
  kind: string,
  baseUrl: string | null,
  authMethod = "api_key"
): Promise<void> {
  await bootstrap.query(
    `INSERT INTO app.ai_provider_configs
       (id, owner_user_id, provider_kind, display_name, base_url, auth_method, acp_agent_id,
        encrypted_credential)
     VALUES ($1, $2, $3, 'Test route', $4, $5, $6, '{}'::jsonb)`,
    [id, owner, kind, baseUrl, authMethod, authMethod === "cli" ? "test-agent" : null]
  );
}

async function labelOf(id: string): Promise<{ route_kind: string; privacy_class: string }> {
  const result = await bootstrap.query(
    "SELECT route_kind, privacy_class FROM app.ai_provider_configs WHERE id = $1",
    [id]
  );
  return result.rows[0];
}

function spend(client: pg.Client, actor: string, route: string, usd: string, owner = actor) {
  return asActor(
    client,
    actor,
    `INSERT INTO app.ai_spend_ledger
       (owner_user_id, route_source, route_id, estimated_usd, source, external_call_id, tokens_out)
     VALUES ($1, 'provider', $2, $3, 'http_adapter', $4, 10)`,
    [owner, route, usd, randomUUID()]
  );
}

function reading(client: pg.Client, actor: string, route: string, window: string) {
  return asActor(
    client,
    actor,
    `INSERT INTO app.ai_route_allowances
       (route_source, route_id, window_kind, used_pct, observed_at, stale_after_secs, source)
     VALUES ('provider', $1, $2, 100, now(), 600, 'direct_probe')`,
    [route, window]
  );
}

beforeAll(async () => {
  await resetEmptyFoundationDatabase();

  bootstrap = await connect(connectionStrings.bootstrap);
  for (const [id, email, isAdmin] of [
    [adminA, "router-rls-a@example.test", true],
    [memberB, "router-rls-b@example.test", false],
    [memberC, "router-rls-c@example.test", false],
    [adminD, "router-rls-d@example.test", true]
  ] as const) {
    await bootstrap.query(
      `INSERT INTO app.users (id, email, name, is_instance_admin, is_bootstrap_owner, status)
       VALUES ($1, $2, 'Router RLS', $3, false, 'active')`,
      [id, email, isAdmin]
    );
  }
  await addProvider(sharedRoute, adminA, "openai-compatible", "https://models.example.test");
  await addProvider(privateRoute, memberC, "openai-compatible", "https://own.example.test");

  app = await connect(connectionStrings.app);
  worker = await connect(connectionStrings.worker);
});

afterAll(async () => {
  await Promise.allSettled(clients.map((client) => client.end()));
});

describe("0378_ai_model_router", () => {
  it("enables and forces RLS on every new table", async () => {
    const result = await bootstrap.query(
      `SELECT c.relname
         FROM pg_class c
         JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'app' AND c.relname = ANY($1)
          AND c.relrowsecurity AND c.relforcerowsecurity`,
      [
        [
          ...ownerOnlyTables,
          "ai_logical_models",
          "ai_instance_routing_defaults",
          "ai_router_experiments",
          "ai_route_allowances",
          "ai_route_spend_totals"
        ]
      ]
    );
    expect(result.rowCount).toBe(9);
  });

  it("labels routes fail-closed and drops the label when the endpoint changes", async () => {
    const loopback = randomUUID();
    const remote = randomUUID();
    const disguised = randomUUID();
    const login = randomUUID();
    await addProvider(loopback, adminA, "ollama", "http://127.0.0.1:11434");
    await addProvider(remote, adminA, "ollama", "http://models.example.test:11434");
    await addProvider(disguised, adminA, "ollama", "http://localhost:80@models.example.test");
    await addProvider(login, adminA, "anthropic", null, "cli");

    expect(await labelOf(loopback)).toEqual({ route_kind: "local", privacy_class: "local_only" });
    expect((await labelOf(remote)).privacy_class).toBe("cloud");
    expect((await labelOf(disguised)).privacy_class).toBe("cloud");
    expect(await labelOf(login)).toEqual({ route_kind: "subscription", privacy_class: "cloud" });

    // A local model repointed at a paid service stops counting as free.
    const switched = randomUUID();
    await addProvider(switched, adminA, "ollama", "http://127.0.0.1:11434");
    await bootstrap.query(
      "UPDATE app.ai_provider_configs SET provider_kind = 'openai-compatible' WHERE id = $1",
      [switched]
    );
    expect(await labelOf(switched)).toEqual({ route_kind: "api_key", privacy_class: "cloud" });
    await expect(
      bootstrap.query("UPDATE app.ai_provider_configs SET backs_up_route_id = id WHERE id = $1", [
        switched
      ])
    ).rejects.toThrow(/check constraint/);

    await bootstrap.query("UPDATE app.ai_provider_configs SET base_url = $2 WHERE id = $1", [
      loopback,
      "http://models.example.test"
    ]);
    expect((await labelOf(loopback)).privacy_class).toBe("cloud");

    await bootstrap.query(
      "UPDATE app.ai_provider_configs SET privacy_class = 'local_only' WHERE id = $1",
      [login]
    );
    expect((await labelOf(login)).privacy_class).toBe("cloud");
  });

  it("hides one user's policies, receipts, spend and outcomes from everyone else", async () => {
    const decision = randomUUID();
    await asActor(
      app,
      memberB,
      `INSERT INTO app.ai_routing_policies (owner_user_id, space_id, max_privacy)
       VALUES ($1, 'home', 'local_only')`,
      [memberB]
    );
    await asActor(
      app,
      memberB,
      `INSERT INTO app.ai_decision_receipts
         (decision_id, owner_user_id, task_type, invocation_mode, policy_version,
          effective_privacy_class, chosen_route_source, chosen_route_id, chosen_provider_model_id)
       VALUES ($1, $2, 'chat', 'interactive', 1, 'cloud', 'provider', $3, 'model-x')`,
      [decision, memberB, sharedRoute]
    );
    await asActor(
      app,
      memberB,
      `INSERT INTO app.ai_task_outcomes
         (owner_user_id, decision_id, route_source, route_id, task_type, outcome)
       VALUES ($1, $2, 'provider', $3, 'chat', 'ok')`,
      [memberB, decision, sharedRoute]
    );
    await spend(app, memberB, sharedRoute, "1");

    for (const table of ownerOnlyTables) {
      const own = await asActor(app, memberB, `SELECT 1 FROM app.${table}`);
      expect.soft(own.rowCount, `${table} owner`).toBe(1);
      for (const [client, role] of [
        [app, "app"],
        [worker, "worker"]
      ] as const) {
        for (const other of [memberC, adminA, adminD]) {
          const seen = await asActor(client, other, `SELECT 1 FROM app.${table}`);
          expect.soft(seen.rowCount, `${table} ${role} ${other}`).toBe(0);
        }
      }
    }

    await expect(spend(app, adminA, sharedRoute, "1", memberB)).rejects.toThrow(
      /row-level security/
    );
    await expect(spend(app, memberB, sharedRoute, "NaN")).rejects.toThrow(/check constraint/);
    await expect(
      asActor(app, memberB, "UPDATE app.ai_spend_ledger SET estimated_usd = 0")
    ).rejects.toThrow(/permission denied/);
  });

  it("counts both members' spend against a shared route without showing it to either", async () => {
    await bootstrap.query("TRUNCATE app.ai_spend_ledger, app.ai_route_spend_totals");
    await bootstrap.query("UPDATE app.ai_provider_configs SET safety_cap_usd = 10 WHERE id = $1", [
      sharedRoute
    ]);
    await spend(app, memberB, sharedRoute, "6");
    await spend(worker, memberC, sharedRoute, "5");

    for (const member of [memberB, memberC]) {
      const rows = await asActor(app, member, "SELECT owner_user_id FROM app.ai_spend_ledger");
      expect(rows.rows).toEqual([{ owner_user_id: member }]);
      const combined = await asActor(
        app,
        member,
        `SELECT t.total_usd >= p.safety_cap_usd AS over_cap, t.total_usd::text AS total,
                t.tokens_out::int AS tokens_out
           FROM app.ai_route_spend_totals t
           JOIN app.ai_provider_configs p ON p.id = t.route_id
          WHERE t.route_id = $1 AND t.window_kind = 'monthly'`,
        [sharedRoute]
      );
      expect(combined.rows).toEqual([{ over_cap: true, total: "11", tokens_out: 20 }]);
    }

    for (const client of [app, worker]) {
      await expect(
        asActor(client, adminA, "UPDATE app.ai_route_spend_totals SET total_usd = 0")
      ).rejects.toThrow(/permission denied/);
    }
  });

  it("keeps a member from writing allowance readings for a shared route", async () => {
    await expect(reading(app, memberB, sharedRoute, "daily")).rejects.toThrow(/row-level security/);
    await reading(app, adminA, sharedRoute, "weekly");

    const changed = await asActor(app, memberB, "UPDATE app.ai_route_allowances SET used_pct = 0");
    expect(changed.rowCount).toBe(0);
    const seen = await asActor(app, memberB, "SELECT used_pct FROM app.ai_route_allowances");
    expect(seen.rows).toEqual([{ used_pct: 100 }]);

    await reading(worker, memberB, sharedRoute, "monthly");
  });

  it("keeps another member's private route out of reach", async () => {
    await reading(app, memberC, privateRoute, "daily");
    await spend(app, memberC, privateRoute, "2");

    for (const table of ["ai_route_allowances", "ai_route_spend_totals"]) {
      const seen = await asActor(app, memberB, `SELECT 1 FROM app.${table} WHERE route_id = $1`, [
        privateRoute
      ]);
      expect(seen.rowCount, table).toBe(0);
    }
    await expect(spend(app, memberB, privateRoute, "99")).rejects.toThrow(/row-level security/);
    await expect(reading(worker, memberB, privateRoute, "weekly")).rejects.toThrow(
      /row-level security/
    );
  });

  it("keeps a person's own agent route readable by that person alone", async () => {
    const agentRoute = randomUUID();
    const ownReading = (client: pg.Client, actor: string, owner: string, used: number) =>
      asActor(
        client,
        actor,
        `INSERT INTO app.ai_route_allowances
           (route_source, route_id, owner_user_id, window_kind, used_pct, observed_at,
            stale_after_secs, source)
         VALUES ('agent_user', $1, $2, 'daily', $3, now(), 600, 'direct_probe')`,
        [agentRoute, owner, used]
      );
    const ownSpend = (actor: string, usd: string) =>
      asActor(
        app,
        actor,
        `INSERT INTO app.ai_spend_ledger
           (owner_user_id, route_source, route_id, estimated_usd, source, external_call_id)
         VALUES ($1, 'agent_user', $2, $3, 'agent_runner', $4)`,
        [actor, agentRoute, usd, randomUUID()]
      );
    const totals = (client: pg.Client, actor: string) =>
      asActor(
        client,
        actor,
        `SELECT total_usd::text AS total FROM app.ai_route_spend_totals
          WHERE route_id = $1 AND window_kind = 'total'`,
        [agentRoute]
      );
    const readings = (client: pg.Client, actor: string) =>
      asActor(client, actor, "SELECT used_pct FROM app.ai_route_allowances WHERE route_id = $1", [
        agentRoute
      ]);

    await ownReading(app, memberB, memberB, 40);
    await ownSpend(memberB, "3");

    for (const client of [app, worker]) {
      for (const other of [memberC, adminA, adminD]) {
        expect((await readings(client, other)).rowCount, other).toBe(0);
        expect((await totals(client, other)).rowCount, other).toBe(0);
        await expect(ownReading(client, other, memberB, 100)).rejects.toThrow(/row-level security/);
      }
    }

    // Someone else using the same route id gets separate rows and changes nothing for the owner.
    await ownReading(app, memberC, memberC, 100);
    await ownSpend(memberC, "50");
    expect((await readings(app, memberB)).rows).toEqual([{ used_pct: 40 }]);
    expect((await totals(app, memberB)).rows).toEqual([{ total: "3" }]);
    expect((await totals(app, memberC)).rows).toEqual([{ total: "50" }]);
  });

  it("lets only an admin change instance defaults and the model catalogue", async () => {
    const insert = `INSERT INTO app.ai_instance_routing_defaults (task_type, max_privacy)
                    VALUES ($1, 'cloud')`;
    await expect(asActor(app, memberB, insert, ["chat"])).rejects.toThrow(/row-level security/);
    await expect(
      asActor(app, memberB, "INSERT INTO app.ai_logical_models (id, family) VALUES ('m', 'f')")
    ).rejects.toThrow(/row-level security/);
    await asActor(app, adminA, insert, ["chat"]);
    const seen = await asActor(worker, memberB, "SELECT 1 FROM app.ai_instance_routing_defaults");
    expect(seen.rowCount).toBe(1);
  });
});
