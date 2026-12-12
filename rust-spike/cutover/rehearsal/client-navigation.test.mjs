import assert from "node:assert/strict";
import { test } from "node:test";
import vm from "node:vm";
import {
  launchInstalledApp,
  settleAppPage,
  fillSavedDraft,
  waitForReplacementWorker,
  closeAppWindows,
  relaunchUpdatedApp,
  signInAndEnterApp
} from "./client-navigation.mjs";

test("successful API sign-in enters the root in the same window before measuring it", async () => {
  const events = [];
  const account = { email: "owner@fixture.invalid", password: "synthetic" };
  const page = {
    async evaluate(fn, value) {
      const result = await vm.runInNewContext(`(${fn.toString()})(account)`, {
        account: value,
        fetch: async (path, options) => {
          assert.equal(path, "/api/auth/sign-in/email");
          assert.equal(options.method, "POST");
          assert.equal(options.headers["content-type"], "application/json");
          assert.deepEqual(JSON.parse(options.body), account);
          events.push("sign-in");
          return { status: 200 };
        }
      });
      return result;
    },
    async goto(url) {
      events.push(url);
    },
    async reload() {
      throw Error("reload retains /sign-in");
    },
    async waitForURL(predicate, options) {
      assert.equal(predicate(new URL("https://fixture.invalid/today")), true);
      assert.equal(options.waitUntil, "load");
      events.push("loaded");
    },
    async waitForFunction() {
      events.push("settled");
    }
  };
  assert.equal(await signInAndEnterApp(page, "https://fixture.invalid", account), 200);
  assert.deepEqual(events, ["sign-in", "https://fixture.invalid/", "loaded", "settled"]);
});

test("a refused API sign-in cannot navigate or pass the authenticated return", async () => {
  for (const status of [401, 403, 500]) {
    const page = {
      async evaluate() {
        return status;
      },
      async goto() {
        assert.fail("must not enter the app after refused sign-in");
      }
    };
    await assert.rejects(
      signInAndEnterApp(page, "https://fixture.invalid", {}),
      new RegExp(`HTTP ${status}`)
    );
  }
});

test("activating releases all old app windows but still requires activated", async () => {
  const scriptURL = "https://fixture.invalid/service-worker.js";
  const versions = new Map([["new", { versionId: "new", scriptURL, status: "activating" }]]);
  let releases = 0;
  await assert.rejects(
    waitForReplacementWorker({ async send() {} }, versions, scriptURL, "old", 10),
    /activation timed out/
  );
  assert.equal(
    await waitForReplacementWorker(
      { async send() {} },
      versions,
      scriptURL,
      "old",
      100,
      async () => {
        releases++;
        versions.set("new", { ...versions.get("new"), status: "activated" });
      }
    ),
    "new"
  );
  assert.equal(releases, 1);
  const closed = [];
  await closeAppWindows(
    {
      pages: () =>
        [
          "about:blank",
          "https://fixture.invalid/",
          "https://fixture.invalid/chat",
          "https://other.invalid/"
        ].map((url) => ({ url: () => url, close: async () => closed.push(url) }))
    },
    "https://fixture.invalid"
  );
  assert.deepEqual(closed, ["https://fixture.invalid/", "https://fixture.invalid/chat"]);
});

test("closing clients does not turn an activating worker into a passing result", async () => {
  const scriptURL = "https://fixture.invalid/service-worker.js";
  let releases = 0;
  await assert.rejects(
    waitForReplacementWorker(
      { async send() {} },
      new Map([["new", { versionId: "new", scriptURL, status: "activating" }]]),
      scriptURL,
      "old",
      15,
      async () => {
        releases++;
      }
    ),
    /activation timed out/
  );
  assert.equal(releases, 1);
});

test("worker return requires a changed activated version at the original script", async () => {
  const scriptURL = "https://fixture.invalid/service-worker.js";
  for (const version of [
    { versionId: "old", scriptURL, status: "activated" },
    { versionId: "new", scriptURL, status: "installing" },
    { versionId: "new", scriptURL: "https://other.invalid/service-worker.js", status: "activated" }
  ]) {
    await assert.rejects(
      waitForReplacementWorker(
        { async send() {} },
        new Map([[version.versionId, version]]),
        scriptURL,
        "old",
        10
      ),
      /activation timed out/
    );
  }
  const cdp = {
    async send(method, params) {
      assert.equal(method, "ServiceWorker.updateRegistration");
      assert.deepEqual(params, { scopeURL: "https://fixture.invalid/" });
    }
  };
  assert.equal(
    await waitForReplacementWorker(
      cdp,
      new Map([["new", { versionId: "new", scriptURL, status: "activated" }]]),
      scriptURL,
      "old"
    ),
    "new"
  );
});

test("an unresponsive worker update cannot consume the host crossing deadline", async () => {
  await assert.rejects(
    waitForReplacementWorker(
      { send: () => new Promise(() => {}) },
      new Map(),
      "https://fixture.invalid/service-worker.js",
      "old",
      10
    ),
    /update request timed out/
  );
});

test("return closes the old window and launches before requiring authenticated Rust", async () => {
  const events = [];
  const page = {
    setDefaultTimeout() {},
    async waitForURL(predicate) {
      assert.equal(predicate(new URL("https://fixture.invalid/sign-in")), true);
    },
    async waitForFunction() {}
  };
  const old = {
    async close() {
      events.push("closed");
    },
    async goto() {
      throw Error("must not navigate the updating window");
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
  assert.equal(await relaunchUpdatedApp(context, cdp, old, "https://fixture.invalid"), page);
  assert.deepEqual(events, ["closed", "listening", "PWA.launch"]);
});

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
