import assert from "node:assert/strict";
import test from "node:test";
import {
  esc,
  factRows,
  reviewRows,
  historyRows,
  detail,
  addForm,
  filters,
  empty,
  broken,
  pager,
  shortDate
} from "./view.mjs";
import { canSave, change, deviceState, screen } from "./search-model.mjs";
import { memoryApi } from "./api.mjs";
import { describe } from "./reembed.mjs";

const fact = {
  id: "f1",
  objectText: "<b>likes tea</b>",
  status: "active",
  pinned: true,
  confidenceTier: "confirmed",
  recordKind: "preference",
  createdAt: "2026-11-01T10:00:00.000Z",
  sources: [{ sourceKind: "chat" }]
};

test("memory text is escaped in every row and in the detail pane", () => {
  assert.equal(esc(`<a href="x">&'`), "&lt;a href=&quot;x&quot;&gt;&amp;&#39;");
  const rows = factRows([fact]);
  assert.ok(!rows.includes("<b>"));
  for (const mode of ["view", "correct", "replace", "stale", "forget"]) {
    assert.ok(!detail(fact, mode).includes("<b>likes"), mode);
  }
  assert.ok(detail(fact, "view").includes("Confirmed"));
  const review = reviewRows([
    { id: "c1", title: "<i>x</i>", provenance: "inferred", recordKind: "goal" }
  ]);
  assert.ok(!review.includes("<i>"));
  assert.ok(review.includes('data-act="accept"') && review.includes('data-act="suppress"'));
  assert.ok(!historyRows([], [{ title: "<u>y</u>", status: "suppressed" }]).includes("<u>"));
});

test("a row marks only what is not plain, active and confirmed", () => {
  assert.ok(factRows([fact]).includes("Pinned"));
  const plain = factRows([{ ...fact, pinned: false }]);
  assert.ok(!plain.includes("jds-badge") && !plain.includes("Pinned"));
  assert.ok(factRows([{ ...fact, confidenceTier: "inferred" }]).includes("Unconfirmed"));
  assert.ok(factRows([{ ...fact, status: "stale" }]).includes("Stale"));
});

test("every dialog names itself, offers a way out and shows its error inside", () => {
  const shown = { error: "<b>no</b>" };
  for (const html of [
    detail(fact, "view", shown),
    detail(fact, "correct", shown),
    detail(fact, "replace", shown),
    detail(fact, "stale", shown),
    detail(fact, "forget", shown),
    addForm(shown)
  ]) {
    assert.match(html, /role="dialog" aria-modal="true" aria-labelledby="memory-dialog-title"/);
    assert.match(html, /data-act="(close|cancel|cancel-add)"/);
    assert.match(html, /role="alert">&lt;b&gt;no/);
  }
});

test("a calendar date does not shift with the time zone and old dates show their year", () => {
  const now = new Date("2026-12-23T12:00:00Z");
  assert.equal(shortDate("2026-02-15T00:00:00Z", { day: true, now }), "Feb 15");
  assert.equal(shortDate("2025-07-01T12:00:00Z", { now }), "Jul 1, 2025");
  assert.equal(shortDate("", { now }), "");
});

test("the pager shows only when there is another page", () => {
  assert.equal(pager(0, 5, false, 5), "");
  assert.ok(pager(0, 20, true, 42).includes("1 to 20 of 42"));
  assert.ok(pager(2, 2, false, null).includes("41 to 42"));
});

test("the search model page saves only a real change and needs the note text agreement", () => {
  const view = { provider: "device", device: { state: "ready" }, hasCredential: false };
  const form = { url: " https://x.test ", model: "m", key: "", confirm: false };
  assert.equal(canSave({ view, choice: "device", form }), false);
  assert.equal(canSave({ view, choice: "off", form }), true);
  assert.equal(canSave({ view, choice: "endpoint", form }), false);
  assert.equal(canSave({ view, choice: "endpoint", form: { ...form, confirm: true } }), true);
  assert.deepEqual(change({ choice: "device", form }), { onDevice: true });
  assert.deepEqual(change({ choice: "off", form }), { url: "", model: "" });
  assert.deepEqual(change({ choice: "endpoint", form: { ...form, confirm: true } }), {
    url: "https://x.test",
    model: "m",
    confirmOffDevice: true
  });
  const html = screen({ view, choice: "endpoint", form: { ...form, url: '"><i>' }, reembed: null });
  assert.ok(!html.includes("<i>") && html.includes("Send the text of every account"));
  assert.equal(deviceState({ state: "downloading", percent: 42 }).text, "Downloading, 42%");
  assert.equal(deviceState({ state: "failed", message: "x" }).button, "Try again");
  assert.equal(deviceState({ state: "notDownloaded" }).button, "Download");
});

test("empty and broken states render without coloured left borders or inline styles", () => {
  for (const html of [empty(), broken()]) {
    assert.ok(html.length > 0);
    assert.ok(!html.includes("style="));
  }
  assert.ok(!filters({ q: "", status: "", recordKind: "", sourceKind: "" }, {}).includes("style="));
});

test("the api maps a failure status to an error and passes bodies through", async () => {
  const calls = [];
  const api = memoryApi({
    request: async (method, path, body) => {
      calls.push([method, path, body]);
      if (path.startsWith("/dashboard")) return { status: 200, body: { items: [] } };
      return { status: 409, body: { error: "Ambiguous" } };
    }
  });
  assert.deepEqual(await api.facts({ q: "tea", status: "" }), { items: [] });
  assert.equal(calls[0][1], "/dashboard?q=tea");
  await assert.rejects(
    api.decide("c1", "accept"),
    (e) => e.status === 409 && e.detail === "Ambiguous"
  );
  assert.deepEqual(calls[1], ["POST", "/candidates/c1/accept", {}]);
});

test("the search data section shows only what is true and offers one action", () => {
  assert.equal(describe({ otherModel: 0, run: null }), null);
  assert.deepEqual(describe({ otherModel: 3, run: null }), {
    text: "3 passages use another model",
    button: "Update",
    act: "start"
  });
  assert.equal(describe({ otherModel: 1, run: null }).text, "1 passage uses another model");
  const going = describe({ otherModel: 3, run: { status: "running", staged: 2, total: 3 } });
  assert.equal(going.text, "Updating 2 of 3 passages");
  assert.equal(going.act, "cancel");
  assert.equal(describe({ otherModel: 3, run: { status: "failed" } }).act, "start");
  assert.equal(describe({ otherModel: 0, run: { status: "done" } }), null);
});
