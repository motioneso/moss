/**
 * Real-browser proof of Gmail and Calendar full control, run by the Connectors live gate after
 * Google is connected (JS754_CHAT=1). Nothing is intercepted. A scripted stand-in agent program
 * picks the tools; the server, cards, receipts and Gmail API calls are real.
 * Needs ORIGIN, EMAIL, PASSWORD, OUT, GOOGLE_STATE, MAIL_USER and MAIL_PASSWORD.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { chromium, expect as pwExpect, type Page } from "@playwright/test";

const env = process.env;
for (const name of [
  "ORIGIN",
  "EMAIL",
  "PASSWORD",
  "OUT",
  "GOOGLE_STATE",
  "MAIL_USER",
  "MAIL_PASSWORD"
]) {
  if (!env[name]) throw new Error(`Set ${name}`);
}
const origin = env.ORIGIN!;
const out = env.OUT!;
const expect = pwExpect.configure({ timeout: 60_000 });
const browser = await chromium.launch({ channel: env.PW_CHANNEL || undefined });
const context = await browser.newContext({
  ignoreHTTPSErrors: true,
  viewport: { width: 1280, height: 1020 }
});
const page = await context.newPage();
const signIn = await context.request.post(`${origin}/api/auth/sign-in/email`, {
  headers: { origin },
  data: { email: env.EMAIL, password: env.PASSWORD }
});
assert.equal(signIn.status(), 200, "sign-in");

type Google = {
  sent: string[];
  sentThreads: string[];
  refusedDeletes: string[];
  messages: { subject: string; id: string; labels: string[] | null }[];
};
const google = (): Google => JSON.parse(readFileSync(env.GOOGLE_STATE!, "utf8"));
const mailbox = (subject: string) => google().messages.find((m) => m.subject === subject)!;
const shot = (name: string) => page.screenshot({ path: join(out, name) });

// The two messages the run acts on, as the server cached them from the fake Gmail.
const replyTarget = "Quarterly plan";
const deleteTarget = "Invoice reminder";
let cached: { id: string; subject: string }[] = [];
for (let i = 0; i < 120; i++) {
  const response = await context.request.get(`${origin}/api/m/email/messages`, {
    headers: { origin }
  });
  if (response.status() === 200) {
    const body = await response.json();
    const rows = (Array.isArray(body) ? body : (body.messages ?? body.items ?? [])) as {
      id: string;
      subject?: string;
    }[];
    cached = rows.map((r) => ({ id: r.id, subject: r.subject ?? "" }));
    if (
      cached.some((m) => m.subject === replyTarget) &&
      cached.some((m) => m.subject === deleteTarget)
    )
      break;
  }
  await new Promise((done) => setTimeout(done, 500));
}
const replyId = cached.find((m) => m.subject === replyTarget)?.id;
const deleteId = cached.find((m) => m.subject === deleteTarget)?.id;
assert.ok(replyId && deleteId, `Gmail messages were not cached: ${JSON.stringify(cached)}`);
assert.equal(google().sent.length, 0, "nothing sent yet");
assert.ok(!mailbox(deleteTarget).labels?.includes("TRASH"), "nothing trashed yet");

// 1. Flip the switches on the Email settings screen: "Send a reply" off, "Delete" on.
await page.goto(
  `${origin}/module-frame?module=email&path=${encodeURIComponent("/settings/email")}`
);
const settings = page.frameLocator("#frame");
const sendSwitch = settings.getByLabel("Send a reply", { exact: true });
const deleteSwitch = settings.getByLabel("Delete", { exact: true });
await sendSwitch.waitFor({ state: "attached", timeout: 60_000 });
const toggle = (name: string) =>
  settings
    .locator("label.jds-switch")
    .filter({ has: settings.getByText(name, { exact: true }) })
    .click();
if (await sendSwitch.isChecked()) await toggle("Send a reply");
await expect(sendSwitch).not.toBeChecked();
if (!(await deleteSwitch.isChecked())) await toggle("Delete");
await expect(deleteSwitch).toBeChecked();
await shot("email-switches.png");
// The choice is saved, not just painted.
await page.reload();
await expect(settings.getByLabel("Send a reply", { exact: true })).not.toBeChecked();
await expect(settings.getByLabel("Delete", { exact: true })).toBeChecked();
console.log('PASS Email settings: "Send a reply" saved off and "Delete" saved on');

// 2. Ask Moss in chat to reply to one message.
await page.goto(`${origin}/`);
if (
  !(await page
    .getByRole("button", { name: "Open conversations" })
    .isVisible()
    .catch(() => false))
) {
  await page.getByRole("button", { name: /^Chat with/ }).click();
}
const ask = async (text: string) => {
  await page.getByRole("textbox", { name: /^Message/ }).fill(text);
  await page.getByRole("button", { name: "Send", exact: true }).click();
};
const replyBody = "Thanks, the plan works for me. See you Friday.";
await ask(
  `ACT_RAW: email_sendReply ${JSON.stringify({ cacheMessageId: replyId, body: replyBody })}`
);
const receipts = page.locator(".chatd-receipt");
await expect(receipts)
  .toHaveCount(1, { timeout: 45_000 })
  .catch(async (error) => {
    await shot("reply-failed.png");
    console.log("PAGE TEXT AT FAILURE:", (await page.locator("body").innerText()).slice(0, 3000));
    throw error;
  });
await expect(receipts.first().getByRole("status")).toHaveText("Done");
await expect(page.getByRole("region", { name: "Action request" })).toHaveCount(0);
await shot("reply-done-receipt.png");
const afterReply = google();
assert.equal(afterReply.sent.length, 1, "the reply went out exactly once");
assert.ok(afterReply.sent[0]!.includes(replyBody), "the sent message carries the reply text");
assert.ok(
  !mailbox(deleteTarget).labels?.includes("TRASH") &&
    !mailbox(replyTarget).labels?.includes("TRASH"),
  "the reply trashed nothing"
);
console.log("PASS reply with the switch off: a Done receipt, one Gmail send, no card");

// 3. Ask Moss to delete another message. Delete is on, so a red card must wait for approval.
await ask(`ACT_RAW: email_trash ${JSON.stringify({ messageIds: [deleteId] })}`);
const card = page.getByRole("region", { name: "Action request" });
await expect(card).toHaveCount(1);
await expect(card.getByRole("button", { name: "Approve", exact: true })).toBeVisible();
const cardText = await card.innerText();
assert.ok(cardText.includes(deleteTarget), `the card names the message to delete: ${cardText}`);
assert.ok(!cardText.includes(replyTarget), "the card is the delete card, not the reply turn");
await expect(receipts).toHaveCount(1);
await shot("delete-card.png");
// Waiting is not an accident of timing: Gmail has seen no trash call while the card is open.
await page.waitForTimeout(2000);
assert.ok(!mailbox(deleteTarget).labels?.includes("TRASH"), "not trashed while the card waits");
assert.equal(google().sent.length, 1, "no second send");

// 4. Approve the card.
await card.getByRole("button", { name: "Approve", exact: true }).click();
await expect(receipts)
  .toHaveCount(2, { timeout: 45_000 })
  .catch(async (error) => {
    await shot("delete-failed.png");
    const text = await page.locator("body").innerText();
    console.log(
      "PAGE TEXT AT FAILURE:",
      text.slice(Math.max(0, text.indexOf("Moss\nConnected")), 3500)
    );
    console.log("GOOGLE STATE:", JSON.stringify(google()).slice(0, 1500));
    throw error;
  });
await expect(card).toHaveCount(0);
await shot("delete-done-receipt.png");
const final = google();
assert.ok(mailbox(deleteTarget).labels?.includes("TRASH"), "the message is in Trash after Approve");
assert.deepEqual(final.refusedDeletes, [], "nothing was permanently deleted");
assert.equal(final.sent.length, 1, "still exactly one send");
console.log(
  "PASS delete with the switch on: a card, nothing trashed while it waited, trashed after Approve"
);

// 5. Connect: no Gmail app-password preset, and generic IMAP still works on the server.
await page.goto(
  `${origin}/module-frame?module=connectors&path=${encodeURIComponent("/settings/connections")}`
);
const connect = page.frameLocator("#frame");
await connect.getByRole("button", { name: "Connect Google" }).waitFor({ timeout: 60_000 });
assert.equal(await connect.getByRole("button", { name: "Connect Gmail" }).count(), 0);
assert.equal(await connect.getByText("app password", { exact: false }).count(), 0);
await shot("connect-screen.png");
const probe = (providerId: string, password: string) =>
  context.request.post(`${origin}/api/m/connectors/imap/test-connection`, {
    headers: { origin },
    data: { providerId, username: env.MAIL_USER, password }
  });
const gmailPreset = await probe("imap-gmail", env.MAIL_PASSWORD!);
assert.equal(gmailPreset.status(), 400, "the Gmail app-password preset is refused by the server");
const generic = await probe("imap-yahoo", env.MAIL_PASSWORD!);
assert.equal(generic.status(), 200, "generic IMAP is still accepted");
assert.equal((await generic.json()).result, "ok", "generic IMAP login still checks out");
console.log("PASS Connect: no Gmail app-password preset, generic IMAP still offered and working");

await browser.close();
