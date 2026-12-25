#!/usr/bin/env node
// Setup knowledge for the gates, delivered when a gate starts instead of in every agent's context.
//
// `scripts/run-gate.sh start` runs this before it launches anything. A missing requirement refuses
// in the first second with the fix. A note prints once, only for the gates it concerns.

import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const RUSTUP = {
  name: "RUSTUP_HOME",
  fix: `export RUSTUP_HOME=${join(homedir(), ".rustup")}`
};
const TARGET = {
  name: "CARGO_TARGET_DIR",
  fix: "export CARGO_TARGET_DIR=<a folder only this task uses>"
};
const CARGO = {
  name: "CARGO_HOME",
  fix: "export CARGO_HOME=<a folder only this task uses>; copy the registry cache in for offline runs"
};
const BROWSER = {
  name: "MOSS_BROWSER_DIR",
  fix: "export MOSS_BROWSER_DIR=<browser from rust-spike/module-host/tools/fetch-chrome.sh>"
};

/** Environment a gate needs. Without this table the gate refuses only after a long build. */
export const REQUIREMENTS = [
  { gates: /^test:rust-(connectors(-chat)?-live|calendar-server)$/, env: [RUSTUP] },
  { gates: /^test:rust-calendar-server$/, env: [CARGO, TARGET] },
  { gates: /^test:rust-phase6-offline-bundle$/, env: [RUSTUP, TARGET] },
  { gates: /^test:rust-phase6-install-requests$/, env: [CARGO, RUSTUP, TARGET] },
  { gates: /^test:rust-browser-live$/, env: [CARGO, RUSTUP, TARGET, BROWSER] }
];

/** Advice for one gate family. Each entry earned its place by costing someone a failed run. */
export const NOTES = [
  {
    gates: /^test:rust-/,
    note:
      "Use one CARGO_TARGET_DIR per source snapshot, and one each for builds that overlap. A shared " +
      "one mixes crate builds and fails with type errors. Gates and doctests that share a target " +
      "folder or module.wasm run in sequence."
  },
  {
    gates: /^test:rust-/,
    note: "Cargo exit 101 with no failed test is usually earlyoom. Use -j 1 and --test-threads=1."
  },
  {
    gates: /^test:rust-sports/,
    note: "Reads live ESPN data. A red run can depend on tonight's games, so rerun before blaming code."
  },
  {
    gates: /^test:rust-weather/,
    note: "Set WEATHER_GUEST_TARGET_DIR=$CARGO_TARGET_DIR/guest."
  },
  {
    gates: /^test:rust-tasks/,
    note:
      "tasks-privacy reads TASKS_COMPONENT. Keep a separate target folder for the usefulness-rules " +
      "module, and clean its debug and release artifacts separately."
  },
  {
    gates: /^test:rust-notifications-server$/,
    note: "Reads NOTIFICATIONS_OUT."
  },
  {
    gates: /^test:rust-connectors/,
    note: "sync_speed is a long fuel search. --nocapture shows progress, and it checks fuel, not time."
  },
  {
    gates: /^test:rust-connectors-chat-live$/,
    note: "On a shared machine, set MOSS_BUILD_LOCK to the common lock file so its builds queue."
  },
  {
    gates: /^test:rust-connectors/,
    note: "The greenmail reply helper hardcodes ports 3143 and 3025, whatever GREENMAIL_*_PORT says."
  },
  {
    gates: /^test:rust-calendar/,
    note:
      "Date fixtures anchor to America/Los_Angeles, never UTC's today. Deadline fault fixtures set " +
      "deadline_ceiling as well as deadline, and a call budget in the manifest overrides both."
  },
  {
    gates: /^test:rust-(chat|agents)/,
    note:
      "Live chat fixtures need gateway_bin pointing at a built moss-tool-gateway, and module-worker " +
      "gates need a native dist with MOSS_COMPILED_BUNDLE."
  },
  {
    gates: /^test:rust-chat-saved/,
    note: "The ignored job helper runs without CHAT_SAVED_OWNER."
  },
  {
    gates: /^test:rust-backtrack/,
    note:
      "Host package tests need --features package-tests and BACKTRACK_COMPONENT_WASM. Installed tests " +
      "share a database, so each test world resets its jobs and schedules first."
  },
  {
    gates: /^test:rust-people-(large|server)$/,
    note:
      "Native UI tests need an executor and SSR, lifecycle fixtures join startup refresh, and WIT " +
      "imports match declared capabilities."
  },
  {
    gates: /^test:rust-phase6-offline-bundle$/,
    note: "Removes and restores refusal guards in the source. Never run it beside another cargo build."
  },
  {
    gates: /^test:rust-phase6-exit-journey$/,
    note:
      "Set EXIT_LAN_HOST when the first non-loopback IPv4 is not the LAN or tailnet address. Owner " +
      "setup stays on localhost."
  },
  {
    gates: /^test:rust-phase7-docker-(export|import)$/,
    note:
      "Set PHASE7_DOCKER_SCRATCH outside every other container's mounts (for example /var/tmp), or the " +
      "one-writer fence refuses."
  },
  {
    gates: /^test:rust-phase7-restore$/,
    note:
      "A restore refuses a destination name that already has a master key. Use a fresh private keyring " +
      "or a new name."
  },
  {
    gates: /^test:rust-phase7-backup-screens$/,
    note: "Keep PLAYWRIGHT_BROWSERS_PATH and clear an inherited INVOCATION_ID."
  },
  {
    gates: /^test:rust-phase8-pending-jobs/,
    note: "Set PLATFORM_CARGO_TARGET_DIR to a scratch folder."
  },
  {
    gates: /^test:rust-phase7-update-feed$/,
    note: "Keep one task-owned CARGO_HOME for the negative controls and the real-server gate."
  },
  {
    gates: /^test:rust-phase7-pg-bundle$/,
    note:
      "The runner takes --postgres and --scratch. Meson and Ninja are installed by Windows CI only, " +
      "never on this machine."
  }
];

export function preflight(gate, env = process.env, root = process.cwd()) {
  const missing = new Map();
  if (!existsSync(join(root, "node_modules/.bin/tsx"))) {
    missing.set("node_modules", "pnpm install --frozen-lockfile --offline");
  }
  for (const { gates, env: needed } of REQUIREMENTS) {
    if (!gates.test(gate)) continue;
    for (const { name, fix } of needed) if (!env[name]) missing.set(name, fix);
  }
  return {
    missing: [...missing].map(([name, fix]) => ({ name, fix })),
    notes: NOTES.filter(({ gates }) => gates.test(gate)).map(({ note }) => note)
  };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const gate = process.argv[2] ?? "";
  const { missing, notes } = preflight(gate);
  for (const note of notes) console.log(`note (${gate}): ${note}`);
  for (const { name, fix } of missing) console.error(`${gate} needs ${name}. Fix:\n  ${fix}`);
  if (missing.length > 0) process.exitCode = 1;
}
