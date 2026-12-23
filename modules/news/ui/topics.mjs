import { h, button, badge, fill } from "./dom.mjs";
import { describedTopicsGate, topicErrorMessage } from "./domain.mjs";
import { failure, field, formActions, gate, row, rows, section, status } from "./parts.mjs";

/** The "Your topics" list, its add and edit form, and the web search gate. */
export function describedTopics({ api, navigate, state, refresh, retryRow }) {
  const root = h("div", {});
  let adding = false;
  let editingId = null;
  let label = "";
  let guidance = "";
  let busy = null; // "create" | "edit" | null
  let removingId = null;
  let message = null;
  let error = null;
  let removeFailed = false;

  const resetForm = () => {
    adding = false;
    editingId = null;
    label = "";
    guidance = "";
  };

  async function submit() {
    const trimmed = label.trim();
    if (!trimmed || busy) return;
    message = null;
    error = null;
    const operation = editingId ? "edit" : "create";
    busy = operation;
    paint();
    try {
      if (editingId) {
        await api.updateTopic(editingId, { label: trimmed, guidance: guidance.trim() });
      } else {
        const text = guidance.trim();
        await api.createTopic(text ? { label: trimmed, guidance: text } : { label: trimmed });
      }
      await refresh();
      resetForm();
      message = operation === "create" ? "Topic added" : "Changes saved";
    } catch (caught) {
      error = topicErrorMessage(caught);
    }
    busy = null;
    paint();
  }

  async function remove(topic) {
    removingId = topic.id;
    removeFailed = false;
    paint();
    try {
      await api.removeTopic(topic.id);
      await refresh();
      message = "Topic removed";
    } catch {
      removeFailed = true;
    }
    removingId = null;
    paint();
  }

  function topicRow(topic) {
    const locked = busy !== null || removingId === topic.id;
    return row({
      title: topic.label,
      detail: topic.guidance,
      badges: [topic.validationStatus !== "approved" ? badge("Needs a check", "amber") : null],
      actions: [
        button("Edit", {
          variant: "quiet",
          size: "sm",
          "aria-label": `Edit ${topic.label}`,
          disabled: locked,
          onClick: () => {
            resetForm();
            editingId = topic.id;
            label = topic.label;
            guidance = topic.guidance ?? "";
            message = null;
            error = null;
            paint();
          }
        }),
        button("Remove", {
          variant: "quiet",
          size: "sm",
          "aria-label": `Remove ${topic.label}`,
          disabled: locked,
          onClick: () => void remove(topic)
        })
      ]
    });
  }

  function form() {
    const cancel = () => {
      resetForm();
      error = null;
      message = null;
      paint();
    };
    const save = button(
      busy === "create"
        ? "Checking…"
        : busy === "edit"
          ? "Saving…"
          : editingId
            ? "Save changes"
            : "Add topic",
      { type: "submit", disabled: busy !== null || !label.trim() }
    );
    return h(
      "form",
      {
        class: "nw-form",
        onSubmit: (event) => {
          event.preventDefault();
          void submit();
        }
      },
      field({
        id: "nw-addtopic-label",
        label: "Topic",
        value: label,
        placeholder: "Mechanical watches",
        disabled: busy !== null,
        onInput: (value) => {
          label = value;
          message = null;
          save.disabled = busy !== null || !label.trim();
        }
      }),
      field({
        id: "nw-addtopic-guidance",
        label: "Include or leave out",
        value: guidance,
        placeholder: "Not smartwatches",
        disabled: busy !== null,
        onInput: (value) => {
          guidance = value;
          message = null;
        }
      }),
      error ? failure(error) : null,
      formActions(
        button("Cancel", { variant: "quiet", disabled: busy !== null, onClick: cancel }),
        save
      )
    );
  }

  function paint() {
    const availability = state.pers?.availability ?? null;
    const topics = state.pers?.customTopics ?? [];
    const open = adding || editingId !== null;
    const enabled = availability?.freeformTopicsEnabled === true;
    const needsAttention = topics.some((topic) => topic.validationStatus !== "approved");
    const add = button("Add topic", {
      variant: "secondary",
      size: "sm",
      disabled: !enabled,
      "aria-expanded": "false",
      onClick: () => {
        resetForm();
        adding = true;
        message = null;
        paint();
      }
    });
    fill(
      root,
      section(
        "Your topics",
        open ? null : add,
        open ? form() : null,
        topics.length > 0
          ? rows(topics.map(topicRow))
          : open
            ? null
            : enabled || !availability
              ? status("No topics yet.")
              : null,
        !enabled && availability
          ? gate(describedTopicsGate(availability.webSearchReason), navigate)
          : null,
        removeFailed ? failure("That topic could not be removed. Try again.") : null,
        needsAttention ? retryRow() : null,
        message ? status(message) : null
      )
    );
  }

  return { el: root, paint };
}
