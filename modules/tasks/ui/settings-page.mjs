/* global window */
import { moduleClient } from "./guest-bridge.mjs";
import { taskSettings } from "./settings.mjs";

const client = moduleClient();
const settings = taskSettings({
  api: (method, path, body = null) => client.request(method, path, body)
});
window.addEventListener("pagehide", () => client.dispose(), { once: true });
void settings.load();
