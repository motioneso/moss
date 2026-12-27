// Host Chromium regression against the installed old app's observed chip markup.
// CLIENT_TEST_CHROMIUM can select an already-cached executable; nothing is installed.
import assert from "node:assert/strict";
import { test } from "node:test";
import { chromium } from "playwright-core";
import { failedAttachment } from "./client-navigation.mjs";

test("the real failed chip is detected by file and visible state, not tooltip text", async () => {
  const browser = await chromium.launch({
    headless: true,
    ...(process.env.CLIENT_TEST_CHROMIUM
      ? { executablePath: process.env.CLIENT_TEST_CHROMIUM }
      : {}),
    args: ["--no-sandbox"]
  });
  try {
    const page = await browser.newPage();
    // SVG decoration omitted; classes, title, names, status and remove button match
    // the actual installed old composer inspected in the kept F28 diagnostic pair.
    await page.setContent(`
      <div class="chatd-attach__row" aria-label="Pending attachments">
        <span class="chatd-attach__chip is-error" title="Upload failed. Please try again.">
          <span class="chatd-attach__name">f24-synthetic.txt</span>
          <span class="chatd-attach__meta">failed</span>
          <button aria-label="Remove f24-synthetic.txt" class="chatd-attach__x" type="button">x</button>
        </span>
      </div>`);
    assert.equal(
      await page.getByText("Upload failed. Please try again.", { exact: true }).isVisible(),
      false
    );
    assert.equal(await failedAttachment(page, "f24-synthetic.txt").isVisible(), true);
    assert.equal(await failedAttachment(page, "other.txt").isVisible(), false);
    assert.equal(await failedAttachment(page, "synthetic.txt").isVisible(), false);
    await page.locator(".chatd-attach__meta").evaluate((e) => {
      e.textContent = "uploading…";
    });
    assert.equal(await failedAttachment(page, "f24-synthetic.txt").isVisible(), false);
    await page.locator(".chatd-attach__meta").evaluate((e) => {
      e.textContent = "failed";
    });
    await page.locator(".chatd-attach__chip").evaluate((e) => e.classList.remove("is-error"));
    assert.equal(await failedAttachment(page, "f24-synthetic.txt").isVisible(), false);
    await page.locator(".chatd-attach__chip").evaluate((e) => e.classList.add("is-error"));
    await page.locator('[aria-label="Pending attachments"]').evaluate((e) => {
      e.style.display = "none";
    });
    assert.equal(await failedAttachment(page, "f24-synthetic.txt").isVisible(), false);
  } finally {
    await browser.close();
  }
});
