import { spawnSync } from "node:child_process";
import { getMossDatabaseUrls } from "@moss/db";

if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");

const urls = getMossDatabaseUrls();
const lock = process.env.MOSS_BUILD_LOCK;
const env = {
  ...process.env,
  JS48_APP_URL: urls.app,
  JS48_WORKER_URL: urls.worker,
  JS48_BOOTSTRAP_URL: urls.bootstrap,
  JS48_AUTH_URL: urls.auth
};

function run(command: string, args: string[], withLock = false): void {
  const actualCmd = withLock && lock ? "flock" : command;
  const actualArgs = withLock && lock ? [lock, command, ...args] : args;
  const res = spawnSync(actualCmd, actualArgs, { stdio: "inherit", env });
  if (res.error || res.signal) {
    console.error(`${command} did not finish`, res.error?.message, res.signal);
    process.exit(1);
  }
  if ((res.status ?? 1) !== 0) {
    process.exit(res.status ?? 1);
  }
}

run(
  "cargo",
  [
    "+1.95.0",
    "test",
    "--locked",
    "--offline",
    "-j",
    "4",
    "--manifest-path",
    "rust-spike/host-jobs/Cargo.toml",
    "--test",
    "agents_memory",
    "--",
    "--ignored",
    "--nocapture",
    "--test-threads=1"
  ],
  true
);

run(
  "cargo",
  [
    "+1.95.0",
    "test",
    "--locked",
    "--offline",
    "-j",
    "4",
    "--manifest-path",
    "rust-spike/host-jobs/Cargo.toml",
    "--test",
    "export",
    "the_real_queries_all_run_as_the_worker_role",
    "--",
    "--ignored",
    "--nocapture",
    "--test-threads=1"
  ],
  true
);

run(
  "cargo",
  [
    "+1.95.0",
    "test",
    "--locked",
    "--offline",
    "-j",
    "4",
    "--manifest-path",
    "rust-spike/shell/app/Cargo.toml",
    "--bin",
    "moss-server",
    "search_agent_chats_returns_owner_chunks_filters_space_and_isolates_owners",
    "--",
    "--ignored",
    "--nocapture",
    "--test-threads=1"
  ],
  true
);
