import assert from "node:assert/strict";
import test from "node:test";

import { createImages as news } from "./images.mjs";
import { createImages as sports } from "../../sports/ui/images.mjs";

const image = (url) => {
  const values = { "data-img": url };
  return {
    getAttribute: (name) => values[name] ?? null,
    setAttribute: (name, value) => (values[name] = value)
  };
};

for (const [name, createImages] of Object.entries({ news, sports })) {
  test(`${name}: a picture gets a second try before it is dropped`, async () => {
    const calls = {};
    const dropped = [];
    const flaky = image("flaky");
    const missing = image("missing");
    let settled = 0;
    await new Promise((done) => {
      const images = createImages(
        {
          picture: async (url) => {
            calls[url] = (calls[url] ?? 0) + 1;
            if (url === "missing" || calls[url] === 1) throw new Error("busy");
            return `data:${url}`;
          }
        },
        {
          retryMs: 1,
          onFail: (img) => dropped.push(img),
          onSettled: () => ++settled === 2 && done()
        }
      );
      images.hydrate({ querySelectorAll: () => [flaky, missing] });
    });
    assert.deepEqual(calls, { flaky: 2, missing: 2 });
    assert.equal(flaky.getAttribute("src"), "data:flaky");
    assert.deepEqual(dropped, [missing]);
  });
}
