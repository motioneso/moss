import { spawnSync } from "node:child_process";
import { getMossDatabaseUrls } from "@moss/db";
if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");
const urls = getMossDatabaseUrls();
// MOSS_BUILD_LOCK serialises builds on a shared box.
const lock = process.env.MOSS_BUILD_LOCK;
const run = spawnSync(
  lock ? "flock" : "cargo",
  [
    ...(lock ? [lock, "cargo"] : []),
    "+1.95.0",
    "test",
    "--locked",
    "--offline",
    "--manifest-path",
    "rust-spike/shell/app/Cargo.toml",
    "--bin",
    "moss-server",
    "assistant_settings_people_cannot_change_or_read_each_other",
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
