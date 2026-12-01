/* global window */
"use strict";
// Transport for the real dev example; native builds use wry IPC.
let polling = false;
const poll = async () => {
  if (polling) return;
  polling = true;
  for (;;) {
    const state = await (await fetch("/state")).json();
    window.moss.show(state);
    if (state.screen !== "updating") break;
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  polling = false;
};
window.ipc = {
  async postMessage(body) {
    const response = await fetch("/action", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body
    });
    if (!response.ok) {
      window.moss.show({
        screen: "update-failed",
        code: "app_update_recovery_needed",
        message: "The dev action failed."
      });
      return;
    }
    const state = await response.json();
    if (state.open) window.location.assign(state.open);
    else {
      window.moss.show(state);
      if (state.screen === "updating") poll();
    }
  }
};
