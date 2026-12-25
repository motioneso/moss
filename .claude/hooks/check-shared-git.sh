#!/usr/bin/env bash
# PreToolUse(Bash) guard: stops git commands that sweep up or destroy another session's work.
#
# The stash is shared by every worktree, so a bare stash is blocked everywhere. The rest is
# blocked only in the main checkout, where several sessions edit one tree.
#
# Contract: stdin is the PreToolUse JSON payload. Exit 0 allows; exit 2 blocks and sends stderr
# to the model. Prefix MOSS_ALLOW_TREE_GIT=1 once you know no other session is
# working in the tree, for example to return the main checkout to main after a merge.
set -uo pipefail

command -v jq > /dev/null 2>&1 || exit 0
payload=$(cat)
cmd=$(jq -r 'select(.tool_name == "Bash") | .tool_input.command // empty' <<< "$payload" 2> /dev/null)
[ -n "$cmd" ] || exit 0
cwd=$(jq -r '.cwd // empty' <<< "$payload" 2> /dev/null)

block() {
  echo "BLOCKED: $1" >&2
  exit 2
}

shared=0
[ -d "${cwd:-.}/$(git -C "${cwd:-.}" rev-parse --show-cdup 2> /dev/null).git" ] && shared=1

# Quoted text goes first, so a commit message that mentions a command is not read as one.
bare=$(sed -E "s/'[^']*'//g; s/\"[^\"]*\"//g" <<< "$cmd" | tr '|&;()' '\n')
while IFS= read -r seg; do
  seg=$(sed -E 's/^[[:space:]]+//' <<< "$seg")
  [[ "$seg" == MOSS_ALLOW_TREE_GIT=1* ]] && continue
  seg=$(sed -E 's/^([A-Za-z_][A-Za-z0-9_]*=[^[:space:]]*[[:space:]]+)*//; s/^git([[:space:]]+-[Cc][[:space:]]+[^[:space:]]+)+/git/; s/[[:space:]](-F|--file)[=[:space:]]+[^[:space:]]+//' <<< "$seg")

  if grep -qE '^git stash([[:space:]]*$|[[:space:]]+(pop|clear)|[[:space:]]+push[[:space:]]*$)' <<< "$seg"; then
    block "every worktree shares one stash, so this can take another session's work. Commit to your branch instead."
  fi
  [ "$shared" = 1 ] || continue
  if grep -qE '^git add[[:space:]]+(.*[[:space:]])?(-A|--all|-u|\.)([[:space:]]|$)' <<< "$seg"; then
    block "this checkout is shared, and this stages other sessions' files. Name your paths."
  fi
  if grep -qE '^git commit([[:space:]]|$)' <<< "$seg" && ! grep -qE '^git commit.*[[:space:]](--[[:space:]]+)?[^-[:space:]][^[:space:]]*[/.][^[:space:]]*' <<< "$seg"; then
    block "this checkout is shared, and a commit without paths takes whatever is staged. Use: git commit <paths> -m \"...\""
  fi
  grep -qE '^git stash[[:space:]]+(list|show)([[:space:]]|$)' <<< "$seg" && continue
  if grep -qE '^git (reset[[:space:]].*--hard|checkout|switch|stash|clean)([[:space:]]|$)' <<< "$seg"; then
    block "this checkout is shared, and this changes the tree under other sessions. Use a separate worktree, or prefix MOSS_ALLOW_TREE_GIT=1 once no other session is working here."
  fi
done <<< "$bare"
exit 0
