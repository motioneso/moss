/* global document */

import { moduleClient } from "./guest-bridge.mjs";
import { h, button, loading } from "./dom.mjs";

const LABEL = "Moss can read Wellness data";
const DETAIL = "Moods, check-in notes and dose counts";

/** Calls the Wellness routes and turns every failure into an error that carries its status. */
export function wellnessApi(client) {
  return {
    async call(method, path, body) {
      let reply;
      try {
        reply = await client.request(method, path, body ?? null);
      } catch (error) {
        if (!Number.isInteger(error?.status)) throw error;
        reply = { status: error.status, body: error.body };
      }
      if (!(reply && typeof reply.status === "number" && "body" in reply)) {
        reply = { status: 200, body: reply };
      }
      if (reply.status >= 400) {
        const failure = new Error("Wellness request failed");
        failure.status = reply.status;
        throw failure;
      }
      return reply.body;
    }
  };
}

/** Draws the settings screen into `root`. `api.call` reads and saves the assistant access choice. */
export function renderSettings(root, { api }) {
  let consent = null;
  let loadFailed = false;
  let saving = false;
  let saveFailed = false;
  let run = 0;

  async function load() {
    const mine = ++run;
    try {
      const reply = await api.call("GET", "/wellness/ai-consent");
      if (mine !== run) return;
      consent = reply;
      loadFailed = false;
    } catch {
      if (mine !== run) return;
      loadFailed = true;
    }
    paint();
  }

  async function choose(granted) {
    saving = true;
    saveFailed = false;
    run++; // A read that started before this write must not overwrite its answer.
    paint();
    try {
      consent = await api.call("PUT", "/wellness/ai-consent", { granted });
      loadFailed = false;
    } catch {
      saveFailed = true;
    }
    saving = false;
    paint();
  }

  const retry = () =>
    button("Try again", {
      variant: "secondary",
      size: "sm",
      onclick: () => {
        loadFailed = false;
        paint();
        void load();
      }
    });

  function paint() {
    if (!consent) {
      root.replaceChildren(
        loadFailed
          ? h(
              "div",
              { class: "jds-empty", role: "alert" },
              h("div", { class: "jds-empty__title" }, "Wellness settings could not be loaded"),
              h("div", { class: "jds-empty__actions" }, retry())
            )
          : loading("Loading settings")
      );
      return;
    }
    const input = h("input", {
      type: "checkbox",
      role: "switch",
      "aria-label": LABEL,
      checked: consent.effective === true,
      disabled: saving
    });
    input.addEventListener("change", () => void choose(input.checked));
    root.replaceChildren(
      h(
        "section",
        { class: "jds-setting-section" },
        h("h2", { class: "jds-setting-section__title" }, "Moss access"),
        h(
          "div",
          { class: "jds-setting" },
          h(
            "span",
            { class: "jds-setting__label" },
            LABEL,
            h("span", { class: "jds-setting__detail" }, DETAIL),
            saveFailed
              ? h(
                  "span",
                  { class: "jds-hint jds-hint--error", role: "alert" },
                  "That could not be saved. Try again."
                )
              : null
          ),
          h(
            "div",
            { class: "jds-setting__control" },
            h(
              "label",
              { class: "jds-switch" },
              input,
              h("span", { class: "jds-switch__track" }, h("span", { class: "jds-switch__thumb" }))
            )
          )
        )
      )
    );
  }

  paint();
  void load();
  return { load };
}

if (typeof document !== "undefined" && document.getElementById("root")) {
  const client = moduleClient();
  renderSettings(document.getElementById("root"), { api: wellnessApi(client) });
}
