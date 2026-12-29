# People public interface

This is the compatibility contract for the Phase 5 port. The package handlers are
exercised through signed installation and an installed consumer fixture. Real authenticated
application composition remains open; this is not a claim of live availability.

People owns contact IDs and projections. Tasks, notes and calendar keep their existing
contact IDs. They call the host's public API port rather than reading People tables or
importing the module's private source. The host supplies the authenticated account; callers
must never send an actor, database connection or runtime role.

Consumers declare `"requires": { "people": ">=0.1.0, <1.0.0" }` plus the `api/call/people`
capability. The request uses the SDK's existing `{name, parameters}` envelope:

```rust,ignore
Client(host).api("people", "findPeopleByNames", json!({"names": ["Alice", "Al"]}))
```

The package declares these names in `provides`, each at version `0.1.0`:

| Name                      | Parameters           | Result                                             |
| ------------------------- | -------------------- | -------------------------------------------------- |
| `findPeopleByNames`       | `{names: string[]}`  | `PersonByNameMatch[]`                              |
| `resolve`                 | `{query: string}`    | `{person: Person \| null}`                         |
| `getPerson`               | `{personId: string}` | `PersonDetail`                                     |
| `listEmailIdentityValues` | `{}`                 | normalized stored email identity values as strings |

`findPeopleByNames` preserves the existing helper's behavior:

- Consider only the first thirty raw names, trim them, discard empty names and deduplicate
  ignoring case. The cap applies before discarding or deduplicating.
- Match exact active display names or active `alias`/`display_name` identities, ignoring
  case. Prefix and fuzzy matches are not part of this operation.
- Return one result per active person, ordered by creation time. The direct-name match
  precedes an alias match when both refer to the same person at the same creation time.
- Each result is `{name, role, note, matchedName}`. `matchedName` is the first trimmed request
  spelling that matched. `role` and `note` are the first nonempty trimmed summary lines, or
  null. Each line is capped at two hundred JavaScript string units, including its ellipsis.
- Return an empty array when nothing matches. Results contain only the calling account's data.

`resolve` trims and lowercases a query, tries stored identities first and then the earliest
created exact display-name match. It retains the current service's status behavior rather
than silently applying the active-only rule from `findPeopleByNames`.

`Person` retains these response fields: `id`, `ownerUserId`, `displayName`,
`relationshipSummary`, `contextSummary`, `status`, `confidence`, `memoryEntityId`,
`mergedIntoPersonId`, `archivedAt`, `mergedAt`, `createdAt`, `updatedAt`.
`PersonDetail` adds `identities` and the twenty most recent `recentLinks`. Dates are ISO
timestamps and optional values are null. The current wire value of confidence is a
decimal string (for example `"0.75"`): node-postgres returns `NUMERIC(4,2)` as text,
and the legacy TypeScript type assertion does not convert it. The native persistence
differential check verifies that behavior; changing it to a JSON number would change
the interface. Internal normalized identity values and raw source references are not added
to the ordinary identity/link response.

The current `repository` module is an internal persistence checkpoint. The compiled guest
implements the `findPeopleByNames`, `resolve`, `getPerson` and
`listEmailIdentityValues` API envelopes above. The installed-package gate passes routing
all four through an installed consumer fixture, including a positive owner lookup followed
by unrelated-user and administrator denial checks. Real application composition remains
open. It also covers person projections and composite
indexing state internally. Indexing-state
rows currently retain database field names internally; the eventual service must preserve
the legacy external response shape. Do not use this internal module as a consumer interface.

`listEmailIdentityValues` retains the current helper's behavior: all email-address identities
for the account, without adding a new active-only filter. It is for owner-scoped source
filtering, not a way to read another account's contacts.

## Chat and UI compatibility

Retain all seven exact tool names: `people.resolve`, `people.getContext`, `people.listRecent`,
`people.acceptMatch`, `people.rejectMatch`, `people.merge`, `people.splitIdentity`.
`getContext` includes link citation tokens of the form `sourceKind:sourceRefHash:id` and its
existing column order. `listRecent` defaults to twenty and keeps display-name ordering.
Match review keeps the existing approval rules. Note-backed writes, merges and identity
splits remain blocked on the chat app-action path; a declared API does not remove a block.

People remains in Settings → Memory & context → People, with no separate People page.
The notes folder preference stays at the existing `people-notes-folder` key in shared account
preferences. Legacy relative folders resolve against `notes-source-path`, then pass the same
host allowed-root checks as absolute folders. Module-local storage is not canonical note storage.

The job kinds remain `person-index` and `sync-person-memory`. Job envelopes are account-scoped
and metadata-only. Indexing retains the batch cap, delayed start and stable idempotency behavior;
memory sync remains the existing stub until its composition layer supplies a memory provider.

## Internal job dispatch checkpoint

The compiled guest now implements both job kinds and these additive API names. They are
not installed public package APIs yet; the four consumer lookups above remain unchanged.

| Name                | Parameters                   | Result                                 |
| ------------------- | ---------------------------- | -------------------------------------- |
| `enqueueIndex`      | `IndexCommand`               | `{enqueued: true}`                     |
| `enqueueIndexBatch` | `{commands: IndexCommand[]}` | `{enqueued: number}`; first fifty only |
| `enqueueMemorySync` | `MemoryCommand`              | `{enqueued: true}`                     |

`IndexCommand` is `{commandId, source, sourceRefHash, sourceVersion?, reason}`.
`MemoryCommand` is `{commandId, personId, personUpdatedAt, reason}`. Command IDs are UUIDs;
all other fields retain their existing string values, including opaque hashes and versions.
The host supplies the actor. Strict envelopes reject extra fields, including caller-selected
actors. A new logical cycle needs a fresh command UUID. Retry the same command unchanged;
reusing its ID for different content fails. Queue deduplication includes completed work,
so a permanent source/person ID would incorrectly suppress future cycles.

The guest stores an immutable record in the account-scoped `people-commands` collection
through `kv/records.get` and `kv/records.put`. Only `{"command-id": "<uuid>"}` reaches the
queue. The command retains its original availability time across retries: fifteen minutes
after the first index enqueue, immediate for memory sync. Records survive completion until
module data purge; aggregate quotas and automatic cleanup are not implemented.

Trusted composition supplies the account KV resource `person-providers`, mapping each
source kind to its declared provider module. It must declare the corresponding `api/call`
resources and versioned dependencies; a guest cannot use this map to widen its grant.
`person-providers` itself is a KV resource, not an installable module or required dependency.
The provider implements `collectPersonSignals` with parameters
`{sourceRefHash, sourceVersion?}` and result `{signals: PersonContextSignal[]}`. The same
authenticated account reaches that API; no actor is taken from the command. Missing providers
are a no-op, matching the existing worker. Provider I/O precedes the first People query.
The shipping manifest adds `get` and `person-providers` to its single KV capability for
that lookup. The host represents a capability as an operation/resource cross product;
it does not support separate grants for the same port. `set` and `delete` remain ungranted.
A regression
executes the compiled worker with the shipping manifest and real command records/queue,
requiring a missing provider to finish without changing any of the seven People tables.
The provider adapter in the differential test is a fixture; real installed provider dispatch
remains a package-composition qualification step.

The `job` export accepts `{queue, parameters: {"command-id": "<uuid>"}}` for the two exact
job names. Indexing uses the invocation's database transaction for projections, identities,
links, events and indexing state. Its memory follow-ups require both
`jobs/enqueue-after-commit` and `jobs/enqueue-options`; assemble the generic adapter as
specified in [the host contract](../../rust-spike/module-host/COMMAND_RECORDS.md).
Publication happens after commit, with deterministic child command IDs for retries. This is
an at-least-once seam, not an atomic database/queue outbox. A publication failure returns an
error for queue retry; another indexing pass can append another legacy event.

The package declares both command-reference queue schemas and capability grants. Installed
scheduler retries and real provider composition still require qualification. This checkpoint
does not connect ingest nudges, network HTTP, or the real chat and Settings application.

## Internal route-envelope checkpoint

The guest accepts the shared SDK's `RouteRequest` for the paths below. `path` is the
matched template; IDs come from `params`, decoded query values from `query`, and JSON
input from `body`. The installed gate replays these envelopes through namespaced dispatch;
they are not new consumer API names. Network HTTP composition remains open.

| Method | Template                                | Result body                                                |
| ------ | --------------------------------------- | ---------------------------------------------------------- |
| GET    | `/people`                               | `{people}`                                                 |
| GET    | `/people/resolve`                       | `{person}`; null if unresolved                             |
| GET    | `/people/match-candidates`              | `{candidates}`                                             |
| GET    | `/people/:id`                           | `{person}` with identities and recent links                |
| GET    | `/people/:id/links`                     | `{links}`                                                  |
| POST   | `/people/match-candidates/:id/accept`   | `{accepted: true}`                                         |
| POST   | `/people/match-candidates/:id/reject`   | `{rejected: true}`                                         |
| POST   | `/people/match-candidates/:id/suppress` | `{suppressed: true}`                                       |
| POST   | `/people/:id/merge`                     | `{person}`                                                 |
| POST   | `/people/:id/split-identity`            | `{person}`                                                 |
| POST   | `/people`                               | `{person, notePath}`                                       |
| PATCH  | `/people/:id`                           | `{person, notePath}` or projection-only `{person}`         |
| POST   | `/people/:id/archive`                   | `{archived: true, person, notePath}` or `{archived: true}` |
| POST   | `/people/notes/refresh`                 | `{discovered, projected, ignored, candidates}`             |
| POST   | `/people/index/refresh`                 | status 202, `{enqueued}`                                   |

Responses use `{status, body}`. Internal failures return status 500 and
`{error: "Internal Server Error"}`; unavailable refresh returns status 400 and
`{error: "People notes folder is unavailable"}`. The host finalizes failed response
envelopes as failures, rolling back the invocation and compensating its note writes.
A refused merge or match decision returns status 409 and `{error}` with a plain reason. The
matching tool call fails with a public error. The codes are `person_merge_same`,
`person_already_merged` and `person_match_already_accepted`. Repeating the same match decision
succeeds and changes nothing. A rejected or suppressed match can still be accepted.
A merge moves the links the kept person does not have. A link to a source both people share
stays on the merged person.
Rename/archive fall back only before publication when the folder or canonical note is
unavailable; a failed publication/projection never becomes a projection-only success.
The availability decision uses the host's opt-in
[`notes.status` contract](../../rust-spike/module-host/LINKED_NOTES_STATUS.md).
Busy folders, invalid/oversized content and backend failures abort instead of falling back.

For note-backed PATCH, the legacy schema validates only `displayName` and `status`.
The port also retains legacy handling of the extra `aliases`, `emails` and `phones`
members: null keeps the old list, empty lists clear it, and mixed JSON arrays use
JavaScript string conversion. Null array elements render as `null` in frontmatter,
but as empty items in managed email/phone summaries. Empty strings and objects with
numeric `length: 0` also clear the list; unusable list values fail the request.
These rules apply after canonical-note discovery; projection fallback ignores those
members. Unknown fields and summaries remain ignored. Dollar replacement tokens
remain literal, as the documented note-corruption safeguard requires.

Manual index refresh accepts `{sourceRefs: [{source, sourceRefHash, sourceVersion?, reason}]}`,
with zero to fifty references. It retains Fastify's string coercion and validates the whole
batch before sending jobs. Extra members cannot select an account. Each reference gets a
fresh immutable command and the existing fifteen-minute delay; opaque source fields stay
in account command records, and only command UUIDs reach the queue. The legacy module uses
pg-boss's standard queue policy, so repeated references and requests create separate jobs.
Internal command retries still deduplicate using their original UUID. A send failure returns
the safe 500 response; earlier sends in the batch remain queued, as in the legacy route.
Rust stores each immutable command before sending it. A failed send can therefore leave
an unsent command record as well as earlier queued jobs. Repeating the manual request
creates fresh IDs, so it can duplicate earlier work and accumulate more stored records.
Command retention and quotas are not implemented; repeated signed-in requests can grow
this storage without a module-level bound.
The Rust handler requires the host queue adapter. If it is absent it returns a safe 500;
it does not reproduce the legacy library's optional-boss branch, which acknowledges the
batch without sending any jobs. The ordinary legacy application supplies a boss.
The installed functional replay requires the default five-second host call budget for up to
fifty sequential real queue sends. Part 17's passing receipt follows earlier deadline misses;
its exact elapsed time and limitations are in the delivery report. This is not a latency
guarantee under other host load. The network listener, ingest nudges and real provider
composition remain unqualified.

On methods that parse a body, the People route-value boundary rejects decoded JSON with an own `__proto__` member
or a `constructor` object with an own `prototype` member, matching Fastify's parser error.
It checks arrays and unknown fields before schema validation/coercion, including note-only
lists and routes without a body schema. No host service runs for these rejected bodies.
GET bodies are ignored, matching Fastify's bodyless-method handling.
Plain `constructor`/`prototype` members, differently cased names and string values retain
their ordinary behavior. This is decoded-body dispatch parity, not qualification of the
shipping listener's raw HTTP parser (malformed JSON, content types, size limits and empty
bodies still need that boundary's tests).

This does not widen the typed note-service API. The oracle covers selected finite numeric
values; extreme numeric inputs still need broader parity work. Empty list elements can
produce unreadable frontmatter: legacy publication may precede the resulting projection
error. Repair the note before retrying such an edit.

The differential gate compares legacy body-schema errors and coercion as well as selected
query/error cases through installed dispatch when supplied a package. Positive limits
above `u32::MAX` use an uncapped SDK scan if they fit PostgreSQL `int8`; repeated search
values use JavaScript comma joining and repeated equality filters use node-postgres array
text. This covers the enumerated oracle cases, not all HTTP inputs. Ingest
nudges and real network HTTP compatibility remain unfinished.

## Part five Settings bridge

The package manifest declares the four public lookup APIs at version `0.1.0`, unchanged
from the contract above. The installed-consumer gate qualifies these calls with synthetic
accounts; actual Tasks, Notes and Calendar composition remains to be qualified.

The module frame uses the existing People data/note routes and these setting routes:

| Method   | Path                                 | Body/result                                           |
| -------- | ------------------------------------ | ----------------------------------------------------- |
| GET, PUT | `/people/notes-settings`             | `{folder: string \| null}`                            |
| GET, PUT | `/people/note-suggestions`           | `{enabled: boolean}`                                  |
| GET      | `/people/note-folders?path=...`      | `{directories: [{name, path}]}`                       |
| GET      | `/people/notes-directories?path=...` | `{path: string \| null, directories: [{name, path}]}` |

`note-folders` is an additive module-local adapter for the shared chooser: an empty path
lists only trusted account roots; a selected absolute path lists its subfolders through
`VaultContext`. It is not the legacy relative `notes-directories` endpoint. Suggestions use
the existing shared preference member, not module KV storage. The trusted settings adapter
commits its single-operation writes immediately; later guest failure cannot undo that save.

`notes-directories` retains the legacy relative-folder contract: an absent/blank path lists
the selected People root and returns `path: null`; child paths and returned directory paths
are relative to that root. Repeated path values fail with the ordinary safe 500 response.
Unavailable folders and rejected paths return the safe 400 folder error. Locale-sensitive
ordering and unusual filesystem/backend failures remain outside the current parity cases.
Fastify coerces a null folder to an empty string; empty and null saves retain the legacy
400 folder error and preserve the preference. Neither endpoint accepts a caller-selected actor.
