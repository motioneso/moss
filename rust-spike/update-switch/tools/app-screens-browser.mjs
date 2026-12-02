// Real desktop app screens against the shared app code and a real throwaway server.
// No route interception and no fake replies. One case per run; the Python runner resets
// the fixture between cases and supplies generated values only.
/* global document */
import { chromium } from "@playwright/test";
import { readFile, mkdir } from "node:fs/promises";
import assert from "node:assert/strict";
import path from "node:path";

let input = "";
for await (const chunk of process.stdin) input += chunk;
const config = JSON.parse(input);
const browser = await chromium.launch({ args: ["--no-sandbox", "--force-prefers-reduced-motion"] });
const pages = [];
const sizes = { desktop: { width: 1280, height: 900 }, phone: { width: 390, height: 844 } };

async function open(origin, size = "desktop") {
  const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: sizes[size] });
  const page = await context.newPage();
  pages.push(page);
  page.setDefaultTimeout(180_000);
  await mkdir(config.proof, { recursive: true });
  page.shot = (name) => page.screenshot({ path: path.join(config.proof, `${size}-${name}.png`) });
  await page.goto(origin);
  return page;
}
const heading = (page, name) => page.getByRole("heading", { name, exact: true });
const back = (page, name) => page.getByRole("button", { name: `← ${name}`, exact: true });
const button = (page, name) => page.getByRole("button", { name, exact: true });
const trace = async () => readFile(config.trace, "utf8").catch(() => "");

async function noOverlap(page, label) {
  // Nothing may crowd its neighbour: every button keeps at least 8px from the next one.
  const gaps = await page.evaluate(() => {
    const boxes = [...document.querySelectorAll("button")]
      .filter((b) => b.offsetParent)
      .map((b) => b.getBoundingClientRect());
    const found = [];
    for (let i = 0; i < boxes.length; i++) {
      for (let j = i + 1; j < boxes.length; j++) {
        const a = boxes[i],
          b = boxes[j];
        const across = Math.min(a.right, b.right) - Math.max(a.left, b.left);
        const down = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
        if (across > 0 && down > 0) found.push("overlap");
        else if (down > 0 && Math.max(a.left, b.left) - Math.min(a.right, b.right) < 8)
          found.push("side");
        else if (across > 0 && Math.max(a.top, b.top) - Math.min(a.bottom, b.bottom) < 8)
          found.push("stack");
      }
    }
    return found;
  });
  assert.deepEqual(gaps, [], `${label}: buttons keep an 8px gap`);
}

const cases = {
  async firstRun() {
    for (const size of ["desktop", "phone"]) {
      const page = await open(config.origins.real, size);
      await heading(page, "Where does your Moss live?").waitFor();
      for (const name of [
        "This computer",
        "Another computer",
        "Restore a backup",
        "Move from Docker"
      ]) {
        await page.getByRole("button", { name }).first().waitFor();
      }
      await page.shot("first-run");
      await noOverlap(page, `first run ${size}`);
      await button(page, "Restore a backup").click();
      await heading(page, "Restore a backup").waitFor();
      await page.shot("restore");
      await page.goto(config.origins.real);
      await button(page, "Move from Docker").click();
      await heading(page, "Move from Docker").waitFor();
      await page.shot("docker-import");
      await page.goto(config.origins.real);
      await page.getByRole("button", { name: /Another computer/ }).click();
      await heading(page, "Connect to another computer").waitFor();
      await page.shot("another-computer");
      await page.context().close();
    }
  },

  async disk() {
    const expected = {
      real: null,
      on: "on",
      off: "off",
      unknown: "unknown",
      // A verified result without a protection claim must never read as On.
      unclaimed: "unknown"
    };
    for (const [mode, shown] of Object.entries(expected)) {
      const page = await open(config.origins[mode]);
      await page.getByRole("button", { name: /This computer/ }).click();
      await heading(page, "Disk encryption").waitFor();
      const badge = page.locator("[data-disk]");
      await badge.waitFor();
      const value = await badge.getAttribute("data-disk");
      if (shown) assert.equal(value, shown, `${mode} disk result shows ${shown}`);
      else assert.ok(["on", "off", "unknown"].includes(value), "the real result is one of three");
      const text = await page.locator("body").innerText();
      if (value !== "on") {
        assert.ok(
          !/protected|encrypted and|your data is safe/i.test(text),
          `${mode}: no protection claim`
        );
        await button(page, "Open disk settings").waitFor();
      } else {
        assert.equal(
          await button(page, "Open disk settings").count(),
          0,
          "On has no settings button"
        );
      }
      await page.shot(`disk-${mode}`);
      if (value === "off" || value === "unknown") {
        await button(page, "Open disk settings").click();
        await page.waitForTimeout(300);
        assert.ok((await trace()).includes("disk-settings"), "Open disk settings reaches the app");
      }
      await button(page, "Continue").click();
      await page.getByText("Servers", { exact: true }).first().waitFor();
      await page.shot(`disk-${mode}-continued`);
      await page.context().close();
    }
  },

  async servers() {
    for (const size of ["desktop", "phone"]) {
      const page = await open(config.origins.real, size);
      await page.getByRole("button", { name: /This computer/ }).click();
      await button(page, "Continue").click();
      await page.getByText("Running", { exact: true }).first().waitFor();
      const facts = page.getByLabel("This computer");
      await facts.waitFor();
      assert.match(await facts.innerText(), new RegExp(config.versions.old.replaceAll(".", "\\.")));
      await button(page, "Check for updates").waitFor();
      await button(page, "Back up now").waitFor();
      await page.shot("servers");
      await noOverlap(page, `servers ${size}`);
      const asked = page.waitForRequest((r) => r.url().endsWith("/settings/backups"));
      await button(page, "Back up now").click();
      await asked;
      await page.goto(config.origins.real);
      await page.getByRole("button", { name: /This computer/ }).click();
      await button(page, "Continue").click();
      await button(page, "Desktop settings").click();
      await heading(page, "Desktop settings").waitFor();
      await page.getByText(config.versions.old, { exact: false }).first().waitFor();
      const automatic = page.getByLabel("Update automatically");
      assert.equal(await automatic.isChecked(), false, "automatic updates start off");
      // The real input is visually hidden; a person clicks the switch itself.
      await page.locator(".jds-switch__track").click();
      await page
        .locator('input[aria-label="Update automatically"]:checked')
        .waitFor({ state: "attached" });
      // Leave and come back: the choice comes from the app, not from the page.
      await back(page, "Servers").click();
      await button(page, "Desktop settings").click();
      await heading(page, "Desktop settings").waitFor();
      assert.equal(
        await page.getByLabel("Update automatically").isChecked(),
        true,
        "the choice sticks"
      );
      await page.shot("desktop-settings");
      await noOverlap(page, `desktop settings ${size}`);
      // The app keeps this choice until it quits; later cases need it off.
      await page.locator(".jds-switch__track").click();
      await page
        .locator('input[aria-label="Update automatically"]:not(:checked)')
        .waitFor({ state: "attached" });
      await page.context().close();
    }
  },

  async serverPage() {
    for (const size of ["desktop", "phone"]) {
      const page = await open(config.server.origin + "/sign-in", size);
      const reply = await page
        .context()
        .request.post(config.server.origin + "/api/auth/sign-in/email", {
          data: { email: config.server.email, password: config.server.password },
          headers: { origin: config.server.origin }
        });
      assert.ok(reply.ok(), "the generated account signs in");
      await page.goto(config.server.origin + "/settings/updates");
      await heading(page, "Updates").waitFor();
      await page.locator("#version-row").waitFor({ state: "visible" });
      assert.match(
        await page.locator("#version").innerText(),
        new RegExp(config.versions.old.replaceAll(".", "\\."))
      );
      await page.shot("server-updates");
      await page.context().close();
    }
  },

  async updateAvailable() {
    const page = await open(config.origins.real);
    await page.getByRole("button", { name: /This computer/ }).click();
    await button(page, "Continue").click();
    await button(page, "Check for updates").click();
    await page.getByText(`Moss ${config.versions.next} is ready`, { exact: true }).waitFor();
    await button(page, "Later").waitFor();
    await page.shot("update-ready");
    await noOverlap(page, "update ready");
    await button(page, "Later").click();
    await page.getByText("Servers", { exact: true }).first().waitFor();
    assert.match(await page.getByLabel("This computer").innerText(), /is ready/);
    await page.shot("update-later");
    await page.context().close();
  },

  async updating() {
    const page = await open(config.origins.real);
    await page.getByRole("button", { name: /This computer/ }).click();
    await button(page, "Continue").click();
    await button(page, "Check for updates").click();
    await button(page, "Update now").click();
    const list = page.getByRole("list", { name: "Update progress" });
    await list.waitFor();
    await page.shot("updating-start");
    const seen = new Set();
    for (let i = 0; i < 4000; i++) {
      const done = await page.locator("ol.connect-progress li.done").count();
      seen.add(done);
      if (done === 3) await page.shot("updating-middle");
      if ((await page.getByLabel("This computer").count()) > 0) break;
      await page.waitForTimeout(100);
    }
    assert.ok(seen.size >= 2, "progress moves while the updater runs");
    await page.getByText("Running", { exact: true }).first().waitFor();
    assert.match(
      await page.getByLabel("This computer").innerText(),
      new RegExp(config.versions.next.replaceAll(".", "\\."))
    );
    await page.shot("updated");
    await page.context().close();
  },

  async failed() {
    const page = await open(config.origins.real);
    await page.getByRole("button", { name: /This computer/ }).click();
    await button(page, "Continue").click();
    await button(page, "Check for updates").click();
    await button(page, "Update now").click();
    await page
      .getByText("Update failed. Your previous version is running.", { exact: true })
      .waitFor();
    assert.equal(
      await button(page, "Restore last backup").count(),
      0,
      "a rolled-back update needs no restore"
    );
    await button(page, "Show details").click();
    await page.getByText("app_update_failed_rolled_back", { exact: true }).waitFor();
    await page.shot("rolled-back");
    await noOverlap(page, "rolled back");
    await button(page, "Servers").click();
    await page.getByText("Servers", { exact: true }).first().waitFor();
    assert.match(
      await page.getByLabel("This computer").innerText(),
      new RegExp(config.versions.old.replaceAll(".", "\\."))
    );
    await page.context().close();
  },

  async recovery() {
    const page = await open(config.origins.paused);
    await page.getByRole("button", { name: /This computer/ }).click();
    await button(page, "Continue").click();
    await button(page, "Check for updates").click();
    await button(page, "Update now").click();
    // The updater stops itself at the named step. A real kill there leaves recovery needed.
    let marker = null;
    for (let i = 0; i < 6000 && !marker; i++) {
      const raw = await readFile(config.pause, "utf8").catch(() => "");
      try {
        const parsed = JSON.parse(raw);
        if (parsed.step === config.pauseStep && Number.isInteger(parsed.pid)) marker = parsed;
      } catch {
        // The pause file is not complete JSON yet; read it again.
      }
      if (!marker) await page.waitForTimeout(100);
    }
    assert.ok(marker, "the updater reached the pause step");
    process.kill(marker.pid, "SIGKILL");
    await page.getByText("Moss needs your help to finish the update.", { exact: true }).waitFor();
    await button(page, "Restore last backup").waitFor();
    await page.shot("recovery-needed");
    await noOverlap(page, "recovery needed");
    await button(page, "Restore last backup").click();
    await heading(page, "Restore a backup").waitFor();
    await page.context().close();
  }
};

try {
  await cases[config.case]();
  console.log(`app-screens ${config.case} PASS`);
} catch (error) {
  console.error(String(error && error.stack ? error.stack : error).slice(0, 4000));
  // What the person would have seen when the case stopped.
  const seen = await pages
    .at(-1)
    ?.locator("body")
    .innerText({ timeout: 5000 })
    .catch(() => "");
  console.error(`SCREEN TEXT: ${String(seen).replace(/\s+/g, " ").slice(0, 600)}`);
  process.exitCode = 1;
} finally {
  await browser.close();
}
