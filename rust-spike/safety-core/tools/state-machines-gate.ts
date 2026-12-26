// Runs the ignored state machine proofs for accounts, the agent runner and integrations.
// A proof fails while its bug exists, so this gate is red until every listed bug is fixed.
import { spawnSync } from "node:child_process";
import { getMossDatabaseUrls } from "@moss/db";

if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");
const urls = getMossDatabaseUrls();

// The account proofs need a database with no owner, so they run first.
const suites: [manifest: string, target: string[], filter?: string][] = [
  ["rust-spike/safety-core/Cargo.toml", ["--test", "state_machine_findings"]],
  ["rust-spike/integrations/host/Cargo.toml", ["--test", "state_machine_findings"]],
  ["rust-spike/on-device/Cargo.toml", ["--test", "state_machine_findings"]],
  [
    "rust-spike/shell/app/Cargo.toml",
    ["--bin", "moss-server"],
    "an_agent_restarted_between_messages"
  ]
];

const only = process.env.STATE_MACHINES_ONLY;
let failed = false;
for (const [manifest, target, filter] of suites) {
  if (only && !manifest.includes(only)) continue;
  const run = spawnSync(
    "cargo",
    [
      "+1.95.0",
      "test",
      "--locked",
      "--manifest-path",
      manifest,
      ...target,
      ...(filter ? [filter] : []),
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
  if (run.error) console.error(run.error.message);
  failed ||= run.status !== 0;
}
process.exit(failed ? 1 : 0);
