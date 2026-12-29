/* global document */
import { nameRow } from "./name-row.mjs";
// List-scoped tag editing uses the same authenticated routes as task details.
export function tagManager({ api, run, changed, bindForm, focus }) {
  const $ = (id) => document.getElementById(id);
  let list = null;
  let tags = [];
  let deleting = null;
  const drafts = new Map();
  async function refresh() {
    tags = (await api("GET", `/tasks/lists/${list.id}/tags`)).tags;
    const present = new Set(tags.map((tag) => tag.id));
    for (const id of drafts.keys()) if (!present.has(id)) drafts.delete(id);
    $("tags-error").hidden = true;
    render();
  }
  function render() {
    $("tag-names").replaceChildren(
      ...tags.map((tag) =>
        nameRow({
          id: `rename-tag-${tag.id}`,
          label: `Rename #${tag.name}`,
          value: tag.name,
          draft: drafts.get(tag.id),
          drafted: (value) => (value === null ? drafts.delete(tag.id) : drafts.set(tag.id, value)),
          save: async (value) => {
            await api("PATCH", `/tasks/lists/${list.id}/tags/${tag.id}`, { name: value });
            drafts.delete(tag.id);
            await refresh();
            await changed();
            $("notice").textContent = "Tag renamed.";
            focus($(`rename-tag-${tag.id}`));
          },
          actions: [["Delete", `Delete #${tag.name}`, () => ask(tag)]],
          run,
          bindForm
        })
      )
    );
    $("tags-empty").hidden = tags.length !== 0;
  }
  function ask(tag) {
    deleting = tag;
    $("delete-tag-title").textContent = `Delete #${tag.name}?`;
    $("delete-tag-confirmation").hidden = false;
    focus($("keep-tag").querySelector("button"));
  }
  function answered(target) {
    deleting = null;
    $("delete-tag-confirmation").hidden = true;
    focus(target);
  }
  $("keep-tag").addEventListener("click", () => {
    const id = deleting?.id;
    answered(null);
    $(`rename-tag-${id}`)?.focus();
  });
  $("confirm-delete-tag").addEventListener("click", () =>
    run(async () => {
      const tag = deleting;
      answered($("manage-tag-name"));
      await api("DELETE", `/tasks/lists/${list.id}/tags/${tag.id}`);
      drafts.delete(tag.id);
      await refresh();
      await changed();
      $("notice").textContent = "Tag deleted.";
    })
  );
  bindForm($("manage-tag-form"), async () => {
    await api("POST", `/tasks/lists/${list.id}/tags`, { name: $("manage-tag-name").value });
    $("manage-tag-name").value = "";
    await refresh();
    await changed();
    $("notice").textContent = "Tag added.";
    focus($("manage-tag-name"));
  });
  return {
    async open(selected) {
      // Fetch first: failed loading must not replace the current screen or drafts.
      const result = await api("GET", `/tasks/lists/${selected.id}/tags`);
      list = selected;
      tags = result.tags;
      deleting = null;
      $("list-tags-heading").textContent = `Tags in ${list.name}`;
      $("tags-editor").hidden = false;
      $("lists-editor").hidden = true;
      $("tags-error").hidden = true;
      render();
      focus($("manage-tag-name"));
    },
    close() {
      $("tags-editor").hidden = true;
      deleting = null;
    },
    hasDraft: () =>
      !$("tags-editor").hidden && (drafts.size > 0 || $("manage-tag-name").value !== ""),
    discard() {
      drafts.clear();
      $("manage-tag-name").value = "";
    }
  };
}
