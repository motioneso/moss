/** Real Rust server over HTTPS with the installed Connectors package. Run through verify-gate. */
import { spawnSync } from "node:child_process";
import { chmodSync, mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { getMossDatabaseUrls } from "@moss/db";
import { ciFirewallApproval } from "../../../rust-spike/module-host/tools/firewall-approval.js";

if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");
for (const name of [
  "CARGO_HOME",
  "RUSTUP_HOME",
  "CARGO_TARGET_DIR",
  "JS224_CONNECTORS_PACKAGE",
  "JS225_EMAIL_PACKAGE",
  "JS181_CALENDAR_PACKAGE",
  "JS220_TASKS_PACKAGE"
]) {
  if (!process.env[name]) throw new Error(`Set ${name}`);
}
const urls = getMossDatabaseUrls();
const target = process.env.CARGO_TARGET_DIR!;
const sharedDir = join(target, "connectors-shared");
if (
  spawnSync("python3", ["rust-spike/module-ui/build-assets.py", sharedDir], { stdio: "inherit" })
    .status !== 0
) {
  throw new Error("shared screen assets did not build");
}
// A shared box sets MOSS_BUILD_LOCK so builds queue instead of competing for memory.
function cargo(args: string[], extra: Record<string, string> = {}, locked = true) {
  const lock = locked ? process.env.MOSS_BUILD_LOCK : undefined;
  const result = spawnSync(
    lock ? "flock" : "cargo",
    [...(lock ? [lock, "cargo"] : []), "+1.95.0", ...args],
    { stdio: "inherit", env: { ...process.env, ...extra } }
  );
  if (result.status !== 0) process.exit(result.status ?? 1);
}
cargo([
  "build",
  "--offline",
  "--locked",
  "--manifest-path",
  "rust-spike/shell/Cargo.toml",
  "-p",
  "moss-server"
]);
cargo([
  "build",
  "--offline",
  "--locked",
  "--manifest-path",
  "rust-spike/network/Cargo.toml",
  "--bin",
  "moss-network"
]);
cargo([
  "build",
  "--offline",
  "--locked",
  "--manifest-path",
  "rust-spike/standins/Cargo.toml",
  "--bin",
  "fake-google"
]);
cargo([
  "build",
  "--offline",
  "--locked",
  "--manifest-path",
  "rust-spike/standins/Cargo.toml",
  "--bin",
  "fake-mail"
]);
cargo([
  "build",
  "--offline",
  "--locked",
  "--manifest-path",
  "rust-spike/standins/Cargo.toml",
  "--bin",
  "fake-outlook"
]);
// JS754_CHAT=1 adds the chat proof: the real shell, a real runner with a scripted stand-in agent
// program, and a second browser script that drives Email settings and the chat drawer.
const chat: Record<string, string> = {};
if (process.env.JS754_CHAT === "1") {
  const shellWeb = join(target, "chat-shell-web");
  const uiTarget = join(target, "chat-shell-ui");
  cargo(
    [
      "build",
      "--offline",
      "--locked",
      "--release",
      "--manifest-path",
      "rust-spike/shell/Cargo.toml",
      "-p",
      "moss-shell-ui",
      "--target",
      "wasm32-unknown-unknown"
    ],
    { CARGO_TARGET_DIR: uiTarget }
  );
  cargo(
    [
      "build",
      "--offline",
      "--locked",
      "--release",
      "--manifest-path",
      "rust-spike/ui/bindgen/Cargo.toml"
    ],
    { CARGO_TARGET_DIR: join(target, "chat-bindgen") }
  );
  const bindgen = spawnSync(
    join(target, "chat-bindgen/release/ui-bindgen"),
    [join(uiTarget, "wasm32-unknown-unknown/release/moss-shell-ui.wasm"), shellWeb, "app"],
    { stdio: "inherit" }
  );
  if (bindgen.status !== 0) process.exit(bindgen.status ?? 1);
  for (const args of [
    ["rust-spike/shell/assets/build-assets.py", shellWeb],
    ["rust-spike/module-ui/build-assets.py", join(shellWeb, "module-shared")]
  ]) {
    if (spawnSync("python3", args, { stdio: "inherit" }).status !== 0) {
      throw new Error(`${args[0]} failed`);
    }
  }
  spawnSync("cp", ["rust-spike/shell/assets/index.html", join(shellWeb, "index.html")]);
  cargo([
    "build",
    "--offline",
    "--locked",
    "--manifest-path",
    "rust-spike/agents/Cargo.toml",
    "--bins"
  ]);
  const stand = join(process.cwd(), "rust-spike/shell/tools/chat_acts_stand_in_agent.py");
  chmodSync(stand, 0o755);
  const runnerBase = join(target, "chat-runner");
  rmSync(runnerBase, { recursive: true, force: true });
  mkdirSync(runnerBase, { recursive: true, mode: 0o700 });
  Object.assign(chat, {
    MOSS_CALENDAR_SHELL_WEB: shellWeb,
    JS754_RUNNER_BIN: join(target, "debug/moss-runner"),
    JS754_GATEWAY_BIN: join(target, "debug/moss-tool-gateway"),
    JS754_STAND_IN: stand,
    JS754_RUNNER_BASE: runnerBase,
    JS754_GOOGLE_STATE: join(target, "chat-google-state.json"),
    JS754_CHAT_SCRIPT: join(process.cwd(), "modules/connectors/tools/chat-browser.ts")
  });
}
cargo([
  "test",
  "--offline",
  "--locked",
  "--manifest-path",
  "rust-spike/module-host/Cargo.toml",
  "--test",
  "connectors_server",
  "--no-run"
]);
cargo(
  [
    "test",
    "--offline",
    "--locked",
    "--manifest-path",
    "rust-spike/module-host/Cargo.toml",
    "--test",
    "connectors_server",
    "--",
    "--ignored",
    "--nocapture"
  ],
  {
    ...(process.env.MOSS_CALENDAR_PUBLIC_HOST ? ciFirewallApproval(target) : {}),
    ...chat,
    MOSS_MODULE_SHARED_DIR: sharedDir,
    MOSS_CONNECTORS_BROWSER_SCRIPT: join(
      process.cwd(),
      "modules/connectors/tools/server-browser.ts"
    ),
    MOSS_CONNECTORS_BROWSER_OUT:
      process.env.MOSS_CONNECTORS_BROWSER_OUT ?? join(target, "connectors-shots"),
    JS43_APP_URL: urls.app,
    JS43_WORKER_URL: urls.worker,
    JS43_BOOTSTRAP_URL: urls.bootstrap,
    JS170_AUTH_URL: urls.auth,
    JS230_FAKE_GOOGLE: join(target, "debug/fake-google"),
    JS237_FAKE_MAIL: join(target, "debug/fake-mail"),
    JS270_FAKE_OUTLOOK: join(target, "debug/fake-outlook"),
    JS170_SERVER: join(target, "debug/moss-server"),
    JS170_CERTIFICATE: join(target, "debug/moss-network")
  },
  false
);
