// @vitest-environment jsdom
import { readFileSync } from "node:fs";
import vm from "node:vm";
import { afterEach, describe, expect, it, vi } from "vitest";

const assets = "rust-spike/shell/connect/assets/";
const warning =
  "Unsent chat messages stay in the old browser and won't appear here—ask everyone to send or copy them before moving.";

function screen(state: Record<string, unknown>) {
  document.body.innerHTML = '<section id="screen"></section>';
  const postMessage = vi.fn();
  const context = vm.createContext({
    window: { ipc: { postMessage } },
    document,
    clearTimeout,
    setTimeout
  });
  for (const name of ["restore.js", "import.js", "app.js", "connect.js"]) {
    vm.runInContext(readFileSync(assets + name, "utf8"), context);
  }
  vm.runInContext(`window.moss.show(${JSON.stringify(state)})`, context);
  return document.getElementById("screen")!;
}

afterEach(() => {
  document.body.replaceChildren();
});

describe("Docker move draft warning", () => {
  it.each([
    ["before choosing an export", { screen: "docker-import" }, "Choose file"],
    [
      "before confirming the move",
      { screen: "docker-import", file: "fixture.mossbak", facts: { accounts: 1, canStage: true } },
      "Move"
    ],
    ["before activating", { screen: "docker-import-result" }, "Activate this Moss"]
  ])("warns %s", (_step, state, action) => {
    const root = screen(state as Record<string, unknown>);
    const note = root.querySelector('[role="note"]');
    expect(note?.textContent).toBe(warning);
    const button = [...root.querySelectorAll("button")].find(
      (node) => node.textContent === action
    )!;
    expect(button).toBeDefined();
    // DOM order puts preservation advice before the action that continues the move.
    expect(note!.compareDocumentPosition(button) & 4).toBeTruthy();
    expect(button.disabled).toBe(false);
  });
});
