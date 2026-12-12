/* global document */
(() => {
  const KEY = "moss.settings.export-job-id";
  const $ = (id) => document.getElementById(id);
  const names = [
    "Profile & account",
    "Memory — facts, patterns & corrections",
    "Tasks & commitments",
    "Calendar cache",
    "Conversations",
    "Meetings — notes, transcripts & summaries",
    "Settings & persona"
  ];
  for (const name of names) {
    const li = document.createElement("li");
    li.className = "jds-badge jds-badge--outline";
    li.textContent = name;
    $("included").append(li);
  }
  let timer;
  const show = (which) => {
    for (const id of ["idle", "working", "ready", "failed"]) $(id).hidden = id !== which;
  };
  const note = (text) => {
    $("status").hidden = !text;
    $("status").textContent = text || "";
  };
  const forget = () => {
    try {
      localStorage.removeItem(KEY);
    } catch {
      // ignored on purpose
    }
    clearTimeout(timer);
    show("idle");
  };
  async function check(id) {
    let res;
    try {
      res = await fetch(`/api/me/export/status/${id}`, { credentials: "same-origin" });
    } catch {
      note("Couldn't check your export.");
      return;
    }
    if (res.status === 404) return forget();
    if (!res.ok) return note("Couldn't check your export.");
    note("");
    const job = await res.json();
    const late = job.expiresAt && Date.parse(job.expiresAt) <= Date.now();
    if (job.status === "expired" || (job.status === "ready" && late)) {
      forget();
      return note("Your export expired. Prepare a new archive.");
    }
    if (job.status === "ready") {
      $("download").href = `/api/me/export/download/${id}`;
      return show("ready");
    }
    if (job.status === "failed") return show("failed");
    $("working-title").textContent =
      job.status === "pending" ? "Queued…" : "Building your archive…";
    show("working");
    timer = setTimeout(() => check(id), 3000);
  }
  async function start() {
    note("");
    const res = await fetch("/api/me/export", { method: "POST", credentials: "same-origin" });
    if (!res.ok) return note("Couldn't start export");
    const { jobId } = await res.json();
    try {
      localStorage.setItem(KEY, jobId);
    } catch {
      // ignored on purpose
    }
    check(jobId);
  }
  $("prepare").addEventListener("click", start);
  $("retry").addEventListener("click", () => {
    forget();
    start();
  });
  $("again").addEventListener("click", forget);
  let stored = null;
  try {
    stored = localStorage.getItem(KEY);
  } catch {
    // ignored on purpose
  }
  show("idle");
  if (stored) check(stored);
})();
