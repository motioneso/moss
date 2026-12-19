import { join } from "node:path";
import { spawnSync } from "node:child_process";

export function buildDigestImportFixture(): string {
  if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use scripts/run-gate.sh");
  if (!process.env.CARGO_TARGET_DIR) throw new Error("Set a task-owned CARGO_TARGET_DIR");
  const target =
    process.env.DIGEST_IMPORT_TARGET_DIR ?? join(process.env.CARGO_TARGET_DIR, "digest-import");
  const build = spawnSync(
    "nice",
    [
      "-n",
      "10",
      "cargo",
      "+1.95.0",
      "build",
      "--locked",
      "--offline",
      "-j",
      "4",
      "--manifest-path",
      "rust-spike/Cargo.toml",
      "-p",
      "moss-backup",
      "--bin",
      "pending-jobs-fixture"
    ],
    { stdio: "inherit", env: { ...process.env, CARGO_TARGET_DIR: target } }
  );
  if (build.status !== 0) process.exit(build.status ?? 1);
  return join(
    target,
    "debug",
    process.platform === "win32" ? "pending-jobs-fixture.exe" : "pending-jobs-fixture"
  );
}
