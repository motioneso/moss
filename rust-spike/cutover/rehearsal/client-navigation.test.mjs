import assert from "node:assert/strict";
import { test } from "node:test";
import vm from "node:vm";
import { launchInstalledApp, settleAppPage, fillSavedDraft } from "./client-navigation.mjs";

test("PWA launch waits for the app URL and loaded document before evaluation", async () => {
  const events = [];
  let loaded = false;
  const page = {
    setDefaultTimeout() {},
    async waitForURL(predicate, options) {
      assert.equal(predicate(new URL("about:blank")), false);
      assert.equal(predicate(new URL("https://fixture.invalid/")), true);
      assert.equal(options.waitUntil, "load");
      events.push("app loaded");
      loaded = true;
    },
    async waitForFunction(predicate, origin) {
      for (const [actualOrigin, readyState, expected] of [
        [origin, "complete", true],
        [origin, "loading", false],
        ["null", "complete", false]
      ]) {
        assert.equal(
          vm.runInNewContext(`(${predicate.toString()})(origin)`, {
            origin,
            location: { origin: actualOrigin },
            document: { readyState }
          }),
          expected
        );
      }
      assert.equal(loaded, true);
      assert.equal(origin, "https://fixture.invalid");
      events.push("ready");
    }
  };
  const context = {
    async waitForEvent() {
      events.push("listening");
      return page;
    }
  };
  const cdp = {
    async send(method) {
      events.push(method);
    }
  };
  assert.equal(await launchInstalledApp(context, cdp, "https://fixture.invalid"), page);
  assert.deepEqual(events, ["listening", "PWA.launch", "app loaded", "ready"]);
});

test("a failed navigation cannot count as an app launch", async () => {
  await assert.rejects(
    settleAppPage(
      {
        async waitForURL() {
          throw Error("navigation failed");
        }
      },
      "https://fixture.invalid"
    ),
    /navigation failed/
  );
});

test("an old shell drawer replaced during startup is reopened and saved", async () => {
  let fills = 0,
    opens = 0,
    visible = true,
    saved = false;
  const box = {
    first() {
      return this;
    },
    async isVisible() {
      return visible;
    },
    async fill() {
      if (++fills === 1) {
        visible = false;
        throw Error("element detached");
      }
      saved = true;
    }
  };
  const page = {
    async evaluate() {
      return { available: true };
    },
    locator() {
      return box;
    },
    getByRole() {
      return {
        async click() {
          opens++;
          visible = true;
        }
      };
    },
    async waitForURL() {},
    async waitForFunction(_predicate, expected) {
      if (expected === "draft") assert.equal(saved, true);
    }
  };
  assert.equal(await fillSavedDraft(page, "https://fixture.invalid", "draft"), box);
  assert.equal(fills, 2);
  assert.equal(opens, 1);
  assert.equal(saved, true);
});

test("a composer that never saves fails instead of declaring a draft", async () => {
  let fills = 0;
  const box = {
    first() {
      return this;
    },
    async isVisible() {
      return true;
    },
    async fill() {
      fills++;
    }
  };
  const page = {
    async evaluate() {
      return { available: true };
    },
    locator() {
      return box;
    },
    async waitForURL() {},
    async waitForFunction(_predicate, expected) {
      if (expected === "draft") throw Error("draft not saved");
    }
  };
  await assert.rejects(fillSavedDraft(page, "https://fixture.invalid", "draft"), /draft not saved/);
  assert.equal(fills, 2);
});

// The installed old app can briefly expose an editable box before its no-model answer.
test("a fast fill cannot hide a missing chat-model fixture", async () => {
  let opened = false;
  const box = {
    first() {
      return this;
    },
    async isVisible() {
      return true;
    },
    async fill() {}
  };
  const page = {
    async evaluate() {
      return { available: false, reason: "needs-config" };
    },
    locator() {
      return box;
    },
    getByRole() {
      return {
        async click() {
          opened = true;
        }
      };
    },
    async waitForFunction() {},
    async waitForURL() {}
  };
  await assert.rejects(
    fillSavedDraft(page, "https://fixture.invalid", "draft"),
    /Chat fixture has no available model.*needs-config/
  );
  assert.equal(opened, false);
});
