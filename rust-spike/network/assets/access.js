/* global document, location, window */
"use strict";
const status = document.getElementById("status");
const show = (role, message) => {
  status.setAttribute("role", role);
  status.classList.toggle("jds-hint--error", role === "alert");
  status.textContent = message;
};
const say = (message) => show("status", message);
const sayAlert = (message) => show("alert", message);
const firewallReasons = {
  unknown: "Could not confirm the firewall change. Try again.",
  firewall_service_unavailable: "Reinstall Moss or restart the firewall.",
  foreign_rule: "Rename or remove the other rule in your firewall settings, then try again.",
  no_firewall_manager: "Install and turn on ufw or firewalld, then try again.",
  stuck:
    "The firewall rule may still be open. Try again, or remove Moss's rule in your firewall settings.",
  legacy_rule: "Remove the old Moss rule in your firewall settings, then try again.",
  cleaned_up: "The old firewall rule was cleaned up. Try again to turn sharing on."
};
const explanation = (code, reason) =>
  firewallReasons[reason] ||
  {
    sign_in_body_timeout: "That connection was too slow. Try signing in again.",
    sign_in_body_too_large: "This sign-in request is too large. Reload the page and try again.",
    sign_in_rate_limited: "Too many tries. Wait a minute, then try again.",
    INVALID_EMAIL_OR_PASSWORD: "The email or password did not match. Try again.",
    setup_is_complete: "Moss already has an owner. Go back and sign in.",
    setup_is_local_only: "Create the owner account on the computer running Moss.",
    registration_disabled: "Moss is not taking new accounts.",
    account_pending_approval: "Your account is waiting for an admin to approve it.",
    origin_or_sharing_refused: "This address is not allowed. Open Moss at a trusted address.",
    app_firewall_refused: "The firewall did not allow Moss. Try again.",
    host_refused: "This address is not trusted. Open Moss at its configured address."
  }[code];
// A change with a time limit that passes with no answer reads as "Couldn't confirm".
async function call(path, method = "GET", body, timeout) {
  const response = await fetch(path, {
    method,
    credentials: "same-origin",
    headers: body === undefined ? {} : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: timeout && window.AbortSignal?.timeout ? window.AbortSignal.timeout(timeout) : undefined
  });
  const result = await response.json();
  if (!response.ok) {
    const failure = new Error(
      explanation(result.code, result.reason) ||
        result.message ||
        result.error ||
        "That did not work. Try again."
    );
    failure.sharing = result.sharing;
    throw failure;
  }
  return result;
}
// The banner greets by the clock in front of the person, as Today does.
const greeting = document.getElementById("greeting");
if (greeting) {
  const hour = new Date().getHours();
  greeting.firstChild.data = "Good ";
  greeting.lastElementChild.textContent =
    hour < 12 ? "morning." : hour < 18 ? "afternoon." : "evening.";
}
const waiting = "Your account is waiting for an admin to approve it.";
// True when the signed-in account still waits for approval.
const isWaiting = async () => {
  const response = await fetch("/api/me", { credentials: "same-origin" });
  if (response.status !== 403) return false;
  const body = await response.json().catch(() => ({}));
  return body.code === "account_pending_approval";
};
for (const id of ["sign-in", "setup", "sign-up"]) {
  const form = document.getElementById(id);
  if (!form) continue;
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const button = form.querySelector("button");
    button.disabled = true;
    say(id === "sign-in" ? "Signing in" : "Creating your account");
    try {
      await call(
        `/api/auth/${id === "sign-in" ? "sign-in" : "sign-up"}/email`,
        "POST",
        Object.fromEntries(new FormData(form))
      );
      form.reset();
      if (id === "sign-up") {
        form.remove();
        say(`Account created. ${waiting}`);
      } else if (id === "sign-in" && (await isWaiting())) {
        say(waiting);
        button.disabled = false;
      } else location.assign(id === "setup" ? "/settings/ai?setup=1" : "/today");
    } catch (error) {
      sayAlert(error.message);
      button.disabled = false;
    }
  });
}
if (document.getElementById("sign-in")) {
  isWaiting()
    .then((yes) => yes && say(waiting))
    .catch(() => {});
}
if (document.getElementById("sign-up") || document.getElementById("sign-up-link")) {
  call("/api/sign-up/status")
    .then(({ open }) => {
      const link = document.getElementById("sign-up-link");
      if (link) link.hidden = !open;
      const form = document.getElementById("sign-up");
      if (!form) return;
      if (open) {
        form.hidden = false;
        say("");
      } else {
        form.remove();
        document.getElementById("auth-title").textContent = "Sign-ups are closed";
        say("Ask the person who runs this Moss for an account.");
      }
    })
    .catch((error) => {
      if (document.getElementById("sign-up")) say(error.message);
    });
}
if (document.getElementById("setup") || document.getElementById("setup-link")) {
  call("/api/setup/status")
    .then(({ complete }) => {
      const form = document.getElementById("setup");
      if (form) {
        if (complete) {
          form.remove();
          document.getElementById("auth-title").textContent = "Moss is already set up";
        } else form.hidden = false;
        say(complete ? "It has an owner account. Sign in to carry on." : "");
      }
      const link = document.getElementById("setup-link");
      if (link) link.hidden = complete;
    })
    .catch(() => {
      if (document.getElementById("setup"))
        say("Open this page on the computer running Moss to create its owner account.");
    });
}
const sharing = document.getElementById("sharing");
if (sharing) {
  const box = document.getElementById("sharing-enabled");
  const confirmBox = document.getElementById("confirm");
  const retry = document.getElementById("retry");
  const pausedPanel = document.getElementById("paused-sharing");
  const blockedPanel = document.getElementById("blocked-sharing");
  const legacyPanel = document.getElementById("legacy-sharing");
  const resume = document.getElementById("resume-sharing");
  let paused = false;
  let blocked = false;
  let legacy = false;
  let firewallSettings = null;
  const paint = (result) => {
    paused = result.firewall === "paused";
    blocked = result.firewall === "paused_blocked";
    legacy = result.firewall === "legacy";
    if (result.firewall_settings !== undefined) firewallSettings = result.firewall_settings;
    pausedPanel.hidden = !paused;
    blockedPanel.hidden = !blocked;
    legacyPanel.hidden = !legacy;
    resume.disabled = false;
    box.checked = result.sharing || paused || blocked;
    box.disabled = false;
    const logging = document.getElementById("detailed-logging");
    logging.checked = result.detailed_logging === true;
    logging.disabled = false;
    document.getElementById("firewall").textContent =
      paused || blocked
        ? "Paused"
        : legacy
          ? "Old rule"
          : result.firewall === "allowed"
            ? "Allowed"
            : result.firewall === "disabled"
              ? "Off"
              : "Not asked yet";
    document.getElementById("address").textContent = result.origins[0] || "No network found.";
    document.getElementById("address-state").textContent =
      paused || blocked ? "Paused" : result.sharing ? "On" : "Off";
    document.getElementById("fingerprint").textContent = result.fingerprint;
    const list = document.getElementById("origins");
    list.replaceChildren(
      ...result.origins.slice(1).map((origin) => {
        const line = document.createElement("span");
        line.textContent = origin;
        return line;
      })
    );
  };
  let target = true;
  const { MossStatus } = window;
  const sharingLine = MossStatus.line(document.getElementById("sharing-status"));
  const sharingText = (on) =>
    on ? "Sharing on. Other devices can reach Moss at this address." : "Sharing off";
  const retrySharing = () => (target ? start() : put(false));
  const checkSharing = async () => {
    sharingLine.working("Checking");
    try {
      const result = await call("/api/network");
      paint(result);
      if (result.sharing === target) sharingLine.done(sharingText(target));
      else
        sharingLine.failed(
          result.sharing ? "Sharing is still on" : "Sharing is still off",
          paused || blocked || legacy ? undefined : retrySharing
        );
    } catch (error) {
      if (MossStatus.unconfirmed(error)) sharingLine.unknown(checkSharing);
      else sharingLine.failed(error.message, checkSharing);
    }
  };
  const put = async (on) => {
    target = on;
    box.disabled = true;
    retry.hidden = true;
    resume.disabled = true;
    say("");
    sharingLine.working(on ? "Waiting for your firewall" : "Turning sharing off");
    try {
      await call("/api/network", "PUT", { sharing: on });
      // The change reply carries no address list, so the screen reads the full state again.
      paint(await call("/api/network"));
      sharingLine.done(sharingText(on));
    } catch (error) {
      if (MossStatus.unconfirmed(error)) {
        sharingLine.unknown(checkSharing);
        box.disabled = false;
        resume.disabled = false;
        return;
      }
      // A failed read leaves the screen as it was, since it cannot say what is true now.
      await call("/api/network")
        .then(paint)
        .catch(() => sayAlert("Moss could not read the current state. Reload this page."));
      sharingLine.failed(error.message, paused || blocked || legacy ? undefined : retrySharing);
      retry.hidden = paused || blocked || legacy;
    }
  };
  call("/api/network")
    .then((result) => {
      paint(result);
      say("");
    })
    .catch(() => {
      sharing.hidden = true;
      sayAlert("Sharing settings could not be loaded. ");
      const again = document.createElement("button");
      again.type = "button";
      again.className = "jds-btn jds-btn--link";
      again.textContent = "Try again";
      again.addEventListener("click", () => location.reload());
      status.append(again);
    });
  resume.addEventListener("click", () => put(true));
  document.getElementById("clear-legacy").addEventListener("click", async () => {
    try {
      await call("/api/network/legacy", "DELETE");
      paint(await call("/api/network"));
      say("The old rule record is cleared. You can turn sharing on again.");
    } catch (error) {
      sayAlert(error.message);
    }
  });
  document.getElementById("open-firewall-settings").addEventListener("click", () => {
    if (firewallSettings) {
      const link = document.createElement("a");
      link.href = firewallSettings;
      link.click();
    } else {
      say("Open your firewall settings and look for Moss in the list of allowed programs.");
    }
  });
  const logging = document.getElementById("detailed-logging");
  const loggingLine = MossStatus.line(document.getElementById("logging-status"));
  const loggingText = (on) => (on ? "Detailed logging on" : "Detailed logging off");
  const checkLogging = (wanted) => async () => {
    loggingLine.working("Checking");
    try {
      const result = await call("/api/network");
      const on = result.detailed_logging === true;
      logging.checked = on;
      if (on === wanted) loggingLine.done(loggingText(on));
      else
        loggingLine.failed(`Detailed logging is still ${on ? "on" : "off"}`, () =>
          setLogging(wanted)
        );
    } catch (error) {
      if (MossStatus.unconfirmed(error)) loggingLine.unknown(checkLogging(wanted));
      else loggingLine.failed(error.message, checkLogging(wanted));
    }
  };
  const setLogging = async (wanted) => {
    logging.checked = wanted;
    logging.disabled = true;
    loggingLine.working("Saving");
    try {
      await call("/api/network/logging", "PUT", { detailed: wanted }, 15000);
      loggingLine.done(loggingText(wanted));
    } catch (error) {
      if (MossStatus.unconfirmed(error)) loggingLine.unknown(checkLogging(wanted));
      else {
        loggingLine.failed(error.message, () => setLogging(wanted));
        // The switch shows what the server is doing now, which a failed save can leave changed.
        await call("/api/network")
          .then((result) => {
            logging.checked = result.detailed_logging === true;
          })
          .catch(() => {
            logging.checked = !wanted;
          });
      }
    }
    logging.disabled = false;
  };
  logging.addEventListener("change", () => setLogging(logging.checked));
  box.addEventListener("change", () => {
    if (box.checked) {
      box.checked = false;
      confirmBox.showModal();
    } else put(false);
  });
  document.getElementById("cancel").addEventListener("click", () => confirmBox.close());
  const start = () => {
    confirmBox.close();
    put(true);
  };
  document.getElementById("turn-on").addEventListener("click", start);
}
document.getElementById("sign-out")?.addEventListener("click", async () => {
  try {
    await call("/api/auth/sign-out", "POST", {});
    location.assign("/sign-in");
  } catch (error) {
    say(error.message);
  }
});
