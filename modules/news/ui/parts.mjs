import { h, button, badge } from "./dom.mjs";

/** A prerequisite line with its fix link. The link goes through the host, so it opens in the app. */
export function gate({ requirement, href, linkLabel }, navigate) {
  return h(
    "p",
    { class: "jds-hint" },
    requirement,
    " ",
    h(
      "a",
      {
        class: "jds-btn jds-btn--link",
        href,
        onClick: (event) => {
          event.preventDefault();
          void navigate(href).catch(() => {});
        }
      },
      linkLabel
    )
  );
}

/** A settings section: a title, an optional action at the right end, and the content under it. */
export function section(title, action, ...children) {
  return h(
    "section",
    { class: "jds-setting-section", "aria-label": title },
    h(
      "div",
      { class: "jds-setting-section__head" },
      h("h2", { class: "jds-setting-section__title" }, title),
      action
    ),
    ...children
  );
}

export const rows = (items) => h("ul", { class: "jds-rows jds-rows--inline" }, items);

/** One list row: a title, a quiet line under it, and the actions at the right end. */
export function row({ title, detail, badges = [], actions = [], below = [] }) {
  return h(
    "li",
    {},
    h(
      "div",
      { class: "jds-rows__main" },
      h("span", { class: "jds-rows__title" }, title),
      detail ? h("span", { class: "jds-rows__detail" }, detail) : null,
      ...below
    ),
    h("div", { class: "jds-rows__actions" }, ...badges, ...actions)
  );
}

export function sourceHealthBadge(source) {
  if (source.validationStatus !== "approved") return badge("Needs a check", "amber");
  switch (source.healthStatus) {
    case "authentication_failed":
      return badge("Key rejected", "red");
    case "temporarily_unavailable":
      return badge("Unavailable", "amber");
    case "disabled":
      return badge("Off", "neutral");
    case "unsupported":
      return badge("Unsupported", "amber");
    default:
      return null;
  }
}

export const status = (...text) => h("p", { class: "jds-hint", role: "status" }, ...text);
export const failure = (...text) =>
  h("p", { class: "jds-hint jds-hint--error", role: "alert" }, ...text);

/** A labelled text box. */
export function field({ id, label, value, placeholder, disabled, onInput, multiline = false }) {
  const input = h(multiline ? "textarea" : "input", {
    id,
    class: "jds-input",
    type: multiline ? null : "text",
    value,
    placeholder,
    disabled,
    maxlength: multiline ? "500" : null
  });
  input.addEventListener("input", () => onInput(input.value, input));
  return h(
    "label",
    { class: "jds-field", for: id },
    h("span", { class: "jds-label" }, label),
    input
  );
}

export const formActions = (...children) => h("div", { class: "nw-form__actions" }, ...children);

export { button };
