/* global document */

// Gives a segmented control the parts of a select that the screen uses: a readable and
// writable value, and one event when the person picks an option.
export function segmentedChoice(id, eventName) {
  const node = document.getElementById(id);
  const options = [...node.querySelectorAll("[data-value]")];
  Object.defineProperty(node, "value", {
    get: () =>
      options.find((option) => option.getAttribute("aria-pressed") === "true")?.dataset.value ?? "",
    set: (value) => {
      for (const option of options)
        option.setAttribute("aria-pressed", String(option.dataset.value === value));
    }
  });
  for (const option of options)
    option.addEventListener("click", () => {
      if (node.value === option.dataset.value) return;
      node.value = option.dataset.value;
      node.dispatchEvent(new document.defaultView.Event(eventName));
    });
  return node;
}
