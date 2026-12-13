import { spawnSync } from "node:child_process";
import { getMossDatabaseUrls } from "@moss/db";

if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use scripts/run-gate.sh");
if (!process.env.CARGO_TARGET_DIR) throw new Error("Set a task-owned CARGO_TARGET_DIR");
const urls = getMossDatabaseUrls();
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
    "--test-threads=1"
  ],
  {
    stdio: "inherit",
    env: {
      ...process.env,
      JS48_APP_URL: urls.app,
      JS48_WORKER_URL: urls.worker,
      JS48_BOOTSTRAP_URL: urls.bootstrap
    }
  }
);
process.exit(run.status ?? 1);
