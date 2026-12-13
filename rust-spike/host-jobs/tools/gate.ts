import { spawnSync } from "node:child_process";
import { getMossDatabaseUrls } from "@moss/db";
import { buildDigestImportFixture } from "./digest-fixture";
if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");
const urls = getMossDatabaseUrls();
const fixture = buildDigestImportFixture();
const run = spawnSync(
  "nice",
  [
    "-n",
    "10",
    "cargo",
    "+1.95.0",
    "test",
    "--locked",
    "--offline",
    "-j",
    "4",
    "--manifest-path",
    "rust-spike/host-jobs/Cargo.toml",
    "--test",
    "database",
    "--test",
    "push",
    "--test",
    "export",
    "--test",
    "upgrade",
    "--test",
    "proactive",
    "--test",
    "archive",
    "--test",
    "voice",
    "--test",
    "heartbeat",
    "--test",
    "digest",
    "--test",
    "retention",
    "--test",
    "scheduled_read",
    "--test",
    "digest",
    "--test",
    "scheduled_read",
    "--",
    "--ignored",
    "--nocapture",
    "--test-threads=1"
  ],
  {
    stdio: "inherit",
    env: {
      ...process.env,
      F73_PENDING_FIXTURE: fixture,
      JS48_APP_URL: urls.app,
      JS48_WORKER_URL: urls.worker,
      JS48_BOOTSTRAP_URL: urls.bootstrap,
      JS48_AUTH_URL: urls.auth
    }
  }
);
process.exit(run.status ?? 1);
