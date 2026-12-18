#!/usr/bin/env python3
"""Builds the static Settings and confirmation mockups for the JS-686 spec.

Usage: python3 build.py [publish-dir]

Writes settings.html, one board page per topic and index.html into this folder. settings.html
is the Rust shell frame with the proposed Settings page, using the shipped shell stylesheet
(pruned to the classes the mockups use), the shipped icons and Archivo inlined. It takes
?pane=, ?state=, ?who=admin|member and ?host=app|browser. Every page is self-contained HTML.
With publish-dir, the built pages are copied there too.
"""
import base64
import html
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[4]
SHELL = ROOT / "rust-spike/shell"


# Shipped assets.

def shell_css() -> str:
    with tempfile.TemporaryDirectory() as out:
        subprocess.run([sys.executable, str(SHELL / "assets/build-assets.py"), out], check=True,
                       stdout=subprocess.DEVNULL)
        return (Path(out) / "app.css").read_text()


def rust_icons() -> dict:
    src = (SHELL / "ui/src/icons.rs").read_text()
    found = re.findall(r'pub const ([A-Z0-9_]+): &str =\s*r(#+)"(.*?)"\2;', src, re.S)
    return {name: body for name, _, body in found}


ICONS = rust_icons()

# Lucide shapes the shell does not ship yet.
ICONS.update({
    "USER": '<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"></path><circle cx="12" cy="7" r="4"></circle>',
    "PALETTE": '<circle cx="13.5" cy="6.5" r=".5" fill="currentColor"></circle><circle cx="17.5" cy="10.5" r=".5" fill="currentColor"></circle><circle cx="8.5" cy="7.5" r=".5" fill="currentColor"></circle><circle cx="6.5" cy="12.5" r=".5" fill="currentColor"></circle><path d="M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.93 0 1.65-.75 1.65-1.69 0-.44-.18-.84-.44-1.13-.29-.29-.44-.65-.44-1.13a1.64 1.64 0 0 1 1.67-1.67h2c3.05 0 5.55-2.5 5.55-5.55C21.97 6.01 17.46 2 12 2z"></path>',
    "SPARKLES": '<path d="M9.94 15.5A2 2 0 0 0 8.5 14.06l-6.14-1.58a.5.5 0 0 1 0-.96L8.5 9.94A2 2 0 0 0 9.94 8.5l1.58-6.14a.5.5 0 0 1 .96 0L14.06 8.5a2 2 0 0 0 1.44 1.44l6.14 1.58a.5.5 0 0 1 0 .96L15.5 14.06a2 2 0 0 0-1.44 1.44l-1.58 6.14a.5.5 0 0 1-.96 0z"></path>',
    "DOWNLOAD": '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"></path><path d="m7 10 5 5 5-5"></path><path d="M12 15V3"></path>',
    "ACTIVITY": '<path d="M22 12h-4l-3 9L9 3l-3 9H2"></path>',
    "STAR": '<path d="M12 2l3.09 6.26L22 9.27l-5 4.87 1.18 6.88L12 17.77l-6.18 3.25L7 14.14 2 9.27l6.91-1.01L12 2z"></path>',
    "CPU": '<rect width="16" height="16" x="4" y="4" rx="2"></rect><rect width="6" height="6" x="9" y="9" rx="1"></rect><path d="M15 2v2M15 20v2M2 15h2M2 9h2M20 15h2M20 9h2M9 2v2M9 20v2"></path>',
    "USERS": '<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"></path><circle cx="9" cy="7" r="4"></circle><path d="M22 21v-2a4 4 0 0 0-3-3.87"></path><path d="M16 3.13a4 4 0 0 1 0 7.75"></path>',
    "WIFI": '<path d="M12 20h.01"></path><path d="M2 8.82a15 15 0 0 1 20 0"></path><path d="M5 12.86a10 10 0 0 1 14 0"></path><path d="M8.5 16.43a5 5 0 0 1 7 0"></path>',
    "ARCHIVE": '<rect width="20" height="5" x="2" y="3" rx="1"></rect><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"></path><path d="M10 12h4"></path>',
    "REFRESH_CW": '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"></path><path d="M21 3v5h-5"></path><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"></path><path d="M8 16H3v5"></path>',
    "SMARTPHONE": '<rect width="14" height="20" x="5" y="2" rx="2"></rect><path d="M12 18h.01"></path>',
    "LIST": '<path d="M3 12h.01M3 18h.01M3 6h.01M8 12h13M8 18h13M8 6h13"></path>',
    "MONITOR": '<rect width="20" height="14" x="2" y="3" rx="2"></rect><path d="M8 21h8M12 17v4"></path>',
    "SERVER": '<rect width="20" height="8" x="2" y="2" rx="2"></rect><rect width="20" height="8" x="2" y="14" rx="2"></rect><path d="M6 6h.01M6 18h.01"></path>',
    "ALERT": '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"></path><path d="M12 9v4"></path><path d="M12 17h.01"></path>',
    "LOADER": '<path d="M21 12a9 9 0 1 1-6.22-8.56"></path>',
    "HELP": '<circle cx="12" cy="12" r="10"></circle><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"></path><path d="M12 17h.01"></path>',
    "ARROW_LEFT": '<path d="m12 19-7-7 7-7"></path><path d="M19 12H5"></path>',
    "CHEVRON_RIGHT": '<path d="m9 18 6-6-6-6"></path>',
    "FOLDER": '<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"></path>',
    "SEARCH": '<circle cx="11" cy="11" r="8"></circle><path d="m21 21-4.3-4.3"></path>',
})


def icon(name: str, size: int = 24, cls: str = "") -> str:
    lucide = name.lower().replace("_", "-")
    extra = f" {cls}" if cls else ""
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 24 24" '
            f'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" '
            f'stroke-linejoin="round" class="lucide lucide-{lucide}{extra}" aria-hidden="true">'
            f'{ICONS[name]}</svg>')


def brand(size: int) -> str:
    return (f'<svg viewBox="0 0 24 24" width="{size}" height="{size}" fill="none" aria-hidden="true">'
            f'{ICONS["BRAND_MARK"]}</svg>')


def esc(text: str) -> str:
    return html.escape(text, quote=True)


# Controls, all shipped classes.

def btn(text: str, variant: str = "secondary", disabled: bool = False, ic: str = "") -> str:
    dis = " disabled" if disabled else ""
    lead = icon(ic, 15) if ic else ""
    return f'<button type="button" class="jds-btn jds-btn--{variant} jds-btn--sm"{dis}>{lead}{esc(text)}</button>'


def inp(value: str, label: str, invalid: bool = False, disabled: bool = False) -> str:
    extra = ' aria-invalid="true"' if invalid else ""
    extra += " disabled" if disabled else ""
    return f'<input class="jds-input" aria-label="{esc(label)}" value="{esc(value)}"{extra} />'


def sel(value: str, label: str) -> str:
    return (f'<div class="jds-selectwrap"><select class="jds-select" aria-label="{esc(label)}">'
            f'<option>{esc(value)}</option></select>'
            f'<span class="jds-selectwrap__chev">{icon("CHEVRON_DOWN", 15)}</span></div>')


def seg(options: list, active: str, label: str) -> str:
    opts = "".join(f'<button type="button" class="jds-segmented__opt" aria-pressed="{"true" if o == active else "false"}">{esc(o)}</button>'
                   for o in options)
    return f'<div class="jds-segmented" role="group" aria-label="{esc(label)}">{opts}</div>'


def sw(on: bool, label: str, busy: bool = False) -> str:
    checked = " checked" if on else ""
    dis = " disabled" if busy else ""
    return (f'<label class="jds-switch"><input type="checkbox" role="switch"{checked}{dis} />'
            f'<span class="jds-switch__track"><span class="jds-switch__thumb"></span></span>'
            f'<span class="jds-switch__label">{esc(label)}</span></label>')


def badge(text: str, tone: str = "neutral") -> str:
    return f'<span class="jds-badge jds-badge--{tone}">{esc(text)}</span>'


def ind(text: str, tone: str) -> str:
    return f'<span class="jds-indicator jds-indicator--{tone}"><span class="jds-indicator__dot"></span>{esc(text)}</span>'


# Proposed ActionStatus line (spec section 3.3).

def st(kind: str, text: str, action: str = "", time: str = "") -> str:
    glyph = {"working": icon("LOADER", 14, "mk-spin"), "done": icon("CHECK", 14),
             "failed": icon("ALERT", 14), "unknown": icon("HELP", 14), "settled": ""}[kind]
    role = "alert" if kind == "failed" else "status"
    when = f'<span class="mk-status__time">{esc(time)}</span>' if time else ""
    act = f'<button type="button" class="jds-btn jds-btn--link jds-btn--sm">{esc(action)}</button>' if action else ""
    return f'<p class="mk-status mk-status--{kind}" role="{role}"><span class="mk-status__msg">{glyph}{esc(text)}</span>{when}{act}</p>'


def progress(done: int, total: int, label: str) -> str:
    pct = round(100 * done / total)
    return (f'<div class="mk-progress"><div class="jds-progress" role="progressbar" aria-valuenow="{pct}" '
            f'aria-valuemin="0" aria-valuemax="100" aria-label="{esc(label)}">'
            f'<div class="jds-progress__fill" style="width:{pct}%"></div></div>'
            f'<p class="mk-status mk-status--working" role="status"><span class="mk-status__msg">{icon("LOADER", 14, "mk-spin")}{esc(label)}</span></p></div>')


def steps(items: list) -> str:
    rows = []
    for text, state in items:
        glyph = {"done": icon("CHECK", 14), "now": icon("LOADER", 14, "mk-spin"), "next": ""}[state]
        rows.append(f'<li class="mk-steps__item mk-steps__item--{state}"><span class="mk-steps__mark">{glyph}</span>{esc(text)}</li>')
    return f'<ol class="mk-steps">{"".join(rows)}</ol>'


def toast(tone: str, title: str, msg: str, action: str = "") -> str:
    glyph = {"ready": "CHECK", "drift": "ALERT", "error": "ALERT"}[tone]
    act = f'<div class="mk-toast__act">{btn(action, "quiet")}</div>' if action else ""
    return (f'<div class="mk-toasts"><div class="jds-toast jds-toast--{tone}" role="status">'
            f'<span class="jds-toast__icon">{icon(glyph, 18)}</span><div class="jds-toast__body">'
            f'<div class="jds-toast__title">{esc(title)}</div><div class="jds-toast__msg">{esc(msg)}</div>{act}</div>'
            f'<button type="button" class="jds-iconbtn jds-iconbtn--sm" aria-label="Dismiss">{icon("X", 15)}</button></div></div>')


def dialog(title: str, desc: str, body: str, foot: str) -> str:
    d = f'<p class="jds-dialog__desc">{esc(desc)}</p>' if desc else ""
    return (f'<div class="jds-dialog-scrim"><div class="jds-dialog" role="dialog" aria-modal="true" aria-label="{esc(title)}">'
            f'<div class="jds-dialog__head"><h2 class="jds-dialog__title">{esc(title)}</h2>{d}</div>'
            f'<div class="jds-dialog__body">{body}</div><div class="jds-dialog__foot">{foot}</div></div></div>')


# Page pieces.

def row(name: str, control: str, status: str = "", value: str = "") -> str:
    v = f'<span class="mk-row__value">{esc(value)}</span>' if value else ""
    return (f'<div class="mk-row"><div class="mk-row__label"><span class="mk-row__name">{esc(name)}</span>{v}</div>'
            f'<div class="mk-row__control"><div class="mk-row__inline">{control}</div>{status}</div></div>')


def item(main: str, meta: str, actions: str = "", lead: str = "") -> str:
    lead_html = f'<span class="mk-item__lead">{lead}</span>' if lead else ""
    return (f'<li class="mk-item">{lead_html}<div class="mk-item__text"><span class="mk-item__main">{esc(main)}</span>'
            f'<span class="mk-item__meta">{esc(meta)}</span></div>'
            f'<div class="mk-item__actions">{actions}</div></li>')


def items(rows: list) -> str:
    return f'<ul class="mk-items">{"".join(rows)}</ul>'


def sec(title: str, body: str, head_action: str = "") -> str:
    act = f'<div class="mk-sec__act">{head_action}</div>' if head_action else ""
    return (f'<section class="mk-sec"><div class="mk-sec__head"><h2 class="mk-sec__title">{esc(title)}</h2>{act}</div>'
            f'{body}</section>')


def pane(group: str, title: str, body: str, actions: str = "") -> str:
    act = f'<div class="mk-pane__actions">{actions}</div>' if actions else ""
    return (f'<div class="mk-pane"><header class="mk-pane__head">'
            f'<a class="jds-iconbtn mk-back" href="#" data-back aria-label="All settings">{icon("ARROW_LEFT", 18)}</a>'
            f'<div class="mk-pane__titles"><p class="jds-eyebrow">{esc(group)}</p>'
            f'<h1 class="mk-pane__title">{esc(title)}</h1></div>{act}</header>{body}</div>')


# Panes. Each returns {state: html}; "default" is required.

def p_profile() -> dict:
    def build(name_status: str = "", toast_html: str = "") -> str:
        body = sec("Name and time", "".join([
            row("Display name", inp("Alex Morgan", "Display name") + btn("Save"), name_status),
            row("Time zone", sel("London (GMT)", "Time zone")),
            row("Clock", seg(["24 hour", "12 hour"], "24 hour", "Clock")),
            row("Language and region", sel("English (United Kingdom)", "Language and region")),
        ]))
        body += sec("Where you're signed in", items([
            item("This computer", "Desktop app · now", lead=icon("MONITOR", 18)),
            item("Phone", "Browser · 2 hours ago", btn("Sign out", "quiet"), lead=icon("SMARTPHONE", 18)),
        ]), btn("Sign out everywhere else", "quiet"))
        return pane("You", "Profile", body) + toast_html
    return {
        "default": build(),
        "saving": build(st("working", "Saving")),
        "saved": build(st("done", "Saved")),
        "settled": build(st("settled", "Saved", time="11:02")),
        "failed": build(st("failed", "Name is too long. Use 60 characters or fewer.",)),
        "toast": build(st("settled", "Saved", time="11:02"),
                       toast("ready", "Backups moved", "40 backups are now on Backups drive.", "Open backups")),
    }


def p_appearance() -> dict:
    themes = "".join(
        f'<button type="button" class="mk-theme{" is-active" if active else ""}" aria-pressed="{"true" if active else "false"}">'
        f'<span class="mk-theme__swatch mk-theme__swatch--{key}"></span><span class="mk-theme__name">{esc(name)}</span></button>'
        for key, name, active in [("park", "Park Press", True), ("classic", "Classic", False), ("custom", "Custom", False)])
    body = sec("Theme", f'<div class="mk-themes">{themes}</div>')
    body += sec("Colour mode", row("Mode", seg(["Light", "Dark", "Match device"], "Match device", "Colour mode"),
                                   st("settled", "Saved", time="10:41")))
    return {"default": pane("You", "Appearance", body)}


def p_assistant() -> dict:
    told = ("You are Moss, this person's personal assistant. Modules installed: Tasks, Calendar, "
            "Notes, Briefings. How to work: act through the app; ask before deleting or sending outside.")

    def build(instr_status: str = "", yolo: bool = False, yolo_status: str = "", overlay: str = "") -> str:
        body = sec("Name and voice", "".join([
            row("Assistant name", inp("Moss", "Assistant name") + btn("Save")),
            row("Answers", seg(["Brief", "Balanced", "Detailed"], "Balanced", "Answer length"),
                st("settled", "Saved", time="09:15")),
        ]))
        body += sec("Standing instructions", "".join([
            row("What Moss is told", f'<details class="mk-told"><summary>Show</summary><p>{esc(told)}</p></details>'),
            row("Your instructions",
                '<textarea class="jds-textarea mk-textarea" aria-label="Your instructions" rows="4">'
                'Keep replies short. Use British spelling. Remind me about school pickups at 15:00.</textarea>'
                + btn("Save"), instr_status),
        ]))
        body += sec("Approvals", row("Auto-approve actions", sw(yolo, "On" if yolo else "Off"), yolo_status))
        return pane("You", "Assistant", body) + overlay
    confirm = dialog("Turn on auto-approve?", "Moss runs changes without asking. Deleting and sending outside still ask.",
                     "", btn("Cancel", "quiet") + btn("Turn on", "danger"))
    return {
        "default": build(),
        "saved": build(st("done", "Instructions saved. Moss uses them from the next message.")),
        "confirm": build(overlay=confirm),
        "yolo-on": build(st("settled", "Saved", time="08:50"), True, st("done", "Auto-approve on")),
    }


def p_notifications() -> dict:
    def build(digest_status: str = "") -> str:
        body = sec("In Moss", row("How often Moss speaks up", seg(["Quiet", "Balanced", "Proactive"], "Balanced", "Push level"),
                                  st("settled", "Saved", time="Mon")))
        body += sec("Email digest", "".join([
            row("Email digest", sw(True, "On"), digest_status),
            row("How often", seg(["Daily", "Weekly"], "Daily", "Digest frequency")),
            row("Time", sel("07:00", "Digest time")),
            row("Send to", sel("alex@example.com", "Digest address")),
            row("Last digest", '<span class="mk-plain">Today 07:00</span>' + btn("Send one now", "quiet")),
        ]))
        return pane("You", "Alerts", body)
    return {
        "default": build(),
        "unknown": build(st("unknown", "Couldn't confirm", "Check again")),
        "sent": build(st("done", "Digest sent to alex@example.com")),
    }


def p_data() -> dict:
    def build(export: str, overlay: str = "") -> str:
        body = sec("Export", row("Your data", export))
        body += sec("Delete account", row("Delete account", btn("Delete account", "danger")))
        return pane("You", "Your data", body) + overlay
    typed = dialog("Delete your account?", "Your notes, tasks and chats are removed from this server.",
                   '<div class="jds-field"><label class="jds-label">Type DELETE to confirm</label>'
                   + inp("DELE", "Type DELETE to confirm") + "</div>",
                   btn("Cancel", "quiet") + btn("Delete account", "danger", disabled=True))
    return {
        "default": build(btn("Prepare export", "primary")),
        "building": build(btn("Prepare export", disabled=True) + progress(2, 5, "Building your archive")),
        "ready": build(btn("Download", "primary", ic="DOWNLOAD") + st("done", "Ready until tomorrow 11:02")),
        "delete": build(btn("Prepare export", "primary"), typed),
    }


def p_activity() -> dict:
    rows = [item("Chat answer", "11:05 · Claude Sonnet 5.5 · 3.2 s"),
            item("Morning briefing", "07:00 · Claude Haiku 5.5 · 6.8 s"),
            item("Task sorted", "Yesterday 18:12 · Claude Haiku 5.5 · 0.9 s"),
            item("Chat answer", "Yesterday 17:40 · Claude Sonnet 5.5 · 4.1 s")]
    body = sec("Model calls", items(rows), seg(["All", "Chat", "Jobs"], "All", "Filter"))
    return {"default": pane("You", "Activity", body)}


def p_whatsnew() -> dict:
    body = sec("16 December", items([
        item("Approve a batch at once", "Added"),
        item("Stop works while an approval is waiting", "Fixed")]))
    body += sec("12 December", items([item("Backups run every night", "Added"),
                                      item("Faster module installs", "Changed")]))
    return {"default": pane("You", "What's new", body)}


def p_ai() -> dict:
    body = sec("Providers", items([
        item("Claude", "Signed in", ind("Ready", "ready"), lead=icon("CPU", 18)),
        item("Codex", "Signed in", ind("Ready", "ready"), lead=icon("CPU", 18)),
        item("API key", "Not set", btn("Add"), lead=icon("CPU", 18))]), btn("Add a provider", "quiet", ic="PLUS"))
    body += sec("Models", "".join([
        row("Chat", sel("Claude Sonnet 5.5", "Chat model"), st("settled", "Saved", time="Dec 12")),
        row("Fast jobs", sel("Claude Haiku 5.5", "Fast model")),
        row("Web search", sel("Built-in search", "Web search")),
    ]))
    body += sec("Auto-approve", "".join([
        row("For this server", sw(True, "On")),
        row("Who can use it", '<span class="mk-plain">Alex Morgan, Jamie Cole</span>' + btn("Change", "quiet")),
    ]))
    return {"default": pane("This server", "AI", body)}


def p_people() -> dict:
    def build(jamie: str = "", overlay: str = "", pending: bool = True, pend_status: str = "") -> str:
        members = [item("Alex Morgan", "Owner · alex@example.com", lead=icon("USER", 18)),
                   item("Jamie Cole", "Member · jamie@example.com",
                        btn("Make admin", "quiet") + btn("Remove", "quiet"), lead=icon("USER", 18))]
        body = sec("Members", items(members) + jamie)
        pend = items([item("Sam Lee", "Asked 2 days ago", btn("Reject", "quiet") + btn("Approve", "primary"),
                           lead=icon("USER", 18))]) if pending else ""
        body += sec("Waiting for approval", pend + pend_status)
        body += sec("Sign-ups", "".join([
            row("New sign-ups", sw(True, "Allowed")),
            row("New accounts", seg(["Need approval", "Join straight away"], "Need approval", "New accounts")),
        ]))
        return pane("This server", "People", body) + overlay
    remove = dialog("Remove Jamie Cole?", "Jamie is signed out everywhere and loses access to this server.",
                    '<div class="jds-field"><label class="jds-label">Type Jamie Cole to confirm</label>'
                    + inp("Jamie Cole", "Type the name to confirm") + "</div>",
                    btn("Cancel", "quiet") + btn("Remove", "danger"))
    return {
        "default": build(),
        "approved": build(pending=False, pend_status=st("done", "Sam Lee approved. They can sign in now.")),
        "remove": build(overlay=remove),
    }


def p_modules() -> dict:
    def build(status: str = "", on: bool = True) -> str:
        def mod(name: str, version: str, auto: bool, st_html: str = "") -> str:
            return (f'<li class="mk-mod"><div class="mk-item__text"><span class="mk-item__main">{esc(name)}</span>'
                    f'<span class="mk-item__meta">{esc(version)}</span></div>'
                    f'<div class="mk-mod__controls">{sw(auto, "Automatic updates")}{sw(True, "On for everyone")}</div>'
                    f'{st_html}</li>')
        mods = (mod("Tasks", "1.8.2", True) + mod("Calendar", "2.1.0", on, status)
                + mod("Finance", "0.9.4", False) + mod("News", "1.2.0", True))
        body = sec("Installed", f'<ul class="mk-items">{mods}</ul>',
                   btn("Sources", "quiet") + btn("Install from file", "quiet"))
        return pane("This server", "Modules", body)
    return {
        "default": build(),
        "saved": build(st("done", "Calendar updates automatically"), True),
        "failed": build(st("failed", "Couldn't change Calendar. The server is restarting.", "Retry"), False),
    }


def p_sharing() -> dict:
    def build(on: bool, share_status: str = "", log_status: str = "", busy: bool = False) -> str:
        rows = row("Share on your network", sw(on, "On" if on else "Off", busy), share_status)
        if on:
            rows += row("Address", '<span class="mk-plain">https://192.0.2.10:8443</span>' + badge("Trusted", "pine"))
            rows += row("Firewall", ind("Allowed", "ready"))
        body = sec("Network", rows)
        body += sec("Logs", row("Detailed logging", sw(False, "Off"), log_status))
        return pane("This server", "Sharing", body)
    return {
        "default": build(True),
        "off": build(False),
        "working": build(True, st("working", "Waiting for your firewall"), busy=True),
        "on": build(True, st("done", "Sharing on. Other devices can reach Moss at this address.")),
        "failed": build(False, st("failed", "Your firewall blocked Moss. Allow it in your firewall settings.", "Retry")),
        "log-saved": build(True, log_status=st("done", "Detailed logging off")),
    }


BACKUPS = [("Today 03:00", "1.2 GB"), ("Yesterday 03:00", "1.2 GB"), ("Sunday 03:00", "1.1 GB")]


def p_backups() -> dict:
    def build(folder: str = "/Volumes/Archive/Moss", folder_status: str = "", sched_status: str = "",
              overlay: str = "", change_disabled: bool = False) -> str:
        list_rows = [item(when, size, btn("Restore", "quiet"), lead=icon("ARCHIVE", 18)) for when, size in BACKUPS]
        body = sec("Recent backups", items(list_rows))
        body += sec("Settings", "".join([
            row("Folder", f'<span class="mk-plain">{esc(folder)}</span>' + btn("Change", disabled=change_disabled), folder_status),
            row("Schedule", sel("Daily at 03:00", "Schedule"), sched_status),
            row("Keep", '<span class="mk-plain">7 daily, 4 weekly</span>'),
            row("Recovery key", '<span class="mk-plain">In the desktop app</span>'),
        ]))
        return pane("This server", "Backups", body, btn("Back up now", "primary")) + overlay

    def picker(app: bool, value: str = "", status: str = "", invalid: bool = False) -> str:
        if app:
            field = ('<div class="mk-row__inline">' + f'<span class="mk-plain">{esc(value or "No folder chosen")}</span>'
                     + btn("Choose folder", ic="FOLDER") + "</div>")
        else:
            field = ('<div class="jds-field"><label class="jds-label">Folder path</label>'
                     + inp(value, "Folder path", invalid) + "</div>")
        return dialog("Change backup folder", "", field + status,
                      btn("Cancel", "quiet") + btn("Continue", "primary", disabled=not value or invalid))
    confirm = dialog("Move 40 backups?", "From /Volumes/Archive/Moss to /Volumes/Backups/Moss. 3.2 GB.",
                     "", btn("Cancel", "quiet") + btn("Move backups", "primary"))
    new = "/Volumes/Backups/Moss"
    return {
        "default": build(),
        "pick-app": build(overlay=picker(True, new, st("done", "Folder is empty. 410 GB free."))),
        "pick-browser": build(overlay=picker(False, new)),
        "checking": build(overlay=picker(False, new, st("working", "Checking the folder"))),
        "check-failed": build(overlay=picker(False, "/Volumes/Backup/Moss",
                                             st("failed", "Folder not found."), True)),
        "confirm": build(overlay=confirm),
        "moving": build(folder_status=progress(12, 40, "Moving backups. 12 of 40"), change_disabled=True),
        "moved": build(new, st("done", "Backups now go to /Volumes/Backups/Moss. 40 moved.")),
        "settled": build(new, st("settled", "Changed", time="11:02")),
        "failed": build(folder_status=st("failed", "Not enough space on Backups. Still using the old folder.", "Retry")),
        "schedule-saved": build(sched_status=st("done", "Backups run daily at 03:00")),
    }


def p_updates() -> dict:
    def build(version: str, check: str, health: bool = True) -> str:
        body = sec("Version", row("Moss", version, check))
        if health:
            body += sec("Health", "".join([
                row("Database", ind("Working", "ready")),
                row("Background jobs", ind("Running", "ready")),
                row("Disk", ind("41% used", "ready")),
            ]))
        return pane("This server", "Updates", body)
    up = f'<span class="mk-plain">0.9.4</span>{badge("Up to date", "pine")}' + btn("Check now")
    ready = f'<span class="mk-plain">0.9.4</span>{badge("0.9.5 is ready", "amber")}' + btn("Install and restart", "primary")
    return {
        "default": build(up, st("settled", "Checked", time="10:58")),
        "checking": build(f'<span class="mk-plain">0.9.4</span>' + btn("Check now", disabled=True),
                          st("working", "Checking for updates")),
        "ready": build(ready, st("done", "Found 0.9.5")),
        "installing": build(f'<span class="mk-plain">0.9.4</span>',
                            steps([("Downloaded", "done"), ("Checked the signature", "done"),
                                   ("Installing", "now"), ("Restarting Moss", "next")])),
        "failed": build(up, st("failed", "Couldn't reach the update server.", "Retry")),
    }


def p_devices() -> dict:
    def build(status: str = "") -> str:
        rows = [item("Alex's phone", "Browser · Alex · 2 min ago", btn("Remove", "quiet"), icon("SMARTPHONE", 18)),
                item("Kitchen laptop", "Desktop app · Jamie · yesterday", btn("Remove", "quiet"), icon("MONITOR", 18)),
                item("Trail Marker", "Mac · Alex · today", btn("Remove", "quiet"), icon("MONITOR", 18)),
                item("Meeting ring", "Recorder · Alex · Monday", btn("Remove", "quiet"), icon("MIC", 18))]
        return pane("This server", "Devices", sec("Linked", items(rows) + status),
                    btn("Link a device", "primary", ic="PLUS"))
    return {"default": build(),
            "removed": build(st("done", "Kitchen laptop removed. It is signed out."))}


def p_log() -> dict:
    rows = [item("Alex changed the backup folder", "11:02"),
            item("Sam Lee was approved", "10:40"),
            item("Moss updated to 0.9.4", "Yesterday 03:10"),
            item("Jamie linked Kitchen laptop", "Yesterday 18:22")]
    return {"default": pane("This server", "Server log", sec("Recent", items(rows)))}


def p_desktop() -> dict:
    def build(status: str = "", login: bool = True) -> str:
        body = sec("This computer", "".join([
            row("Start Moss at login", sw(login, "On" if login else "Off"), status),
            row("Update automatically", sw(True, "On")),
            row("Desktop notifications", sw(True, "On") + btn("Send test", "quiet")),
            row("Disk encryption", badge("On", "pine")),
        ]))
        body += sec("Recovery key", row("Recovery key", btn("Show") + btn("Check your key", "quiet")))
        return pane("This computer", "Desktop", body, btn("Quit app", "quiet"))
    return {"default": build(),
            "saved": build(st("done", "Moss starts when you log in"))}


def p_servers() -> dict:
    def build(status: str = "") -> str:
        rows = [item("This computer", "Running · 0.9.4", btn("Stop", "quiet") + btn("Open", "primary"), icon("MONITOR", 18)),
                item("Office server", "https://198.51.100.7:8443", btn("Remove", "quiet") + btn("Switch"), icon("SERVER", 18))]
        return pane("This computer", "Servers", sec("Servers", items(rows) + status), btn("Add a server", "primary", ic="PLUS"))
    return {"default": build(),
            "stopping": build(st("working", "Stopping Moss")),
            "stopped": build(st("done", "Moss is stopped. Press Start to run it again."))}


# Navigation, in spec section 4.2 order. Admin-only panes carry admin=True.

GROUPS = [
    ("you", "You", [("profile", "Profile", "USER", p_profile, False),
                    ("appearance", "Appearance", "PALETTE", p_appearance, False),
                    ("assistant", "Assistant", "SPARKLES", p_assistant, False),
                    ("notifications", "Alerts", "BELL", p_notifications, False),
                    ("data", "Your data", "DOWNLOAD", p_data, False),
                    ("activity", "Activity", "ACTIVITY", p_activity, False),
                    ("whatsnew", "What's new", "STAR", p_whatsnew, False)]),
    ("server", "This server", [("ai", "AI", "CPU", p_ai, True),
                               ("people", "People", "USERS", p_people, True),
                               ("modules", "Modules", "PACKAGE", p_modules, True),
                               ("sharing", "Sharing", "WIFI", p_sharing, True),
                               ("backups", "Backups", "ARCHIVE", p_backups, True),
                               ("updates", "Updates", "REFRESH_CW", p_updates, True),
                               ("devices", "Devices", "SMARTPHONE", p_devices, False),
                               ("log", "Server log", "LIST", p_log, True)]),
    ("computer", "This computer", [("desktop", "Desktop", "MONITOR", p_desktop, False),
                                   ("servers", "Servers", "SERVER", p_servers, False)]),
]


def settings_nav() -> str:
    out = []
    for key, label, panes in GROUPS:
        links = "".join(
            f'<a class="set2__navitem mk-navitem" href="settings.html?pane={slug}" data-pane="{slug}"'
            f'{" data-admin" if admin else ""}>{icon(ic, 17, "ic")}<span class="lbl">{esc(name)}</span>'
            f'<span class="mk-navitem__chev">{icon("CHEVRON_RIGHT", 16)}</span></a>'
            for slug, name, ic, _, admin in panes)
        out.append(f'<div class="mk-navgroup" data-group="{key}"><p class="set2__navgroup mk-navgroup__label">{esc(label)}</p>{links}</div>')
    search = (f'<div class="mk-search">{icon("SEARCH", 16)}<input class="jds-input" aria-label="Search settings" '
              f'placeholder="Search settings" /></div>')
    return f'<nav class="mk-set__nav" aria-label="Settings">{search}{"".join(out)}</nav>'


RAIL = [("HOUSE", "Today"), ("SQUARE_CHECK_BIG", "Tasks"), ("CALENDAR_DAYS", "Calendar"),
        ("MIC", "Meetings"), ("NEWSPAPER", "News"), ("BELL", "Notifications"), ("PACKAGE", "Modules")]


def frame() -> str:
    nav = "".join(f'<a href="#" class="module-link" title="{label}">{icon(ic, 17)}'
                  f'<span class="module-link__label">{label}</span></a>' for ic, label in RAIL)
    return f"""<div class="app-frame" data-nav="expanded">
<aside id="moss-main-navigation" class="sidebar">
<div class="brand-row"><div class="brand-lockup"><span class="brand-mark">{brand(24)}</span><span class="brand-wordmark">Moss</span></div>
<span class="nav-collapse"><button type="button" class="jds-iconbtn" aria-label="Collapse navigation">{icon("CHEVRONS_LEFT")}</button></span></div>
<nav class="module-nav" aria-label="Main"><div class="nav-group">{nav}</div></nav>
<div class="rail-foot"><div class="jds-menu jds-menu--content shell-account-menu">
<button type="button" class="jds-menu__trigger jds-menu__trigger--content mk-account" aria-label="Alex Morgan, account and settings">
<span class="jds-avatar jds-avatar--sm" aria-hidden="true">A</span><span class="jds-usermenu__id"><span class="jds-usermenu__nm">Alex Morgan</span></span>
{icon("CHEVRON_UP", 16)}</button></div></div>
</aside>
<div class="workspace-area">
<header class="topbar">
<button aria-label="Open navigation" class="icon-button mobile-only" type="button">{icon("MENU", 20)}</button>
<div class="topbar-titles"><div class="topbar-title-row"><span class="topbar-title">Settings</span></div></div>
<div class="topbar-actions"><button aria-label="Open Moss" class="icon-button" type="button">{icon("MESSAGE_SQUARE", 19)}</button></div>
</header>
<div class="workspace-body">
<main class="content-surface"><div class="mk-set" data-view="pane">{settings_nav()}<div class="mk-set__pane"></div></div></main>
</div>
</div>
</div>"""


SETTINGS_JS = """
const params = new URLSearchParams(location.search);
const pane = params.get("pane") || "profile";
const state = params.get("state") || "default";
const who = params.get("who") || "admin";
const host = params.get("host") || "app";
const q = (s) => document.querySelector(s);
const phone = matchMedia("(max-width: 720px)").matches;
const shown = pane === "index" && !phone ? "profile" : pane;
const tpl = document.getElementById("t-" + shown + "-" + state) || document.getElementById("t-" + shown + "-default");
q(".mk-set__pane").innerHTML = tpl ? tpl.innerHTML : "";
q(".mk-set").dataset.view = pane === "index" ? "index" : "pane";
const keep = "&who=" + who + "&host=" + host;
document.querySelectorAll(".mk-navitem").forEach((a) => {
  a.href += keep;
  if (a.dataset.pane === shown && !(phone && pane === "index")) {
    a.classList.add("is-active");
    a.setAttribute("aria-current", "page");
  }
  if (who === "member" && a.hasAttribute("data-admin")) a.remove();
});
if (host === "browser") q('[data-group="computer"]').remove();
const back = q("[data-back]");
if (back) back.href = "settings.html?pane=index" + keep;
"""


# CSS pruning: keep rules whose selectors only name classes the mockups use.

def strip_comments(css: str) -> str:
    return re.sub(r"/\*.*?\*/", "", css, flags=re.S)


def blocks(css: str):
    i, n = 0, len(css)
    while i < n:
        j = i
        while j < n and css[j] not in "{;":
            j += 1
        if j >= n:
            return
        prelude = css[i:j].strip()
        if css[j] == ";":
            yield prelude, None
            i = j + 1
            continue
        depth, k = 1, j + 1
        while k < n and depth:
            if css[k] == "{":
                depth += 1
            elif css[k] == "}":
                depth -= 1
            k += 1
        yield prelude, css[j + 1:k - 1]
        i = k


def split_selectors(prelude: str) -> list:
    parts, depth, cur = [], 0, ""
    for ch in prelude:
        if ch in "([":
            depth += 1
        elif ch in ")]":
            depth -= 1
        if ch == "," and depth == 0:
            parts.append(cur)
            cur = ""
        else:
            cur += ch
    parts.append(cur)
    return [p.strip() for p in parts if p.strip()]


def prune(css: str, used: set) -> str:
    out = []
    for prelude, body in blocks(css):
        if body is None:
            if not prelude.startswith("@import"):
                out.append(prelude + ";")
        elif prelude.startswith(("@media", "@supports", "@layer", "@container")):
            inner = prune(body, used)
            if inner.strip():
                out.append(f"{prelude}{{{inner}}}")
        elif prelude.startswith(("@keyframes", "@font-face", "@property", "@page")):
            out.append(f"{prelude}{{{body}}}")
        else:
            keep = [s for s in split_selectors(prelude)
                    if set(re.findall(r"\.([A-Za-z_][\w-]*)", s)) <= used]
            if keep:
                out.append(f"{', '.join(keep)}{{{body.strip()}}}")
    return "\n".join(out)


def inline_fonts(css: str) -> str:
    fonts = ROOT / "apps/web/public"

    def data(match: re.Match) -> str:
        path = fonts / match.group(1).lstrip("/")
        if not path.exists():
            return "none"
        encoded = base64.b64encode(path.read_bytes()).decode()
        return f'url("data:font/woff2;base64,{encoded}")'

    css = re.sub(r'url\("(/fonts/[^"]+\.woff2)"\)', data, css)
    return re.sub(r'url\("/textures/[^"]+"\)', "none", css)


def defined_classes(css: str) -> set:
    return set(re.findall(r"\.([A-Za-z_][\w-]*)", strip_comments(css)))


# Pages.

# Viewer chrome for the board pages only; not part of the proposed product UI.
BOARD_CSS = """
:root { color-scheme: light; --ink: #282c25; --muted: #5d6257; --rule: #d9d4c7; --paper: #f2eee4; }
* { box-sizing: border-box; }
body { margin: 0; padding: 24px 28px 48px; background: var(--paper); color: var(--ink);
  font-family: "Helvetica Neue", Helvetica, system-ui, -apple-system, "Segoe UI", Arial, sans-serif; }
h1 { margin: 0 0 4px; font-size: 26px; }
h2 { margin: 32px 0 12px; padding-top: 12px; border-top: 1px solid var(--rule); font-size: 18px; }
h3 { margin: 0 0 8px; font-size: 14px; font-weight: 600; color: var(--muted); }
a { color: #2f5d43; font-weight: 600; text-underline-offset: 4px; }
nav { display: flex; flex-wrap: wrap; gap: 8px 20px; font-size: 15px; }
.desktop { display: grid; gap: 24px; }
.phones { display: flex; flex-wrap: wrap; gap: 24px; }
figure { margin: 0; }
figcaption { margin: 0 0 8px; font-size: 14px; color: var(--muted); }
figcaption a { font-weight: 600; }
iframe { display: block; border: 1px solid var(--rule); border-radius: 10px; background: #fff; }
.d { width: 1280px; height: 820px; }
.p { width: 390px; height: 820px; border-radius: 28px; }
.index { list-style: none; padding: 0; line-height: 1.9; font-size: 16px; }
.index span { color: var(--muted); font-weight: 400; }
"""


def page(title: str, head: str, body: str) -> str:
    return (f'<!doctype html>\n<html lang="en" data-theme="light" data-color-mode="light">\n<head>\n'
            f'<meta charset="utf-8" />\n<meta name="viewport" content="width=device-width, initial-scale=1" />\n'
            f'<title>{esc(title)}</title>\n{head}\n</head>\n<body>\n{body}\n</body>\n</html>\n')


def all_states() -> dict:
    out = {}
    for _, _, panes in GROUPS:
        for slug, _, _, fn, _ in panes:
            for state, markup in fn().items():
                out[f"{slug}-{state}"] = markup
    return out


def settings_page(css: str, states: dict) -> str:
    templates = "\n".join(f'<template id="t-{key}">{markup}</template>' for key, markup in states.items())
    return page("Moss Settings mockup", f"<style>\n{css}\n</style>",
                f"{frame()}\n{templates}\n<script>{SETTINGS_JS}</script>")


# Boards: (query, caption, show on phone).

BOARDS = [
    ("layout", "Settings layout and navigation", "One page, three groups. Admin panes hide from members; This computer shows only in the desktop app.", [
        ("pane=profile", "Admin in the desktop app", True),
        ("pane=index", "Phone opens on the list of settings", True),
        ("pane=profile&who=member&host=browser", "Member in a browser: no admin panes, no This computer", True),
    ]),
    ("confirmations", "Confirmation on every action", "Every action says it worked, or why not, at the control the person used.", [
        ("pane=profile&state=saving", "1. Working: shown within 300 ms, at the control", True),
        ("pane=profile&state=saved", "2. Done: a short line says what changed", True),
        ("pane=profile&state=settled", "3. Settled: a quiet time stays until the next change", True),
        ("pane=profile&state=failed", "4. Failed: the reason in plain words, with Retry", True),
        ("pane=notifications&state=unknown", "5. Unknown: the server did not answer, so Check again", True),
        ("pane=sharing&state=failed", "6. Failed switch: goes back to what the server holds", True),
        ("pane=modules&state=saved", "7. Switch saved: no more silent flips", True),
        ("pane=updates&state=installing", "8. Long action: steps, page stays usable", True),
        ("pane=profile&state=toast", "9. Toast only after leaving the place of the action", True),
        ("pane=people&state=remove", "10. Destructive: confirm first, then the same rule", True),
    ]),
    ("backup-folder", "Backup folder change", "Ben's case. Every step shows what is happening.", [
        ("pane=backups", "Before", True),
        ("pane=backups&state=pick-app", "Desktop app: the computer's folder picker, checked at once", True),
        ("pane=backups&state=pick-browser", "Browser: a typed path", True),
        ("pane=backups&state=checking", "Checking the folder before anything moves", True),
        ("pane=backups&state=check-failed", "Bad folder: said in the dialog, nothing moves", True),
        ("pane=backups&state=confirm", "Confirm: what moves, from where, to where", True),
        ("pane=backups&state=moving", "Moving: a count, the rest of the page still works", True),
        ("pane=backups&state=moved", "Done", True),
        ("pane=backups&state=settled", "Later", True),
        ("pane=backups&state=failed", "Failed: old folder still in use", True),
        ("pane=backups&state=schedule-saved", "Schedule change confirmed", True),
    ]),
    ("you", "You", "Settings each person has for themselves.", [
        ("pane=profile", "Profile", True),
        ("pane=appearance", "Appearance", True),
        ("pane=assistant", "Assistant: name, answers, standing instructions, auto-approve", True),
        ("pane=assistant&state=saved", "Assistant: instructions saved", False),
        ("pane=assistant&state=confirm", "Assistant: turning on auto-approve asks first", False),
        ("pane=notifications", "Alerts: push level and email digest", True),
        ("pane=data", "Your data: export and delete", True),
        ("pane=data&state=building", "Your data: export building", False),
        ("pane=data&state=delete", "Your data: delete asks for typed confirmation", False),
        ("pane=activity", "Activity: model calls", True),
        ("pane=whatsnew", "What's new", True),
    ]),
    ("server", "This server", "Admin settings for the server Moss runs on. Members see Devices only.", [
        ("pane=ai", "AI", True),
        ("pane=people", "People", True),
        ("pane=people&state=approved", "People: approval confirmed", False),
        ("pane=modules", "Modules", True),
        ("pane=sharing", "Sharing", True),
        ("pane=sharing&state=working", "Sharing: waiting for the firewall", False),
        ("pane=sharing&state=on", "Sharing: turned on", False),
        ("pane=backups", "Backups, inside the app frame", True),
        ("pane=updates", "Updates: check now and health", True),
        ("pane=updates&state=ready", "Updates: ready to install", False),
        ("pane=devices", "Devices: every linked phone, computer and recorder", True),
        ("pane=devices&state=removed", "Devices: removed", False),
        ("pane=log", "Server log", True),
    ]),
    ("computer", "This computer", "Desktop app only. Hidden in a browser.", [
        ("pane=desktop", "Desktop", True),
        ("pane=desktop&state=saved", "Desktop: switch confirmed", True),
        ("pane=servers", "Servers", True),
        ("pane=servers&state=stopped", "Servers: Moss stopped", False),
    ]),
]


def board(slug: str, name: str, lede: str, shots: list) -> str:
    nav = " ".join(f'<a href="{s}.html">{esc(n)}</a>' for s, n, _, _ in BOARDS if s != slug)

    def fig(query: str, label: str, cls: str) -> str:
        return (f'<figure><figcaption>{esc(label)} · <a href="settings.html?{query}">open</a></figcaption>'
                f'<iframe class="{cls}" loading="lazy" title="{esc(label)}" src="settings.html?{query}"></iframe></figure>')
    desk = "".join(fig(q, label, "d") for q, label, _ in shots)
    phone = "".join(fig(q, label, "p") for q, label, on in shots if on)
    body = (f'<p><a href="index.html">All boards</a></p><h1>{esc(name)}</h1><p>{esc(lede)}</p><nav>{nav}</nav>'
            f'<h2>Desktop</h2><div class="desktop">{desk}</div>'
            f'<h2>Phone</h2><div class="phones">{phone}</div>')
    return page(f"{name} - Moss Settings mockups", f"<style>{BOARD_CSS}</style>", body)


def index() -> str:
    items_html = "".join(f'<li><a href="{slug}.html">{esc(name)}</a> <span>{esc(lede)}</span></li>'
                         for slug, name, lede, _ in BOARDS)
    body = (f'<h1>Rust Moss Settings and confirmations</h1><p>Mockups for the design spec. '
            f'<a href="settings.html">Open the Settings page</a> and click around.</p><ul class="index">{items_html}</ul>')
    return page("Rust Moss Settings - mockups", f"<style>{BOARD_CSS}</style>", body)


def main() -> None:
    own = (HERE / "mockups.css").read_text()
    states = all_states()
    markup = frame() + "".join(states.values())
    used = set()
    for attr in re.findall(r'class="([^"]*)"', markup):
        used.update(attr.split())
    used |= {"is-active"}
    shipped = prune(strip_comments(shell_css()), used)

    # Hooks with no style of their own: shipped icon hooks and the nav icon hook.
    hooks = {"lucide", "ic", "lbl"}
    missing = sorted(c for c in used - hooks if not c.startswith("lucide-")
                     and c not in defined_classes(shipped) | defined_classes(own))
    if missing:
        sys.exit("Classes with no style anywhere: " + ", ".join(missing))
    css = inline_fonts(shipped) + "\n" + own
    pages = {"settings.html": settings_page(css, states), "index.html": index()}
    pages.update({f"{slug}.html": board(slug, name, lede, shots) for slug, name, lede, shots in BOARDS})
    for name, text in pages.items():
        (HERE / name).write_text(text)
    if len(sys.argv) > 1:
        dest = Path(sys.argv[1])
        dest.mkdir(parents=True, exist_ok=True)
        for name in pages:
            shutil.copy(HERE / name, dest / name)
    print(f"Built {len(pages)} pages, settings.html {len(pages['settings.html']) // 1024} KB, "
          f"{len(states)} states")


if __name__ == "__main__":
    main()
