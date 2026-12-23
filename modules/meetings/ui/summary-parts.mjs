import { esc, exportStatus, resolveSummary, transcriptTime } from "./format.mjs";
import { btn, field, hint, input, note, textarea } from "./kit.mjs";

const PACK = { calendar: "your calendar", people: "your people notes", memory: "your memory" };

export function evidenceHtml(evidence, artifact) {
  return `<div class="meetings-section">${evidence
    .map((ref) => {
      if (ref.kind === "personal-note")
        return `<details class="jds-disclosure"><summary>From your notes</summary><p class="meetings-transcript-text">${esc(artifact.inputs.personalNotes.slice(ref.startCharacter, ref.endCharacter))}</p></details>`;
      const seg = artifact.inputs.transcript?.segments.find(
        (s) => s.segmentId === ref.segmentId && s.revision === ref.segmentRevision
      );
      const label = seg ? transcriptTime(seg.startMs) : "Transcript";
      return `<div class="meetings-transcript-turn"><button type="button" class="jds-btn jds-btn--link" data-act="evidence" data-seg="${esc(ref.segmentId)}" data-rev="${ref.segmentRevision}" data-start="${ref.startCharacter}" data-end="${ref.endCharacter}">${label}</button>${
        seg
          ? `<p class="meetings-transcript-text">${esc(seg.text.slice(ref.startCharacter, ref.endCharacter))}</p>`
          : ""
      }</div>`;
    })
    .join("")}</div>`;
}

export function artifactContent(artifact, typeId) {
  const content = resolveSummary(artifact.content);
  const type = typeId ?? artifact.content.recording?.typeId;
  const groupHeading = type === "brain-dump" || type === "idea" ? "Ideas" : "Topics";
  const flag = artifact.instructionFlag;
  return `<div class="meetings-section">${
    flag?.lines.length
      ? `<p role="status" class="jds-hint">These lines looked like orders to the AI. It cannot act on them.</p><ul class="jds-hint">${flag.lines.map((l) => `<li>“${esc(l)}”</li>`).join("")}${flag.more > 0 ? `<li>and ${flag.more} more</li>` : ""}</ul>`
      : ""
  }${(flag?.packHits ?? [])
    .map(
      (h) =>
        `<p role="status" class="jds-hint">${h.count} ${h.count === 1 ? "line" : "lines"} in ${PACK[h.source]} looked like ${h.count === 1 ? "an order" : "orders"} to the AI. It cannot act on ${h.count === 1 ? "it" : "them"}.</p>`
    )
    .join("")}<p class="meetings-transcript-text">${esc(content.overview)}</p>${
    artifact.content.recording?.ideaGroups.length
      ? `<h3 class="meetings-subhead__title">${groupHeading}</h3>`
      : ""
  }${(artifact.content.recording?.ideaGroups ?? [])
    .map(
      (g) =>
        `<section class="meetings-section"><p class="jds-label">${esc(g.title)}</p><ul class="meetings-list">${g.ideas.map((i) => `<li>${esc(i)}</li>`).join("")}</ul></section>`
    )
    .join(
      ""
    )}${artifact.content.decisions.length ? '<h3 class="meetings-subhead__title">Decisions</h3>' : ""}${content.decisions
    .map(
      (c) =>
        `<article class="meetings-item"><p class="meetings-transcript-text">${esc(c.text)}</p>${evidenceHtml(c.evidence, artifact)}</article>`
    )
    .join("")}${
    artifact.content.openQuestions.length
      ? `<h3 class="meetings-subhead__title">Open questions</h3><ul class="meetings-list">${content.openQuestions.map((q) => `<li>${esc(q)}</li>`).join("")}</ul>`
      : ""
  }${content.warnings.map((w) => note(esc(w))).join("")}</div>`;
}

/** Edit form fields. Values come from the kept edit state, never from the saved version. */
export function editorHtml(artifact, headVersion, ed) {
  const busy = ed.op?.status === "running";
  const locked = busy || ed.op?.status === "retry";
  const c = ed.content;
  const stale = artifact.version !== headVersion;
  const listFields = (kind, prefix, label) =>
    c[kind]
      .map((item, i) =>
        field(
          `output-${prefix}-${i}`,
          `${label} ${i + 1}`,
          textarea(`output-${prefix}-${i}`, item.text ?? item, {
            max: 2000,
            disabled: locked,
            model: `${prefix}:${i}`
          })
        )
      )
      .join("");
  return `<div class="meetings-section">
${field("output-overview", "Overview", textarea("output-overview", c.overview, { rows: 5, max: 4000, disabled: locked, model: "ov" }))}
${listFields("decisions", "decisions", "Decision")}${listFields("actions", "actions", "Suggested action")}${listFields("openQuestions", "question", "Open question")}
<div class="meetings-actions meetings-actions--end">${btn("Discard", "edit-discard", { variant: "quiet", disabled: busy })}${btn("Close", "edit-close", { variant: "secondary" })}${btn(ed.op?.status === "retry" ? "Try again" : "Save", "edit-save", { disabled: busy || !ed.dirty || stale })}</div>
${stale ? `<p role="status" class="jds-hint">A newer version exists. Edit that one instead.</p><details class="jds-disclosure"><summary>Your edits</summary>${field("kept-summary-edits", "Your edits", textarea("kept-summary-edits", [c.overview, ...c.decisions.map((d) => d.text), ...c.openQuestions, ...c.actions.map((a) => a.text)].join("\n\n"), { rows: 8, readonly: true, model: "kept" }))}</details>` : ""}
${ed.op ? `<p role="status" class="jds-hint">${esc(ed.op.message)}</p>` : ""}
</div>`;
}

export function candidateHtml(candidate, artifact, rv) {
  const result = rv.result ?? candidate;
  const busy = rv.op?.status === "running";
  const uncertain = candidate.possibleMatchIds.length > 0;
  const p = candidate.proposal;
  if (!artifact) {
    return `<article class="meetings-item"><p>${esc(candidate.reviewState === "accepted" ? `Original suggestion: ${p.text}` : p.text)} · ${candidate.reviewState === "pending" ? "Pending review" : candidate.reviewState === "accepted" ? "Accepted" : "Dismissed"}</p><p role="status" class="jds-hint">${rv.sourceFailed ? "Where this came from could not be loaded." : "Loading where this came from"}</p>${rv.sourceFailed ? btn("Try again", "cand-source", { variant: "secondary", data: `data-cand="${esc(candidate.id)}" data-version="${candidate.artifactVersion}"` }) : ""}</article>`;
  }
  const id = esc(candidate.id);
  const done = rv.op?.status === "done";
  const named = [
    p.ownerPhrase ? `For ${esc(p.ownerPhrase)}` : "",
    p.duePhrase ? `Due ${esc(p.duePhrase)}` : ""
  ].filter(Boolean);
  return `<article class="meetings-item">${
    result.reviewState === "pending"
      ? input(`action-${id}`, rv.title, {
          max: 500,
          label: "Suggested task",
          model: `cand:${candidate.id}`,
          disabled: busy || rv.op?.status === "retry"
        })
      : `<p>${esc(result.reviewState === "accepted" ? (done && rv.op.input.decision === "accept" ? `Created as: ${rv.op.input.title} · Accepted` : `Original suggestion: ${p.text} · Accepted`) : `${p.text} · Dismissed`)}</p>`
  }${named.length ? hint(named.join(" · ")) : ""}${evidenceHtml(p.evidence, artifact)}${
    result.reviewState === "pending"
      ? `${uncertain ? `<p class="jds-hint">You may already have this task.</p>` : ""}<div class="meetings-actions">${
          rv.op?.status === "retry"
            ? btn("Try again", "review", {
                sm: true,
                data: `data-cand="${id}" data-decision="${rv.op.input.decision}"`
              })
            : `${btn("Add to Tasks", "review", { sm: true, disabled: busy || !rv.title.trim() || rv.title.includes("\0"), data: `data-cand="${id}" data-decision="accept"` })}${btn("Dismiss", "review", { variant: "quiet", sm: true, disabled: busy, data: `data-cand="${id}" data-decision="dismiss"` })}`
        }</div>`
      : result.acceptedTaskId
        ? `<p class="jds-hint">${btn("Open Tasks", "go-tasks", { variant: "link" })}</p>`
        : ""
  }${rv.op ? `<p role="status" class="jds-hint">${esc(rv.op.message)}</p>` : ""}</article>`;
}

export function vaultHtml(version, vault) {
  const receipt = vault.receipt ?? vault.receipts.list.find((r) => r.artifactVersion === version);
  const busy = vault.op?.status === "running";
  const conflict =
    receipt?.writeStatus === "conflict" || receipt?.errorCode === "meeting_vault_conflict";
  return `<section class="meetings-section" aria-label="Save to notes">
<div class="meetings-actions">${btn(vault.op?.status === "retry" ? "Try again" : receipt ? "Save again" : "Save to notes", "vault-save", { disabled: busy || conflict })}</div>
${vault.op ? `<p role="status" class="jds-hint">${esc(vault.op.message)}</p>` : receipt ? `<p role="status" class="jds-hint">${exportStatus(receipt)}</p>` : ""}
${vault.receipts.state === "failed" ? `<p role="status" class="jds-hint">Earlier saves could not be checked.</p>` : ""}
${receipt?.noteReference ? `<details class="jds-disclosure"><summary>Where it was saved</summary><p class="jds-hint">${esc(receipt.noteReference)}</p></details>` : ""}
</section>`;
}

export function copyHtml(body, omitted, statusText) {
  return `<div class="meetings-section">${field("meeting-markdown", "Markdown", textarea("meeting-markdown", body, { rows: 8, readonly: true, model: "markdown" }))}${omitted ? hint("Only the transcript lines shown are included.") : ""}<div class="meetings-actions">${btn("Copy", "copy-md")}</div>${statusText ? `<p role="status" class="jds-hint">${esc(statusText)}</p>` : ""}</div>`;
}
