# Phase 8 F98: outside model reads an attachment through the real gateway

Status: **passed in the stated scope. The ledger row closes.** A real Claude model, signed in
through the product, read a text file, a PDF and a DOCX attached by a fresh test owner and returned
the random marker hidden in each file. Three controls each failed the same check.

Scope: a throwaway Linux install of the main branch, own data folder, own Postgres, own port.
Not production and not the shared dev database. Built commit `b31f108ba` plus the sign-in fix
`8f40bf602`. Ben's answer of 2026-12-14 is "Claude subscription (recommended)", through the CLI
sign-in, cheapest Claude model, never an API key ([F97](2026-12-14-phase8-ben-answers-f97.md)).

## Result

| Run                                        | Marker in answer | Read tool recorded for that user | Outcome                   |
| ------------------------------------------ | ---------------- | -------------------------------- | ------------------------- |
| Owner, text attachment                     | Yes              | Yes                              | **Pass**                  |
| Owner, PDF attachment                      | Yes              | Yes                              | **Pass**                  |
| Owner, DOCX attachment                     | Yes              | Yes                              | **Pass**                  |
| Control: second user asks for owner's file | No               | Tool ran, file refused           | Check fails, as it should |
| Control: wrong attachment id               | No               | Tool ran, file refused           | Check fails, as it should |
| Control: attachments off, tool not offered | No               | No                               | Check fails, as it should |
| Same conversation, tool restored           | Yes              | Yes                              | **Pass**                  |

The check passes only if the marker is in the answer and the activity record for that user lists the
attachment read tool for that turn. The marker exists only inside the file bytes, never in any
prompt or message, so the model cannot know it without reading the file.

How each control was made:

- Second user: a non-admin user, added by SQL because sign-up only works for the first owner,
  sent the owner's attachment id both as an attachment (HTTP 503, "Attachment not found"; the
  server maps every refusal to 503, so a follow-up could make it a 404) and in plain text. The tool returned "Attachment not found or unavailable" and no marker.
- Wrong id: a random UUID in the message. Same refusal text from the tool.
- Attachments off: the same conversation, same file, with the vault folder replaced by a regular file and
  the service restarted, so attachments are disabled and the tool is not offered. This switches off
  the whole attachment feature, not only the tool. That is still a fair control, because the message
  manifest carries only the file name, type and size, and the contents come only through the tool. The model
  searched its tool list, found nothing, and answered without the marker. Putting the folder back and
  restarting made the same question pass.

## Evidence

The activity record lists fourteen turns. Seven are the runs in the table. The other seven are the
first manual text run (1), reruns of the positive runs (2), the two setup turns that told the model to
reply OK (2), and a first tool-off attempt (2 turns: tool off, then restored) whose question was too
weak, so the model did not use the tool even after it was restored. The attempt was redone with the
attachment id in the conversation. None were dropped from the results table.

- The gateway's own record is the per-turn row in the model activity log and its detail row.
  The gateway keeps no per-call log of its own. The step names are reported by the runner.
- Independent of that record, the runner's own session transcripts hold the tool results. The
  owner's reads returned the file text with the marker. The wrong-id read and the second user's read
  both returned only the refusal text.
- The model name reported on every turn is `claude-haiku-4-5-20251001`, the cheapest Claude tier
  the account offered. It was set through the product's own chat default setting.
- Haiku sometimes tried a built-in shell tool first. The product held it for approval. The run
  rejected it, after which the model searched its tools and called the attachment read tool.

## What the model call sends

Read from the code, then counted on the run.

- The Claude command line carries the tool server config. Its environment holds a socket path and a
  lease file path, not a token.
- The subscription token reaches the agent as an environment variable (`CLAUDE_CODE_OAUTH_TOKEN`)
  with a cleared environment and a per-account home folder. That is by design. The claim is limited
  to Moss's side.
- Count-only searches for token-shaped strings (`sk-ant-oat...` and the wider `sk-ant-...` form)
  found 0 hits in the server log, runner log, database log, the runner's per-account folders
  including the session transcripts, the test accounts file and the recorded evidence. The two job
  tables held 29 and 0 rows with 0 hits. The only file that held the bare prefix was the Claude
  program itself, where it is a constant.
- The sealed token sits in the owner's provider row. Deleting the database removes that copy but
  does not revoke the token. Ben cancels it in his Claude account if he wants it gone.

## Bug found and fixed: no pasted code could finish Claude sign-in

Two defects in the in-product sign-in, both reproduced with the real Claude CLI in a terminal
session with a fake code.

1. The product wrote the code and a newline in one write. The Claude screen treats that as a
   paste and waits. The product now writes the code, pauses 400 ms, then sends a carriage return.
2. The sign-in link came back doubled with a BEL byte between the copies, because the CLI prints
   it as a terminal hyperlink. The link pattern now stops at any control byte.

The link test fails without the pattern fix and passes with it. The typing is now one helper that
takes a write function, and its test records the writes: two writes, code then carriage return, with
the pause between. That test fails against the old single write (one write instead of two) and
passes with the fix. The terminal probe with the real CLI and a real code completing sign-in on this
run (HTTP 200, flow ready, provider row created) show the behaviour itself. rustfmt (1.95.0) reports
both changed Rust files clean. Six earlier real codes failed before this was
found. Some of those failures were also process mistakes (two stored copies of one secret name;
the flow accepts only one code per link).

## Cleanup

Service stopped and removed (no systemd unit mentions the run), port released, install, database,
build output, bundle, scratch homes, accounts file and link files deleted. About 20 GB freed.

## Not proven

- Models other than the one Claude tier used, and any other outside provider.
- Behaviour on the Mac and Windows, and on a production install.
- That the agent never writes the token to a file outside the folders searched. The
  searches covered every folder the runner owns.
- Token revocation. The minted token stays valid until Ben cancels it.
