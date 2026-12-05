// Phase 8 part 5, proof (d). Seals a push signing key and a device subscription with the old
// app's own code, starts a stand-in push service on this machine, runs the Rust sender against
// it, and checks what arrives. Disposable data only; no database and no network beyond loopback.
//
// Usage (from a folder with node_modules): tsx phase8-push-proof.ts <rust-test-binary> <port>
import assert from "node:assert/strict";
import {
  createECDH,
  createHmac,
  createPublicKey,
  createVerify,
  createDecipheriv,
  randomBytes
} from "node:crypto";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import webpush from "web-push";
import {
  createPushSigningCipher,
  createPushSubscriptionCipher
} from "../../../packages/notifications/src/push-crypto.js";

const [binary, portText] = process.argv.slice(2);
assert(binary && portText, "usage: <rust-test-binary> <port>");
const port = Number(portText);
const secret = randomBytes(24).toString("hex");
const env = { NODE_ENV: "production", JARVIS_AI_SECRET_KEY: secret, JARVIS_AI_SECRET_KEY_ID: "v1" };
const host = "push.example.com";

const b64 = (b: Buffer) => b.toString("base64url");
const fromB64 = (s: string) => Buffer.from(s, "base64url");

function sealKey(keys: { publicKey: string; privateKey: string }) {
  return {
    publicKey: keys.publicKey,
    sealed: createPushSigningCipher(env).encryptJson({ privateKey: keys.privateKey })
  };
}
const carried = webpush.generateVAPIDKeys();
const stranger = webpush.generateVAPIDKeys();

// The device: its own keys, as a browser would hand them over at subscribe time.
const device = createECDH("prime256v1");
device.generateKeys();
const deviceAuth = randomBytes(16);
const endpoint = `https://${host}/send/${randomBytes(8).toString("hex")}`;
const subscription = createPushSubscriptionCipher(env).encryptJson({
  endpoint,
  p256dh: b64(device.getPublicKey()),
  auth: b64(deviceAuth)
});

function hkdf(salt: Buffer, ikm: Buffer, info: Buffer, length: number) {
  const prk = createHmac("sha256", salt).update(ikm).digest();
  return createHmac("sha256", prk)
    .update(Buffer.concat([info, Buffer.from([1])]))
    .digest()
    .subarray(0, length);
}
function decrypt(body: Buffer): string {
  const salt = body.subarray(0, 16);
  const idLength = body[20]!;
  const senderPublic = body.subarray(21, 21 + idLength);
  const cipherText = body.subarray(21 + idLength);
  const shared = device.computeSecret(senderPublic);
  const key = hkdf(
    deviceAuth,
    shared,
    Buffer.concat([Buffer.from("WebPush: info\0"), device.getPublicKey(), senderPublic]),
    32
  );
  const cek = hkdf(salt, key, Buffer.from("Content-Encoding: aes128gcm\0"), 16);
  const nonce = hkdf(salt, key, Buffer.from("Content-Encoding: nonce\0"), 12);
  const tag = cipherText.subarray(cipherText.length - 16);
  const d = createDecipheriv("aes-128-gcm", cek, nonce);
  d.setAuthTag(tag);
  const plain = Buffer.concat([d.update(cipherText.subarray(0, cipherText.length - 16)), d.final()]);
  return plain.subarray(0, plain.lastIndexOf(2)).toString();
}
// Checks the signature against the key the device was given at subscribe time, never the key
// the request claims for itself.
function signedByCarriedKey(authorization: string): boolean {
  const token = /^vapid t=([^,]+),/.exec(authorization)?.[1];
  if (!token) return false;
  const [head, claims, signature] = token.split(".");
  if (!head || !claims || !signature) return false;
  const raw = fromB64(carried.publicKey);
  const publicKey = createPublicKey({
    key: {
      kty: "EC",
      crv: "P-256",
      x: b64(raw.subarray(1, 33)),
      y: b64(raw.subarray(33, 65))
    },
    format: "jwk"
  });
  const verify = createVerify("SHA256").update(`${head}.${claims}`);
  const body = JSON.parse(fromB64(claims).toString());
  return (
    body.aud === `https://${host}` &&
    verify.verify({ key: publicKey, dsaEncoding: "ieee-p1363" }, fromB64(signature))
  );
}

const received: string[] = [];
const refused: string[] = [];
const peer = http.createServer((req, res) => {
  const chunks: Buffer[] = [];
  req.on("data", (c: Buffer) => chunks.push(c));
  req.on("end", () => {
    try {
      assert(signedByCarriedKey(String(req.headers.authorization)), "signature");
      received.push(decrypt(Buffer.concat(chunks)));
      res.writeHead(201).end();
    } catch (error) {
      refused.push(String(error));
      res.writeHead(403).end();
    }
  });
});
await new Promise<void>((ok) => peer.listen(port, "127.0.0.1", ok));

const scratch = mkdtempSync(join(tmpdir(), "phase8-push-"));
const fixture = join(scratch, "fixture.json");
writeFileSync(
  fixture,
  JSON.stringify({ key: sealKey(carried), otherKey: sealKey(stranger), subscription })
);
// Async so this process keeps answering as the stand-in push service while the test runs.
function runRust(control: boolean) {
  received.length = 0;
  refused.length = 0;
  return new Promise<{ ok: boolean; out: string }>((done) => {
    const child = spawn(binary!, ["--ignored", "--nocapture", "phase8_push"], {
      env: {
        PATH: process.env.PATH,
        PHASE8_PUSH_FIXTURE: fixture,
        PHASE8_PUSH_SECRET: secret,
        MOSS_TEST_ONLY_PUSH_PEER: `${host}=http://127.0.0.1:${port}`,
        ...(control ? { PHASE8_PUSH_CONTROL: "1" } : {})
      }
    });
    let out = "";
    child.stdout.on("data", (c) => (out += c));
    child.stderr.on("data", (c) => (out += c));
    child.on("close", (code) => done({ ok: code === 0, out }));
  });
}
try {
  const good = await runRust(false);
  assert(good.ok, `the push did not reach the device:\n${good.out.slice(-2000)}`);
  assert.equal(received.length, 1, "the stand-in received no push");
  const message = JSON.parse(received[0]!);
  assert.equal(message.title, "Moss");
  console.log("ok: a device subscribed before the move received a push signed with the carried key");

  const control = await runRust(true);
  assert(!control.ok, "control: a push signed with a stranger key must not pass");
  assert(control.out.includes("the push did not reach the device"), `control failed for another reason:\n${control.out.slice(-1500)}`);
  assert.equal(received.length, 0, "control: the stand-in accepted a stranger signature");
  assert(refused.length >= 1 && refused[0]!.includes("signature"), "control: refusal was not the signature check");
  console.log("ok: control - the stand-in refused a push signed with another key, and the Rust test failed");
  console.log("phase8_push (d): PASS");
} finally {
  peer.close();
  rmSync(scratch, { recursive: true, force: true });
}
