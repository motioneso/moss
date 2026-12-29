# Memory package

## 0.1.4

- Confirming or correcting a memory that was already replaced is refused, so one memory no longer ends up with two current answers. It also stays replaced after its replacement is deleted.

## 0.1.3

- The screens follow the theme and the light or dark mode chosen in Settings.
- Memory uses the shared tabs, rows and dialogs. A memory opens in a dialog on every screen size, and adding, correcting, replacing, marking stale and forgetting are dialogs too.
- Search keeps your place while results load, and a search with no results offers to clear the filters.
- The Search model page offers the model that runs on this server and shows its download.

## 0.1.2

- Add the public `listRecentFiles` call. It returns the caller's files of one kind indexed since a moment, newest first, each with its first few chunks in line order, so the proactive scan can look for notes that mention the caller's priority anchors. It reads only the caller's own files.

## 0.1.0

- Memory is now a built-in package. It keeps the same tables and saved data as before.
- Admins can set the model that turns note text into searchable vectors from Settings, Memory search model. Note text is sent to the endpoint you choose, and the screen says so before saving. Running the model on this device is not available yet.
- Notes search and indexing use this one model setting. Until it is set, they say "No embedding model is set up".
- The Memory screen is now part of this package, under Settings, Memory & context. To review lists what Moss suggests, five at a time, and each suggestion can be accepted, dismissed or never suggested again. Saved memories has search, status, kind and source filters and paging, and each memory can be pinned, confirmed, corrected, replaced, marked stale or forgotten. You can also add a memory by hand. History shows replaced and expired memories and dismissed suggestions.
- The Memory search model setting moved to Settings, Memory & context, Search model.
