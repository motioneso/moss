/**
 * Firewall approval for module server gates.
 *
 * Disposable CI exercises the real firewall with scripted owner approval.
 * Local Linux fixtures exercise the same helper against a private fake manager.
 * Neither path changes release authorization or claims local OS firewall proof.
 */
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  writeFileSync
} from "node:fs";
import { delimiter, join } from "node:path";

export function ciFirewallApproval(target: string): Record<string, string> {
  if (process.env.JARVIS_GATE_RUN !== "1") throw new Error("Use verify-gate");
  if (process.env.GITHUB_ACTIONS !== "true") {
    if (process.platform !== "linux") return {};
    const path = process.env.PATH ?? "";
    if (path.split(delimiter).some((dir) => existsSync(join(dir, "firewall-cmd")))) {
      throw new Error("The local firewall fixture needs a PATH without firewalld");
    }
    mkdirSync(target, { recursive: true });
    const bin = mkdtempSync(join(target, "fixture-firewall-"));
    const manager = join(bin, "ufw");
    writeFileSync(manager, readFileSync(new URL("./fixture-firewall.py", import.meta.url)), {
      mode: 0o700
    });
    chmodSync(manager, 0o700);
    const approval = join(bin, "approve");
    writeFileSync(approval, '#!/bin/sh\nexec "$@"\n', { mode: 0o700 });
    chmodSync(approval, 0o700);
    return { PATH: bin + delimiter + path, MOSS_FIREWALL_STAND_IN: approval };
  }
  if (spawnSync("sudo", ["-n", "ufw", "show", "added"], { stdio: "inherit" }).status !== 0) {
    throw new Error("The CI firewall approval needs passwordless sudo and ufw");
  }
  const standIn = join(target, "firewall-approve");
  writeFileSync(standIn, '#!/bin/sh\nexec sudo -n -- "$@"\n', { mode: 0o700 });
  chmodSync(standIn, 0o700);
  return { MOSS_FIREWALL_STAND_IN: standIn };
}
