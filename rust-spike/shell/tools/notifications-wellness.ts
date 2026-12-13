/** Optional real Wellness producer for the disposable notification browser fixture. */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { closeSync, openSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import type { APIRequestContext } from "@playwright/test";
import type pg from "pg";
import type { MossDatabaseUrls } from "../../../packages/db/src/urls.js";

export async function installWellness(
  out: string,
  server: string,
  urls: MossDatabaseUrls
): Promise<string> {
  const registry = process.env.NOTIFICATIONS_WELLNESS_REGISTRY!;
  const keys = JSON.parse(readFileSync(join(registry, "public.json"), "utf8")) as {
    root: string;
    publisher: string;
  };
  const { id: registryId } = JSON.parse(readFileSync(join(registry, "registry.json"), "utf8")) as {
    id: string;
  };
  const settings = join(out, "modules.json");
  writeFileSync(
    settings,
    JSON.stringify({
      data: join(out, "data"),
      migrations_url: urls.bootstrap,
      producer_url: urls.app,
      worker_url: urls.worker,
      connector_key: "ab".repeat(32),
      ai_key: "cd".repeat(32)
    }),
    { mode: 0o600 }
  );
  // Only synthetic fixture keys, in task scratch. The canonical installer verifies the signed bytes.
  const log = openSync(join(out, "wellness-install.log"), "a", 0o600);
  try {
    execFileSync(
      server,
      [
        "install-module",
        "--instance",
        out,
        "--registry-id",
        registryId,
        "--registry-folder",
        registry,
        "--root-key",
        keys.root,
        "--first-party-key",
        keys.publisher,
        "--approve",
        "wellness"
      ],
      {
        stdio: ["ignore", log, log],
        env: { ...process.env, MOSS_INSTALL_DATABASE_URL: urls.bootstrap }
      }
    );
  } finally {
    closeSync(log);
  }
  return settings;
}

export async function dueWellnessNotice(
  owner: APIRequestContext,
  root: pg.Client,
  origin: string
): Promise<string> {
  const deadline = Date.now() + 120_000;
  for (;;) {
    const ready = await owner.get("/api/m/wellness/wellness/medications");
    if (ready.status() === 200) break;
    assert(Date.now() < deadline, "installed Wellness routes become available");
    await delay(500);
  }
  // The existing F33 fixture uses this actual UTC minute and changes only the saved
  // synthetic pending slot and delayed queue clock, then lets the real worker consume it.
  const now = new Date();
  const schedule = now.toISOString().slice(11, 16);
  const made = await owner.post("/api/m/wellness/wellness/medications", {
    headers: { origin },
    data: {
      name: "Synthetic reminder dose",
      frequencyType: "once_daily",
      scheduleTimes: [schedule],
      remindersEnabled: true
    }
  });
  assert.equal(made.status(), 201, "real opted-in medication");
  const mid = (await made.json()).medication.id as string;
  now.setUTCSeconds(0, 0);
  const due = now.toISOString();
  await root.query(
    "UPDATE app.wellness_medication_reminders SET state=jsonb_set(state,'{pending,scheduledFor}',to_jsonb($2::text)) WHERE id=$1",
    [mid, due]
  );
  const released = await root.query(
    "UPDATE moss_queue.jobs SET run_at=now() WHERE queue LIKE '%wellness-medication-reminder%' AND payload->'params'->>'medication-id'=$1 AND run_at>now() RETURNING id",
    [mid]
  );
  assert(released.rowCount, "real reminder was queued");
  for (;;) {
    const notice = await root.query(
      "SELECT id FROM app.notifications WHERE module_id='wellness' AND event_key LIKE $1 AND title='Medication reminder' AND body='It''s time for your scheduled medication.' AND href='/wellness'",
      [`medication:${mid}:%`]
    );
    if (notice.rows.length === 1) {
      const handled = await root.query(
        "SELECT state->>'lastSentFor' AS at FROM app.wellness_medication_reminders WHERE id=$1",
        [mid]
      );
      assert.equal(handled.rows[0].at, due);
      console.log(
        "PASS: real Wellness due-reminder worker saved its generic owner notification and handled-slot watermark"
      );
      return notice.rows[0].id as string;
    }
    assert(Date.now() < deadline, "due Wellness reminder saves a generic notification");
    await delay(500);
  }
}
