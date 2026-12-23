/* global document, window, ResizeObserver */
import { moduleClient } from "./guest-bridge.mjs";
import { goalsHtml, headHtml } from "./view.mjs";

const client = moduleClient();
const root = document.getElementById("root");
function resize() {
  void client.resize(Math.ceil(root.getBoundingClientRect().height)).catch(() => {});
}
new ResizeObserver(resize).observe(root);
window.addEventListener("pagehide", () => client.dispose(), { once: true });
client
  .theme()
  .then((theme) => {
    if (typeof theme?.theme === "string") document.documentElement.dataset.theme = theme.theme;
    if (typeof theme?.colorMode === "string")
      document.documentElement.dataset.colorMode = theme.colorMode;
  })
  .catch(() => {});

async function load() {
  root.innerHTML = `<section aria-busy="true">${headHtml}<div class="jds-load" role="status">Loading your goals</div></section>`;
  try {
    const goals = await client.request("GET", "/goals/today");
    if (!Array.isArray(goals)) throw new Error();
    root.innerHTML = goalsHtml(goals);
  } catch {
    root.innerHTML = `<section>${headHtml}<p class="jds-hint jds-hint--error" role="alert">Your goals could not be loaded. <button type="button" class="jds-btn jds-btn--link">Try again</button></p></section>`;
    root.querySelector("button").addEventListener("click", () => void load());
  }
  resize();
}
void load();
