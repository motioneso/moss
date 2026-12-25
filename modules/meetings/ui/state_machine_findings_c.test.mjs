/** Reproductions for the state machine audit, part C. Each test fails until its finding is fixed. */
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

test(
  "F-19-2 text typed while a save runs is kept when the person opens another meeting",
  proof,
  async () => {
    const saves = [];
    const waiting = [];
    const meeting = (id) => ({
      id,
      title: id,
      personalNotes: "",
      notesRevision: 1,
      updatedAt: "2026-11-18T10:00:00Z"
    });
    const never = () => new Promise(() => {});
    const known = {
      record: async (id) => ({ meeting: meeting(id) }),
      putNotes: (id, body) => {
        saves.push({ id, text: body.personalNotes });
        return new Promise((resolve) => waiting.push(resolve));
      }
    };
    const api = new Proxy(known, { get: (target, name) => target[name] ?? never });
    const oldInterval = globalThis.setInterval;
    globalThis.setInterval = () => 0;
    let screen;
    try {
      screen = recordScreen({
        api,
        draw: () => {},
        go: () => {},
        focus: () => {},
        navigate: () => {}
      });
      screen.start("m-1", null);
      await settle();

      screen.input("notes", "first");
      await new Promise((resolve) => setTimeout(resolve, 700));
      assert.deepEqual(saves, [{ id: "m-1", text: "first" }]);

      // The save is still running when more text is typed and another meeting opens.
      screen.input("notes", "first and second");
      screen.start("m-2", null);
      waiting[0]({ meeting: { ...meeting("m-1"), personalNotes: "first", notesRevision: 2 } });
      await new Promise((resolve) => setTimeout(resolve, 900));
      assert.equal(saves.at(-1).text, "first and second", "the later text was never sent");
    } finally {
      screen?.leave();
      globalThis.setInterval = oldInterval;
    }
  }
);
