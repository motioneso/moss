# Ask-first mockups (F162)

Static pages for the spec `../2026-12-19-gmail-calendar-full-control-design.md`.

- Look comes from `../outlook-mail-mockup/moss-ui.css`, a frozen copy of the shipped styles.
- `layout.css` is layout only.
- Settings markup mirrors `modules/email/ui/src/views.rs` (hairline sections, `jds-switch` rows).
- Card and done-line markup mirrors `rust-spike/shell/ui/src/chat_cards.rs`.
- All names and addresses are invented (`example.com`).

| Page | Shows |
| --- | --- |
| `01-email-settings.html` | Email settings, every Ask first switch on (the default) |
| `02-email-settings-send-off.html` | Same, with Send a reply and Archive switched off |
| `03-calendar-settings.html` | Calendar settings with Ask first |
| `04-chat-cards.html` | Send card, Add event card with a guest, red Move to Trash batch, done line |
| `05-email-settings-phone.html` | Email settings at phone width |
