/* global document */

import { moduleClient } from "./guest-bridge.mjs";
import { newsApi } from "./api.mjs";
import { h, button, fill } from "./dom.mjs";
import {
  ADD_SOURCE_GATE,
  curatedTileState,
  exclusionRejectionMessage,
  normalizePublisherDomain,
  planSourceToggle,
  planTopicToggle
} from "./domain.mjs";
import { failure, field, gate, row, rows, section, sourceHealthBadge, status } from "./parts.mjs";
import { describedTopics } from "./topics.mjs";
import { addSourceFlow } from "./add-source.mjs";
import { storyPreferences } from "./feedback.mjs";

const REVALIDATION_REFETCH_DELAYS_MS = [2000, 6000, 15000];

/** Draws the News settings screen into `root`. */
export function renderSettings(
  root,
  { api, navigate = async () => {}, locale, timers = globalThis }
) {
  const state = {
    catalog: null,
    prefs: null,
    pers: null,
    prefsError: false,
    persError: false,
    loadingPrefs: true,
    loadingPers: true
  };
  let writing = false;
  let saved = false;
  let saveFailed = false;
  let addingSource = false;
  let revalidating = false;
  let revalidated = null; // "ok" | "error" | null
  let removingSourceId = null;
  let removeSourceFailed = false;
  let removingExclusionId = null;
  let removeExclusionFailed = false;
  let exclusionBusy = false;
  let exclusionInput = "";
  let exclusionError = null;

  const topicsArea = h("div", {});
  const builtinArea = h("div", {});
  const customArea = h("div", {});
  const exclusionsArea = h("div", {});

  async function loadPrefs() {
    state.loadingPrefs = true;
    paintPrefs();
    try {
      const [catalog, prefs] = await Promise.all([api.catalog(), api.prefs()]);
      state.catalog = catalog;
      state.prefs = prefs.prefs ?? [];
      state.prefsError = false;
    } catch {
      state.prefsError = true;
    }
    state.loadingPrefs = false;
    paintPrefs();
  }

  async function loadPers() {
    try {
      state.pers = await api.personalization();
      state.persError = false;
    } catch {
      state.persError = true;
    }
    state.loadingPers = false;
    paintPers();
  }

  const refreshPers = async () => {
    await loadPers();
  };

  const prefsReady = () => state.catalog !== null && state.prefs !== null && !state.prefsError;

  async function mutatePreferences(ops) {
    if (writing || !prefsReady()) return;
    writing = true;
    saved = false;
    saveFailed = false;
    paintPrefs();
    try {
      // Sequential on purpose. The order matters (pin includes before adding the first).
      for (const op of ops) {
        if (op.op === "create") await api.createPref(op.kind, op.key);
        else await api.deletePref(op.id);
      }
      saved = true;
    } catch {
      saveFailed = true;
    }
    try {
      state.prefs = (await api.prefs()).prefs ?? [];
      state.prefsError = false;
    } catch {
      state.prefsError = true;
    }
    writing = false;
    paintPrefs();
  }

  async function revalidate() {
    if (revalidating) return;
    revalidating = true;
    revalidated = null;
    paintPers();
    try {
      await api.revalidate();
      revalidated = "ok";
      for (const delay of REVALIDATION_REFETCH_DELAYS_MS)
        timers.setTimeout(() => void loadPers(), delay);
    } catch {
      revalidated = "error";
    }
    revalidating = false;
    paintPers();
  }

  const revalidationNote = () =>
    revalidated === "ok"
      ? status("Checking now.")
      : revalidated === "error"
        ? failure("The check could not start. Try again.")
        : null;

  const retryRow = () =>
    h(
      "div",
      { class: "nw-form__actions" },
      button(revalidating ? "Checking…" : "Check again", {
        variant: "secondary",
        size: "sm",
        disabled: revalidating,
        onClick: () => void revalidate()
      }),
      revalidationNote()
    );

  const topics = describedTopics({ api, navigate, state, refresh: refreshPers, retryRow });
  const addFlow = addSourceFlow({
    api,
    refresh: refreshPers,
    onClose: () => {
      addingSource = false;
      paintCustom();
    }
  });
  const feedback = storyPreferences({ api, refreshOverview: async () => {}, locale });

  function paintPrefs() {
    const pending = !prefsReady() || writing;
    const followed = new Set(
      (state.prefs ?? []).filter((pref) => pref.kind === "topic").map((pref) => pref.key)
    );
    const catalogTopics = state.catalog?.topics ?? [];
    fill(
      topicsArea,
      catalogTopics.length > 0
        ? section(
            "Topics",
            null,
            h(
              "div",
              { class: "nw-chips" },
              catalogTopics.map((topic) => {
                const active = prefsReady() && followed.has(topic.topicKey);
                return h(
                  "button",
                  {
                    type: "button",
                    class: `jds-btn jds-btn--chip${active ? " jds-btn--active" : ""}`,
                    disabled: pending,
                    "aria-pressed": prefsReady() ? String(active) : null,
                    onClick: () =>
                      void mutatePreferences(planTopicToggle(topic.topicKey, state.prefs))
                  },
                  topic.label
                );
              })
            )
          )
        : null
    );
    paintBuiltin();
  }

  function paintBuiltin() {
    const sources = state.catalog?.sources ?? [];
    const excludedDomains = (state.pers?.sourceExclusions ?? []).map(
      (entry) => entry.canonicalDomain
    );
    const ready = prefsReady();
    const pending = !ready || writing;
    const tile = (source) => {
      const mode = ready ? curatedTileState(source, state.prefs, excludedDomains) : "off";
      const toggle = h("input", {
        type: "checkbox",
        role: "switch",
        id: `nw-source-${source.sourceKey}`,
        "aria-label": source.label,
        disabled: pending || mode === "excluded",
        onChange: () =>
          void mutatePreferences(planSourceToggle(source.sourceKey, sources, state.prefs))
      });
      toggle.checked = mode === "on";
      return h(
        "div",
        { class: "jds-setting" },
        h(
          "span",
          { class: "jds-setting__label" },
          source.label,
          mode === "excluded" ? h("span", { class: "jds-setting__detail" }, "Excluded below") : null
        ),
        h(
          "label",
          { class: "jds-setting__control jds-switch" },
          toggle,
          h("span", { class: "jds-switch__track" }, h("span", { class: "jds-switch__thumb" }))
        )
      );
    };
    fill(
      builtinArea,
      section(
        "Sources",
        null,
        !ready
          ? state.prefsError
            ? failure(
                "Your sources could not be loaded. ",
                button("Try again", {
                  variant: "link",
                  disabled: state.loadingPrefs,
                  onClick: () => void loadPrefs()
                })
              )
            : h("div", { class: "jds-load", role: "status" }, "Loading sources…")
          : h("div", { class: "nw-switches" }, sources.map(tile)),
        saveFailed ? failure("Not everything was saved. Check the choices and try again.") : null,
        h(
          "span",
          { class: "jds-sr-only", role: "status" },
          writing ? "Saving" : saved ? "Saved" : ""
        )
      )
    );
  }

  async function removeSource(source) {
    removingSourceId = source.id;
    removeSourceFailed = false;
    paintPers();
    try {
      await api.removeSource(source.id);
      await refreshPers();
    } catch {
      removeSourceFailed = true;
    }
    removingSourceId = null;
    paintPers();
  }

  function sourceRow(source) {
    const unhealthy = source.validationStatus !== "approved" || source.healthStatus !== "healthy";
    return row({
      title: source.label,
      detail: source.canonicalDomain,
      badges: [sourceHealthBadge(source)],
      actions: [
        unhealthy
          ? button(revalidating ? "Checking…" : "Check again", {
              variant: "quiet",
              size: "sm",
              "aria-label": `Check ${source.label} again`,
              disabled: revalidating,
              onClick: () => void revalidate()
            })
          : null,
        button("Remove", {
          variant: "quiet",
          size: "sm",
          "aria-label": `Remove ${source.label}`,
          disabled: removingSourceId === source.id,
          onClick: () => void removeSource(source)
        })
      ]
    });
  }

  async function submitExclusion() {
    if (exclusionBusy) return;
    const normalized = normalizePublisherDomain(exclusionInput);
    if (!normalized.ok) {
      exclusionError = exclusionRejectionMessage(normalized.reason);
      paintExclusions();
      return;
    }
    exclusionError = null;
    exclusionBusy = true;
    paintExclusions();
    try {
      await api.addExclusion(exclusionInput.trim());
      exclusionInput = "";
      await refreshPers();
    } catch (caught) {
      exclusionError =
        caught?.status && caught.message !== "News request failed"
          ? caught.message
          : "That publisher could not be excluded. Try again.";
    }
    exclusionBusy = false;
    paintExclusions();
  }

  async function removeExclusion(entry) {
    removingExclusionId = entry.id;
    removeExclusionFailed = false;
    paintExclusions();
    try {
      await api.removeExclusion(entry.id);
      await refreshPers();
    } catch {
      removeExclusionFailed = true;
    }
    removingExclusionId = null;
    paintExclusions();
  }

  function paintExclusions() {
    const exclusions = state.pers?.sourceExclusions ?? [];
    fill(
      exclusionsArea,
      state.pers === null
        ? null
        : section(
            "Excluded publishers",
            null,
            h(
              "form",
              {
                class: "nw-form nw-form--line",
                onSubmit: (event) => {
                  event.preventDefault();
                  void submitExclusion();
                }
              },
              field({
                id: "nw-exclusion-input",
                label: "Website",
                value: exclusionInput,
                placeholder: "example.com",
                disabled: exclusionBusy,
                onInput: (value) => {
                  exclusionInput = value;
                  exclusionError = null;
                }
              }),
              button("Exclude", { variant: "secondary", type: "submit", disabled: exclusionBusy })
            ),
            exclusionError ? failure(exclusionError) : null,
            exclusions.length > 0
              ? rows(
                  exclusions.map((entry) =>
                    row({
                      title: entry.canonicalDomain,
                      actions: [
                        button("Remove", {
                          variant: "quiet",
                          size: "sm",
                          "aria-label": `Remove ${entry.canonicalDomain}`,
                          disabled: removingExclusionId === entry.id,
                          onClick: () => void removeExclusion(entry)
                        })
                      ]
                    })
                  )
                )
              : null,
            removeExclusionFailed
              ? failure("That publisher could not be removed. Try again.")
              : null
          )
    );
  }

  function paintCustom() {
    const availability = state.pers?.availability ?? null;
    const customSources = state.pers?.customSources ?? [];
    const enabled = availability?.customSourceByUrlEnabled === true;
    const add = button("Add source", {
      variant: "secondary",
      size: "sm",
      disabled: !enabled,
      "aria-expanded": "false",
      onClick: () => {
        addingSource = true;
        paintCustom();
      }
    });
    const open = addingSource && enabled;
    fill(
      customArea,
      state.pers === null
        ? null
        : section(
            "Your sources",
            open ? null : add,
            open ? addFlow.el : null,
            customSources.length > 0
              ? rows(customSources.map(sourceRow))
              : enabled && !open
                ? status("No sources of your own yet.")
                : null,
            !enabled ? gate(ADD_SOURCE_GATE, navigate) : null,
            removeSourceFailed ? failure("That source could not be removed. Try again.") : null,
            customSources.length > 0 ? revalidationNote() : null
          )
    );
  }

  function paintPers() {
    if (state.pers === null) {
      fill(
        topics.el,
        section(
          "Your topics",
          null,
          state.persError
            ? failure(
                "Your topics and sources could not be loaded. ",
                button("Try again", {
                  variant: "link",
                  disabled: state.loadingPers,
                  onClick: () => {
                    state.loadingPers = true;
                    void loadPers();
                  }
                })
              )
            : h("div", { class: "jds-load", role: "status" }, "Loading topics…")
        )
      );
    } else topics.paint();
    paintCustom();
    paintExclusions();
    paintBuiltin();
  }

  fill(
    root,
    h(
      "div",
      { class: "nw-settings" },
      builtinArea,
      customArea,
      topicsArea,
      topics.el,
      exclusionsArea,
      feedback.el
    )
  );

  paintPrefs();
  paintPers();
  void loadPrefs();
  void loadPers();
  void feedback.load();
  return { loadPrefs, loadPers };
}

if (typeof document !== "undefined" && document.getElementById("root")) {
  const client = moduleClient();
  renderSettings(document.getElementById("root"), {
    api: newsApi(client),
    navigate: (path) => client.navigate(path),
    locale: globalThis.navigator?.language
  });
}
