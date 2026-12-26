/** Reproductions for the state machine audit, part C. A skipped test has an unfixed finding. */
import test from "node:test";
import assert from "node:assert/strict";
import { capturePanel } from "./capture.mjs";
import { recordScreen } from "./record.mjs";

const proof = { skip: process.env.STATE_MACHINES !== "1" && "run with STATE_MACHINES=1" };
const settle = () => new Promise((resolve) => setImmediate(resolve));

const recording = () => ({
  grantId: "grant-1",
  desired: "recording",
  generation: 1,
  observed: { generation: 1, phase: "recording" },
  lastSeenAt: new Date().toISOString(),
  serverTime: new Date().toISOString(),
  expiresAt: new Date(Date.now() + 7_200_000).toISOString(),
  recordedDurationMs: 1000,
  gaps: []
});

test("F-19-1 a start that worked is not called unconfirmed for ever", proof, async () => {
  let capture = null;
  const panel = capturePanel({
    api: {
      capture: async () => {
        if (!capture) throw new Error("connection lost");
        return { capture, processingReady: true };
      },
      preferences: async () => ({}),
      devices: async () => ({ devices: [], processingReady: true }),
      captureStart: async () => {
        throw new Error("connection lost");
      }
    },
    draw: () => {},
    meeting: { id: "m-1" },
    heading: "",
    onLive: () => {},
    navigate: () => {}
  });

  panel.acts["capture-start"]();
  await settle();
  assert.match(panel.render(), /Try again/);

  // The request had reached the server. The next check shows the recording running.
  capture = recording();
  panel.acts["capture-check"]();
  await settle();
  const html = panel.render();
  assert.match(html, /Recording<\/span>/);
  assert.doesNotMatch(html, /The command is unconfirmed/);
});

const meeting = (id, personalNotes = "", notesRevision = 1) => ({
  id,
  title: id,
  personalNotes,
  notesRevision,
  createdAt: "2026-11-18T10:00:00Z",
  updatedAt: "2026-11-18T10:00:00Z"
});

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** A record screen whose note saves stay open until the test settles them. */
async function notesScreen(run) {
  const saves = [];
  const stored = new Map();
  const known = {
    record: async (id) => ({ meeting: stored.get(id) ?? meeting(id) }),
    putNotes: (id, body) =>
      new Promise((resolve, reject) => {
        saves.push({
          id,
          text: body.personalNotes,
          revision: body.expectedRevision,
          ok: () => {
            stored.set(id, meeting(id, body.personalNotes, body.expectedRevision + 1));
            resolve({ meeting: stored.get(id) });
          },
          fail: (status) => reject(Object.assign(new Error("save failed"), { status }))
        });
      })
  };
  const never = () => new Promise(() => {});
  const api = new Proxy(known, { get: (target, name) => target[name] ?? never });
  const oldInterval = globalThis.setInterval;
  globalThis.setInterval = () => 0;
  const screen = recordScreen({
    api,
    draw: () => {},
    go: () => {},
    focus: () => {},
    navigate: () => {}
  });
  const sent = () => saves.map(({ id, text, revision }) => ({ id, text, revision }));
  try {
    screen.start("m-1", null);
    await settle();
    await run({ screen, saves, sent, stored });
  } finally {
    screen.leave();
    globalThis.setInterval = oldInterval;
  }
}

/** Types a first edit and waits for its save to be on the way. */
async function typeFirst({ screen, sent }) {
  screen.input("notes", "first");
  await wait(700);
  assert.deepEqual(sent(), [{ id: "m-1", text: "first", revision: 1 }]);
}

const later = { id: "m-1", text: "first and second", revision: 2 };

test("F-19-2 text typed while a save runs is kept when the person opens another meeting", () =>
  notesScreen(async (t) => {
    await typeFirst(t);
    // The save is still running when more text is typed and another meeting opens.
    t.screen.input("notes", "first and second");
    t.screen.start("m-2", null);
    t.saves[0].ok();
    await settle();
    assert.deepEqual(t.sent().slice(1), [later], "the later text was never sent");
  }));

test("F-19-2 a save that fails after the switch is retried on return without losing text", () =>
  notesScreen(async (t) => {
    await typeFirst(t);
    t.screen.input("notes", "first and second");
    t.screen.start("m-2", null);
    t.saves[0].fail(500);
    await settle();
    assert.equal(t.screen.ws.notes.text, "");

    t.screen.start("m-1", null);
    await settle();
    assert.equal(t.screen.ws.notes.text, "first and second");
    assert.match(t.screen.render(), /Couldn’t save\. Your edits are kept here\./);

    t.screen.acts["notes-retry"]();
    t.saves[1].ok();
    await wait(700);
    assert.deepEqual(t.sent().at(-1), later);
  }));

test("F-19-2 returning while the save still runs shows the newer text and saves it", () =>
  notesScreen(async (t) => {
    await typeFirst(t);
    t.screen.input("notes", "first and second");
    t.screen.start("m-2", null);
    t.screen.start("m-1", null);
    await settle();
    assert.equal(t.screen.ws.notes.text, "first and second");
    t.saves[0].ok();
    await wait(700);
    assert.deepEqual(t.sent().slice(1), [later]);
  }));

test("F-19-2 a conflict met after the switch is offered on return, and keeping my version saves", () =>
  notesScreen(async (t) => {
    await typeFirst(t);
    t.screen.start("m-2", null);
    t.stored.set("m-1", meeting("m-1", "from elsewhere", 5));
    t.saves[0].fail(409);
    await settle();

    t.screen.start("m-1", null);
    await settle();
    assert.match(t.screen.render(), /from elsewhere/);
    t.screen.acts["notes-keep"]();
    await wait(700);
    assert.deepEqual(t.sent().at(-1), { id: "m-1", text: "first", revision: 5 });
  }));
