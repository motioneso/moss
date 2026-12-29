/* global document */
// Keep the static status visible until both the bridge and the Rust screen start.
// Dynamic imports let a failed JS download reach the same fallback as failed Wasm.
const startup = document.querySelector("#connectors-startup");
try {
  const [{ default: init }] = await Promise.all([
    import("./connectors.js"),
    import("./bridge.mjs")
  ]);
  await init({ module_or_path: new URL("./connectors_bg.wasm", import.meta.url) });
  startup?.remove();
} catch {
  startup?.setAttribute("role", "alert");
  if (startup) {
    startup.querySelector(".jds-empty__title").textContent = "Connections could not be loaded";
    startup.querySelector(".jds-empty__sub").textContent = "Reload the page to try again";
  }
}
