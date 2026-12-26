/* global document, window */
"use strict";

// ActionStatus for pages outside the Leptos frame: the same markup, states and timing.
// One line sits under the control a person used. Working, then done, which settles into a
// quiet "Saved 11:02" that stays until the next change; failed with Try again; unknown with
// Check again when the server never answered. A failure may carry the server's error code.

(() => {
  const SETTLE_MS = 4000;
  const SVG = {
    working: '<path d="M21 12a9 9 0 1 1-6.2-8.6"/>',
    done: '<path d="M20 6 9 17l-5-5"/>',
    failed: '<circle cx="12" cy="12" r="10"/><path d="M12 8v4"/><path d="M12 16h.01"/>',
    unknown:
      '<circle cx="12" cy="12" r="10"/><path d="M9.1 9a3 3 0 0 1 5.8 1c0 2-3 3-3 3"/><path d="M12 17h.01"/>'
  };
  // "14:05" or "2:05 PM" in local time, on the clock the person chose in Settings.
  const clock = (at) => {
    const twelve = document.documentElement.getAttribute("data-clock") === "12";
    return new Date(at).toLocaleTimeString(undefined, {
      hour: twelve ? "numeric" : "2-digit",
      minute: "2-digit",
      hourCycle: twelve ? "h12" : "h23"
    });
  };

  function icon(kind) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    for (const [name, value] of Object.entries({
      viewBox: "0 0 24 24",
      fill: "none",
      stroke: "currentColor",
      "stroke-width": "2",
      "stroke-linecap": "round",
      "stroke-linejoin": "round",
      "aria-hidden": "true"
    }))
      svg.setAttribute(name, value);
    svg.innerHTML = SVG[kind];
    return svg;
  }

  function unconfirmed(error) {
    return (
      error instanceof TypeError ||
      (error && (error.name === "AbortError" || error.name === "TimeoutError")) ||
      (error && error.unconfirmed === true)
    );
  }

  /** Controls one status line. `host` is the element that holds it. */
  function line(host) {
    host.classList.add("jds-action-status");
    let timer = 0;
    let state = { kind: "idle" };

    function paint(kind, text, opts = {}) {
      window.clearTimeout(timer);
      state = { kind, text, ...opts };
      host.className = `jds-action-status jds-action-status--${kind}`;
      host.setAttribute("role", kind === "failed" ? "alert" : "status");
      host.dataset.state = kind;
      if (opts.code) host.dataset.code = opts.code;
      else delete host.dataset.code;
      host.replaceChildren();
      if (kind === "idle") return;
      const msg = document.createElement("span");
      msg.className = "jds-action-status__msg";
      if (SVG[kind]) msg.append(icon(kind));
      msg.append(text);
      host.append(msg);
      if (opts.time) {
        const time = document.createElement("span");
        time.className = "jds-action-status__time";
        time.textContent = opts.time;
        host.append(time);
      }
      if (opts.action) {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "jds-btn jds-btn--link jds-btn--sm";
        button.textContent = opts.action.label;
        button.addEventListener("click", opts.action.run);
        host.append(button);
      }
    }

    return {
      get state() {
        return state;
      },
      clear: () => paint("idle", ""),
      working: (text = "Saving") => paint("working", text),
      done(text = "Saved", settled = "Saved", at = Date.now()) {
        paint("done", text);
        const settle = () => paint("settled", settled, { time: clock(at) });
        if (Date.now() - at >= SETTLE_MS) settle();
        else timer = window.setTimeout(settle, SETTLE_MS - (Date.now() - at));
      },
      failed: (text, retry, code) =>
        paint("failed", text, {
          code,
          ...(retry ? { action: { label: "Try again", run: retry } } : {})
        }),
      unknown: (check) =>
        paint(
          "unknown",
          "Couldn't confirm",
          check ? { action: { label: "Check again", run: check } } : {}
        )
    };
  }

  /** Runs one action against its line: working at once, then done, failed or unknown. */
  async function run(status, work, opts = {}) {
    status.working(opts.working || "Saving");
    try {
      const result = await work();
      const text = typeof opts.done === "function" ? opts.done(result) : opts.done;
      status.done(text || "Saved", opts.settled || "Saved");
      return { ok: true, result };
    } catch (error) {
      if (unconfirmed(error)) status.unknown(opts.check);
      else status.failed((error && error.message) || "That did not work.", opts.retry);
      return { ok: false, error };
    }
  }

  window.MossStatus = { line, run, unconfirmed, clock };
})();
