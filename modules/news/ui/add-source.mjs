import { h, button, fill } from "./dom.mjs";
import {
  PREVIEW_REQUEST_ERROR,
  addSourceErrorMessage,
  previewOutcomeMessage,
  zipPreviewCandidates
} from "./domain.mjs";
import { failure, field, formActions, status } from "./parts.mjs";

/** Add a source: type an address, check it, pick the match, confirm. */
export function addSourceFlow({ api, refresh, onClose }) {
  const root = h("div", {});
  let input = "";
  let preview = null;
  let selected = null;
  let added = null;
  let busy = null; // "preview" | "confirm" | null
  let confirmError = null;
  let previewError = false;

  async function check() {
    const text = input.trim();
    if (!text || busy) return;
    added = null;
    preview = null;
    confirmError = null;
    previewError = false;
    busy = "preview";
    paint();
    try {
      preview = await api.previewSource(text);
      selected = preview.candidateIds?.[0] ?? null;
    } catch {
      previewError = true;
    }
    busy = null;
    paint();
  }

  async function confirm() {
    if (!preview?.confirmationId || !selected || busy) return;
    confirmError = null;
    busy = "confirm";
    paint();
    try {
      await api.confirmSource({ confirmationId: preview.confirmationId, candidateId: selected });
      input = "";
      preview = null;
      selected = null;
      added = "Source added.";
      await refresh();
    } catch (caught) {
      confirmError =
        caught?.status && caught.message !== "News request failed"
          ? caught.message
          : "That source could not be added. Try again.";
    }
    busy = null;
    paint();
  }

  function reset() {
    preview = null;
    selected = null;
    confirmError = null;
    paint();
  }

  function candidateList(candidates) {
    const many = candidates.length > 1;
    return h(
      "ul",
      { class: "jds-rows", role: many ? "radiogroup" : null },
      candidates.map(({ candidate, candidateId }) =>
        h(
          "li",
          {},
          h(
            "label",
            { class: "nw-choice", for: `nw-cand-${candidateId}` },
            many
              ? h("input", {
                  type: "radio",
                  name: "nw-addsource-candidate",
                  id: `nw-cand-${candidateId}`,
                  checked: selected === candidateId,
                  disabled: busy !== null,
                  onChange: () => {
                    selected = candidateId;
                  }
                })
              : null,
            h(
              "span",
              { class: "jds-rows__main" },
              h("span", { class: "jds-rows__title" }, candidate.label),
              h("span", { class: "jds-rows__detail" }, candidate.canonicalDomain),
              candidate.redirectNote
                ? h("span", { class: "jds-rows__detail" }, candidate.redirectNote)
                : null
            )
          )
        )
      )
    );
  }

  function paint() {
    const checkButton = button(busy === "preview" ? "Checking…" : "Check", {
      type: "submit",
      disabled: busy !== null || !input.trim()
    });
    const candidates = preview ? zipPreviewCandidates(preview) : [];
    const problem = preview?.error
      ? addSourceErrorMessage(preview.error)
      : ((preview ? previewOutcomeMessage(preview) : null) ??
        confirmError ??
        (previewError ? PREVIEW_REQUEST_ERROR : null));
    fill(
      root,
      h(
        "form",
        {
          class: "nw-form",
          onSubmit: (event) => {
            event.preventDefault();
            void check();
          }
        },
        field({
          id: "nw-addsource-input",
          label: "Website or subreddit",
          value: input,
          placeholder: "politico.com or r/technology",
          disabled: busy !== null,
          onInput: (value) => {
            input = value;
            added = null;
            checkButton.disabled = busy !== null || !input.trim();
          }
        }),
        problem ? failure(problem) : null,
        candidates.length > 0
          ? [
              preview.duplicateOfSourceId ? status("You already have this source.") : null,
              candidateList(candidates),
              formActions(
                button("Cancel", { variant: "quiet", disabled: busy !== null, onClick: reset }),
                button(busy === "confirm" ? "Adding…" : "Add source", {
                  disabled: busy !== null || !selected,
                  onClick: () => void confirm()
                })
              )
            ]
          : formActions(
              button("Close", { variant: "quiet", disabled: busy !== null, onClick: onClose }),
              checkButton
            ),
        added ? status(added) : null
      )
    );
  }

  paint();
  return { el: root };
}
