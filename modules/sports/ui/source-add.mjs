/* global document */
import { h, button, clear } from "./dom.mjs";
import { check, errorHint } from "./settings-ui.mjs";
import { assignmentPicker } from "./source-pick.mjs";
import {
  PREVIEW_REJECTION_COPY,
  confirmBody,
  targetDisplayLabel,
  targetKey
} from "./settings-logic.mjs";

/** The "Add a source" flow. A site is checked first and only saved after the person confirms. */
export function mountAddSource({ api, store, onAdded, onCancel }) {
  let selected = new Map();
  let preview = null;
  let accepted = false;
  let previewing = false;
  let confirming = false;
  let failure = null;

  const root = h("div", { class: "sp-panel sp-addsource" });
  const field = h("input", {
    id: "sp-addsource-input",
    class: "jds-input",
    type: "text",
    placeholder: "theathletic.com or r/nfl"
  });
  const checkBtn = button("Check", { type: "submit", disabled: true });
  const cancelBtn = button("Cancel", { variant: "quiet", onClick: cancel });
  const dynamic = h("div", { class: "sp-panel" });
  const formActions = h("div", { class: "sp-panel__actions" }, checkBtn, cancelBtn);
  const form = h(
    "form",
    { class: "sp-panel", id: "sp-addsource-form" },
    h(
      "label",
      { class: "jds-field", for: "sp-addsource-input" },
      h("span", { class: "jds-label" }, "Website or subreddit"),
      field
    ),
    dynamic,
    formActions
  );
  root.append(form);

  const busy = () => previewing || confirming;

  function errorText() {
    if (preview?.status === "rejected") {
      return (
        (preview.reason ? PREVIEW_REJECTION_COPY[preview.reason] : undefined) ??
        "That publication can't be added."
      );
    }
    if (preview?.status === "unavailable") return "Connect an AI service first, then add a source.";
    return failure;
  }

  function candidate() {
    const c = preview.candidate;
    const dupe = Boolean(preview.duplicateOfSourceId);
    return h(
      "div",
      { class: "sp-panel" },
      h("h3", { class: "jds-leaguename" }, c.label),
      dupe ? h("p", { class: "jds-hint", role: "status" }, "You already have this source.") : null,
      c.sampleHeadlines?.length > 0
        ? h(
            "ul",
            { class: "jds-story-lines", "aria-label": "Sample headlines" },
            c.sampleHeadlines.map((title) =>
              h(
                "li",
                { class: "jds-story-line" },
                h("p", { class: "jds-story-line__title" }, title)
              )
            )
          )
        : null,
      preview.authorizationAcknowledgement && !dupe
        ? check({
            id: "sp-addsource-ack",
            label: preview.authorizationAcknowledgement,
            checked: accepted,
            disabled: busy(),
            onChange: (value) => {
              accepted = value;
              paint();
            }
          }).el
        : null
    );
  }

  function paint() {
    const focusId = document.activeElement?.id;
    const ready = preview?.status === "ok" && Boolean(preview.candidate);
    const addable = ready && !preview.duplicateOfSourceId;
    clear(dynamic);
    field.disabled = busy();
    cancelBtn.disabled = busy();
    checkBtn.disabled = busy() || !field.value.trim();
    checkBtn.textContent = previewing ? "Checking" : "Check";
    if (field.value.trim())
      dynamic.append(
        assignmentPicker({
          store,
          selected: new Set(selected.keys()),
          onToggle: toggleTarget,
          disabled: busy(),
          idPrefix: "sp-addsource-assign"
        })
      );
    const text = errorText();
    if (text) dynamic.append(errorHint(text));
    if (ready) dynamic.append(candidate());
    clear(formActions).append(
      addable
        ? button(confirming ? "Adding" : "Add source", {
            disabled: busy() || !accepted,
            onClick: confirm
          })
        : checkBtn,
      cancelBtn
    );
    if (focusId) document.getElementById(focusId)?.focus();
  }

  function toggleTarget(target) {
    const key = targetKey(target);
    if (selected.has(key)) selected.delete(key);
    else selected.set(key, target);
    preview = null;
    accepted = false;
    paint();
  }

  function reset() {
    field.value = "";
    preview = null;
    selected = new Map();
    accepted = false;
    failure = null;
    paint();
  }

  function cancel() {
    reset();
    onCancel();
  }

  async function confirm() {
    if (
      !preview?.confirmationId ||
      !preview.candidate ||
      !preview.authorizationAcknowledgement ||
      !accepted
    )
      return;
    confirming = true;
    failure = null;
    paint();
    try {
      await api.confirmSource(confirmBody(preview));
      confirming = false;
      reset();
      onAdded();
      return;
    } catch (error) {
      failure = error?.detail ?? "Could not add that source. Try again.";
    }
    confirming = false;
    paint();
  }

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const url = field.value.trim();
    if (!url || busy()) return;
    preview = null;
    failure = null;
    previewing = true;
    paint();
    try {
      preview = await api.previewSource({
        url,
        assignments: [...selected.values()].map((target) => ({ target }))
      });
      accepted = false;
    } catch {
      failure = "Could not check that publication. Try again.";
    }
    previewing = false;
    paint();
  });

  field.addEventListener("input", () => {
    preview = null;
    accepted = false;
    failure = null;
    paint();
  });

  paint();
  return {
    el: root,
    focus: () => field.focus(),
    label: (t) =>
      targetDisplayLabel(t, store.follows, store.competitionsByKey, store.teamsByCompetition)
  };
}
