/* global document, Node */

/** Builds an element. Props starting with "on" become listeners; null and false children are skipped. */
export function h(tag, props, ...children) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(props ?? {})) {
    if (value === null || value === undefined || value === false) continue;
    if (key.startsWith("on") && typeof value === "function") {
      el.addEventListener(key.slice(2).toLowerCase(), value);
    } else if (key === "class") {
      el.className = value;
    } else if (key === "value") {
      el.value = String(value);
    } else if (key === "href" && !/^\//.test(String(value))) {
      continue;
    } else if (value === true) {
      el.setAttribute(key, "");
    } else {
      el.setAttribute(key, String(value));
    }
  }
  for (const child of children.flat(Infinity)) {
    if (child === null || child === undefined || child === false) continue;
    el.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return el;
}

/** Replaces an element's children, skipping empty values so they never print as text. */
export function fill(el, ...children) {
  // Keep the caret in a text box that is rebuilt while someone types in it.
  const active = document.activeElement;
  const keep = active && active.id && el.contains(active) ? active : null;
  const start = keep?.selectionStart ?? null;
  const end = keep?.selectionEnd ?? null;
  el.replaceChildren(
    ...children
      .flat(Infinity)
      .filter((c) => c !== null && c !== undefined && c !== false)
      .map((c) => (c instanceof Node ? c : document.createTextNode(String(c))))
  );
  if (keep && keep !== document.activeElement) {
    const again = document.getElementById(keep.id);
    if (again && el.contains(again)) {
      again.focus();
      if (start !== null && again.setSelectionRange) again.setSelectionRange(start, end);
    }
  }
  return el;
}

export function button(label, { variant = "primary", size = "md", ...rest } = {}) {
  const cls = ["jds-btn", `jds-btn--${variant}`, size !== "md" ? `jds-btn--${size}` : null]
    .filter(Boolean)
    .join(" ");
  return h("button", { type: "button", ...rest, class: cls }, label);
}

/** Tones follow the shared sheet. The old "pine" tone is "forest" there. */
export function badge(label, tone = "neutral", { dot = false } = {}) {
  return h(
    "span",
    { class: `jds-badge jds-badge--${tone === "pine" ? "forest" : tone}` },
    dot ? h("span", { class: "jds-badge__dot" }) : null,
    label
  );
}
