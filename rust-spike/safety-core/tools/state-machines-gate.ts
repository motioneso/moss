// Runs the ignored account tests in state_machine_findings.rs. They need a database with no owner.
import { spawnSync } from "node:child_process";
import { getMossDatabaseUrls } from "@moss/db";

if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");
const urls = getMossDatabaseUrls();

const run = spawnSync(
  "cargo",
  [
    "+1.95.0",
    "test",
    "--locked",
    "--manifest-path",
    "rust-spike/safety-core/Cargo.toml",
    "--test",
    "state_machine_findings",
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
      JS48_BOOTSTRAP_URL: urls.bootstrap,
      JS48_AUTH_URL: urls.auth
    }
  }
);
if (run.error || run.signal) console.error("cargo did not finish", run.error?.message, run.signal);
process.exit(run.status ?? 1);
