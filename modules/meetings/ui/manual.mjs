/* global document */
import { randomKey } from "./format.mjs";
import { alertHint, btn, field, input, pageHead, select, textarea } from "./kit.mjs";

/** Manual entry: paste a transcript and let Moss file and summarise it. */
export function manualScreen({ api, draw, go }) {
  const s = {
    title: "",
    typeId: "",
    transcript: "",
    types: { state: "loading", list: [] },
    phase: "idle",
    requestKey: null,
    error: ""
  };

  async function loadTypes() {
    s.types = { state: "loading", list: [] };
    try {
      const reply = await api.recordingTypes();
      s.types = { state: "ready", list: (reply.types ?? []).filter((t) => !t.retired) };
    } catch {
      s.types = { state: "failed", list: [] };
    }
    draw();
  }

  async function submit() {
    if (s.phase === "saving" || !s.transcript.trim()) return;
    s.requestKey ??= randomKey();
    const body = { requestKey: s.requestKey, transcript: s.transcript };
    if (s.title.trim()) body.title = s.title.trim();
    if (s.typeId) body.typeId = s.typeId;
    s.phase = "saving";
    s.error = "";
    draw();
    try {
      const reply = await api.manual(body);
      s.phase = "idle";
      s.requestKey = null;
      s.title = s.typeId = s.transcript = "";
      go({ view: "record", id: reply.meetingId });
    } catch (error) {
      if ([400, 409, 413].includes(error?.status)) {
        s.requestKey = null;
        s.phase = "idle";
        s.error = "Check the title, type and transcript, then try again.";
      } else {
        s.phase = "retry";
        s.error = "The recording may not have been added. Try again.";
      }
      draw();
    }
  }

  function render() {
    const saving = s.phase === "saving";
    const locked = saving || s.phase === "retry";
    return `${pageHead('<h1 class="meetings-head__title">Add recording</h1>', { back: "Meetings", disabled: locked })}
<form class="meetings-manual" data-form="manual">
${field("recording-title", "Title", input("recording-title", s.title, { max: 240, model: "title", placeholder: "Automatic", disabled: locked }))}
${field("recording-type", "Type", select("recording-type", [["", "Automatic"], ...s.types.list.map((t) => [t.id, t.name])], s.typeId, { model: "typeId", disabled: locked || s.types.state !== "ready" }))}
${s.types.state === "failed" ? `<p role="alert" class="jds-hint jds-hint--error meetings-manual__wide">Recording types could not be loaded. ${btn("Try again", "types-retry", { variant: "link" })}</p>` : ""}
<div class="meetings-manual__wide">${field("recording-transcript", "Transcript", textarea("recording-transcript", s.transcript, { rows: 16, max: 100000, placeholder: "Paste or type the transcript", model: "transcript", disabled: locked }))}</div>
<div class="meetings-manual__wide meetings-manual__foot">
${s.error ? alertHint(s.error) : ""}
${btn("Cancel", "back", { variant: "quiet", disabled: locked })}
${btn(saving ? "Adding…" : s.phase === "retry" ? "Try again" : "Add recording", "submit", { type: "submit", disabled: saving || !s.transcript.trim() })}
</div>
</form>`;
  }

  return {
    start() {
      if (s.types.state !== "ready") void loadTypes();
    },
    render,
    input(name, value) {
      s[name] = value;
      // The submit button depends on the transcript, and typing does not redraw.
      const submitButton = document.querySelector('[data-act="submit"]');
      if (submitButton && name === "transcript") {
        submitButton.disabled = s.phase === "saving" || !s.transcript.trim();
      }
    },
    submit,
    acts: { back: () => go({ view: "home" }), "types-retry": () => void loadTypes() }
  };
}
