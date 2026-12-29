/* global document */
// One editable name in a list of names: the field, Save once it differs, then the row's actions.
export function nameRow({
  id,
  label,
  value,
  draft,
  colour,
  drafted,
  save,
  actions,
  run,
  bindForm
}) {
  const make = (tag, className, content = "") => {
    const node = document.createElement(tag);
    node.className = className;
    node.textContent = content;
    return node;
  };
  const row = make("li", "");
  const form = make("form", "tasks-namerow");
  if (colour) {
    const dot = make("span", "tk-panel__dot");
    dot.style.setProperty("--tk-swatch", colour);
    form.append(dot);
  }
  const input = make("input", "jds-input");
  input.id = id;
  input.value = draft ?? value;
  input.required = true;
  input.maxLength = 100;
  input.setAttribute("aria-label", label);
  const submit = make("button", "jds-btn jds-btn--secondary jds-btn--sm", "Save");
  submit.type = "submit";
  submit.hidden = input.value === value;
  input.addEventListener("input", () => {
    const changed = input.value !== value;
    drafted(changed ? input.value : null);
    submit.hidden = !changed;
  });
  const end = make("div", "jds-rows__actions");
  end.append(submit);
  for (const [text, name, act, buttonId] of actions) {
    const button = make("button", "jds-btn jds-btn--quiet jds-btn--sm", text);
    button.type = "button";
    button.setAttribute("aria-label", name);
    if (buttonId) button.id = buttonId;
    button.addEventListener("click", () => run(act));
    end.append(button);
  }
  form.append(input, end);
  bindForm(form, () => save(input.value));
  row.append(form);
  return row;
}
