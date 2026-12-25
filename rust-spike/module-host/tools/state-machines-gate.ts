// Runs the ignored proofs from docs/architecture/state-machines.md.
// A proof fails while its bug exists, so this gate is red until every listed bug is fixed.
import { spawnSync } from "node:child_process";
import { getMossDatabaseUrls } from "@moss/db";

if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");
const urls = getMossDatabaseUrls();

const suites: [manifest: string, test: string][] = [
  ["rust-spike/module-host/Cargo.toml", "state_machine_findings"],
  ["rust-spike/module-host/Cargo.toml", "state_machine_findings_database"],
  ["rust-spike/host-jobs/Cargo.toml", "state_machine_findings"],
  ["modules/meals/host/Cargo.toml", "state_machine_findings"],
  ["modules/meetings/host/Cargo.toml", "state_machine_findings"]
];

const only = process.env.STATE_MACHINES_ONLY;
const target = process.env.CARGO_TARGET_DIR ?? "/tmp/moss-state-machines";
const components = ["meals", "meetings"].map((name) => ({ name, wasm: `${target}/${name}.wasm` }));
for (const { name, wasm } of components) {
  if (only && !`modules/${name}`.includes(only)) continue;
  const build = spawnSync(`modules/${name}/tools/build-component.sh`, [wasm], {
    stdio: "inherit",
    env: { ...process.env, CARGO_TARGET_DIR: target }
  });
  if (build.status !== 0) process.exit(build.status ?? 1);
}
const memoryTarget = `${target}/memory-guest`;
if (!only || "modules/meetings".includes(only)) {
  // The meetings proofs install the real Memory package next to Meetings.
  const build = spawnSync(
    "cargo",
    [
      "+1.95.0",
      "build",
      "--locked",
      "--release",
      "--lib",
      "--target",
      "wasm32-unknown-unknown",
      "--manifest-path",
      "modules/memory/src/Cargo.toml"
    ],
    {
      stdio: "inherit",
      env: {
        ...process.env,
        CARGO_TARGET_DIR: memoryTarget,
        RUSTFLAGS:
          "-C link-arg=--import-memory -C link-arg=--initial-memory=2097152 -C link-arg=--max-memory=67108864"
      }
    }
  );
  if (build.status !== 0) process.exit(build.status ?? 1);
}
let failed = false;
for (const [manifest, test] of suites) {
  if (only && !manifest.includes(only)) continue;
  const run = spawnSync(
    "cargo",
    [
      "+1.95.0",
      "test",
      "--locked",
      "--manifest-path",
      manifest,
      "--test",
      test,
      "--",
      "--ignored",
      "--nocapture",
      "--test-threads=1"
    ],
    {
      stdio: "inherit",
      env: {
        ...process.env,
        JS43_APP_URL: urls.app,
        JS43_WORKER_URL: urls.worker,
        JS43_MIGRATION_URL: urls.migration,
        JS43_BOOTSTRAP_URL: urls.bootstrap,
        JS48_APP_URL: urls.app,
        JS48_WORKER_URL: urls.worker,
        JS48_BOOTSTRAP_URL: urls.bootstrap,
        JS48_AUTH_URL: urls.auth,
        MEALS_COMPONENT_WASM: `${target}/meals.wasm`,
        MEETINGS_COMPONENT_WASM: `${target}/meetings.wasm`,
        MEMORY_CORE_WASM: `${memoryTarget}/wasm32-unknown-unknown/release/moss_memory.wasm`
      }
    }
  );
  if (run.error) console.error(run.error.message);
  failed ||= run.status !== 0;
}
process.exit(failed ? 1 : 0);
