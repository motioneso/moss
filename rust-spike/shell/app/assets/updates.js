/* global document, location */
"use strict";
const byId = (id) => document.getElementById(id);

function summary(row) {
  const parts = [row.version || "—"];
  if (row.failed) parts.push("Could not check");
  else if (row.latest && row.latest !== row.version) parts.push(`${row.latest} is ready`);
  else if (row.checkedAt) parts.push("Up to date");
  if (row.checkedAt) {
    const time = new Date(row.checkedAt * 1000).toLocaleTimeString([], {
      hour: "2-digit",
      minute: "2-digit"
    });
    parts.push(`Checked ${time}`);
  }
  return parts.join(" · ");
}

async function load() {
  const response = await fetch("/api/updates", { credentials: "same-origin" });
  if (response.status === 401) {
    location.assign("/sign-in");
    return;
  }
  const row = await response.json();
  if (!row.version) {
    byId("status").textContent = "The version is not available.";
    return;
  }
  byId("status").hidden = true;
  byId("version").textContent = summary(row);
  byId("version-row").hidden = false;
}

load().catch(() => {
  byId("status").setAttribute("role", "alert");
  byId("status").textContent = "The version is not available.";
});
