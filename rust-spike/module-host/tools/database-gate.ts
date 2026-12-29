import { spawnSync } from "node:child_process";
import { getMossDatabaseUrls } from "@moss/db";
if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");
const urls = getMossDatabaseUrls();
const suites = ["database", "state_machine_findings_database"];
const selected = process.env.MODULE_HOST_SUITE;
if (selected && !suites.includes(selected)) {
  throw new Error("Unknown module-host database test suite");
}
for (const suite of selected ? [selected] : suites) {
  const run = spawnSync(
    "cargo",
    [
      "+1.95.0",
      "test",
      "--manifest-path",
      "rust-spike/module-host/Cargo.toml",
      "--test",
      suite,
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
        JS43_BOOTSTRAP_URL: urls.bootstrap
      }
    }
  );
  if (run.status !== 0) process.exit(run.status ?? 1);
}
process.exit(0);
