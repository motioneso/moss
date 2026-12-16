// Phase 8 part 5d, proof. Seals a connector credential with the old app's own code before a
// connector key rotation, exports the old app's environment after it, runs the real Rust import
// step and the server's own key lookup, and checks the credential opens. Disposable data only;
// no database and no network.
//
// Usage (from a folder with node_modules): tsx phase8-connector-proof.ts <rust-test-binary>
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createConnectorSecretCipher } from "../../../packages/connectors/src/crypto.js";

const [binary] = process.argv.slice(2);
assert(binary, "usage: <rust-test-binary>");
const retiredSecret = randomBytes(32).toString("hex");
const currentSecret = randomBytes(32).toString("hex");
// The old app before the rotation, where the account was connected.
const before = {
  NODE_ENV: "production",
  JARVIS_CONNECTOR_SECRET_KEY: retiredSecret,
  JARVIS_CONNECTOR_SECRET_KEY_ID: "v1"
};
// And after it.
const after = {
  NODE_ENV: "production",
  JARVIS_CONNECTOR_SECRET_KEY: currentSecret,
  JARVIS_CONNECTOR_SECRET_KEY_ID: "v2",
  JARVIS_CONNECTOR_SECRET_KEYS: JSON.stringify({ v1: retiredSecret })
};
const sealed = createConnectorSecretCipher(before).encryptJson({
  refreshToken: "sentinel-refresh-token"
});
assert.equal((sealed as { keyId?: string }).keyId, "v1");

// The old app's own code opens it after the rotation, and cannot without the retired key.
const open = (env: Record<string, string>) => {
  const cipher = createConnectorSecretCipher(env);
  return cipher.decryptJson(cipher.parseEnvelope(sealed));
};
assert.deepEqual(open(after), { refreshToken: "sentinel-refresh-token" });
const withoutRetired = { ...after } as Record<string, string>;
delete withoutRetired.JARVIS_CONNECTOR_SECRET_KEYS;
assert.throws(() => open(withoutRetired), "the old app cannot open it without the retired key");

// What `docker inspect` of the old app holds: each container's environment.
const exportBundle = (vars: Record<string, string>) => {
  const environment = Object.entries({
    ...vars,
    JARVIS_AI_SECRET_KEY: randomBytes(32).toString("hex"),
    BETTER_AUTH_SECRET: randomBytes(32).toString("hex")
  }).map(([k, v]) => `${k}=${v}`);
  return { containers: [{ environment }, { environment }] };
};
const scratch = mkdtempSync(join(tmpdir(), "phase8-connector-"));
try {
  const fixture = join(scratch, "fixture.json");
  writeFileSync(
    fixture,
    JSON.stringify({
      sealed,
      bundle: exportBundle(after),
      bundleWithoutRetired: exportBundle(withoutRetired)
    })
  );
  const run = (control: boolean) => {
    const result = spawnSync(binary, ["--ignored", "--nocapture", "phase8_connector"], {
      env: {
        PATH: process.env.PATH,
        PHASE8_CONNECTOR_FIXTURE: fixture,
        ...(control ? { PHASE8_CONNECTOR_CONTROL: "1" } : {})
      },
      encoding: "utf8"
    });
    return { ok: result.status === 0, out: `${result.stdout}${result.stderr}` };
  };
  const good = run(false);
  assert(good.ok && good.out.includes("opened=true"), `did not open:\n${good.out.slice(-2000)}`);
  console.log("ok: a connector credential sealed before a key rotation opens after the import");
  const control = run(true);
  assert(!control.ok, "control: an export without the retired key must not open the credential");
  assert(
    control.out.includes("opened=false"),
    `control failed for another reason:\n${control.out.slice(-1500)}`
  );
  console.log("ok: control - exported without the retired key the credential does not open");
  console.log("phase8_connector (5d): PASS");
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
