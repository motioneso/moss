// @vitest-environment jsdom
import { readFileSync } from "node:fs";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

// Drives the real standalone pages: their HTML, the shared status helper and the page script,
// with only the network replaced.

const statusSource = readFileSync("rust-spike/network/assets/status.js", "utf8");
const pages = {
  sharing: {
    html: readFileSync("rust-spike/network/assets/sharing.html", "utf8"),
    script: readFileSync("rust-spike/network/assets/access.js", "utf8")
  },
  backups: {
    html: readFileSync("rust-spike/shell/app/assets/backups.html", "utf8"),
    script: readFileSync("rust-spike/shell/app/assets/backups.js", "utf8")
  }
};

type Reply = { status?: number; body?: unknown } | Error;
type Route = (body: unknown) => Reply | Promise<Reply>;

const network = {
  sharing: false,
  firewall: "disabled",
  origins: ["https://192.0.2.10:5443"],
  fingerprint: "AA:BB",
  detailed_logging: false
};

const backups = (hour: number | null) => ({
  settings: { folder: "/backups", hour, problem: null },
  backups: [],
  operation: null
});

function open(page: keyof typeof pages, routes: Record<string, Route>) {
  const calls: { key: string; body: unknown }[] = [];
  const doc = new DOMParser().parseFromString(pages[page].html, "text/html");
  document.body.innerHTML = doc.body.innerHTML;
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
    this.open = true;
  };
  HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
    this.open = false;
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string, init: RequestInit = {}) => {
      const key = `${init.method ?? "GET"} ${path}`;
      const body = init.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ key, body });
      const route = routes[key];
      if (!route) throw new Error(`unexpected ${key}`);
      const reply = await route(body);
      if (reply instanceof Error) throw reply;
      const status = reply.status ?? 200;
      return { ok: status < 400, status, json: async () => reply.body ?? {} };
    })
  );
  window.eval(statusSource);
  // Each page script declares top-level names, so it runs in its own scope per test.
  window.eval(`(function () {\n${pages[page].script}\n})();`);
  return { calls };
}

const settle = async () => {
  for (let i = 0; i < 10; i += 1) await Promise.resolve();
  await vi.advanceTimersByTimeAsync(0);
};

function line(id: string) {
  const node = document.getElementById(id);
  if (!node) throw new Error(`no status line #${id}`);
  return {
    state: node.dataset.state,
    role: node.getAttribute("role"),
    // Parts of the line sit apart by layout gap, not by text.
    text: [...node.childNodes]
      .map((part) => part.textContent)
      .join(" ")
      .replace(/\s+/g, " ")
      .trim(),
    action: node.querySelector("button")
  };
}

function toggle(id: string) {
  const input = document.getElementById(id) as HTMLInputElement;
  input.checked = !input.checked;
  input.dispatchEvent(new Event("change", { bubbles: true }));
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  document.body.innerHTML = "";
});

describe("sharing page confirms each change at the switch", () => {
  it("says detailed logging is on, then settles into a saved stamp", async () => {
    let detailed = false;
    open("sharing", {
      "GET /api/network": () => ({ body: { ...network, detailed_logging: detailed } }),
      "PUT /api/network/logging": (body) => {
        detailed = (body as { detailed: boolean }).detailed;
        return { body: {} };
      }
    });
    await settle();
    toggle("detailed-logging");
    expect(line("logging-status")).toMatchObject({ state: "working", text: "Saving" });
    await settle();
    expect(line("logging-status")).toMatchObject({
      state: "done",
      role: "status",
      text: "Detailed logging on"
    });
    await vi.advanceTimersByTimeAsync(4000);
    expect(line("logging-status").state).toBe("settled");
    expect(line("logging-status").text).toMatch(/^Saved \d{1,2}:\d{2}/);
  });

  it("says why logging did not change, resets the switch and offers Try again", async () => {
    let refuse = true;
    open("sharing", {
      "GET /api/network": () => ({ body: network }),
      "PUT /api/network/logging": () =>
        refuse
          ? { status: 503, body: { message: "Moss could not change its log level." } }
          : { body: {} }
    });
    await settle();
    toggle("detailed-logging");
    await settle();
    const failed = line("logging-status");
    expect(failed).toMatchObject({
      state: "failed",
      role: "alert",
      text: "Moss could not change its log level. Try again"
    });
    expect((document.getElementById("detailed-logging") as HTMLInputElement).checked).toBe(false);

    refuse = false;
    failed.action?.click();
    await settle();
    expect(line("logging-status")).toMatchObject({ state: "done", text: "Detailed logging on" });
    expect((document.getElementById("detailed-logging") as HTMLInputElement).checked).toBe(true);
  });

  it("says it couldn't confirm when the server never answers, and Check again reads it", async () => {
    let detailed = false;
    let drop = true;
    open("sharing", {
      "GET /api/network": () => ({ body: { ...network, detailed_logging: detailed } }),
      "PUT /api/network/logging": () => {
        detailed = true;
        return drop ? new TypeError("Failed to fetch") : { body: {} };
      }
    });
    await settle();
    toggle("detailed-logging");
    await settle();
    const unknown = line("logging-status");
    expect(unknown).toMatchObject({ state: "unknown", text: "Couldn't confirm Check again" });
    drop = false;
    unknown.action?.click();
    await settle();
    expect(line("logging-status")).toMatchObject({ state: "done", text: "Detailed logging on" });
    expect((document.getElementById("detailed-logging") as HTMLInputElement).checked).toBe(true);
  });

  it("says sharing is off when it is turned off", async () => {
    let sharing = true;
    open("sharing", {
      "GET /api/network": () => ({ body: { ...network, sharing, firewall: "allowed" } }),
      "PUT /api/network": (body) => {
        sharing = (body as { sharing: boolean }).sharing;
        return { body: {} };
      }
    });
    await settle();
    toggle("sharing-enabled");
    expect(line("sharing-status")).toMatchObject({ state: "working", text: "Turning sharing off" });
    await settle();
    expect(line("sharing-status")).toMatchObject({ state: "done", text: "Sharing off" });
  });
});

describe("backups page confirms the schedule at the schedule row", () => {
  function pick(value: string) {
    const select = document.getElementById("schedule") as HTMLSelectElement;
    select.value = value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  }

  it("says when backups now run, without locking the rest of the page", async () => {
    let hour: number | null = 3;
    open("backups", {
      "GET /api/backups": () => ({ body: backups(hour) }),
      "PUT /api/backups/settings": (body) => {
        hour = (body as { hour: number | null }).hour;
        return { body: backups(hour) };
      }
    });
    await settle();
    pick("23");
    expect(line("schedule-status")).toMatchObject({ state: "working", text: "Saving" });
    expect((document.getElementById("back-up") as HTMLButtonElement).disabled).toBe(false);
    await settle();
    expect(line("schedule-status")).toMatchObject({
      state: "done",
      text: "Backups run daily at 23:00"
    });
    pick("off");
    await settle();
    expect(line("schedule-status")).toMatchObject({ state: "done", text: "Daily backups off" });
  });

  it("puts a refused schedule back and says why at the row", async () => {
    open("backups", {
      "GET /api/backups": () => ({ body: backups(3) }),
      "PUT /api/backups/settings": () => ({
        status: 409,
        body: { message: "A restore is running.", code: "app_backup_busy" }
      })
    });
    await settle();
    pick("23");
    await settle();
    expect(line("schedule-status")).toMatchObject({
      state: "failed",
      role: "alert",
      text: "A restore is running. Try again"
    });
    expect((document.getElementById("schedule") as HTMLSelectElement).value).toBe("3");
    expect(document.getElementById("status")?.textContent).toBe("");
  });

  it("says once, at Back up now, why a backup was refused", async () => {
    let problem: string | null = null;
    open("backups", {
      "GET /api/backups": () => ({
        body: { ...backups(3), settings: { folder: "/backups", hour: 3, problem } }
      }),
      "POST /api/backups": () => {
        problem = "app_keystore_locked";
        return {
          status: 422,
          body: { message: "Your key store is locked.", code: "app_keystore_locked" }
        };
      }
    });
    await settle();
    (document.getElementById("back-up") as HTMLButtonElement).click();
    expect((document.getElementById("back-up") as HTMLButtonElement).disabled).toBe(true);
    await settle();
    expect(line("backup-status")).toMatchObject({
      state: "failed",
      role: "alert",
      text: "Your key store is locked."
    });
    expect(document.querySelectorAll('[data-code="app_keystore_locked"]')).toHaveLength(1);
    expect((document.getElementById("back-up") as HTMLButtonElement).disabled).toBe(false);
  });

  it("keeps a running backup locked when a schedule change is refused", async () => {
    let finish: (value: Reply) => void = () => {};
    open("backups", {
      "GET /api/backups": () => ({ body: backups(3) }),
      "POST /api/backups": () => new Promise((resolve) => (finish = resolve)),
      "PUT /api/backups/settings": () => ({
        status: 409,
        body: { message: "A restore is running.", code: "app_backup_busy" }
      })
    });
    await settle();
    const backUp = document.getElementById("back-up") as HTMLButtonElement;
    pick("23");
    backUp.click();
    await settle();
    expect(line("schedule-status")).toMatchObject({ state: "failed" });
    expect(backUp.disabled).toBe(true);
    finish({ body: backups(3) });
    await settle();
    expect(line("backup-status")).toMatchObject({ state: "done" });
    expect(backUp.disabled).toBe(false);
  });
});

describe("backups page checks a new folder, then shows the move", () => {
  const listing = (move: unknown) => ({ ...backups(3), move });
  const choose = async (folder: string) => {
    (document.getElementById("change-folder") as HTMLButtonElement).click();
    (document.getElementById("folder-input") as HTMLInputElement).value = folder;
    (document.getElementById("folder-form") as HTMLFormElement).requestSubmit();
    await settle();
  };
  const confirm = async () => {
    (document.getElementById("move-form") as HTMLFormElement).requestSubmit();
    await settle();
  };

  it("says why a folder was refused and moves nothing", async () => {
    const { calls } = open("backups", {
      "GET /api/backups": () => ({ body: listing(null) }),
      "POST /api/backups/folder/check": () => ({
        status: 422,
        body: { message: "Folder not found.", code: "app_backup_folder_missing" }
      })
    });
    await settle();
    await choose("/nowhere");
    expect(line("folder-check")).toMatchObject({ state: "failed", text: "Folder not found." });
    expect(document.getElementById("folder-input")?.getAttribute("aria-invalid")).toBe("true");
    expect((document.getElementById("folder-dialog") as HTMLDialogElement).open).toBe(true);
    expect((document.getElementById("move-dialog") as HTMLDialogElement).open).toBeFalsy();
    expect(calls.some((call) => call.key === "POST /api/backups/folder")).toBe(false);
  });

  it("shows the move's progress, then where backups now go", async () => {
    let move: unknown = null;
    open("backups", {
      "GET /api/backups": () => ({ body: listing(move) }),
      "POST /api/backups/folder/check": () => ({
        body: { destination: "/new/Moss backups", count: 4, bytes: 2048, free: 1e9, fresh: false }
      }),
      "POST /api/backups/folder": (body) => {
        expect(body).toEqual({ folder: "/new" });
        move = { state: "moving", done: 1, total: 4, requested: "/new" };
        return { status: 202, body: { count: 4, bytes: 2048, fresh: false } };
      }
    });
    await settle();
    await choose("/new");
    expect(document.getElementById("move-title")?.textContent).toBe("Move 4 backups?");
    expect(document.getElementById("move-confirm")?.textContent).toBe("Move backups");
    await confirm();
    expect(document.getElementById("folder-move")?.hidden).toBe(false);
    expect(document.getElementById("folder-moving")?.textContent).toBe("Moving backups. 1 of 4");
    expect(document.getElementById("folder-bar")?.getAttribute("aria-valuenow")).toBe("25");
    expect((document.getElementById("change-folder") as HTMLButtonElement).disabled).toBe(true);
    move = {
      state: "done",
      moved: 4,
      folder: "/new/Moss backups",
      at: Date.now(),
      requested: "/new"
    };
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    expect(document.getElementById("folder-move")?.hidden).toBe(true);
    expect(line("folder-status")).toMatchObject({ state: "done" });
    expect(line("folder-status").text).toContain("Backups now go to /new/Moss backups. 4 moved.");
    expect((document.getElementById("change-folder") as HTMLButtonElement).disabled).toBe(false);
  });

  it("never reports a move with a copy that did not match as done", async () => {
    let move: unknown = null;
    open("backups", {
      "GET /api/backups": () => ({ body: listing(move) }),
      "POST /api/backups/folder/check": () => ({
        body: { destination: "/new/Moss backups", count: 2, bytes: 10, free: 1e9, fresh: false }
      }),
      "POST /api/backups/folder": () => {
        move = { state: "moving", done: 0, total: 2, requested: "/new" };
        return { status: 202, body: { count: 2, bytes: 10, fresh: false } };
      }
    });
    await settle();
    await choose("/new");
    await confirm();
    move = {
      state: "failed",
      code: "app_backup_copy_mismatch",
      message: "A copied backup did not match the original.",
      at: Date.now(),
      requested: "/new"
    };
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    expect(line("folder-status")).toMatchObject({
      state: "failed",
      role: "alert",
      text: "A copied backup did not match the original. Still using the old folder. Try again"
    });
    expect(document.querySelector('#folder-status[data-state="done"]')).toBeNull();
  });

  it("says it cannot confirm a move the server no longer knows about", async () => {
    let move: unknown = null;
    open("backups", {
      "GET /api/backups": () => ({ body: listing(move) }),
      "POST /api/backups/folder/check": () => ({
        body: { destination: "/new/Moss backups", count: 2, bytes: 10, free: 1e9, fresh: false }
      }),
      "POST /api/backups/folder": () => {
        move = { state: "moving", done: 0, total: 2, requested: "/new" };
        return { status: 202, body: { count: 2, bytes: 10, fresh: false } };
      }
    });
    await settle();
    await choose("/new");
    await confirm();
    move = null;
    await vi.advanceTimersByTimeAsync(1000);
    await settle();
    expect(document.getElementById("folder-move")?.hidden).toBe(true);
    expect(line("folder-status").state).toBe("unknown");
    expect((document.getElementById("change-folder") as HTMLButtonElement).disabled).toBe(false);
  });

  it("does not report an earlier move's outcome as this one's", async () => {
    const stale = {
      state: "done",
      moved: 3,
      folder: "/old/Moss backups",
      at: 1,
      requested: "/old"
    };
    open("backups", { "GET /api/backups": () => ({ body: listing(stale) }) });
    await settle();
    expect(line("folder-status").state).not.toBe("done");
  });
});
