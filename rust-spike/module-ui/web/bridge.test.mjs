import { test, mock } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { connectModuleFrame, readScreen } from "./host-bridge.mjs";
import { moduleClient } from "./guest-bridge.mjs";
function setup({
  loadsBeforeConnect = 0,
  request = () => ({ saved: true }),
  keyed = true,
  connect = true,
  theme = () => ({ theme: "sage" }),
  opened = [],
  save,
  minimumHeight,
  resized,
  fixedHeight,
  present,
  shade
} = {}) {
  let listener;
  const replies = [];
  const calls = [];
  const source = { postMessage: (m) => replies.push(m) };
  const frame = new EventTarget();
  Object.assign(frame, { contentWindow: source, style: {} });
  const hostWindow = {
    addEventListener: (_, fn) => {
      listener = fn;
    },
    removeEventListener() {}
  };
  const dispose = connectModuleFrame(frame, "sample.counter", {
    hostWindow,
    ...(keyed ? { screenUrl: "/module-ui/sample.counter/digest/ui/index.html" } : {}),
    request: (...args) => {
      calls.push(args);
      return request(...args);
    },
    theme,
    minimumHeight,
    fixedHeight,
    resized,
    present,
    shade,
    ...(save ? { save } : {}),
    navigate: () => null,
    open: (url) => {
      opened.push(url);
      return null;
    },
    chat: () => null
  });
  const commandPort = { postMessage() {}, start() {}, close() {} };
  const documentKey = new URLSearchParams(
    new URL(frame.src ?? "/", "https://moss.invalid").hash.slice(1)
  ).get("moss-frame");
  const bootstrap = (origin = "null", from = source, port = commandPort, key = documentKey) =>
    listener({
      source: from,
      origin,
      data: { channel: "moss.module.v1", type: "connect", documentKey: key },
      ports: [port]
    });
  bootstrap("https://moss.example.test");
  bootstrap("null", {});
  if (keyed) bootstrap("null", source, commandPort, "different-document");
  assert.equal(commandPort.onmessage, undefined);
  for (let i = 0; i < loadsBeforeConnect; i++) frame.dispatchEvent(new Event("load"));
  if (connect) bootstrap();
  if (loadsBeforeConnect === 0) frame.dispatchEvent(new Event("load"));
  const send = (message) =>
    commandPort.onmessage?.({
      ports: [{ postMessage: (m) => replies.push(m), close() {} }],
      data: { channel: "moss.module.v1", id: "one", ...message }
    });
  return { send, replies, calls, frame, dispose, bootstrap };
}
test("embedded sections can collapse to zero height without changing page defaults", async () => {
  const widget = setup({ minimumHeight: 0 });
  await widget.send({ type: "resize", height: 0 });
  assert.equal(widget.frame.style.height, "0px");
  await widget.send({ type: "resize", height: 121.2 });
  assert.equal(widget.frame.style.height, "122px");
  const page = setup();
  await page.send({ type: "resize", height: 0 });
  assert.equal(page.frame.style.height, "160px");
});
test("a frame can ask the page around it to dim, with a plain on or off only", async () => {
  const seen = [];
  const s = setup({ shade: (on) => (seen.push(on), null) });
  await s.send({ type: "shade", on: true });
  assert.equal(s.replies.at(-1).ok, true);
  await s.send({ type: "shade", on: "yes" });
  assert.equal(s.replies.at(-1).ok, false);
  await s.send({ type: "shade", on: false });
  assert.deepEqual(seen, [true, false]);
  const plain = setup();
  await plain.send({ type: "shade", on: true });
  assert.equal(plain.replies.at(-1).ok, false);
});
// Waits for port messages, which a busy machine can deliver late.
const until = async (ready) => {
  for (let tries = 0; !ready() && tries < 100; tries += 1)
    await new Promise((resolve) => setTimeout(resolve, 20));
};

test("the guest reports a dialog once when it opens and once when it closes", async () => {
  let look;
  let open = false;
  const sent = [];
  const client = moduleClient({
    guestWindow: {
      parent: {
        postMessage: (_message, _origin, [port]) => {
          port.onmessage = ({ data }) => {
            sent.push([data.type, data.on]);
          };
        }
      },
      document: {
        documentElement: {
          querySelectorAll: () => (open ? [{ getClientRects: () => [{}] }] : []),
          setAttribute() {}
        }
      },
      MutationObserver: class {
        constructor(fn) {
          look = fn;
        }
        observe() {}
      }
    }
  });
  look();
  open = true;
  look();
  look();
  open = false;
  look();
  try {
    await until(() => sent.length >= 2);
    assert.deepEqual(sent, [
      ["shade", true],
      ["shade", false]
    ]);
  } finally {
    client.dispose();
  }
});
test("an async theme callback replies with its value, not a promise", async () => {
  const s = setup({ theme: async () => ({ theme: "sage", displayName: "Ben" }) });
  s.send({ type: "theme" });
  await new Promise((resolve) => setTimeout(resolve, 10));
  assert.deepEqual(s.replies.at(-1), {
    channel: "moss.module.v1",
    id: "one",
    ok: true,
    result: { theme: "sage", displayName: "Ben" }
  });
});
test("open passes only plain web addresses to the host", async () => {
  const opened = [];
  const s = setup({ opened });
  await s.send({ type: "open", url: "https://example.com/story?a=1" });
  assert.equal(s.replies.at(-1).ok, true);
  for (const url of [
    "javascript:alert(1)",
    "data:text/html,hi",
    "file:///etc/passwd",
    "/relative",
    "https://example.com/\nx",
    "https://example.com/" + "a".repeat(5000),
    42
  ]) {
    await s.send({ type: "open", url });
    assert.equal(s.replies.at(-1).ok, false, String(url));
  }
  assert.deepEqual(opened, ["https://example.com/story?a=1"]);
  s.dispose();
});
test("initial frame load before the queued connect message still permits requests", async () => {
  const s = setup({ loadsBeforeConnect: 1 });
  await s.send({ type: "request", method: "GET", path: "/entries" });
  assert.deepEqual(s.calls, [["GET", "/api/m/sample.counter/entries", null]]);
  assert.equal(s.replies[0].ok, true);
  s.frame.dispatchEvent(new Event("load"));
  await s.send({ type: "request", method: "GET", path: "/entries" });
  assert.equal(s.calls.length, 1);
  s.dispose();
});
test("navigation before any connect message revokes a still-unconnected bridge", async () => {
  const s = setup({ loadsBeforeConnect: 2 });
  await s.send({ type: "request", method: "GET", path: "/entries" });
  assert.equal(s.calls.length, 0);
  assert.equal(s.replies.length, 0);
  s.dispose();
});
test("a late connect from a different document cannot claim the waiting bridge", async () => {
  const s = setup({ loadsBeforeConnect: 1, connect: false });
  for (const key of [undefined, null, "different-document"])
    s.bootstrap("null", s.frame.contentWindow, undefined, key === undefined ? "" : key);
  await s.send({ type: "request", method: "GET", path: "/entries" });
  assert.equal(s.calls.length, 0);
  s.bootstrap();
  await s.send({ type: "request", method: "GET", path: "/entries" });
  assert.equal(s.calls.length, 1);
  s.dispose();
});
test("unkeyed legacy callers still refuse a connection after initial load", async () => {
  const s = setup({ loadsBeforeConnect: 1, keyed: false });
  await s.send({ type: "request", method: "GET", path: "/entries" });
  assert.equal(s.calls.length, 0);
  s.dispose();
});
test("navigation discards a response still waiting on the host", async () => {
  let finish;
  const s = setup({
    loadsBeforeConnect: 1,
    request: () => new Promise((resolve) => (finish = resolve))
  });
  const pending = s.send({ type: "request", method: "GET", path: "/entries" });
  assert.equal(s.calls.length, 1);
  s.frame.dispatchEvent(new Event("load"));
  finish({ saved: true });
  await pending;
  assert.equal(s.replies.length, 0);
  s.dispose();
});
test("only the bound opaque frame can invoke own-module routes", async () => {
  const s = setup();
  assert.equal(s.calls.length, 0);
  await s.send({ type: "request", method: "GET", path: "/entries?tag=one" });
  assert.deepEqual(s.calls, [["GET", "/api/m/sample.counter/entries?tag=one", null]]);
  assert.equal(s.replies[0].ok, true);
  for (const path of ["//evil.test", "/../../people", "/%2e%2e/%2e%2e/people", "/x\\y"])
    await s.send({ type: "request", method: "GET", path });
  assert.equal(s.calls.length, 1);
  s.dispose();
  await s.send({ type: "request", method: "GET", path: "/entries" });
  assert.equal(s.calls.length, 1);
});
test("resize is bounded and errors do not forward host diagnostics", async () => {
  const s = setup();
  await s.send({ type: "resize", height: 1 });
  assert.equal(s.frame.style.height, "160px");
  await s.send({ type: "unknown" });
  assert.equal(s.replies.at(-1).error, "Moss could not finish this request");
});
test("a failed route passes its status and small body, and nothing else, to the screen", async () => {
  const fail = (status, body) =>
    setup({
      request: () => {
        throw Object.assign(new Error("secret host detail"), { status, body });
      }
    });
  const s = fail(400, { error: "Path is not within an allowed notes root" });
  await s.send({ type: "request", method: "GET", path: "/x" });
  assert.deepEqual(s.replies.at(-1), {
    channel: "moss.module.v1",
    id: "one",
    ok: false,
    error: "Moss could not finish this request",
    status: 400,
    body: { error: "Path is not within an allowed notes root" }
  });
  const big = fail(500, { text: "x".repeat(5000) });
  await big.send({ type: "request", method: "GET", path: "/x" });
  assert.equal(big.replies.at(-1).status, 500);
  assert.equal("body" in big.replies.at(-1), false);
  const odd = fail(200, { a: 1 });
  await odd.send({ type: "request", method: "GET", path: "/x" });
  assert.equal("status" in odd.replies.at(-1), false);
});
test("guest receives replies only on its document-bound port and disposes pending work", async () => {
  let receive;
  let transport;
  const next = () =>
    new Promise((resolve) => {
      receive = resolve;
    });
  const client = moduleClient({
    guestWindow: {
      location: { hash: "#moss-frame=fixture-document-key" },
      parent: {
        postMessage(message, target, ports) {
          assert.equal(target, "*");
          assert.equal(message.type, "connect");
          assert.equal(message.documentKey, "fixture-document-key");
          transport = ports[0];
          transport.onmessage = ({ data, ports: replies }) =>
            receive({ message: data, port: replies[0] });
        }
      }
    },
    timeoutMs: 1000
  });
  const first = next();
  const result = client.request("GET", "/entries");
  let sent = await first;
  sent.port.postMessage({ channel: "moss.module.v1", id: "wrong", ok: true, result: "wrong" });
  sent.port.postMessage({
    channel: "moss.module.v1",
    id: sent.message.id,
    ok: true,
    result: [{ title: "Own entry" }]
  });
  assert.deepEqual(await result, [{ title: "Own entry" }]);
  sent.port.close();
  const second = next();
  const pending = client.theme();
  sent = await second;
  const rejected = assert.rejects(pending, /Module closed/);
  client.dispose();
  await rejected;
  sent.port.close();
  await assert.rejects(client.theme(), /Module closed or busy/);
  transport.close();
});
test("guest times out a parent which never replies", async () => {
  let port;
  let transport;
  let received;
  const arrived = new Promise((resolve) => {
    received = resolve;
  });
  const client = moduleClient({
    guestWindow: {
      parent: {
        postMessage(_, __, ports) {
          transport = ports[0];
          transport.onmessage = (event) => {
            port = event.ports[0];
            received();
          };
        }
      }
    },
    timeoutMs: 5
  });
  const rejected = assert.rejects(client.theme(), /Moss did not reply/);
  await arrived;
  await rejected;
  client.dispose();
  port.close();
  transport.close();
});

test("a newly loaded document cannot invoke routes on the old frame bridge", async () => {
  const s = setup();
  await s.send({ type: "request", method: "GET", path: "/entries" });
  assert.equal(s.calls.length, 1);
  // The newly navigating document tries to bootstrap before its load event.
  const replacement = {
    postMessage() {},
    start() {
      throw new Error("new document accepted");
    }
  };
  s.bootstrap("null", s.frame.contentWindow, replacement);
  await s.send({ type: "request", method: "GET", path: "/entries" });
  assert.equal(s.calls.length, 2); // the old document port still belongs to the old document
  s.frame.dispatchEvent(new Event("load"));
  await s.send({ type: "request", method: "GET", path: "/entries" });
  assert.equal(s.calls.length, 2);
  assert.equal(s.replies.length, 2);
  s.dispose();
});

test("keyed screens work without the secure-context-only UUID API", async () => {
  const uuid = mock.method(globalThis.crypto, "randomUUID", () => {
    throw new Error("UUID API unavailable outside a secure context");
  });
  try {
    const s = setup();
    await s.send({ type: "request", method: "GET", path: "/entries" });
    assert.equal(s.calls.length, 1);
    s.dispose();
  } finally {
    uuid.mock.restore();
  }
});

test("screen URLs must remain inside their verified module path after normalization", () => {
  for (const screenUrl of [
    "/module-ui/sample.counter/../other/ui/index.html",
    "/module-ui/sample.counter/%2e%2e/other/ui/index.html",
    "/module-ui/sample.counter/digest/ui/index.html?redirect=other",
    "https://other.example/module-ui/sample.counter/digest/ui/index.html"
  ])
    assert.throws(
      () => connectModuleFrame(new EventTarget(), "sample.counter", { screenUrl }),
      /Invalid screen URL/
    );
});

test("fresh verified-screen token accepts queued initial bootstrap after load, never a replacement", async () => {
  const { openModuleFrame } = await import("./host-bridge.mjs");
  let receive;
  const token = "0123456789abcdef0123456789abcdef";
  const frame = new EventTarget();
  frame.contentWindow = {};
  frame.style = {};
  let calls = 0;
  const hostWindow = {
    location: new URL("https://moss.example.test/calendar"),
    crypto: {
      // Non-secure LAN origins expose getRandomValues, but not randomUUID.
      getRandomValues(bytes) {
        for (let i = 0; i < bytes.length; i++)
          bytes[i] = parseInt(token.slice(i * 2, i * 2 + 2), 16);
        return bytes;
      }
    },
    addEventListener(_, fn) {
      receive = fn;
    },
    removeEventListener() {}
  };
  const callbacks = {
    hostWindow,
    request: () => {
      calls++;
      return null;
    },
    theme: () => null,
    navigate: () => null,
    chat: () => null
  };
  assert.throws(() =>
    openModuleFrame(
      frame,
      "calendar",
      "https://evil.test/module-ui/calendar/x/ui/index.html",
      callbacks
    )
  );
  openModuleFrame(frame, "calendar", "/module-ui/calendar/digest/ui/index.html", callbacks);
  assert.equal(new URL(frame.src).hash, "#moss-bootstrap=" + token);
  frame.dispatchEvent(new Event("load"));
  const port = { postMessage() {}, start() {}, close() {} };
  const connect = (value, candidate = port) =>
    receive({
      source: frame.contentWindow,
      origin: "null",
      data: { channel: "moss.module.v1", type: "connect", bootstrapToken: value },
      ports: [candidate]
    });
  connect(undefined);
  connect("wrong");
  assert.equal(port.onmessage, undefined);
  connect(token);
  assert.equal(typeof port.onmessage, "function");
  const send = () =>
    port.onmessage({
      data: {
        channel: "moss.module.v1",
        id: "one",
        type: "request",
        method: "GET",
        path: "/events"
      },
      ports: [{ postMessage() {}, close() {} }]
    });
  await send();
  assert.equal(calls, 1);
  const replacement = {
    start() {
      throw new Error("replacement bootstrap accepted");
    },
    close() {}
  };
  connect(token, replacement);
  frame.dispatchEvent(new Event("load"));
  await send();
  assert.equal(calls, 1);
  connect(token, replacement);
  assert.equal(replacement.onmessage, undefined);
});

test("guest echoes only its initial document fragment token", () => {
  let message, transport;
  const client = moduleClient({
    guestWindow: {
      location: { hash: "#moss-bootstrap=0123456789abcdef0123456789abcdef" },
      parent: {
        postMessage(value, _, ports) {
          message = value;
          transport = ports[0];
        }
      }
    }
  });
  assert.equal(message.bootstrapToken, "0123456789abcdef0123456789abcdef");
  client.dispose();
  transport.close();
});
test("save hands a small named html file to the host and refuses anything else", async () => {
  const saved = [];
  const s = setup({ save: (file) => saved.push(file) });
  const good = {
    filename: "wellness-2026-11-17.html",
    contentType: "text/html; charset=utf-8",
    text: "<p>hi</p>"
  };
  await s.send({ type: "save", ...good });
  assert.deepEqual(saved, [good]);
  assert.equal(s.replies.at(-1).ok, true);
  const bad = [
    { ...good, filename: "../evil.html" },
    { ...good, filename: "a b.html" },
    { ...good, filename: "x.exe" },
    { ...good, filename: "report" },
    { ...good, filename: "a..html" },
    { ...good, contentType: "application/zip" },
    { ...good, text: 5 },
    { ...good, text: "x".repeat(8 * 1024 * 1024 + 1) }
  ];
  for (const file of bad) {
    await s.send({ type: "save", ...file });
    assert.equal(s.replies.at(-1).ok, false);
  }
  assert.equal(saved.length, 1);
  s.dispose();
});
test("save fails when the host provides no save callback", async () => {
  const s = setup();
  await s.send({
    type: "save",
    filename: "a.html",
    contentType: "text/html; charset=utf-8",
    text: "x"
  });
  assert.equal(s.replies.at(-1).ok, false);
  s.dispose();
});

test("embedded sections opt into zero height while keeping the upper bound", async () => {
  const heights = [];
  const s = setup({ minimumHeight: 0, resized: (height) => heights.push(height) });
  await s.send({ type: "resize", height: 0 });
  assert.equal(s.frame.style.height, "0px");
  await s.send({ type: "resize", height: 20000 });
  assert.equal(s.frame.style.height, "10000px");
  await s.send({ type: "resize", height: Number.NaN });
  assert.equal(s.replies.at(-1).ok, false);
  assert.deepEqual(heights, [0, 10000]);
  s.dispose();
});

test("a full-page screen keeps the height the page gives it", async () => {
  const heights = [];
  const s = setup({ fixedHeight: true, resized: (height) => heights.push(height) });
  await s.send({ type: "resize", height: 2400 });
  assert.equal(s.replies.at(-1).ok, true);
  assert.equal(s.frame.style.height, undefined);
  assert.deepEqual(heights, [2400]);
  s.dispose();
});

test("a module can enter and leave the host's modal presentation", async () => {
  const modes = [];
  const s = setup({
    present: (modal) => {
      modes.push(modal);
      return null;
    }
  });
  await s.send({ type: "present", modal: true });
  assert.equal(s.replies.at(-1).ok, true);
  await s.send({ type: "present", modal: false });
  assert.equal(s.replies.at(-1).ok, true);
  assert.deepEqual(modes, [true, false]);
});

test("leaving host modal presentation restores its original guest control after the host reply", async () => {
  let transport;
  let focused = false;
  const frames = [];
  const opener = { isConnected: true, focus: () => (focused = true) };
  const guestWindow = {
    document: { activeElement: opener },
    requestAnimationFrame: (callback) => frames.push(callback),
    parent: {
      postMessage(_message, _target, ports) {
        transport = ports[0];
        transport.onmessage = ({ data, ports: replies }) => {
          assert.equal(data.type, "present");
          assert.equal(focused, false, "focus must wait for host presentation to close");
          replies[0].postMessage({ channel: "moss.module.v1", id: data.id, ok: true });
          replies[0].close();
        };
      }
    }
  };
  const client = moduleClient({ guestWindow });
  frames.length = 0; // the paint report
  try {
    await client.present(true);
    guestWindow.document.activeElement = {};
    await client.present(false);
    assert.equal(frames.length, 1);
    assert.equal(focused, false);
    frames[0]();
    assert.equal(focused, true);
  } finally {
    client.dispose();
    transport.close();
  }
});

const attributes = (values) => ({
  getAttribute: (name) => values[name] ?? null,
  setAttribute: (name, value) => {
    values[name] = value;
  }
});

test("the screen address carries the page theme and later changes follow on the bound port", async () => {
  const { openModuleFrame } = await import("./host-bridge.mjs");
  let receive, changed, watched, stopped;
  let shown = false;
  const values = { "data-theme": "canyon", "data-color-mode": "dark", "data-clock": "12" };
  const themeRoot = attributes(values);
  const frame = new EventTarget();
  frame.contentWindow = {};
  frame.style = {};
  const hostWindow = {
    location: new URL("https://moss.example.test/calendar"),
    crypto: { getRandomValues: (bytes) => bytes },
    MutationObserver: class {
      constructor(callback) {
        changed = callback;
      }
      observe(target, options) {
        watched = { target, options };
      }
      disconnect() {
        stopped = true;
      }
    },
    addEventListener: (_, fn) => {
      receive = fn;
    },
    removeEventListener() {}
  };
  const dispose = openModuleFrame(frame, "calendar", "/module-ui/calendar/d/ui/index.html", {
    hostWindow,
    themeRoot,
    shown: () => {
      shown = true;
    },
    request: () => null,
    theme: () => null,
    navigate: () => null,
    chat: () => null
  });
  const hash = new URLSearchParams(new URL(frame.src).hash.slice(1));
  assert.equal(hash.get("moss-theme"), "canyon");
  assert.equal(hash.get("moss-mode"), "dark");
  assert.equal(hash.get("moss-clock"), "12");
  assert.equal(frame.style.visibility, "hidden", "nothing shows before the theme is set");
  const sent = [];
  const port = { postMessage: (value) => sent.push(value), start() {}, close() {} };
  receive({
    source: frame.contentWindow,
    origin: "null",
    data: {
      channel: "moss.module.v1",
      type: "connect",
      bootstrapToken: hash.get("moss-bootstrap")
    },
    ports: [port]
  });
  assert.equal(frame.style.visibility, "hidden", "connecting comes before the first themed frame");
  assert.equal(shown, false);
  port.onmessage({ data: { channel: "moss.module.v1", type: "painted" } });
  assert.equal(frame.style.visibility, "");
  assert.equal(shown, true, "the page around the screen takes its loading line away");
  assert.equal(watched.target, themeRoot);
  values["data-theme"] = "light";
  values["data-color-mode"] = "light";
  values["data-clock"] = "24";
  changed();
  assert.deepEqual(sent.at(-1), {
    channel: "moss.module.v1",
    type: "theme",
    theme: "light",
    colorMode: "light",
    clock: "24"
  });
  dispose();
  assert.equal(stopped, true);
});

test("a screen whose files never arrive stays hidden, then reports failure", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { openModuleFrame } = await import("./host-bridge.mjs");
  const open = (failed) => {
    let receive;
    const frame = Object.assign(new EventTarget(), { contentWindow: {}, style: {} });
    const hostWindow = {
      location: new URL("https://moss.example.test/calendar"),
      crypto: { getRandomValues: (bytes) => bytes },
      addEventListener: (_, listener) => {
        receive = listener;
      },
      removeEventListener() {}
    };
    openModuleFrame(frame, "calendar", "/module-ui/calendar/d/ui/index.html", {
      hostWindow,
      failed
    });
    const connect = () =>
      receive({
        source: frame.contentWindow,
        origin: "null",
        data: {
          channel: "moss.module.v1",
          type: "connect",
          bootstrapToken: new URLSearchParams(new URL(frame.src).hash.slice(1)).get(
            "moss-bootstrap"
          )
        },
        ports: [{ postMessage() {}, start() {}, close() {} }]
      });
    return { frame, connect };
  };
  let failures = 0;
  const broken = open(() => (failures += 1));
  broken.frame.dispatchEvent(new Event("load"));
  t.mock.timers.tick(14_999);
  assert.equal(broken.frame.style.visibility, "hidden", "an empty screen is never shown");
  assert.equal(failures, 0);
  t.mock.timers.tick(1);
  assert.equal(failures, 1);

  const slow = open(() => (failures += 1));
  slow.frame.dispatchEvent(new Event("load"));
  t.mock.timers.tick(5_000);
  slow.connect();
  t.mock.timers.tick(20_000);
  assert.equal(slow.frame.style.visibility, "", "a slow screen still shows");
  assert.equal(failures, 1);
});

test("a plain screen without a script shows as it is, and any other silent page fails", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { openModuleFrame } = await import("./host-bridge.mjs");
  const settle = () => new Promise((done) => setImmediate(done));
  const html = (body, init = {}) =>
    new Response(body, { headers: { "content-type": "text/html; charset=utf-8" }, ...init });
  const plain = () => html("<!doctype html><main><h1>Notes</h1></main>");
  const open = async (reply, { early, during } = {}) => {
    const seen = { failures: 0, shows: 0, asked: [], closed: 0 };
    const frame = Object.assign(new EventTarget(), { contentWindow: {}, style: {} });
    let listener;
    let answer;
    const dispose = openModuleFrame(frame, "notes", "/module-ui/notes/d/ui/overview.html", {
      hostWindow: {
        location: new URL("https://moss.example.test/notes"),
        crypto: { getRandomValues: (bytes) => bytes },
        addEventListener: (_, fn) => (listener = fn),
        removeEventListener() {},
        fetch: (address) => {
          seen.asked.push(address);
          return new Promise((done, refuse) => {
            answer = () => (reply instanceof Error ? refuse(reply) : done(reply));
          });
        }
      },
      shown: () => (seen.shows += 1),
      failed: () => (seen.failures += 1)
    });
    const connect = () => {
      const fields = new URLSearchParams(new URL(frame.src).hash.slice(1));
      listener({
        source: frame.contentWindow,
        origin: "null",
        data: {
          channel: "moss.module.v1",
          type: "connect",
          documentKey: fields.get("moss-frame"),
          bootstrapToken: fields.get("moss-bootstrap")
        },
        ports: [{ postMessage() {}, start() {}, close: () => (seen.closed += 1) }]
      });
    };
    const act = { connect, dispose, reload: () => frame.dispatchEvent(new Event("load")) };
    frame.dispatchEvent(new Event("load"));
    if (early) act[early]();
    t.mock.timers.tick(500);
    if (during) act[during]();
    seen.before = frame.style.visibility;
    answer?.();
    await settle();
    seen.visibility = frame.style.visibility;
    t.mock.timers.tick(15_000);
    return seen;
  };

  const shown = await open(plain());
  assert.equal(shown.before, "hidden");
  assert.equal(shown.visibility, "", "a plain page shows");
  assert.equal(shown.failures, 0);
  assert.deepEqual(shown.asked, ["https://moss.example.test/module-ui/notes/d/ui/overview.html"]);

  const silent = {
    "a page with a script": html('<main></main><SCRIPT src="boot.mjs"></SCRIPT>'),
    "a missing page": html("Not found", { status: 404 }),
    "a page that is not HTML": new Response("Busy"),
    "a page from another address": {
      ok: true,
      redirected: true,
      headers: new Headers({ "content-type": "text/html" }),
      text: async () => "<h1>Sign in</h1>"
    },
    "a page that cannot be read": new Error("offline")
  };
  for (const [name, reply] of Object.entries(silent)) {
    const seen = await open(reply);
    assert.equal(seen.visibility, "hidden", `${name} stays hidden`);
    assert.equal(seen.failures, 1, `${name} fails`);
  }

  const quick = await open(plain(), { early: "connect" });
  assert.deepEqual(quick.asked, [], "a screen that connects in time is not read again");
  const slow = await open(plain(), { during: "connect" });
  assert.equal(slow.visibility, "hidden", "a connected screen waits for its own first frame");
  assert.deepEqual([quick.failures, slow.failures, slow.closed], [0, 0, 0]);

  for (const end of ["dispose", "reload"]) {
    assert.deepEqual((await open(plain(), { early: end })).asked, [], `${end} stops the read`);
    const late = await open(plain(), { during: end });
    assert.deepEqual([late.shows, late.failures], [1, 0], `${end} reports nothing late`);
  }
});

test("a screen takes its theme from the address, then from the host, and refuses odd names", async () => {
  const values = {};
  const themes = [];
  const root = attributes(values);
  let transport;
  const client = moduleClient({
    guestWindow: {
      location: { hash: "#moss-bootstrap=a&moss-theme=canyon&moss-mode=dark" },
      document: {
        documentElement: {
          ...root,
          setAttribute(name, value) {
            themes.push(value);
            root.setAttribute(name, value);
          }
        }
      },
      parent: {
        postMessage: (_message, _origin, ports) => {
          transport = ports[0];
        }
      }
    }
  });
  assert.deepEqual(values, { "data-theme": "canyon", "data-color-mode": "dark" });
  const push = (theme, colorMode) =>
    transport.postMessage({ channel: "moss.module.v1", type: "theme", theme, colorMode });
  try {
    push("teal", "light");
    push('x" onload="y', "sepia");
    push("sage", "dark");
    await until(() => values["data-theme"] === "sage" && values["data-color-mode"] === "dark");
    assert.deepEqual(themes, ["canyon", "dark", "teal", "light", "sage", "dark"]);
  } finally {
    client.dispose();
    transport.close();
  }
});

test("every module ships the shared guest bridge unchanged and sets no theme of its own", () => {
  const shared = readFileSync(new URL("./guest-bridge.mjs", import.meta.url), "utf8");
  const modules = new URL("../../../modules/", import.meta.url);
  for (const name of readdirSync(modules)) {
    const ui = new URL(`${name}/ui/`, modules);
    if (!existsSync(ui)) continue;
    const copy = new URL("guest-bridge.mjs", ui);
    if (existsSync(copy)) assert.equal(readFileSync(copy, "utf8"), shared, `${name} bridge`);
    for (const file of readdirSync(ui, { recursive: true }))
      if (file.endsWith(".html"))
        assert.doesNotMatch(
          readFileSync(new URL(file, ui), "utf8"),
          /<html[^>]*data-theme/,
          `${name}/${file}`
        );
  }
});

test("stamps read as today, yesterday or a short date on the chosen clock", async () => {
  const { momentText } = await import("./guest-bridge.mjs");
  const at = { now: new Date("2026-12-23T18:00:00Z"), timeZone: "UTC" };
  assert.equal(momentText("2026-12-23T14:05:00Z", at), "Today 14:05");
  assert.equal(momentText("2026-12-22T09:30:00Z", at), "Yesterday 09:30");
  assert.equal(momentText("2026-12-21T09:30:00Z", at), "Mon, Dec 21, 09:30");
  assert.equal(momentText("2025-12-21T09:30:00Z", at), "Dec 21, 2025, 09:30");
  assert.equal(momentText("nonsense", at), "");
  assert.equal(momentText(null, at), "");
  globalThis.document = { documentElement: { getAttribute: () => "12" } };
  try {
    assert.equal(momentText("2026-12-23T14:05:00Z", at), "Today 2:05 PM");
  } finally {
    delete globalThis.document;
  }
});

test("a screen address is asked for again while modules start, then given up on", async () => {
  const answers = [503, 429, 200];
  const asked = [];
  const read = async (address) => {
    asked.push(address);
    return { status: answers.shift() ?? 503 };
  };
  const reply = await readScreen("tasks", "/today", { read, pause: 0 });
  assert.equal(reply.status, 200);
  assert.equal(asked.length, 3);
  assert.equal(asked[0], "/api/modules/tasks/screen?path=%2Ftoday");
  assert.equal((await readScreen("tasks", "/today", { read, pause: 0, tries: 2 })).status, 503);
  assert.equal(asked.length, 6);
});
