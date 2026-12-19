// Records raw frames from the local service to a file (read-only). Usage: bun record.ts <out.jsonl> [chat key ...]
import { readFileSync, writeFileSync } from "node:fs";
const tok = readFileSync(process.env.HOME + "/.herdr/shepherdr/token", "utf8").trim();
const keys = process.argv.slice(3);
const ws = new WebSocket("ws://127.0.0.1:7788/api/ws", {
  headers: { authorization: "Bearer " + tok }
} as unknown as string[]);
const out: string[] = [];
ws.onopen = () => ws.send(JSON.stringify({ type: "watch", chats: keys }));
ws.onmessage = (e) => {
  const s = String(e.data);
  if (/^\{"type":"(hello|snapshot|chat)"/.test(s)) out.push(s);
};
setTimeout(() => {
  writeFileSync(process.argv[2], out.join("\n"));
  process.exit(0);
}, 6000);
