# Moss chat like Claude Code: chat drawer mockups

Static mockups for section 5 ("Screens") of
[2026-12-16-moss-chat-like-claude-code-design.md](../../2026-12-16-moss-chat-like-claude-code-design.md).

They reuse the Rust shell's real chat drawer markup and its built stylesheet. New classes live in
`mockups.css` and use design tokens only. Sample data is invented.

## Files

| File | What it is |
| --- | --- |
| `index.html` | Links to the five pieces |
| `1-live-steps.html` | Steps ticking under the message, then the streamed reply |
| `2-job-card.html` | Long-job card: running, long-run and cost warnings, stopped, done |
| `3-action-card.html` | Approval card with the exact change, and the approved outcome |
| `4-remembered-note.html` | Remembered-note receipt with undo |
| `5-report.html` | Final report leading with what changed, with links to touched screens |
| `chat.html` | One drawer page; `?s=<state>` picks the state shown |
| `mockups.css` | New classes for the mockups |
| `build.py` | Generates every HTML file |

Each board shows every state at desktop width (1280px, drawer docked) and phone width (390px,
drawer floating). The pages are self-contained: CSS, fonts and scripts are inlined.

## Rebuild

From the repo root:

```
python3 docs/superpowers/specs/mockups/moss-chat-like-claude-code/build.py
```

Pass a folder to also publish a copy there. The build fails if any class in the markup has no
style.
