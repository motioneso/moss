/* global document, window, Element */
import { moduleClient } from "./guest-bridge.mjs";
import { newsApi } from "./screen-api.mjs";
import { createImages } from "./images.mjs";
import { createFeedback } from "./story-menu.mjs";
import * as v from "./view.mjs";

const client = moduleClient();
const api = newsApi(client);
const root = document.getElementById("root");

const STALE_MS = 10 * 60_000;

/* The first fetch runs in the background. The page asks again until it lands. */
const FIRST_FETCH_MS = 4_000;
const FIRST_FETCH_TRIES = 15;
let firstFetchTries = 0;
let firstFetchTimer = 0;

const state = {
  phase: "loading",
  raw: null,
  failed: false,
  filter: null,
  labels: new Map(),
  dismissed: new Set(),
  savedLess: false,
  loadedAt: 0
};

const labelFor = (key) => state.labels.get(key) ?? key;
const data = () => (state.raw ? v.withoutStories(state.raw, state.dismissed) : null);

const images = createImages(api, {
  onSettled: resize,
  onFail: (img) => img.closest(".jds-story-art")?.setAttribute("hidden", "")
});
const fb = createFeedback({
  api,
  onChange: draw,
  onDismiss(id) {
    state.dismissed.add(id);
    state.savedLess = true;
    draw();
  }
});

function resize() {
  const bottom = Math.ceil(root.getBoundingClientRect().bottom + window.scrollY);
  void client.resize(bottom).catch(() => {});
}

function activeFilter(current) {
  return state.filter !== null && current.activeTopics.includes(state.filter) ? state.filter : null;
}

function draw() {
  const current = data();
  const body = current
    ? v.pageHtml({
        data: current,
        filter: activeFilter(current),
        labelFor,
        feedbackHtml: fb.html,
        receipt: state.savedLess ? v.note("You will see less like this.") : "",
        failed: state.failed
      })
    : state.phase === "error"
      ? v.failureState()
      : v.loadingLine();
  root.innerHTML = `<div class="jds-page nw-page">${body}</div>`;
  images.hydrate(root);
  fb.afterRender(root);
  resize();
}

async function load() {
  window.clearTimeout(firstFetchTimer);
  try {
    const [overview, catalog] = await Promise.all([
      api.overview(),
      state.labels.size > 0 ? Promise.resolve(null) : api.catalog().catch(() => null)
    ]);
    for (const topic of catalog?.topics ?? []) state.labels.set(topic.topicKey, topic.label);
    if (v.awaitingFirstFetch(overview) && firstFetchTries < FIRST_FETCH_TRIES) {
      firstFetchTries += 1;
      firstFetchTimer = window.setTimeout(() => void load(), FIRST_FETCH_MS);
      return;
    }
    state.raw = overview;
    state.phase = "ready";
    state.failed = false;
    state.loadedAt = Date.now();
  } catch {
    if (state.raw) state.failed = true;
    else state.phase = "error";
  }
  draw();
}

/* ------------------------------------------------------------------ Events */

root.addEventListener("click", (event) => {
  if (!(event.target instanceof Element)) return;
  if (fb.click(event)) return;
  const link = event.target.closest("a[href]");
  if (link?.hasAttribute("data-ext")) {
    event.preventDefault();
    void client.open(link.href).catch(() => {});
    return;
  }
  if (link?.hasAttribute("data-nav")) {
    event.preventDefault();
    void client.navigate(link.getAttribute("data-nav")).catch(() => {});
    return;
  }
  const chip = event.target.closest("[data-filter]");
  if (chip) {
    const key = chip.getAttribute("data-filter");
    state.filter = key === "" ? null : key;
    draw();
    return;
  }
  if (event.target.closest("[data-retry]")) {
    if (state.raw && v.awaitingFirstFetch(state.raw)) state.raw = null;
    firstFetchTries = 0;
    state.phase = state.raw ? state.phase : "loading";
    if (!state.raw) draw();
    void load();
  }
});
root.addEventListener("submit", (event) => void fb.submit(event));
root.addEventListener("input", (event) => void fb.input(event));
root.addEventListener("keydown", (event) => void fb.key(event));
window.addEventListener("resize", resize);

// Coming back to an aged page reads the front page again.
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible" && Date.now() - state.loadedAt > STALE_MS) void load();
});

client
  .theme()
  .then((theme) => {
    if (typeof theme?.theme === "string") document.documentElement.dataset.theme = theme.theme;
    if (typeof theme?.colorMode === "string")
      document.documentElement.dataset.colorMode = theme.colorMode;
  })
  .catch(() => {});

draw();
void load();
