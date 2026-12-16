#!/usr/bin/env python3
"""Builds the static chat drawer mockups for the "Moss chat like Claude Code" spec.

Usage: python3 build.py [publish-dir]

Writes index.html, one board page per piece and chat.html into this folder. chat.html is the
Rust shell frame and chat drawer, using the shipped shell stylesheet (pruned to the classes the
mockups use) and the shipped icons, with Archivo inlined. Every page is self-contained HTML, so
the folder works from a checkout and from a link server that only serves .html files.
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
        subprocess.run([sys.executable, str(SHELL / "assets/build-assets.py"), out], check=True)
        return (Path(out) / "app.css").read_text()


def rust_icons() -> dict:
    src = (SHELL / "ui/src/icons.rs").read_text()
    found = re.findall(r'pub const ([A-Z0-9_]+): &str =\s*r(#+)"(.*?)"\2;', src, re.S)
    return {name: body for name, _, body in found}


ICONS = rust_icons()
# Lucide shapes the shell does not ship yet.
ICONS.update({
    "STOP": '<rect x="6" y="6" width="12" height="12" rx="1.5"></rect>',
    "UNDO": '<path d="M9 14 4 9l5-5"></path><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"></path>',
    "ARROW_UP_RIGHT": '<path d="M7 7h10v10"></path><path d="M7 17 17 7"></path>',
    "ALERT": '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"></path><path d="M12 9v4"></path><path d="M12 17h.01"></path>',
    "CHEVRON_DOWN": '<path d="m6 9 6 6 6-6"></path>',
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


# Thread pieces. Existing markup copies chat.rs and chat_cards.rs.

def esc(text: str) -> str:
    return html.escape(text, quote=True)


def me(text: str) -> str:
    return (f'<div class="chatd-msg chatd-msg--me"><div><div class="chatd-bubble">{esc(text)}</div>'
            f'</div></div>')


def moss(body: str) -> str:
    return (f'<div class="chatd-msg"><span class="chatd-msg__av">{brand(14)}</span>'
            f'<div class="chatd-bubble"><div class="chatd-md">{body}</div></div></div>')


LOADING_BAR = re.search(r'const LOADING_BAR: &str = r##"(.*?)"##;',
                        (SHELL / "ui/src/chat.rs").read_text(), re.S).group(1)


def loading() -> str:
    return (f'<div class="chatd-loading" aria-live="polite" aria-label="Moss is thinking">'
            f'<span class="chatd-msg__av">{brand(14)}</span>'
            f'<svg class="chatd-loading__bar" xmlns="http://www.w3.org/2000/svg" viewBox="0 14 32 4" '
            f'fill="currentColor" preserveAspectRatio="none" aria-hidden="true">{LOADING_BAR}</svg></div>')


def step(text: str, state: str = "done", meta: str = "") -> str:
    mark = icon("CHECK", 14) if state == "done" else '<span class="chatd-spin"></span>'
    meta_html = f'<span class="chatd-step__meta">{esc(meta)}</span>' if meta else ""
    return (f'<li class="chatd-step chatd-step--{state}"><span class="chatd-step__icon">{mark}</span>'
            f'<span class="chatd-step__text">{esc(text)}</span>{meta_html}</li>')


def steps(items: list) -> str:
    return f'<ol class="chatd-steps" aria-label="Steps">{"".join(items)}</ol>'


def folded(items: list, open_: bool = False, cls: str = "") -> str:
    extra = f" {cls}" if cls else ""
    return (f'<details class="chatd-peek chatd-peek--quiet{extra}"{" open" if open_ else ""}>'
            f'<summary class="chatd-peek__summary chatd-peek__summary--quiet">'
            f'<span class="chatd-peek__label">{len(items)} step{"" if len(items) == 1 else "s"}</span>'
            f'{icon("CHEVRON_DOWN", 12, "chatd-peek__chev")}</summary>'
            f'<div class="chatd-peek__body">{steps(items)}</div></details>')


def field(label: str, value: str) -> str:
    return f'<div class="action-request-field"><dt>{esc(label)}</dt><dd>{value}</dd></div>'


def change(before: str, after: str) -> str:
    return f'<span class="chatd-was">{esc(before)}</span> → {esc(after)}'


def approval(title: str, target: str, fields: list, preview: tuple = None,
             danger: bool = False) -> str:
    preview_html = ""
    if preview:
        rows, body = preview
        meta = "".join(
            f'<div class="action-request-preview__row"><dt class="action-request-preview__label">'
            f'{esc(k)}</dt><dd class="action-request-preview__value">{esc(v)}</dd></div>'
            for k, v in rows)
        preview_html = (f'<div class="action-request-preview"><dl class="action-request-preview__meta">'
                        f'{meta}</dl><p class="action-request-preview__body">{esc(body)}</p></div>')
    fields_html = f'<dl class="action-request-fields">{"".join(fields)}</dl>' if fields else ""
    approve = "jds-btn jds-btn--danger" if danger else "jds-btn jds-btn--primary"
    return (f'<div class="action-request-card" role="region" aria-label="Action request">'
            f'<div class="jds-card jds-card--pad-sm" aria-label="{esc(title)}">'
            f'<div class="action-request-stack">'
            f'<h2 class="action-request-title">{esc(title)}</h2>'
            f'<p class="action-request-target">{esc(target)}</p>'
            f'<div class="action-request-details" role="region" aria-label="Complete action details" '
            f'tabindex="0">{fields_html}{preview_html}</div>'
            f'<div class="action-request-actions">'
            f'<button type="button" class="{approve}">Approve</button>'
            f'<button type="button" class="jds-btn jds-btn--secondary">Reject</button>'
            f'</div></div></div></div>')


def outcome(text: str) -> str:
    return (f'<div class="action-request-outcome"><p class="chatd-status" role="status">'
            f'{esc(text)}</p></div>')


def done_row(fields: list) -> str:
    return (f'<div class="action-request-outcome chatd-receipt"><p class="chatd-status" role="status">Done</p>'
            f'<dl class="action-request-fields">{"".join(fields)}</dl></div>')


def receipt(status: str, note: str, was: str = "", undo: bool = True) -> str:
    undo_html = (f'<button type="button" class="jds-btn jds-btn--quiet jds-btn--sm">'
                 f'{icon("UNDO", 14)}Undo</button>') if undo else ""
    was_html = f'<p class="chatd-receipt__note chatd-was">{esc(was)}</p>' if was else ""
    return (f'<div class="action-request-outcome chatd-receipt">'
            f'<div class="chatd-receipt__head"><p class="chatd-status" role="status">{esc(status)}</p>'
            f'{undo_html}</div>{was_html}<p class="chatd-receipt__note">{esc(note)}</p></div>')


def indicator(status: str, text: str, live: bool = False) -> str:
    live_cls = " jds-indicator--live" if live else ""
    return (f'<span class="jds-indicator jds-indicator--{status}{live_cls}">'
            f'<span class="jds-indicator__dot"></span>{esc(text)}</span>')


def job(state: str, extra: str = "") -> str:
    title = "Match November receipts to card payments"
    done_steps = [
        step("Read 41 receipts from your Receipts folder"),
        step("Read 212 card payments for November"),
        step("Matched 18 receipts by amount and date"),
        step("Matched 4 more by shop name"),
    ]
    stop = (f'<button type="button" class="jds-btn jds-btn--secondary jds-btn--sm">'
            f'{icon("STOP", 13)}Stop</button>')
    if state == "running":
        head = indicator("ready", "Running · 14 min", live=True) + stop
        body = (f'<p class="chatd-job__now"><span class="chatd-spin"></span>Matching receipt 23 of 41</p>'
                f'<div class="chatd-job__meter"><span class="chatd-job__track" role="progressbar" '
                f'aria-valuemin="0" aria-valuemax="41" aria-valuenow="22">'
                f'<span class="chatd-job__fill" style="width:54%"></span></span>22 of 41</div>'
                + folded(done_steps, cls="chatd-job__steps"))
    elif state in ("long", "costly"):
        head = indicator("drift", "Running · 2 h 10 min" if state == "long" else "Running · 41 min",
                         live=True) + stop
        warn = ("Running for over 2 hours" if state == "long"
                else "Used about $6 of model time so far")
        body = (f'<div class="chatd-job__warn" role="status">{icon("ALERT", 16)}<p>{warn}</p>'
                f'<button type="button" class="jds-btn jds-btn--secondary jds-btn--sm">Keep going</button>'
                f'</div>'
                f'<p class="chatd-job__now"><span class="chatd-spin"></span>Matching receipt 31 of 41</p>'
                f'<div class="chatd-job__meter"><span class="chatd-job__track" role="progressbar" '
                f'aria-valuemin="0" aria-valuemax="41" aria-valuenow="30">'
                f'<span class="chatd-job__fill" style="width:73%"></span></span>30 of 41</div>'
                + folded(done_steps + [step("Matched 8 more by order number")], cls="chatd-job__steps"))
    elif state == "stopped":
        head = indicator("idle", "Stopped · 22 of 41")
        body = (f'<p class="chatd-job__summary">22 receipts matched before you stopped it.</p>'
                + folded(done_steps, cls="chatd-job__steps"))
    else:
        head = indicator("ready", "Done · 38 min")
        all_steps = done_steps + [step("Matched 16 more by order number"),
                                  step("Tagged 38 card payments with their receipt"),
                                  step("Listed 3 receipts with no payment")]
        body = (f'<p class="chatd-job__summary">38 of 41 matched. 3 have no payment.</p>'
                + folded(all_steps, cls="chatd-job__steps"))
    return (f'<section class="chatd-job jds-card jds-card--pad-sm" aria-label="Job: {esc(title)}">'
            f'<div class="chatd-job__stack"><div class="chatd-job__head">{head}</div>'
            f'<h2 class="chatd-job__title">{esc(title)}</h2>{body}{extra}</div></section>')


def links(items: list) -> str:
    return ('<div class="chatd-report__links">' + "".join(
        f'<a class="jds-btn jds-btn--link" href="#">{esc(t)}{icon("ARROW_UP_RIGHT", 13)}</a>'
        for t in items) + "</div>")


# Shared conversation openers.

ASK_TASKS = "Move everything I didn't finish this week to Monday, and tell me what's left on the Harbour St quote."
TASK_STEPS = [
    ("Checked what I remember about you", ""),
    ("Read your open tasks", "23"),
    ("Found 5 not done this week", ""),
    ("Moved 5 tasks to Mon 22 Dec", ""),
    ("Read the Harbour St quote notes", ""),
    ("Added the quote to Friday's plan", ""),
]
REPORT_TEXT = (
    "<p><strong>Moved 5 tasks to Mon 22 Dec and put the Harbour St quote on Friday's plan.</strong></p>"
)
REPORT_REST = (
    "<p>Left on the Harbour St quote:</p>"
    "<ul><li>Price the tiles for the second bathroom</li>"
    "<li>Confirm skip hire dates with Kev</li>"
    "<li>Add the VAT line and send it to Mrs Okafor</li></ul>"
)
STREAM_TEXT = (
    "<p><strong>Moved 5 tasks to Mon 22 Dec and put the Harbour St quote on Friday's plan.</strong></p>"
    "<p>Left on the Harbour St quote:</p>"
    "<ul><li>Price the tiles for the second bathroom</li>"
    "<li>Confirm skip hire dates<span class=\"chatd-caret\"></span></li></ul>"
)


def task_steps(upto: int, now: bool) -> list:
    items = [step(t, "done", m) for t, m in TASK_STEPS[:upto]]
    if now:
        items.append(step("Moving 5 tasks to Mon 22 Dec", "now", "3 of 5"))
    return items


EARLIER = (me("What's on tomorrow?")
           + moss("<p>Boiler service at 15:30, then the school run. Two tasks are due.</p>"))

ASK_RECEIPTS = "Go through my November receipts and match each one to a card payment. Flag any that don't match."
JOB_START = moss("<p>That will take a while, so it runs as a job. Close the chat any time.</p>")


# States. Each one is a whole thread; "expanded" opens the drawer wide on desktop.

STATES = {
    # 1. Live steps
    "steps-start": dict(thread=EARLIER + me(ASK_TASKS) + loading(), waiting=True),
    "steps-working": dict(thread=EARLIER + me(ASK_TASKS) + steps(task_steps(3, True)), waiting=True),
    "steps-streaming": dict(thread=EARLIER + me(ASK_TASKS) + steps(task_steps(6, False))
                            + moss(STREAM_TEXT), waiting=True),
    "steps-finished": dict(thread=EARLIER + me(ASK_TASKS)
                           + folded([step(t, "done", m) for t, m in TASK_STEPS])
                           + moss(REPORT_TEXT + REPORT_REST)),
    "steps-open": dict(thread=EARLIER + me(ASK_TASKS)
                       + folded([step(t, "done", m) for t, m in TASK_STEPS], open_=True)
                       + moss(REPORT_TEXT + REPORT_REST)),
    # 2. Job card
    "job-running": dict(thread=me(ASK_RECEIPTS) + JOB_START + job("running")),
    "job-long": dict(thread=me(ASK_RECEIPTS) + JOB_START + job("long")),
    "job-costly": dict(thread=me(ASK_RECEIPTS) + JOB_START + job("costly")),
    "job-stopped": dict(thread=me(ASK_RECEIPTS) + JOB_START + job("stopped")),
    "job-done": dict(thread=me(ASK_RECEIPTS) + JOB_START + job("done") + moss(
        "<p><strong>Matched 38 of 41 receipts to card payments.</strong></p>"
        + links(["Finance · November"])
        + "<p>No payment found for:</p><ul><li>Hartley's Hardware, £42.60, 3 Nov</li>"
          "<li>Parking, £6.00, 14 Nov</li><li>Corner Café, £8.40, 27 Nov</li></ul>"), expanded=True),
    # 3. Action card
    "action-send": dict(thread=me("Reply to Dana and say we'll pay invoice 1042 on Friday.") + approval(
        "Email Dana at Northside Print",
        "Send an email from your Gmail",
        [],
        ([("To", "dana@northside-print.example"), ("Subject", "Re: Invoice 1042")],
         "Hi Dana,\n\nThanks for the reminder. We'll pay invoice 1042 on Friday 19 December.\n\nBest,\nSam"))),
    "action-change": dict(thread=me("Dana's email says the boiler engineer can't do Thursday. Sort it.")
                          + moss("<p>The engineer offered Friday at 09:00.</p>") + approval(
        "Move the boiler service to Friday",
        "Change a calendar event",
        [field("Event", "Boiler service"),
         field("Starts", change("Thu 18 Dec, 15:30", "Fri 19 Dec, 09:00")),
         field("Ends", change("Thu 18 Dec, 16:30", "Fri 19 Dec, 10:00"))])),
    "action-delete": dict(thread=me("Clear out the side chats I've finished with.") + approval(
        "Delete 4 side chats",
        "Delete conversations. This can't be undone.",
        [field("Chats", "Holiday ideas<br>Boiler quotes<br>Printer setup<br>Gift list")],
        danger=True)),
    "action-approved": dict(thread=me("Dana's email says the boiler engineer can't do Thursday. Sort it.")
                            + moss("<p>The engineer offered Friday at 09:00.</p>")
                            + outcome("Approved · Move the boiler service to Friday")
                            + done_row([field("Starts", change("Thu 18 Dec, 15:30", "Fri 19 Dec, 09:00")),
                                        field("Ends", change("Thu 18 Dec, 16:30", "Fri 19 Dec, 10:00"))])
                            + moss("<p><strong>Moved the boiler service to Fri 19 Dec, 09:00.</strong></p>"
                                   + links(["Calendar · Fri 19 Dec"]))),
    # 4. Remembered note
    "note-saved": dict(thread=me("Remember that I don't take meetings before 10 on weekdays.")
                       + moss("<p>Got it.</p>")
                       + receipt("Remembered", "No meetings before 10:00 on weekdays")
                       + me("Priya's birthday is 3 March, by the way. Can you book a table somewhere for that weekend?")
                       + moss("<p>Booked Lantern Kitchen for Sat 7 March, 19:00, table for four.</p>")
                       + receipt("Remembered", "Priya, your sister. Birthday 3 March")),
    "note-updated": dict(thread=me("Remember that I don't take meetings before 10 on weekdays.")
                         + moss("<p>Got it.</p>")
                         + receipt("Remembered", "No meetings before 10:00 on weekdays")
                         + me("Actually make that 9:30.")
                         + moss("<p>Changed.</p>")
                         + receipt("Updated", "No meetings before 09:30 on weekdays",
                                 was="No meetings before 10:00 on weekdays")),
    "note-undone": dict(thread=me("Remember that I don't take meetings before 10 on weekdays.")
                        + moss("<p>Got it.</p>")
                        + receipt("Forgotten", "No meetings before 10:00 on weekdays", undo=False)),
    # 5. Report
    "report": dict(thread=EARLIER + me(ASK_TASKS)
                   + folded([step(t, "done", m) for t, m in TASK_STEPS])
                   + moss(REPORT_TEXT + links(["Tasks · Mon 22 Dec", "Today · Friday plan"]) + REPORT_REST)),
    "report-wide": dict(thread=EARLIER + me(ASK_TASKS)
                        + folded([step(t, "done", m) for t, m in TASK_STEPS])
                        + moss(REPORT_TEXT + links(["Tasks · Mon 22 Dec", "Today · Friday plan"])
                               + REPORT_REST), expanded=True),
    "report-nothing": dict(thread=me("Did the Harbour St deposit come in?")
                           + folded([step("Searched November card and bank payments", "done", "212")])
                           + moss("<p><strong>Nothing changed.</strong> The £600 deposit from Mrs Okafor "
                                  "arrived on 9 Dec.</p>" + links(["Finance · 9 Dec"]))),
}


# Pieces and their boards. Each state shows at desktop and phone width unless noted.

PIECES = [
    ("1-live-steps", "1. Live steps", [
        ("steps-start", "Before the first step"),
        ("steps-working", "Working"),
        ("steps-streaming", "Reply streaming"),
        ("steps-finished", "Finished, steps folded"),
        ("steps-open", "Finished, steps opened"),
    ]),
    ("2-job-card", "2. Job card", [
        ("job-running", "Running"),
        ("job-long", "Warning: running long"),
        ("job-costly", "Warning: costing a lot"),
        ("job-stopped", "Stopped"),
        ("job-done", "Done"),
    ]),
    ("3-action-card", "3. Action card", [
        ("action-send", "Sending outside Moss"),
        ("action-change", "Changing something"),
        ("action-delete", "Deleting"),
        ("action-approved", "After approval"),
    ]),
    ("4-remembered-note", "4. Remembered note", [
        ("note-saved", "Saved"),
        ("note-updated", "Updated"),
        ("note-undone", "After undo"),
    ]),
    ("5-report", "5. Report", [
        ("report", "Report"),
        ("report-wide", "Report, wide chat"),
        ("report-nothing", "Nothing changed"),
    ]),
]


# The shell frame, copying frame.rs.

NAV = [("HOUSE", "Today", True), ("SQUARE_CHECK_BIG", "Tasks", False),
       ("CALENDAR_DAYS", "Calendar", False), ("MIC", "Meetings", False),
       ("NEWSPAPER", "News", False), ("BELL", "Notifications", False), ("PACKAGE", "Modules", False)]

PLAN = [("School drop-off", "08:30"), ("Call the tile supplier", "10:00"),
        ("Boiler service", "15:30"), ("School run", "15:15"), ("Pay invoice 1042", "Due Fri")]


def frame() -> str:
    nav = "".join(
        f'<a href="#" class="module-link{" active" if active else ""}"'
        f'{" aria-current=\"page\"" if active else ""} title="{label}">{icon(ic, 17)}'
        f'<span class="module-link__label">{label}</span></a>' for ic, label, active in NAV)
    plan = "".join(f'<li class="mk-page__row"><span>{esc(t)}</span><span>{esc(w)}</span></li>'
                   for t, w in PLAN)
    return f"""<div class="app-frame" data-nav="expanded">
<aside id="moss-main-navigation" class="sidebar">
<div class="brand-row"><div class="brand-lockup"><span class="brand-mark">{brand(24)}</span><span class="brand-wordmark">Moss</span></div>
<span class="nav-collapse"><button type="button" class="jds-iconbtn" aria-label="Collapse navigation">{icon("CHEVRONS_LEFT")}</button></span></div>
<nav class="module-nav" aria-label="Main"><div class="nav-group">{nav}</div></nav>
</aside>
<div class="workspace-area">
<header class="topbar">
<button aria-label="Open navigation" class="icon-button mobile-only" type="button">{icon("MENU", 20)}</button>
<div class="topbar-titles"><div class="topbar-title-row"><span class="topbar-title">Today</span></div><span class="topbar-subtitle">Tuesday 16 December</span></div>
<div class="topbar-actions"><button aria-label="Close Moss" aria-pressed="true" class="icon-button chat-unread-button active" type="button">{icon("MESSAGE_SQUARE", 19)}</button></div>
</header>
<div class="workspace-body">
<main class="content-surface"><div class="mk-page"><p class="mk-page__eyebrow">Day plan</p><h1 class="mk-page__title">A light day, one visit</h1><ul class="mk-page__rows">{plan}</ul></div></main>
<div class="chatd" role="dialog" aria-label="Moss chat" tabindex="-1">
<div class="chatd__head">
<div class="chatd-overlay-background"><span class="chatd__mark">{brand(16)}</span>
<div class="chatd__id"><div class="chatd__name">Moss</div><div class="chatd__status">Here when you need me</div></div>
<button type="button" class="jds-iconbtn mk-expand" aria-label="Expand chat" title="Expand chat">{icon("MAXIMIZE2")}</button>
<button type="button" class="jds-iconbtn mk-shrink" aria-label="Shrink chat" title="Shrink chat">{icon("MINIMIZE2")}</button></div>
<div class="chatd-conversations"><button type="button" class="jds-iconbtn" aria-label="Open conversations" title="Conversations">{icon("MENU")}</button></div>
<div class="chatd-overlay-background"><div class="jds-menu"><button type="button" class="jds-menu__trigger" aria-label="More chat options" aria-expanded="false" disabled>{icon("ELLIPSIS", 15)}</button></div>
<button type="button" class="jds-iconbtn" aria-label="Close chat" title="Close chat">{icon("X")}</button></div>
</div>
<div class="chatd__body-wrap"><div class="chatd__body"><div class="chatd-thread"></div></div></div>
<div class="chatd-overlay-background"><div class="chatd__composer">
<div class="chatd__modelrow"><div class="chatd-model chatd-model--locked">{icon("LOCK", 13)}Claude Sonnet 5.5</div></div>
<div class="chatd-input"><textarea aria-label="Message Moss" placeholder="Message Moss…" rows="1"></textarea>
<button type="button" class="jds-iconbtn" aria-label="Attach files" title="Attach files">{icon("PAPERCLIP")}</button>
<button type="button" class="jds-iconbtn" aria-label="Record voice message" disabled>{icon("MIC")}</button>
<button class="chatd-send" aria-label="Send" type="button" disabled>{icon("ARROW_UP", 17)}</button></div>
</div></div>
</div>
</div>
</div>
</div>"""


# Mirrors frame.rs: docked at 1280px and wider, expanded only when docked, never on a phone.
CHAT_JS = """
const id = new URLSearchParams(location.search).get("s") || "steps-working";
const state = document.getElementById("s-" + id);
const q = (s) => document.querySelector(s);
q(".chatd-thread").innerHTML = state ? state.innerHTML : "";
const wide = matchMedia("(min-width: 1280px)").matches;
const phone = matchMedia("(max-width: 720px)").matches;
const expanded = !!(state && state.dataset.expanded) && wide && !phone;
q(".chatd").classList.toggle("chatd--docked", wide);
q(".chatd").classList.toggle("chatd--expanded", expanded);
q(".workspace-body").classList.toggle("workspace-body--docked", wide);
q(".workspace-body").classList.toggle("workspace-body--expanded", expanded);
if (expanded) {
  q(".app-frame").dataset.chatExpanded = "true";
  q(".topbar").hidden = true;
  q(".content-surface").hidden = true;
}
if (!wide || expanded) q(".mk-expand").remove();
if (!expanded) q(".mk-shrink").remove();
if (state && state.dataset.waiting) q(".chatd__status").textContent = "Working";
const body = q(".chatd__body");
body.scrollTop = body.scrollHeight;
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
iframe { display: block; border: 1px solid var(--rule); border-radius: 10px; background: #fff; }
.d { width: 1280px; height: 820px; }
.p { width: 390px; height: 820px; border-radius: 28px; }
.index { list-style: none; padding: 0; line-height: 1.9; font-size: 16px; }
"""


def page(title: str, head: str, body: str) -> str:
    return (f'<!doctype html>\n<html lang="en" data-theme="light" data-color-mode="light">\n<head>\n'
            f'<meta charset="utf-8" />\n<meta name="viewport" content="width=device-width, initial-scale=1" />\n'
            f'<title>{esc(title)}</title>\n{head}\n</head>\n<body>\n{body}\n</body>\n</html>\n')


def chat_page(css: str) -> str:
    templates = "\n".join(
        f'<template id="s-{key}"{" data-expanded=\"1\"" if s.get("expanded") else ""}'
        f'{" data-waiting=\"1\"" if s.get("waiting") else ""}>{s["thread"]}</template>'
        for key, s in STATES.items())
    return page("Moss chat drawer mockup", f"<style>\n{css}\n</style>",
                f"{frame()}\n{templates}\n<script>{CHAT_JS}</script>")


def board(slug: str, name: str, states: list) -> str:
    nav = " ".join(f'<a href="{s}.html">{esc(n)}</a>' for s, n, _ in PIECES if s != slug)
    desk = "".join(f'<figure><h3>{esc(label)}</h3><iframe class="d" loading="lazy" '
                   f'title="{esc(label)}, desktop" src="chat.html?s={key}"></iframe></figure>'
                   for key, label in states)
    phone = "".join(f'<figure><h3>{esc(label)}</h3><iframe class="p" loading="lazy" '
                    f'title="{esc(label)}, phone" src="chat.html?s={key}"></iframe></figure>'
                    for key, label in states)
    body = (f'<p><a href="index.html">All pieces</a></p><h1>{esc(name)}</h1><nav>{nav}</nav>'
            f'<h2>Desktop</h2><div class="desktop">{desk}</div>'
            f'<h2>Phone</h2><div class="phones">{phone}</div>')
    return page(f"{name} - Moss chat mockups", f"<style>{BOARD_CSS}</style>", body)


def index() -> str:
    items = "".join(f'<li><a href="{slug}.html">{esc(name)}</a></li>' for slug, name, _ in PIECES)
    body = f'<h1>Moss chat like Claude Code</h1><p>Chat drawer mockups</p><ul class="index">{items}</ul>'
    return page("Moss chat like Claude Code - mockups", f"<style>{BOARD_CSS}</style>", body)


def main() -> None:
    own = (HERE / "mockups.css").read_text()
    markup = frame() + "".join(s["thread"] for s in STATES.values())
    used = set()
    for attr in re.findall(r'class="([^"]*)"', markup):
        used.update(attr.split())
    used |= {"chatd--docked", "chatd--expanded", "workspace-body--docked",
             "workspace-body--expanded"}
    shipped = prune(strip_comments(shell_css()), used)
    # Hooks with no style of their own: shipped icon and thread hooks, the expand buttons the
    # script toggles, and the done-step state that keeps the base step look.
    hooks = {"lucide", "chatd-thread", "mk-expand", "mk-shrink", "chatd-step--done"}
    missing = sorted(c for c in used - hooks if not c.startswith("lucide-")
                     and c not in defined_classes(shipped) | defined_classes(own))
    if missing:
        sys.exit("Classes with no style anywhere: " + ", ".join(missing))
    css = inline_fonts(shipped) + "\n" + own
    pages = {"chat.html": chat_page(css), "index.html": index()}
    pages.update({f"{slug}.html": board(slug, name, states) for slug, name, states in PIECES})
    for name, text in pages.items():
        (HERE / name).write_text(text)
    if len(sys.argv) > 1:
        dest = Path(sys.argv[1])
        dest.mkdir(parents=True, exist_ok=True)
        for name in pages:
            shutil.copy(HERE / name, dest / name)
    print(f"Built {len(pages)} pages, chat.html {len(pages['chat.html']) // 1024} KB")


if __name__ == "__main__":
    main()
