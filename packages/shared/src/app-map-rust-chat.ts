import type { AppMapItem, CoreAppRemediationDeclaration } from "./app-map-core.js";

export const RUST_CHAT_FEATURES: readonly (AppMapItem & {
  readonly id: string;
  readonly description: string;
})[] = [
  {
    moduleId: "core",
    id: "rust-chat-standing-instructions",
    runtime: "rust",
    description:
      "Every chat agent session starts with standing instructions sent by the server, regardless of which agent kind runs the turn. The instructions tell Moss who it is talking to (the signed-in person's own display name, when set), today's date in their time zone, which modules are installed and enabled for them, to act with available tools rather than only describing what to do, to find and call Moss's own app actions for settings and features without dedicated tools, to read its shipped source pack when unsure how a feature works, to answer short and plain leading with the result and stating what changed, and to save facts to memory when asked if memory tools are available for that person. Standing instructions never include credentials, tokens, or another person's private data."
  },
  {
    moduleId: "core",
    id: "rust-chat-starters",
    runtime: "rust",
    description:
      "An empty chat with an AI connected asks What can I take off your plate? and offers three starters: What should I start with today?, What slipped this week? and Plan tomorrow with me. A starter fills the message box and sends nothing. The starters leave once you type a message of your own. With no AI connected, the empty chat says so and offers Connect an AI, which opens the AI settings."
  },
  {
    moduleId: "core",
    id: "rust-chat-live-steps",
    runtime: "rust",
    description:
      "While a Rust chat turn runs, the chat drawer shows live steps in plain words under the person's message—derived from each tool's description—ticking as each step finishes, with streamed reply text appearing below. The waiting indicator shows only until the first step or streamed text arrives. Once the turn finishes, completed steps fold into an expandable summary above the formatted reply, and remain attached to the saved message. Works across every agent kind supported by the runner (Claude, Codex, OpenCode). Streamed text, step labels, and saved replies pass through the secret cleaner before reaching the drawer or storage, and background follow-up job payloads carry IDs only."
  },
  {
    moduleId: "core",
    id: "rust-chat-unknown-tool",
    runtime: "rust",
    description:
      "When an agent wants to use a tool Moss does not know, chat shows a card titled with the agent's name, 'wants to use a tool Moss doesn't know', listing the tool, its type, the file or command, and any other details it was given. The buttons are Allow once and Don't allow. The answer covers that one call only, and such cards are never grouped. For an agent Moss has not tested yet, every permission request for a tool other than Moss's own shows this card. A tool the agent runs without asking shows none. A tool that names a protected folder is refused without a card."
  },
  {
    moduleId: "core",
    id: "rust-chat-batched-approvals",
    runtime: "rust",
    description:
      "When one chat turn asks to run the same action on multiple items, Moss forwards parallel tool calls together and groups pending approvals for that tool into one card instead of showing one card per item. The card shows a scrollable checklist of every listed item with checkboxes so you can untick any item you want to skip, along with Approve all (or Approve N of M) and Decline all. When the model sends the same action one call at a time instead, a plain action card also offers Approve all this turn, which approves that card and every later call of the same action for the rest of that turn without new cards; those calls fold into the first card as a (+N more this turn) count. That option never covers destructive actions, outside sends, cards with a content preview, agent tool permission requests, or the general app-action tool, and once outside content has entered the chat the button is not offered, so clearing many commitments goes through the one-call bulk reject, which shows a single card. It ends when the turn finishes or is stopped. Deletes and outside sends ask once per batch with their full details and previews while Ask before deleting and Ask before sending are on. Other destructive actions always ask. A delete that the chat agent reports for its own files also asks, including inside its work folder, while Ask before deleting is on. Moss can only see such a delete when the agent reports it. Approving covers only the exact ticked items shown on the card; unticked items are declined and do not run, and any call not listed in the batch is never authorised by it. Stopping a running chat turn with the Stop button works even while approval cards are waiting, ends the turn, and clears every pending approval card for that turn. Works across every agent kind supported by the runner. OpenCode shows an approval card before it runs a shell command or changes a file, including a file in its own work folder; Allow runs the action and Refuse stops it. OpenCode's helper agents (subagents) are refused. Its web searches and public page fetches go ahead without a card, and a fetch of a private network address asks."
  },
  {
    moduleId: "core",
    id: "rust-chat-attachments",
    runtime: "rust",
    description:
      "Attach up to five images, PDF, Word DOCX, text files or JSON files to a Rust chat message, or paste an image. PNG, JPEG, WebP and GIF images may be up to 5 MiB each; PDF, DOCX, text and JSON files may be up to 10 MiB each. Chips show uploading, failed or the file size and offer Remove. Send waits for uploads and also accepts a file without message text; saved attachment-only messages show an Attached files label with their chips. After an upload fails, remove its chip and choose the same file again. Unsent files stay in the open composer after a refused send, but pending files are not saved across a page reload. Uploaded bytes stay in the signed-in person's private vault; another account cannot read or attach them. Saved messages keep display chips, and unsummarized saved user turns restore their attachment manifests when a fresh model session starts. Missing files stay missing: re-attach them when Moss cannot read them. Moss receives a file manifest and reads files on demand: images as image media and documents and text in bounded, searchable pages (up to 12,000 UTF-16 characters and 16,000 rendered bytes per reply). Document extraction has a five-second deadline, a 200-page PDF limit, a 32 MiB Word XML expansion limit and a 4 MiB text safety limit with an explicit truncation note. Failed extraction returns an explicit PDF or DOCX failure note; try a smaller valid document or a plain-text copy. Once a saved conversation contains an attachment or other outside content, writes require an approval card unless Auto-approve actions is active; deletes and outside sends require an approval card while Ask before deleting and Ask before sending are on, and other destructive actions always require one. Twenty unsent uploads are allowed, and the next upload removes abandoned files after 24 hours; sent files are kept. If the server stops after saving a message but before marking its files sent, the next cleanup checks this person’s saved chat references and repairs the marker instead of deleting those files. If that check is unavailable, the upload asks you to retry and keeps the existing files. If saving the message fails, its files remain unsent and eligible for cleanup. If attachment storage cannot open, the app still starts; uploads remain unavailable until storage opens on a successful restart."
  },
  {
    moduleId: "core",
    id: "rust-chat-acts-through-app",
    runtime: "rust",
    description:
      "Every chat agent kind (Claude, Codex, OpenCode) receives three server tools — app_findAction, app_readSource, and app_callAction — with no server shell tool. At startup, moss-server builds a fail-closed route catalog from all shell HTTP routes and installed module manifests, refusing to start if any route lacks a risk class or violates HTTP method, block, or consent rules. app_findAction searches callable routes by plain words for the signed-in person's enabled modules and role, omitting blocked routes and hiding admin-only routes from members. app_readSource reads bounded excerpts (up to 400 lines and 16 KB per call) from the deterministic read-only source.pack shipped alongside that exact app version, covering public source and module manifests only while rejecting path traversal and secret-bearing text. app_callAction calls one allowed route as the signed-in person through the server's own front door using an in-memory single-use pass that expires in seconds, is rejected on external sockets, and never enters prompts, tool results, headers, or logs. Sign-in headers (Cookie, Authorization, Set-Cookie) are stripped; auth, secret-returning, companion, approval, and self-authority routes (including AI model overrides, module approval policies, and Auto-approve and ask-before settings) are always blocked; admin routes stay admin-only and grant no private-data bypass under PostgreSQL row-level security; Wellness routes require the person's Wellness assistant consent and keep therapy notes and raw medication lists withheld; and every result, card, and receipt passes the secret cleaner and module credential sanitizer. In a clean conversation, reads and plain writes run with a change receipt while destructive actions and outside sends raise a server-authored approval card. Turning off Ask before deleting under Settings / Assistant lifts that card for deletes only, and turning off Ask before sending lifts it for sends only. Other destructive actions, such as changing a role, restoring a backup, installing a module or update, or changing network access, always raise it. Once outside content (web, notes, mail, attachments, connected-service data, or recalled memory) enters a conversation, it is durably marked so writes ask for approval when Auto-approve actions is off and run when Auto-approve actions is on, while destructive actions and outside sends ask. A delete or send whose switch is off follows the same rule as writes."
  },
  {
    moduleId: "core",
    id: "rust-chat-background-jobs",
    runtime: "rust",
    description:
      "A Rust chat turn that runs past two minutes promotes into a background job card with its title, live status, current step, folded completed steps, and a Stop button. Background jobs keep running when the chat drawer closes and resume showing their live state or settled card when reopened. There is no hard time cap; long-running or high-usage jobs show a warning banner with Keep going to continue without stopping, and Stop ends the job, voids and clears every pending approval card for that turn, drops pending queued follow-ups, and records the stopped card. If Moss restarts while a job is running, the card settles as Stopped: Moss restarted instead of spinning forever. Background job notifications (chat.job-notify) alert you when a job finishes, fails, or needs an approval, and queued follow-up turns (chat.queued-turn) carry IDs and fixed enums only — never prompts, message text, tool output, private content, or secrets. One job runs per account at a time; sending a new message while one runs asks whether to steer the running job or queue the message for next, and queued messages can be discarded before they start."
  },
  {
    moduleId: "core",
    id: "rust-chat-diagnostics",
    runtime: "rust",
    description:
      "Every chat agent kind receives three read-only, owner-scoped diagnostic tools — app_readJobHistory, app_readRecentErrors, and app_readConnectionHealth — backed by PostgreSQL row-level security so each person (including administrators) sees only their own background job history, recent recorded errors and failed actions, and connected-account sync health with fixed error labels. Secrets, credentials, tokens, and raw logs with private content are never returned, and every response is secret-cleaned and bounded to 16 KB."
  }
];

// Approval failures are card states and HTTP statuses, not emitted error codes.
// CORE_APP_FEATURES describes them; keep only their retry action here.
export const RUST_CHAT_REMEDIATIONS: readonly CoreAppRemediationDeclaration[] = [
  {
    id: "rust-chat-upload-retry",
    runtime: "rust",
    path: "/",
    scope: "user",
    description:
      "If a file upload fails, remove its failed chip and choose the file again. If a file is too large or unsupported, choose a supported image up to 5 MiB or PDF, DOCX, text or JSON file up to 10 MiB. If document extraction fails, try a smaller valid document or a plain-text copy; scanned PDFs need text recognition before attaching. Attachment not found means the file is unavailable to this account: re-attach your own file. Too many unsent attachments means send the files already uploaded or wait for abandoned files to expire."
  },
  {
    id: "rust-chat-ask-again",
    runtime: "rust",
    path: "/",
    scope: "user",
    description: "Ask Moss again and review the new approval card before approving."
  },
  {
    id: "rust-chat-app-action-refused",
    runtime: "rust",
    path: "/",
    scope: "user",
    description:
      "Blocked routes (sign-in, keys, credentials, approvals, Auto-approve and ask-before settings, and withheld Wellness records) must be changed directly on their own screen rather than from chat. If an action requires administrator access, ask the instance owner or sign in with an administrator account. If a module is disabled or not installed, turn it on or request it in Settings / Modules. If Wellness assistant access is off, turn it on in Wellness settings before asking Moss to use Wellness check-ins or insights."
  },
  {
    id: "rust-chat-history-unavailable",
    runtime: "rust",
    path: "/",
    scope: "user",
    description:
      "Chat history is unavailable means the saved conversation could not be read or written. Wait a moment and send the message again; if a reply never showed, ask again."
  },
  {
    id: "rust-chat-conversations-retry",
    runtime: "rust",
    path: "/",
    scope: "user",
    description:
      "Conversations could not be loaded: choose Try again in the Conversations list. Switching or starting a side chat is refused while a reply is running, so wait for the reply first."
  },
  {
    id: "rust-chat-job-stopped",
    runtime: "rust",
    path: "/",
    scope: "user",
    description:
      "If a background job stopped because you clicked Stop or because Moss restarted (Stopped: Moss restarted), review its completed steps on the job card and ask Moss to continue if anything remains."
  }
];
