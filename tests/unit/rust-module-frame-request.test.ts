import { readFileSync } from "node:fs";
import vm from "node:vm";
import { describe, expect, it, vi } from "vitest";

const source = readFileSync("rust-spike/shell/assets/module-frame.js", "utf8").replace(
  /^import .*;$/m,
  ""
);

async function bridge(statuses: number[]) {
  const fetch = vi.fn(async () => {
    const status = statuses.shift() ?? 200;
    return new Response(JSON.stringify({ loaded: true }), { status });
  });
  const pause = vi.fn((resume: () => void) => resume());
  const request = await vm.runInNewContext(`(async () => { ${source}\nreturn request; })()`, {
    URL,
    URLSearchParams,
    location: { search: "?module=calendar", href: "https://moss.test/module-frame" },
    document: { getElementById: () => ({}) },
    window: {},
    matchMedia: () => ({ matches: false }),
    openModuleFrame: () => {},
    setTimeout: pause,
    fetch: (path: string) =>
      path.startsWith("/api/m/")
        ? fetch()
        : Promise.resolve(new Response(JSON.stringify({ src: "/screen" })))
  });
  return { request, fetch, pause };
}

describe("native module screen requests", () => {
  it("waits through a busy first-start host before showing a read failure", async () => {
    const { request, fetch, pause } = await bridge([429, 429, 200]);
    await expect(request("GET", "/api/m/calendar/today", null)).resolves.toEqual({
      loaded: true
    });
    expect(fetch).toHaveBeenCalledTimes(3);
    expect(pause).toHaveBeenCalledTimes(2);
  });

  it("eventually exposes an overloaded host instead of waiting forever", async () => {
    const { request, fetch } = await bridge(Array(100).fill(429));
    await expect(request("GET", "/api/m/calendar/today", null)).rejects.toMatchObject({
      status: 429
    });
    expect(fetch.mock.calls.length).toBeGreaterThan(1);
    expect(fetch.mock.calls.length).toBeLessThanOrEqual(21);
  });

  it.each(["POST", "PUT", "PATCH", "DELETE"])("never repeats a %s", async (method) => {
    const { request, fetch } = await bridge([429, 200]);
    await expect(request(method, "/api/m/calendar/today", {})).rejects.toMatchObject({
      status: 429
    });
    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it("keeps other errors visible", async () => {
    const { request, fetch } = await bridge([500, 200]);
    await expect(request("GET", "/api/m/calendar/today", null)).rejects.toMatchObject({
      status: 500
    });
    expect(fetch).toHaveBeenCalledTimes(1);
  });
});
