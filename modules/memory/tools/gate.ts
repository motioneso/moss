import { spawnSync } from "node:child_process";
import { getMossDatabaseUrls } from "@moss/db";
import { memoryControlArgs } from "./control-selection.js";
if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");
const suites = ["db", "dashboard", "recording", "reembed", "account"];
// Test files that run with another suite.
const alsoRun: Record<string, string[]> = { db: ["state_machine_findings_c"] };
const selected = process.env.MEMORY_SUITE;
if (selected && !suites.includes(selected)) throw new Error("Unknown Memory test suite");
// Preserve the existing multi-suite entry point, including test:rust-memory-recording.
const requested = selected
  ? [selected]
  : (process.env.MEMORY_SUITES ?? suites.join(",")).split(",");
const selectedSuites = requested.map((suite) => ({
  suite,
  controlArgs: memoryControlArgs(suite, process.env.MEMORY_CONTROLS ?? "all")
}));
const urls = getMossDatabaseUrls();
const checks = spawnSync("modules/memory/tools/check.sh", {
  stdio: "inherit",
  env: process.env
});
if (checks.status !== 0) process.exit(checks.status ?? 1);
const env = {
  ...process.env,
  JS48_APP_URL: urls.app,
  JS48_BOOTSTRAP_URL: urls.bootstrap,
  MEMORY_CORE_WASM: `${process.env.CARGO_TARGET_DIR ?? "/tmp/moss-memory-host"}/memory-guest/wasm32-unknown-unknown/release/moss_memory.wasm`
};
let status = 0;
for (const { suite, controlArgs } of selectedSuites) {
  const run = spawnSync(
    "cargo",
    [
      "+1.95.0",
      "test",
      "--locked",
      "--offline",
      "--manifest-path",
      "modules/memory/host/Cargo.toml",
      "--test",
      suite,
      ...(alsoRun[suite] ?? []).flatMap((file) => ["--test", file]),
      "--",
      "--ignored",
      "--nocapture",
      "--test-threads=1",
      ...controlArgs
    ],
    { stdio: "inherit", env }
  );
  status = status || (run.status ?? 1);
}
process.exit(status);
