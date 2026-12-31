import { spawnSync } from "node:child_process";
import { getMossDatabaseUrls } from "@moss/db";

if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");

const urls = getMossDatabaseUrls();
const lock = process.env.MOSS_BUILD_LOCK;
const env = {
  ...process.env,
  CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? "1",
  JS48_APP_URL: urls.app,
  JS48_WORKER_URL: urls.worker,
  JS48_BOOTSTRAP_URL: urls.bootstrap,
  JS48_AUTH_URL: urls.auth
};

const cargoArgs = [
  "+1.95.0",
  "test",
  "--locked",
  "--offline",
  "--manifest-path",
  "rust-spike/shell/Cargo.toml",
  "-p",
  "moss-server",
  "--bin",
  "moss-server",
  "module_ai::gate_",
  "--",
  "--ignored",
  "--nocapture",
  "--test-threads=1",
  // Phase 2a runs in its own process; the relay listener is process-wide.
  "--skip",
  "gate_p2a_tests"
];

const cmd = lock ? "flock" : "cargo";
const args = lock ? [lock, "nice", "cargo", ...cargoArgs] : cargoArgs;
const res = spawnSync(cmd, args, { stdio: "inherit", env });
if (res.error || res.signal) {
  console.error("cargo did not finish", res.error?.message, res.signal);
  process.exit(1);
}
process.exit(res.status ?? 1);
