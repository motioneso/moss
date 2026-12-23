import { readFileSync } from "node:fs";
import vm from "node:vm";
import { describe, expect, it, vi } from "vitest";

const source = readFileSync("rust-spike/module-ui/web/host-bridge.mjs", "utf8").replace(
  /^export /gm,
  ""
);

async function bridge(statuses: number[]) {
  const fetch = vi.fn(async () => {
    const status = statuses.shift() ?? 200;
    if (status !== 200) throw Object.assign(new Error(), { status });
    return { loaded: true };
  });
  const pause = vi.fn((resume: () => void) => resume());
  const connect = vm.runInNewContext(`${source}\nconnectModuleFrame`, {
    URL,
    // The 400 ms timer only reveals the frame; the shorter ones are waits between tries.
    setTimeout: (run: () => void, ms: number) => (ms === 400 ? 0 : pause(run)),
    clearTimeout() {}
  });
  let listener: (event: unknown) => void = () => {};
  const replies: Array<{ ok: boolean; result?: unknown; status?: number }> = [];
  const frame = Object.assign(new EventTarget(), { contentWindow: {}, style: {} });
  const dispose = connect(frame, "calendar", {
    hostWindow: {
      addEventListener: (_: string, fn: typeof listener) => {
        listener = fn;
      },
      removeEventListener() {}
    },
    request: fetch
  });
  const port = { postMessage() {}, start() {}, close() {}, onmessage: async (_: unknown) => {} };
  listener({
    source: frame.contentWindow,
    origin: "null",
    data: { channel: "moss.module.v1", type: "connect" },
    ports: [port]
  });
  frame.dispatchEvent(new Event("load"));
  const request = async (method: string, path: string, body: unknown) => {
    await port.onmessage({
      data: { channel: "moss.module.v1", id: "test", type: "request", method, path, body },
      ports: [{ postMessage: (reply: (typeof replies)[number]) => replies.push(reply), close() {} }]
    });
    const reply = replies.at(-1);
    if (!reply?.ok) throw reply;
    return reply.result;
  };
  return { request, fetch, pause, dispose, replies };
}

describe("native module screen requests", () => {
  it("waits through a busy first-start host before showing a read failure", async () => {
    const { request, fetch, pause } = await bridge([429, 429, 200]);
    await expect(request("GET", "/today", null)).resolves.toEqual({
      loaded: true
    });
    expect(fetch).toHaveBeenCalledTimes(3);
    expect(pause).toHaveBeenCalledTimes(2);
  });

  it("eventually exposes an overloaded host instead of waiting forever", async () => {
    const { request, fetch } = await bridge(Array(100).fill(429));
    await expect(request("GET", "/today", null)).rejects.toMatchObject({
      status: 429
    });
    expect(fetch.mock.calls.length).toBeGreaterThan(1);
    expect(fetch.mock.calls.length).toBeLessThanOrEqual(21);
  });

  it.each(["POST", "PUT", "PATCH", "DELETE"])("never repeats a %s", async (method) => {
    const { request, fetch } = await bridge([429, 200]);
    await expect(request(method, "/today", {})).rejects.toMatchObject({
      status: 429
    });
    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it("keeps other errors visible", async () => {
    const { request, fetch } = await bridge([500, 200]);
    await expect(request("GET", "/today", null)).rejects.toMatchObject({
      status: 500
    });
    expect(fetch).toHaveBeenCalledTimes(1);
  });
  it("revokes a waiting read when the frame closes", async () => {
    const { request, fetch, pause, dispose, replies } = await bridge([429, 200]);
    let resume: () => void = () => {};
    pause.mockImplementationOnce((callback) => {
      resume = callback;
    });
    const pending = request("GET", "/today", null);
    await Promise.resolve();
    dispose();
    resume();
    await expect(pending).rejects.toBeUndefined();
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(replies).toEqual([]);
  });
});
