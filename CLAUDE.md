# CLAUDE.md

Decisions the code can't show you. Read commands, layout and conventions from the repo.

## Orientation

GitHub is the source of truth for status. **The live board is project 2, "Issue and Roadmap Work".**
Projects 1 and 3 are archived, so a query against them finds nothing current.

Run the full gate, `pnpm verify:foundation`, and anything else that touches a database only through the
`verify-gate` skill. A green local gate still excludes CI's browser tests.

## Hard invariants

Each has a real failure behind it. Violating one is a blocker.

- **No admin bypass of private data.** Admin power is configuration power. RLS applies to every actor.
- **Private by default.** Cross-user access needs an explicit grant.
- **Secrets never escape** to frontend responses, logs, job payloads, exports or AI prompts. Connector
  and AI secrets are AES-256-GCM at rest.
- **Job payloads carry ids and small command parameters**, never private content. Don't widen the
  allowed keys to fit content; read it again inside the worker.
- **`AccessContext` is closed.** `workspaceId` was removed on purpose.
- **Provider-agnostic AI.** Features request capabilities and the router picks the user's model. Never
  hardcode a provider or model name.
- **Module isolation.** Modules collaborate through declared public APIs and events. Never query another
  module's tables.
- **Module SQL lives in the owning module's `sql/`**, never in `infra/postgres/migrations/`.
- **A PR must never break prod.** A newly required setting is added to every dev and prod deployment
  config in the same PR. Do it without asking (Ben, 2026-08-16).

Checks enforce `AccessContext`, how jobs are queued, cross-package imports, user files going through
`VaultContext`, and applied migrations staying unedited. Their messages say how to fix a failure.
Nothing checks the other rules above, so they rest on you.

## Process gates

- **Spec before build.** A new feature or module needs an approved spec in `docs/superpowers/specs/` and
  a GitHub `task` issue. A new module also needs mockups of every screen agreed with Ben first.
- **Keep Moss's app map truthful** in the same PR: `packages/shared/src/app-map-core.ts` for core
  screens and settings, the owning manifest for modules. This covers errors and remediations too.
- **Never claim a security property you have not followed through** to the last consumer, vendor code
  included. Watch its test fail with the protection removed.
- **Live-path gate.** A user-facing change needs proof through the real UI on a live dev instance,
  recorded on the PR, with no faked data. Without it the status is _code-complete, unverified_: don't
  merge.
- **Plans and specs are committed** in the PR that creates them, before any lane starts.
- **This repository is public.** Never write credentials, private hostnames, LAN addresses, home folder
  paths or personal data in a document. Use a placeholder.
- **Fill in the PR template's "Release note" section**, in words a non-technical user understands. Use
  `Category: N/A` when no user would notice.

The full rules and their reasons are in `docs/DEVELOPMENT_STANDARDS.md`. Read it before broad feature
work or reviews.

## Working in a shared checkout

Several sessions share `~/Jarv1s`. Before any commit or tree-wide git action there, use the
`shared-checkout` skill. When you finish, leave your worktree clean: commit what matters, delete your
scratch files, stop your servers. One stray file stops the hourly sweeper from removing it.

## Scope guardrails

- Each of these needs its own milestone and spec: real OAuth callbacks, connector sync, full email or
  calendar clients, a module marketplace, a workflow engine.
- Before any UI, CSS or component work, use the `design-system` skill.
- Keep plain Fastify REST plus shared TypeScript contracts (`packages/shared/*-api.ts`).

## Memory

Agent memory is Hindsight. Search it with `hindsight_search_pages`, and use `hindsight_reflect` for the
reasoning behind a past decision. Save a note with `hindsight_ingest_document` when you settle an
architectural decision, an invariant, an RLS classification or a trap that caused a real error. Start its
title with `architecture`, `bug`, `fact` or `pattern`. Reusing a title replaces that note. Never store
secrets or private data.
