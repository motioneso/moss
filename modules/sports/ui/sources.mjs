/* global document */
import { h, button, clear } from "./dom.mjs";
import { badge, check, errorHint, hint, loading, settingSection } from "./settings-ui.mjs";
import { assignmentPicker, coverageList } from "./source-pick.mjs";
import { mountAddSource } from "./source-add.mjs";
import {
  HEALTH_BADGE,
  PHOTO_STATUS_TEXT,
  SPORT_OPTIONS,
  assignmentFailureCopy,
  assignmentTarget,
  confirmBody,
  showRebuild,
  targetDisplayLabel,
  targetKey
} from "./settings-logic.mjs";

/** The "News sources" section of the Sports settings screen. */
export function mountSources({ api, store }) {
  let sources = null;
  let loadFailed = false;
  let editingId = null;
  let selection = new Map();
  let assignPreview = null;
  let assignAck = false;
  let recipePreview = null;
  let recipeAck = false;
  let adding = false;
  let working = null;
  let failure = null;

  const addButton = button("Add source", {
    id: "sp-add-source",
    variant: "secondary",
    size: "sm",
    onClick: () => {
      adding = true;
      paint();
      addFlow.focus();
    }
  });
  const body = h("div", { class: "sp-panel" });
  const root = settingSection({ title: "News sources", id: "sp-src-title", end: addButton }, body);

  const label = (target) =>
    targetDisplayLabel(target, store.follows, store.competitionsByKey, store.teamsByCompetition);

  async function load() {
    try {
      sources = (await api.sources()).sources ?? [];
      loadFailed = false;
    } catch {
      loadFailed = true;
    }
    paint();
  }

  /** Runs one action, shows its busy label, and reports a failure in plain words. */
  async function run(key, errorText, action) {
    working = key;
    failure = null;
    paint();
    try {
      await action();
    } catch {
      failure = errorText;
    }
    working = null;
    paint();
  }

  const isWorking = (prefix, id) => working === `${prefix}:${id}`;
  const anyWorking = () => working !== null;

  function startEditing(source) {
    editingId = source.id;
    selection = new Map(
      source.assignments.flatMap((a) => {
        const target = assignmentTarget(a);
        return target ? [[targetKey(target), target]] : [];
      })
    );
    assignPreview = null;
    assignAck = false;
    failure = null;
    paint();
  }

  function startEditingEspn(source) {
    const targets = source.usesDefaultCoverage
      ? SPORT_OPTIONS.map(({ key }) => ({ kind: "sport", sportKey: key }))
      : source.assignments;
    editingId = source.id;
    selection = new Map(targets.map((t) => [targetKey(t), t]));
    failure = null;
    paint();
  }

  function stopEditing() {
    editingId = null;
    assignPreview = null;
    assignAck = false;
    paint();
  }

  function toggleTarget(target) {
    const key = targetKey(target);
    if (selection.has(key)) selection.delete(key);
    else selection.set(key, target);
    assignPreview = null;
    assignAck = false;
    paint();
  }

  const picker = (idPrefix) =>
    assignmentPicker({
      store,
      selected: new Set(selection.keys()),
      onToggle: toggleTarget,
      disabled: anyWorking(),
      idPrefix
    });

  const small = (text, attrs) => button(text, { variant: "quiet", size: "sm", ...attrs });

  /** One source: its name, badge, detail lines and actions, then an open panel when it has one. */
  function row(source, tag, details, actions, panel) {
    return [
      h(
        "li",
        {},
        h(
          "div",
          { class: "jds-rows__main" },
          h(
            "div",
            { class: "sp-inline" },
            h("span", { class: "jds-rows__title" }, source.label),
            tag
          ),
          details.map((detail) => h("div", { class: "jds-rows__detail" }, detail))
        ),
        h("div", { class: "jds-rows__actions" }, actions)
      ),
      panel ? h("li", { class: "sp-openrow__body" }, h("div", { class: "jds-inset" }, panel)) : null
    ];
  }

  function espnRow(espn) {
    const editing = editingId === espn.id;
    const busy = isWorking("espn", espn.id);
    let coverage = "Not used for headlines";
    if (espn.usesDefaultCoverage) coverage = "All sports";
    else if (espn.enabled) coverage = espn.assignments.map(label).join(", ");
    const save = () =>
      run(`espn:${espn.id}`, "Could not update ESPN coverage. Try again.", async () => {
        await api.saveEspnCoverage([...selection.values()]);
        editingId = null;
        await load();
      });
    return row(
      espn,
      badge("Built-in"),
      [coverage],
      [
        small("Edit coverage", {
          "aria-label": "Edit coverage for ESPN",
          "aria-expanded": String(editing),
          disabled: busy,
          onClick: () => (editing ? stopEditing() : startEditingEspn(espn))
        })
      ],
      editing
        ? h(
            "div",
            { class: "sp-panel" },
            picker("sp-edit-espn"),
            failure === "Could not update ESPN coverage. Try again." ? errorHint(failure) : null,
            h(
              "div",
              { class: "sp-panel__actions" },
              button(busy ? "Saving" : "Save", { disabled: busy, onClick: save }),
              button("Cancel", { variant: "quiet", disabled: busy, onClick: stopEditing })
            )
          )
        : null
    );
  }

  /** What a check found, the tick that accepts it, and the buttons that finish or drop it. */
  function candidateBlock({
    result,
    title,
    ack,
    setAck,
    confirmText,
    saving,
    onConfirm,
    onCancel
  }) {
    const targets = result.candidate.targets;
    return h(
      "div",
      { class: "sp-panel" },
      h("p", { class: "jds-label" }, title),
      targets.length > 0
        ? coverageList(
            title,
            targets.map((t) => t.label)
          )
        : hint("Nothing. This source won't be used."),
      check({
        id: `${title.replace(/\W+/g, "-").toLowerCase()}-ack`,
        label: result.authorizationAcknowledgement,
        checked: ack,
        disabled: saving,
        onChange: (value) => {
          setAck(value);
          paint();
        }
      }).el,
      h(
        "div",
        { class: "sp-panel__actions" },
        button(saving ? "Saving" : confirmText, { disabled: !ack || saving, onClick: onConfirm }),
        button("Cancel", { variant: "quiet", disabled: saving, onClick: onCancel })
      )
    );
  }

  const previewOk = (p, id) =>
    p?.sourceId === id &&
    p.result.status === "ok" &&
    p.result.candidate &&
    p.result.confirmationId &&
    p.result.authorizationAcknowledgement;

  function customRow(source) {
    const hb = HEALTH_BADGE[source.healthState];
    const editing = editingId === source.id;
    const removing = isWorking("remove", source.id);
    const retrying = isWorking("retry", source.id);
    const rebuilding = isWorking("rebuild", source.id);
    const stopping = isWorking("photos", source.id);
    const actions = [];
    if (source.healthState !== "healthy")
      actions.push(
        small(retrying ? "Checking" : "Try again", {
          "aria-label": `Try again: ${source.label}`,
          disabled: anyWorking(),
          onClick: () =>
            run(`retry:${source.id}`, "Could not retry that source. Try again.", async () => {
              await api.retrySource(source.id);
              await load();
            })
        })
      );
    if (showRebuild(source))
      actions.push(
        small(rebuilding ? "Checking" : "Rebuild", {
          "aria-label": `Rebuild ${source.label}`,
          disabled: anyWorking() || editing,
          onClick: () =>
            run(`rebuild:${source.id}`, "Could not rebuild that source. Try again.", async () => {
              recipePreview = { sourceId: source.id, result: await api.previewRecipe(source.id) };
              recipeAck = false;
            })
        })
      );
    actions.push(
      small("Edit coverage", {
        "aria-label": `Edit coverage for ${source.label}`,
        "aria-expanded": String(editing),
        disabled: anyWorking(),
        onClick: () => (editing ? stopEditing() : startEditing(source))
      }),
      small(removing ? "Removing" : "Remove", {
        "aria-label": `Remove ${source.label}`,
        disabled: anyWorking(),
        onClick: () =>
          run(`remove:${source.id}`, "Could not remove that source. Try again.", async () => {
            await api.removeSource(source.id);
            if (editingId === source.id) editingId = null;
            await load();
          })
      })
    );
    const targets = source.assignments.map((a) => {
      const target = assignmentTarget(a);
      return target ? label(target) : "Assigned team or league";
    });
    const details = [targets.length > 0 ? targets.join(", ") : "Not used yet"];
    const photoText = PHOTO_STATUS_TEXT[source.photoStatus];
    if (photoText || source.photosFoundByMoss)
      details.push([
        photoText ?? "",
        source.photosFoundByMoss
          ? [
              " ",
              button(stopping ? "Stopping" : "Stop using Moss's photos", {
                variant: "link",
                "aria-label": `Stop using Moss's photos for ${source.label}`,
                disabled: anyWorking(),
                onClick: () =>
                  run(
                    `photos:${source.id}`,
                    "Could not stop using those photos. Try again.",
                    async () => {
                      await api.stopPhotos(source.id);
                      await load();
                    }
                  )
              })
            ]
          : null
      ]);
    if (source.healthMessage) details.push(source.healthMessage);
    if (source.healthState === "auth_required")
      details.push("This publisher needs a sign-in, which Moss can't use yet.");
    return row(source, hb ? badge(hb.label, hb.tone) : null, details, actions, openPanel(source));
  }

  function openPanel(source) {
    const editing = editingId === source.id;
    if (recipePreview?.sourceId === source.id && !editing) {
      if (!previewOk(recipePreview, source.id))
        return errorHint("That source could not be rebuilt.");
      const result = recipePreview.result;
      return candidateBlock({
        result,
        title: "Rebuilt coverage",
        ack: recipeAck,
        setAck: (value) => (recipeAck = value),
        confirmText: "Rebuild",
        saving: isWorking("recipe", source.id),
        onCancel: () => {
          recipePreview = null;
          recipeAck = false;
          paint();
        },
        onConfirm: () =>
          run(`recipe:${source.id}`, "Could not rebuild that source. Try again.", async () => {
            await api.confirmRecipe(source.id, confirmBody(result));
            recipePreview = null;
            recipeAck = false;
            await load();
          })
      });
    }
    return editing ? editPanel(source) : null;
  }

  function editPanel(source) {
    const checking = isWorking("assign-preview", source.id);
    const reviewed = previewOk(assignPreview, source.id);
    const refused =
      assignPreview?.sourceId === source.id && assignPreview.result.status !== "ok"
        ? assignmentFailureCopy(assignPreview.result)
        : null;
    const problem =
      refused ?? (failure === "Could not update assignments. Try again." ? failure : null);
    return h(
      "div",
      { class: "sp-panel" },
      picker(`sp-edit-${source.id}`),
      problem ? errorHint(problem) : null,
      reviewed
        ? candidateBlock({
            result: assignPreview.result,
            title: "Coverage after saving",
            ack: assignAck,
            setAck: (value) => (assignAck = value),
            confirmText: "Save",
            saving: isWorking("assign", source.id),
            onCancel: stopEditing,
            onConfirm: () =>
              run(`assign:${source.id}`, "Could not update assignments. Try again.", async () => {
                await api.confirmAssignments(source.id, confirmBody(assignPreview.result));
                editingId = null;
                assignPreview = null;
                assignAck = false;
                await load();
              })
          })
        : h(
            "div",
            { class: "sp-panel__actions" },
            button(checking ? "Checking" : "Review changes", {
              disabled: anyWorking(),
              onClick: () =>
                run(
                  `assign-preview:${source.id}`,
                  "Could not update assignments. Try again.",
                  async () => {
                    assignPreview = {
                      sourceId: source.id,
                      result: await api.previewAssignments(source.id, [...selection.values()])
                    };
                    assignAck = false;
                  }
                )
            }),
            button("Cancel", { variant: "quiet", disabled: anyWorking(), onClick: stopEditing })
          )
    );
  }

  const addFlow = mountAddSource({
    api,
    store,
    onAdded: () => {
      adding = false;
      load();
    },
    onCancel: () => {
      adding = false;
      paint();
      addButton.focus();
    }
  });

  function paint() {
    const focusId = document.activeElement?.id;
    clear(body);
    addButton.hidden = adding;
    if (adding) body.append(addFlow.el);
    if (loadFailed)
      body.append(
        errorHint(
          "Your news sources could not be loaded. ",
          button("Try again", { variant: "link", onClick: load })
        )
      );
    else if (sources === null) body.append(loading("Loading sources"));
    if (failure && !failure.startsWith("Could not update")) body.append(errorHint(failure));
    if (sources?.length > 0) {
      const espn = sources.find((s) => s.kind === "builtin");
      const custom = sources.filter((s) => s.kind === "custom");
      body.append(
        h(
          "ul",
          { class: "jds-rows sp-sources" },
          espn ? espnRow(espn) : null,
          custom.map(customRow)
        )
      );
    }
    if (focusId) document.getElementById(focusId)?.focus();
  }

  paint();
  load();
  return { el: root, reload: load, repaint: paint };
}
