import { h, svg, button } from "./dom.mjs";

const CHEVRON_RIGHT = "m9 18 6-6-6-6";
const CHEVRON_DOWN = "m6 9 6 6 6-6";

export function chevron(open) {
  return svg(
    {
      viewBox: "0 0 24 24",
      width: 16,
      height: 16,
      fill: "none",
      stroke: "currentColor",
      "stroke-width": 2,
      "stroke-linecap": "round",
      "stroke-linejoin": "round",
      "aria-hidden": "true"
    },
    open ? CHEVRON_DOWN : CHEVRON_RIGHT
  );
}

export const loading = (text) => h("div", { class: "jds-load", role: "status" }, text);

/** One quiet line, such as an empty list or a search with no matches. */
export const hint = (...children) => h("p", { class: "jds-hint" }, ...children);

export const errorHint = (...children) =>
  h("p", { class: "jds-hint jds-hint--error", role: "alert" }, ...children);

export function badge(label, tone = "neutral", pill = false) {
  return h(
    "span",
    { class: `jds-badge jds-badge--${tone}${pill ? " jds-badge--pill" : ""}` },
    label
  );
}

/** A settings section: its title, an optional control at the right end, then its body. */
export const settingSection = ({ title, id, end }, ...children) =>
  h(
    "section",
    { class: "jds-setting-section", "aria-labelledby": id },
    h(
      "div",
      { class: "jds-setting-section__head" },
      h("h2", { class: "jds-setting-section__title", id }, title),
      end
    ),
    ...children
  );

export function disclosure({ className, expanded, controls, onClick, id }, ...children) {
  return h(
    "button",
    {
      type: "button",
      id,
      class: `jds-disclosure ${className ?? ""}`.trim(),
      "aria-expanded": String(expanded),
      "aria-controls": controls,
      onClick
    },
    ...children
  );
}

/** A checkbox with the shared box mark. `input` is returned so callers can set indeterminate. */
export function check({ label, ariaLabel, checked, disabled, onChange, id, className }) {
  const input = h("input", { type: "checkbox", id, "aria-label": ariaLabel });
  input.checked = Boolean(checked);
  input.disabled = Boolean(disabled);
  input.addEventListener("change", () => onChange(input.checked));
  const box = h(
    "span",
    { class: "jds-check__box" },
    svg(
      {
        viewBox: "0 0 24 24",
        width: 13,
        height: 13,
        fill: "none",
        stroke: "currentColor",
        "stroke-width": 3,
        "aria-hidden": "true"
      },
      "M20 6 9 17l-5-5"
    )
  );
  const el = h(
    "label",
    { class: `jds-check ${className ?? ""}`.trim(), for: id },
    input,
    box,
    label === undefined ? null : label
  );
  return { el, input };
}

export { button };
