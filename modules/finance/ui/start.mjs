// The Start screen. It shows first to a person with no accounts and needs no bank keys.
import { esc, button, sectionHead, masthead, errorState, loadingLine, badge } from "./html.mjs";

const rowHtml = (title, body, aside) =>
  `<li class="fnm-row"><div class="fnm-txmain"><strong>${esc(title)}</strong><span class="jds-hint">${esc(body)}</span></div>${aside}</li>`;

export function startView(s) {
  if (s.error)
    return errorState(
      "Finance could not be loaded",
      button("Try again", { act: "start-reload", size: "md" })
    );
  if (!s.data) return loadingLine("Loading Finance");
  const d = s.data;
  const bank = d.hasBank
    ? badge("Connected", "success")
    : d.keysConfigured
      ? button("Connect a bank", { act: "connect-bank" })
      : badge("Waiting on your admin", "neutral");
  const head = masthead({
    eyebrowText: "Finance",
    title: "Run your money with Moss"
  });
  return `${head}${sectionHead("Get started")}
<ul class="fnm-feed">${rowHtml("Manual account", "Add transactions yourself or import a CSV", button("Add a manual account", { act: "start-add", variant: "primary" }))}${rowHtml("Bank account", "Transactions arrive on their own", bank)}</ul>`;
}
