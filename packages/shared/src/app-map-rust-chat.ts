import type { AppMapItem, CoreAppRemediationDeclaration } from "./app-map-core.js";

export const RUST_CHAT_FEATURES: readonly (AppMapItem & {
  readonly id: string;
  readonly description: string;
})[] = [
  {
    moduleId: "core",
    id: "rust-chat-attachments",
    runtime: "rust",
    description:
      "Attach up to five images, text files or JSON files to a Rust chat message, or paste an image. PNG, JPEG, WebP and GIF images may be up to 5 MiB each; text and JSON files may be up to 10 MiB each. PDF and Word attachments are not available in the Rust app yet. Chips show uploading, failed or the file size and offer Remove. Send waits for uploads and also accepts a file without message text. After an upload fails, remove its chip and choose the same file again. Unsent files stay in the open composer after a refused send, but pending files are not saved across a page reload. Uploaded bytes stay in the signed-in person's private vault; another account cannot read or attach them. Saved messages keep display chips. Moss receives a file manifest and reads files on demand: images as image media and text in bounded, searchable pages. Once a saved conversation contains an attachment, writes require an approval card. Twenty unsent uploads are allowed, and the next upload removes abandoned files after 24 hours; sent files are kept. If saving the message fails, its files remain unsent and eligible for cleanup. If attachment storage cannot open, the app still starts; uploads remain unavailable until storage opens on a successful restart."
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
      "If a file upload fails, remove its failed chip and choose the file again. If a file is too large or unsupported, choose a supported image up to 5 MiB or text/JSON file up to 10 MiB. Attachment not found means the file is unavailable to this account: re-attach your own file. Too many unsent attachments means send the files already uploaded or wait for abandoned files to expire."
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
