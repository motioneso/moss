import assert from "node:assert/strict";
import { test } from "node:test";
import { launchInstalledApp, settleAppPage } from "./client-navigation.mjs";

test("PWA launch waits for the app URL and loaded document before evaluation", async () => {
  const events = [];
  let loaded = false;
  const page = {
    async waitForURL(predicate, options) {
      assert.equal(predicate(new URL("about:blank")), false);
      assert.equal(predicate(new URL("https://fixture.invalid/")), true);
      assert.equal(options.waitUntil, "load");
      events.push("app loaded");
      loaded = true;
    },
    async waitForFunction(_predicate, origin) {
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
