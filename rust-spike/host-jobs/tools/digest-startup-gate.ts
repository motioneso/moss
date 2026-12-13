import { spawnSync } from "node:child_process";
import { getMossDatabaseUrls } from "@moss/db";
import { buildDigestImportFixture } from "./digest-fixture";

if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use scripts/run-gate.sh");
if (!process.env.CARGO_TARGET_DIR) throw new Error("Set a task-owned CARGO_TARGET_DIR");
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
    "digest",
    "--",
    "--ignored",
    "--nocapture",
    "--test-threads=1",
    ...(process.env.DIGEST_CONTROL === "rls"
      ? []
      : ["--skip", "control_without_row_rules_the_second_account_leaks"])
  ],
  {
    stdio: "inherit",
    env: {
      ...process.env,
      F73_PENDING_FIXTURE: fixture,
      JS48_APP_URL: urls.app,
      JS48_WORKER_URL: urls.worker,
      JS48_BOOTSTRAP_URL: urls.bootstrap
    }
  }
);
process.exit(run.status ?? 1);
