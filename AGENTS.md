# AGENTS.md

For Codex and other non-Claude agents. The project's rules are in `CLAUDE.md`, so read that file first.
It applies to you except where it names a Claude Code tool.

- **Skills** are plain files. When `CLAUDE.md` names one, read `.claude/skills/<name>/SKILL.md`.
- **Messaging another agent:** read `docs/agents/herdr-pane-message.md`.
- **Gates:** start them with `scripts/run-gate.sh start --gate <name>`. It refuses in the first second
  when setup is missing, and prints what is known about that gate.
- **Rust fixtures, Windows and browser proof:** read the matching section of `docs/rust-gate-notes.md`.
- **Claude Code hooks do not run for you.** Hold these rules yourself: never pipe a gate into
  another command, never run a database test or migration outside `scripts/run-gate.sh`, and never use
  `git add -A` or a `git commit` without paths in the main checkout.
- **Never use a bare `git stash`,** in any checkout. All worktrees share one stash.

A new setup note goes in `scripts/gate-preflight.mjs` when it concerns a gate, or in
`docs/rust-gate-notes.md`. This file has a word limit that `pnpm check:agent-docs` enforces.
