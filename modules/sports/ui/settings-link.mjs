import { h } from "./dom.mjs";

export const SETTINGS_PATH = "/settings/sports";

/** A button-shaped link to the Sports settings, opened by the app around this frame. */
export const settingsLink = (ctx, label, variant = "primary") =>
  h(
    "a",
    {
      class: `jds-btn jds-btn--${variant}`,
      href: SETTINGS_PATH,
      onClick: (event) => {
        event.preventDefault();
        ctx.navigate(SETTINGS_PATH);
      }
    },
    label
  );
