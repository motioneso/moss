---
name: shared-checkout
description: Safety rules for the shared ~/Jarv1s working tree, which several agent sessions edit at once. Use BEFORE any git commit in the main checkout, and before any tree-wide git action — checkout, stash, reset, branch switch.
---

# Working in the shared checkout

`.claude/hooks/check-shared-git.mjs` blocks the commands that sweep up or destroy another session's
work, and says what to run instead. It covers Claude Code only. Other agents hold the same rules
themselves: no `git add -A`, no commit without paths, no checkout, switch, reset or stash here.

## Before any tree-wide action

Check `herdr pane list` and message the sessions working here with the `herdr-pane-message` skill.
Use a separate worktree for anything that needs a different branch state. Set
`MOSS_ALLOW_TREE_GIT=1` on the command only once no other session is working in the tree.

## Committing a file someone else is also editing

The hook cannot see this one. `git commit <path>` ignores the index and commits the **whole current
content** of the path, so it carries the other session's unfinished work under your message.

1. Run `git diff` on the file and read every added line. All of them must be yours.
2. Commit by explicit path.
3. Run `git show --name-only HEAD` and confirm the file list is exactly what you meant.
