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
      "Every chat agent session starts with standing instructions sent by the server, regardless of which agent kind runs the turn. The instructions tell Moss who it is talking to (the signed-in person's own display name, when set), today's date in their time zone, which modules are installed and enabled for them, to act with available tools rather than only describing what to do, to answer short and plain leading with the result and stating what changed, and to save facts to memory when asked if memory tools are available for that person. Standing instructions never include credentials, tokens, or another person's private data."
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
    id: "rust-chat-batched-approvals",
    runtime: "rust",
    description:
      "When one chat turn asks to run the same action on multiple items, Moss forwards parallel tool calls together and groups pending approvals for that tool into one card instead of showing one card per item. The card shows a scrollable checklist of every listed item with checkboxes so you can untick any item you want to skip, along with Approve all (or Approve N of M) and Decline all. Destructive actions and outside sends still ask once per batch with their full details and previews. Approving covers only the exact ticked items shown on the card; unticked items are declined and do not run, and any call not listed in the batch is never authorised by it. Stopping a running chat turn with the Stop button works even while approval cards are waiting, ends the turn, and clears every pending approval card for that turn. Works across every agent kind supported by the runner."
  },
  {
    moduleId: "core",
    id: "rust-chat-attachments",
    runtime: "rust",
    description:
      "Attach up to five images, PDF, Word DOCX, text files or JSON files to a Rust chat message, or paste an image. PNG, JPEG, WebP and GIF images may be up to 5 MiB each; PDF, DOCX, text and JSON files may be up to 10 MiB each. Chips show uploading, failed or the file size and offer Remove. Send waits for uploads and also accepts a file without message text; saved attachment-only messages show an Attached files label with their chips. After an upload fails, remove its chip and choose the same file again. Unsent files stay in the open composer after a refused send, but pending files are not saved across a page reload. Uploaded bytes stay in the signed-in person's private vault; another account cannot read or attach them. Saved messages keep display chips, and unsummarized saved user turns restore their attachment manifests when a fresh model session starts. Missing files stay missing: re-attach them when Moss cannot read them. Moss receives a file manifest and reads files on demand: images as image media and documents and text in bounded, searchable pages (up to 12,000 UTF-16 characters and 16,000 rendered bytes per reply). Document extraction has a five-second deadline, a 200-page PDF limit, a 32 MiB Word XML expansion limit and a 4 MiB text safety limit with an explicit truncation note. Failed extraction returns an explicit PDF or DOCX failure note; try a smaller valid document or a plain-text copy. Once a saved conversation contains an attachment, writes require an approval card. Twenty unsent uploads are allowed, and the next upload removes abandoned files after 24 hours; sent files are kept. If the server stops after saving a message but before marking its files sent, the next cleanup checks this person’s saved chat references and repairs the marker instead of deleting those files. If that check is unavailable, the upload asks you to retry and keeps the existing files. If saving the message fails, its files remain unsent and eligible for cleanup. If attachment storage cannot open, the app still starts; uploads remain unavailable until storage opens on a successful restart."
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
      "Could not load conversations: choose Retry in the Conversations list. Switching or starting a side chat is refused while a reply is running, so wait for the reply first."
  }
];
