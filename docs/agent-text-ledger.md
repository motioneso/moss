# Agent text ledger

This page lists each rule agents were told, what now holds it, and where the words went. The aim is
that a program holds every rule a program can hold, and that text is kept for judgement.

## How text is loaded

| Text                            | Loaded                        | Words before | Words now |
| ------------------------------- | ----------------------------- | -----------: | --------: |
| `CLAUDE.md`                     | every Claude session          |        1,359 |       649 |
| `AGENTS.md`                     | every Codex and other session |        1,446 |       161 |
| `.claude/skills/*/SKILL.md`     | when used                     |      ~24,000 |   ~24,000 |
| `docs/DEVELOPMENT_STANDARDS.md` | when read                     |        3,078 |    ~2,970 |
| Plans, specs and handoffs       | when read, kept as records    | not measured | unchanged |

## Rules a program now holds

| Rule                                         | Held by                                                                         | Text left                              |
| -------------------------------------------- | ------------------------------------------------------------------------------- | -------------------------------------- |
| User files go through `VaultContext`         | `scripts/check-invariants.ts` (new)                                             | one line                               |
| Jobs are sent through the payload check      | `scripts/check-invariants.ts` (new), `assertMetadataOnlyPayload`                | two lines                              |
| `AccessContext` is closed                    | compile-time lock in `packages/db/src/data-context.ts` (new)                    | one line                               |
| Postgres images carry pgvector               | `scripts/check-invariants.ts` (new)                                             | none                                   |
| Never edit an applied migration              | `scripts/check-staged.mjs` at commit (new), `check:migration-numbers`           | one line                               |
| No private paths or addresses in public text | `scripts/check-staged.mjs` at commit (new)                                      | none                                   |
| Don't sweep up another session's work        | `.claude/hooks/check-shared-git.sh` (new, Claude Code only)                     | skill cut, `AGENTS.md` line            |
| Gate setup and known traps, about 60 notes   | `scripts/gate-preflight.mjs` when the gate starts (new)                         | `docs/rust-gate-notes.md` for the rest |
| Agent text names real scripts, files, skills | `scripts/check-agent-docs.ts` (new)                                             | none                                   |
| Always-loaded files stay short               | word budgets in `scripts/check-agent-docs.ts` (new)                             | one line in `AGENTS.md`                |
| No bare or piped database gate               | `.claude/hooks/check-gate-pipe.sh` and the integration setup                    | skill, `AGENTS.md` line                |
| No imports into another package's internals  | `eslint.config.mjs`                                                             | one line                               |
| Rust route list, CI concurrency group        | `tests/unit/app-map-integrity.test.ts`, `tests/unit/ci-phase-deadlines.test.ts` | none                                   |
| Files are formatted                          | `.githooks/pre-commit`                                                          | none                                   |

## Rules that still rest on text

| Rule                                        | Why no check holds it                                                                         |
| ------------------------------------------- | --------------------------------------------------------------------------------------------- |
| No admin bypass, private by default         | `scripts/audit-release-hardening.ts` covers database policy; a screen or route can still leak |
| Secrets never escape                        | No program can follow a value to every reader                                                 |
| Provider-agnostic AI                        | Provider packages name models rightly, so a name scan needs a reviewed baseline first         |
| Never query another module's tables         | 885 table references exist today; a check needs a generated baseline first                    |
| A new setting goes in every deployment file | Code does not mark which settings are required                                                |
| App map stays truthful                      | Tests compare labels and routes; whether the prose is true is a judgement                     |
| Release note filled in                      | `scripts/append-release-note.mjs` skips a malformed note silently; a CI step could refuse it  |
| Spec first, mockups first, live proof       | People agree these                                                                            |

## Text that was wrong

- Four files named a Hindsight tool that does not exist. They now name `hindsight_search_pages`.
- The standards told agents to use CodeGraph, which is not installed on this machine. That section is gone.
- The app-map rule sat in three files. `AGENTS.md` now points to `CLAUDE.md` instead of repeating it.

## Which text changes what an agent does

The trial harness is in `tools/agent-text-eval`. Results are added here after the trials run.
