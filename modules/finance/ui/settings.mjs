/* global document, window */
// The Finance settings screen, opened from the cog in the Finance header.
import { moduleClient, momentText } from "./guest-bridge.mjs";
import { financeApi } from "./api.mjs";
import { esc, button, badge, loadingLine, errorState } from "./html.mjs";
import { actorLabel, tierLabel, weekWindow } from "./settings-model.mjs";

const client = moduleClient();
const api = financeApi(client);
const root = document.getElementById("root");

const state = {
  setup: null,
  rules: null,
  categories: [],
  activity: null,
  error: false,
  message: "",
  busy: ""
};
let seq = 0;

const row = (title, detail, control = "") =>
  `<div class="jds-setting"><span class="jds-setting__label">${esc(title)}${detail ? `<span class="jds-setting__detail">${esc(detail)}</span>` : ""}</span>${control ? `<div class="jds-setting__control">${control}</div>` : ""}</div>`;

const section = (title, body) =>
  `<section class="jds-setting-section"><h2 class="jds-setting-section__title">${esc(title)}</h2>${body}</section>`;

const none = (text) => `<p class="jds-hint">${esc(text)}</p>`;

function changeRow(change) {
  const detail = `${actorLabel(change.actor)} · ${momentText(change.at)}${change.undone ? " · Undone" : ""}`;
  const undo = button("Undo", {
    act: "undo",
    variant: "quiet",
    extra: ` data-id="${esc(change.id)}"${state.busy ? " disabled" : ""}`
  });
  return row(change.summary, detail, change.undoable ? undo : "");
}

function view() {
  if (state.error)
    return errorState(
      "Settings could not be loaded",
      button("Try again", { act: "reload", size: "md" })
    );
  if (!state.setup) return loadingLine("Loading settings");
  const { tiers, keysConfigured } = state.setup;
  const names = new Map(state.categories.map((c) => [c.id, c.name]));
  const rules = state.rules ?? [];
  const activity = state.activity ?? [];
  return [
    state.message
      ? `<p class="jds-hint jds-hint--error" role="alert">${esc(state.message)}</p>`
      : "",
    section(
      "Sorting",
      row("Merchants you've seen", "", badge(tierLabel(tiers.sorting))) +
        row("New merchants", "", badge(tierLabel(tiers.sortingNew)))
    ),
    section(
      "Bank connection",
      row(
        "Bank keys",
        keysConfigured ? "" : "An admin adds these under Modules, Finance, Keys",
        badge(keysConfigured ? "Saved" : "Not saved", keysConfigured ? "success" : "neutral")
      )
    ),
    section(
      "Merchant rules",
      rules
        .map((r) =>
          row(
            r.payeeKey,
            names.get(r.categoryId) ?? "Archived category",
            badge(r.enabled ? "On" : "Off", r.enabled ? "success" : "neutral")
          )
        )
        .join("") || none("No merchant rules yet")
    ),
    section("Changes this week", activity.map(changeRow).join("") || none("No changes this week"))
  ].join("");
}

function render() {
  root.innerHTML = view();
  void client.resize(Math.ceil(document.documentElement.scrollHeight)).catch(() => {});
}

async function load() {
  const mine = ++seq;
  state.error = false;
  try {
    const { from, to } = weekWindow();
    const [setup, rules, ctx, activity] = await Promise.all([
      api.call("GET", "/finance/setup/status"),
      api.call("GET", "/finance/rules?limit=200"),
      api.call("GET", "/finance/manual/context"),
      api.call(
        "GET",
        `/finance/activity?from=${encodeURIComponent(from)}&to=${encodeURIComponent(to)}&limit=50`
      )
    ]);
    if (mine !== seq) return;
    Object.assign(state, {
      setup,
      rules: rules.rules,
      categories: ctx.categories ?? [],
      activity: activity.activity
    });
  } catch {
    if (mine === seq) state.error = true;
  }
  render();
}

root.addEventListener("click", (event) => {
  const el = event.target instanceof window.Element ? event.target.closest("[data-act]") : null;
  if (!el) return;
  if (el.dataset.act === "reload") return void load();
  if (el.dataset.act === "undo") {
    state.busy = el.dataset.id;
    state.message = "";
    render();
    void api
      .call("POST", "/finance/activity/undo", { activityId: el.dataset.id })
      .then(() => ((state.busy = ""), load()))
      .catch(() => {
        state.busy = "";
        state.message = "That change could not be undone. It may have changed since.";
        render();
      });
  }
});

render();
void load();
