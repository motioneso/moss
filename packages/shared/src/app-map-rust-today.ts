import type { CoreAppSurfaceDeclaration } from "./app-map-core.js";

export const RUST_TODAY_SCREENS: readonly CoreAppSurfaceDeclaration[] = [
  {
    id: "rust-today",
    runtime: "rust",
    label: "Rust Moss - Today",
    description:
      "Today's greeting line, headline and summary come from your real tasks and calendar. The headline counts events still to start and the summary counts all of today's events, with the tasks you should do first, tasks at risk, follow-ups that need you, and tasks done today. After the evening briefing time the screen switches to an evening wind-down headline. A fresh account sees All clear today and Nothing pressing right now. Tasks and Calendar that are not installed count as empty; missing optional packages do not prevent Today from loading. While loading it shows a Loading Today line, and if the numbers cannot be read it says Today could not be loaded with a Try again button, while the rest of the page still shows. With no place saved for weather, the header shows Choose a place for weather, which opens Weather settings. A block that cannot be read says so on one line with Try again. The day plan, commitments and follow-ups are on the left. On the right are Wellness, Email and Long-term goals; on a phone these come after the day. When Wellness is installed, its block shows Medication with a count such as 1 of 2 logged and a Log button that opens the day's doses (with a Manage button that opens the Wellness screen), and Mood with a Check in button that opens the mood check-in. Both save to Wellness. The Email block shows when a mail account is connected; its Refresh button reads new mail and the line beside it says when it is up to date. A block with nothing to show is hidden, and the page uses one column when all three are hidden. Module panels wait about ten seconds for a busy or just-started server before showing their existing error guidance. Busy responses never cause write requests to be repeated. Under the greeting, Today says where your morning briefing stands, taken from your saved Briefings records. It says the briefing is switched off, failed to run, was blocked, or when it runs (for example It runs at 7:00 AM, or It should have run at 7:00 AM once that time has passed). It shows nothing when you have no morning briefing, when Briefings is not installed, or when today's briefing is ready to read. Read your briefing opens the reader. A Needs you section lists the follow-ups from your latest morning briefing; each shows Accept and Dismiss while its task is still suggested, then Accepted or Dismissed once you choose, taken from the task itself, with Reply to ask Moss about it. Under it, a Catch-up list shows the briefing's unhandled emails with Open, Reply, Add task and Dismiss; Add task or Dismiss reads Added to your tasks or Dismissed with an Undo, and handled emails stay hidden after a reload. The section hides when Briefings is not installed or has nothing to show, and rows show without buttons when Tasks is not installed. Calendar owns the saved schedule and read-only task-block review through its calendar.today-plan feature, including the Proposed and Flexible labels, unavailable tasks, schedule gaps and phone disclosure. Those details belong to Calendar rather than core.",
    path: "/",
    scope: "user"
  },
  {
    id: "rust-briefing",
    runtime: "rust",
    label: "Rust Moss - Briefing",
    description:
      "Read your briefing on Today opens the Briefing page. It has Morning and Evening tabs, the briefing text, the sources it used and the earlier briefings. The settings cog beside the title opens the Briefings settings.",
    path: "/briefing",
    scope: "user"
  }
];
