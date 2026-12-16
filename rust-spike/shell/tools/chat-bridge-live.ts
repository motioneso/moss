/** Holds a real installed server and disposable DB for chat bridge and approval UI proof. */
import { spawn, spawnSync } from "node:child_process";
import {
  chmodSync,
  mkdirSync,
  mkdtempSync,
  existsSync,
  readFileSync,
  rmSync,
  writeFileSync
} from "node:fs";
import { dirname, join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { getMossDatabaseUrls } from "@moss/db";
if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");
for (const key of ["CARGO_HOME", "CARGO_TARGET_DIR", "RUSTUP_HOME", "MOSS_CHAT_BRIDGE_PROOF"]) {
  if (!process.env[key]) throw new Error(`Set ${key}`);
}
const target = process.env.CARGO_TARGET_DIR!;
const proof = process.env.MOSS_CHAT_BRIDGE_PROOF!;
// The held browser fixture tests the bridge and approvals, so a local scripted agent is
// sufficient. It still calls the real MCP gateway, runner, server and installed guest.
const suppliedRunner = process.env.MOSS_CHAT_BRIDGE_RUNNER;
if (
  !suppliedRunner &&
  !process.env.MOSS_CHAT_BRIDGE_STAND_IN &&
  ["COMMITMENTS", "PART4D", "NOTES", "NEWS", "PART4B", "FINANCE"].some(
    (name) => process.env[`MOSS_CHAT_${name}_PROOF`] === "1"
  )
) {
  throw new Error(
    "This extended chat proof needs MOSS_CHAT_BRIDGE_RUNNER pointing to a configured runner. The base bridge stand-in supports Scratchpad only."
  );
}
const runnerRoot = suppliedRunner ?? mkdtempSync(join(dirname(target), "bridge-runner-"));
process.env.MOSS_CHAT_BRIDGE_RUNNER = runnerRoot;
let runner: ReturnType<typeof spawn> | undefined;
mkdirSync(proof, { recursive: true });
const urls = getMossDatabaseUrls();
// MOSS_BUILD_LOCK serialises builds on a shared box; the fixture itself runs outside the lock.
function run(command: string, args: string[], extra = {}) {
  if (process.env.MOSS_BUILD_LOCK) {
    args = [process.env.MOSS_BUILD_LOCK, command, ...args];
    command = "flock";
  }
  const result = spawnSync(command, args, { stdio: "inherit", env: { ...process.env, ...extra } });
  if (result.status !== 0) process.exit(result.status ?? 1);
}
const cargo = (manifest: string, args: string[]) =>
  run("cargo", ["+1.95.0", ...args, "--offline", "--locked", "--manifest-path", manifest]);
// This server starts module workers too. Reject the empty developer bundle before building.
run("python3", ["rust-spike/shell/tools/chat-live-setup.py"]);
run("bash", ["modules/scratchpad/tools/build-component.sh", join(target, "scratchpad.wasm")]);
cargo("modules/scratchpad/host/Cargo.toml", ["build", "--bin", "scratchpad-package"]);
run(join(target, "debug/scratchpad-package"), [
  join(target, "scratchpad.wasm"),
  join(target, "scratchpad.mosspkg")
]);
if (process.env.MOSS_CHAT_COMMITMENTS_PROOF === "1") {
  run("bash", ["modules/commitments/tools/build-component.sh", join(target, "commitments.wasm")]);
  cargo("modules/commitments/host/Cargo.toml", ["build", "--bin", "commitments-package"]);
  run(join(target, "debug/commitments-package"), [
    join(target, "commitments.wasm"),
    join(target, "commitments.mosspkg")
  ]);
  process.env.JS383_COMMITMENTS_PACKAGE = join(target, "commitments.mosspkg");
}
if (process.env.MOSS_CHAT_PART4D_PROOF === "1") {
  run("bash", ["rust-spike/shell/tools/chat-part4d-live.sh"]);
  for (const module of ["tasks", "calendar", "email", "connectors", "meals", "web-research"]) {
    process.env[`JS389_${module.replaceAll("-", "_").toUpperCase()}_PACKAGE`] = join(
      target,
      `${module}.mosspkg`
    );
  }
}
if (process.env.MOSS_CHAT_NOTES_PROOF === "1") {
  run("bash", ["modules/notes/tools/build-component.sh", join(target, "notes.wasm")], {
    NOTES_TOOL_CHECKPOINT: "1",
    CARGO_TARGET_DIR: join(target, "notes-guest"),
    MOSS_HOST_TARGET_DIR: target
  });
  cargo("modules/notes/tools/Cargo.toml", ["build", "--bin", "notes-pack"]);
  run(join(target, "debug/notes-pack"), [
    join(target, "notes.wasm"),
    join(target, "notes.mosspkg")
  ]);
  process.env.JS388_NOTES_PACKAGE = join(target, "notes.mosspkg");
}
if (process.env.MOSS_CHAT_NEWS_PROOF === "1") {
  run("bash", ["modules/news/tools/build-component.sh", join(target, "news.wasm")]);
  cargo("modules/news/host/Cargo.toml", ["build", "--bin", "news-package"]);
  run(join(target, "debug/news-package"), [
    join(target, "news.wasm"),
    join(target, "news.mosspkg")
  ]);
  process.env.JS386_NEWS_PACKAGE = join(target, "news.mosspkg");
}
if (process.env.MOSS_CHAT_PART4B_PROOF === "1") {
  for (const module of ["sports", "wellness", "weather", "briefings"]) {
    run("bash", [`modules/${module}/tools/build-component.sh`, join(target, `${module}.wasm`)]);
    cargo(`modules/${module}/host/Cargo.toml`, ["build", "--bin", `${module}-package`]);
    run(join(target, `debug/${module}-package`), [
      join(target, `${module}.wasm`),
      join(target, `${module}.mosspkg`)
    ]);
    process.env[`JS387_${module.toUpperCase()}_PACKAGE`] = join(target, `${module}.mosspkg`);
  }
}
if (process.env.MOSS_CHAT_FINANCE_PROOF === "1") {
  run("bash", ["modules/finance/tools/build-component.sh", join(target, "finance.wasm")]);
  cargo("modules/finance/host/Cargo.toml", ["build", "--bin", "finance-package"]);
  run(join(target, "debug/finance-package"), [
    join(target, "finance.wasm"),
    join(target, "finance.mosspkg")
  ]);
  process.env.JS390_FINANCE_PACKAGE = join(target, "finance.mosspkg");
}
cargo("rust-spike/shell/Cargo.toml", ["build", "-p", "moss-server", "--features", "live-proof"]);
run("python3", [
  "rust-spike/shell/tools/chat-live-setup.py",
  "--server",
  join(target, "debug/moss-server")
]);
cargo("rust-spike/agents/Cargo.toml", ["build", "--bins"]);
cargo("rust-spike/network/Cargo.toml", ["build", "--bin", "moss-network"]);
cargo("rust-spike/module-host/Cargo.toml", ["test", "--no-run", "--test", "scratchpad_server"]);
const web = join(proof, "web");
run("bash", ["modules/scratchpad/tools/screen-build.sh"], { MOSS_SCRATCHPAD_SCREEN_WEB: web });
const fixture = spawn(
  "cargo",
  [
    "+1.95.0",
    "test",
    "--offline",
    "--locked",
    "--manifest-path",
    "rust-spike/module-host/Cargo.toml",
    "--test",
    "scratchpad_server",
    "--",
    "--ignored",
    "--nocapture"
  ],
  {
    stdio: "inherit",
    env: {
      ...process.env,
      JS43_APP_URL: urls.app,
      JS43_WORKER_URL: urls.worker,
      JS43_BOOTSTRAP_URL: urls.bootstrap,
      JS170_AUTH_URL: urls.auth,
      JS170_SERVER: join(target, "debug/moss-server"),
      JS170_CERTIFICATE: join(target, "debug/moss-network"),
      JS286_SCRATCHPAD_PACKAGE: join(target, "scratchpad.mosspkg"),
      MOSS_SCRATCHPAD_SCREEN_WEB: web,
      MOSS_MODULE_SHARED_DIR: join(web, "module-shared"),
      MOSS_SCRATCHPAD_HOLD: proof
    }
  }
);
fixture.on("exit", async (code) => {
  clearInterval(timer);
  if (runner && runner.exitCode === null && runner.signalCode === null) {
    const stopped = new Promise((resolve) => runner!.once("exit", resolve));
    runner.kill("SIGTERM");
    await Promise.race([stopped, delay(5000)]);
    if (runner.exitCode === null && runner.signalCode === null) {
      runner.kill("SIGKILL");
      await stopped;
    }
  }
  if (!suppliedRunner) rmSync(runnerRoot, { recursive: true, force: true });
  process.exit(process.exitCode ? Number(process.exitCode) : (code ?? 1));
});
for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.on(signal, () => fixture.kill(signal));
}
// The fixture writes bridge.json only after installing the real package and asserting its routes.
const deadline = Date.now() + 300_000;
const timer = setInterval(async () => {
  if (existsSync(join(proof, "bridge.json"))) {
    clearInterval(timer);
    try {
      if (!suppliedRunner) {
        const { owner, other } = JSON.parse(readFileSync(join(proof, "bridge.json"), "utf8")) as {
          owner: string;
          other: string;
        };
        const stand = join(
          process.cwd(),
          process.env.MOSS_CHAT_BRIDGE_STAND_IN ??
            "rust-spike/shell/tools/chat_bridge_stand_in_agent.py"
        );
        chmodSync(stand, 0o755);
        const accounts = Object.fromEntries(
          [owner, other].map((id) => {
            const home = join(runnerRoot, "accounts", id, "signin");
            mkdirSync(home, { recursive: true, mode: 0o700 });
            return [
              id,
              {
                kind: "claude",
                program: stand,
                sign_in_home: home,
                person_home: false,
                model: null
              }
            ];
          })
        );
        const config = join(runnerRoot, "proof-runner.json");
        writeFileSync(
          config,
          JSON.stringify({
            root: runnerRoot,
            gateway_bin: join(target, "debug/moss-tool-gateway"),
            confine_bin: null,
            accounts
          }),
          { mode: 0o600 }
        );
        runner = spawn(join(target, "debug/moss-runner"), [config], { stdio: "inherit" });
        runner.on("error", () => {
          console.error("Bridge proof could not start its local runner");
          process.exitCode = 1;
          fixture.kill("SIGTERM");
        });
      }
      const until = Date.now() + 20_000;
      while (!existsSync(join(runnerRoot, "runner.sock"))) {
        if (
          Date.now() > until ||
          (runner && (runner.exitCode !== null || runner.signalCode !== null))
        ) {
          throw new Error(
            "Bridge proof needs a running local runner; no runner socket became available"
          );
        }
        await delay(200);
      }
      console.log(
        "BRIDGE_LIVE_READY: installed server, two accounts and runner; use the task browser"
      );
      if (!suppliedRunner)
        console.log(
          "STAND-IN: BRIDGE_READ or BRIDGE_APPEND: <one line>; real gateway and approval flow, no model or API key"
        );
    } catch (error) {
      console.error(error);
      process.exitCode = 1;
      fixture.kill("SIGTERM");
    }
  } else if (Date.now() > deadline) {
    process.exitCode = 1;
    fixture.kill("SIGTERM");
    clearInterval(timer);
    console.error("Live fixture did not become ready");
  }
}, 500);
