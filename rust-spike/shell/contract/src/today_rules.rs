//! The Today hero and quiet-line rules, computed from the caller's real tasks and events.
//!
//! Pure rules with no clock or network, so they test natively. The browser supplies the
//! current time, the person's day key and a way to turn an instant into a day key in the
//! person's zone. Wording and counting follow `apps/web/src/today/today-labels.ts`,
//! `apps/web/src/tasks/focus.ts` and `apps/web/src/today/evening-mode.tsx`.

use serde::Deserialize;

/// One row of `GET /api/m/tasks/tasks`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RawTask {
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub status: String,
    #[serde(default)]
    pub priority: Option<i64>,
    #[serde(default)]
    pub due_at: Option<String>,
    #[serde(default)]
    pub completed_at: Option<String>,
    #[serde(default)]
    pub parent_task_id: Option<String>,
}

/// One row of `GET /api/m/calendar/events`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RawEvent {
    pub starts_at: String,
    #[serde(default)]
    pub ends_at: String,
    #[serde(default)]
    pub all_day: bool,
}

/// What the browser knows about "now". `day_of` maps an instant to a `YYYY-MM-DD` key in the
/// person's zone. `millis_of` maps an instant or date to epoch milliseconds.
pub struct Clock<'a> {
    pub now_ms: i64,
    pub today: String,
    pub day_of: &'a dyn Fn(&str) -> Option<String>,
    pub millis_of: &'a dyn Fn(&str) -> Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Day,
    Evening,
}

/// Counts behind the hero. `open_top_level` also feeds the quiet-line rule.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub priorities: usize,
    pub at_risk: usize,
    /// Due within two days, not past its day and not already a priority.
    pub due_soon: usize,
    /// Past its day.
    pub overdue: usize,
    pub needs_you: usize,
    pub done_today: usize,
    pub open_top_level: usize,
    pub events_today: usize,
    pub events_left: usize,
    pub events_tomorrow: usize,
}

const TWO_DAYS_MS: i64 = 48 * 60 * 60 * 1000;
const IMPORTANT_MIN: i64 = 4;

/// Days since 1970-01-01 for a `YYYY-MM-DD` key.
fn day_number(key: &str) -> Option<i64> {
    let mut parts = key.get(..10)?.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// The `YYYY-MM-DD` key one day after `key`.
pub fn next_day(key: &str) -> Option<String> {
    let z = day_number(key)? + 1 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

fn is_open_top_level(task: &RawTask) -> bool {
    task.parent_task_id.is_none() && task.status == "todo"
}

/// Important (priority 4 or more) and due within 48 hours or already past.
fn is_do_first(task: &RawTask, clock: &Clock) -> bool {
    let important = task.priority.is_some_and(|p| p >= IMPORTANT_MIN);
    let urgent = task
        .due_at
        .as_deref()
        .and_then(|due| (clock.millis_of)(due))
        .is_some_and(|due| due - clock.now_ms <= TWO_DAYS_MS);
    task.status == "todo" && important && urgent
}

/// Whole days until the task's due day in the person's zone. Negative once it is past.
fn days_left(task: &RawTask, clock: &Clock) -> Option<i64> {
    let due = task.due_at.as_deref().and_then(|d| (clock.day_of)(d))?;
    Some(day_number(&due)? - day_number(&clock.today)?)
}

/// Due today, within two days, or overdue.
fn is_at_risk(task: &RawTask, clock: &Clock) -> bool {
    days_left(task, clock).is_some_and(|days| days <= 2)
}

fn is_overdue(task: &RawTask, clock: &Clock) -> bool {
    days_left(task, clock).is_some_and(|days| days < 0)
}

fn is_done_today(task: &RawTask, clock: &Clock) -> bool {
    task.status == "done"
        && task
            .completed_at
            .as_deref()
            .and_then(|d| (clock.day_of)(d))
            .is_some_and(|day| day == clock.today)
}

/// Whether an event falls on the day `key`. All-day events carry date-only starts and a
/// date-only exclusive end.
fn event_covers(event: &RawEvent, key: &str, clock: &Clock) -> bool {
    if !event.all_day {
        return (clock.day_of)(&event.starts_at).is_some_and(|day| day == key);
    }
    let (Some(start), Some(day)) = (day_number(&event.starts_at), day_number(key)) else {
        return false;
    };
    match day_number(&event.ends_at) {
        Some(end) if end > start => start <= day && day < end,
        _ => start == day,
    }
}

/// Counts everything the hero reads. `tasks` is every task the module returned.
pub fn count(tasks: &[RawTask], events: &[RawEvent], clock: &Clock) -> Counts {
    let open: Vec<&RawTask> = tasks.iter().filter(|t| is_open_top_level(t)).collect();
    let priorities = open.iter().filter(|t| is_do_first(t, clock)).count();
    let risky: Vec<&&RawTask> = open.iter().filter(|t| is_at_risk(t, clock)).collect();
    let mut ids: Vec<&str> = open
        .iter()
        .filter(|t| is_do_first(t, clock) || is_at_risk(t, clock))
        .map(|t| t.id.as_str())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let today_events: Vec<&RawEvent> = events
        .iter()
        .filter(|e| event_covers(e, &clock.today, clock))
        .collect();
    let events_left = today_events
        .iter()
        .filter(|e| {
            let ends = (clock.millis_of)(&e.ends_at).unwrap_or(i64::MAX);
            let starts = (clock.millis_of)(&e.starts_at).unwrap_or(i64::MIN);
            ends >= clock.now_ms && starts >= clock.now_ms
        })
        .count();
    let events_tomorrow = next_day(&clock.today)
        .map(|key| {
            events
                .iter()
                .filter(|e| event_covers(e, &key, clock))
                .count()
        })
        .unwrap_or(0);
    Counts {
        priorities,
        at_risk: risky.len(),
        due_soon: risky
            .iter()
            .filter(|t| !is_overdue(t, clock) && !is_do_first(t, clock))
            .count(),
        overdue: risky.iter().filter(|t| is_overdue(t, clock)).count(),
        needs_you: ids.len(),
        done_today: tasks.iter().filter(|t| is_done_today(t, clock)).count(),
        open_top_level: open.len(),
        events_today: today_events.len(),
        events_left,
        events_tomorrow,
    }
}

/// The one task to begin with, and when it is due.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub title: String,
    pub when: &'static str,
}

/// The most important task that needs the person, then the earliest due.
pub fn start_with(tasks: &[RawTask], clock: &Clock) -> Option<Start> {
    let task = tasks
        .iter()
        .filter(|t| is_open_top_level(t) && !t.title.trim().is_empty())
        .filter(|t| is_do_first(t, clock) || is_at_risk(t, clock))
        .min_by_key(|t| {
            (
                std::cmp::Reverse(t.priority.unwrap_or(0)),
                days_left(t, clock).unwrap_or(i64::MAX),
            )
        })?;
    Some(Start {
        title: task.title.trim().to_string(),
        when: match days_left(task, clock)? {
            ..=-1 => "Slipped",
            0 => "Due today",
            1 => "Due tomorrow",
            _ => "Due soon",
        },
    })
}

const NUMBER_WORDS: [&str; 13] = [
    "ZERO", "ONE", "TWO", "THREE", "FOUR", "FIVE", "SIX", "SEVEN", "EIGHT", "NINE", "TEN",
    "ELEVEN", "TWELVE",
];

fn number_word(n: usize) -> String {
    NUMBER_WORDS
        .get(n)
        .map_or_else(|| n.to_string(), |w| (*w).to_string())
}

/// The two-part display headline: the plain top and the accented tail.
pub fn headline(mode: Mode, counts: &Counts) -> (String, String) {
    if mode == Mode::Evening {
        return match counts.done_today {
            0 => ("THE DAY,".into(), "REVIEWED".into()),
            1 => (number_word(1), "THING DONE".into()),
            n => (number_word(n), "THINGS DONE".into()),
        };
    }
    if counts.needs_you > 0 {
        let tail = if counts.needs_you == 1 {
            "NEEDS YOU"
        } else {
            "NEED YOU"
        };
        return (number_word(counts.needs_you), tail.into());
    }
    if counts.events_left > 0 {
        return (number_word(counts.events_left), "ON THE BOOKS".into());
    }
    ("ALL CLEAR".into(), "TODAY".into())
}

/// A run of lede text. Counts that the old app set in bold carry `bold`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub bold: bool,
}

fn plain(text: impl Into<String>) -> Segment {
    Segment {
        text: text.into(),
        bold: false,
    }
}

fn bold(text: impl Into<String>) -> Segment {
    Segment {
        text: text.into(),
        bold: true,
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Joins clauses: "A", "A and B", "A, B, and C".
fn join(clauses: Vec<Vec<Segment>>) -> Vec<Segment> {
    let last = clauses.len();
    let mut out = Vec::new();
    for (i, clause) in clauses.into_iter().enumerate() {
        if i > 0 {
            out.push(plain(match (last, i + 1 == last) {
                (2, _) => " and ",
                (_, true) => ", and ",
                _ => ", ",
            }));
        }
        out.extend(clause);
    }
    out.push(plain("."));
    out
}

/// The sentence under the headline.
pub fn lede(mode: Mode, counts: &Counts) -> Vec<Segment> {
    let mut clauses: Vec<Vec<Segment>> = Vec::new();
    if mode == Mode::Evening {
        clauses.push(if counts.done_today > 0 {
            vec![
                bold(counts.done_today.to_string()),
                plain(if counts.done_today == 1 {
                    " thing is complete"
                } else {
                    " things are complete"
                }),
            ]
        } else {
            vec![plain("The day is ready to close")]
        });
        clauses.push(if counts.at_risk > 0 {
            vec![
                bold(counts.at_risk.to_string()),
                plain(if counts.at_risk == 1 {
                    " thing is carrying forward"
                } else {
                    " things are carrying forward"
                }),
            ]
        } else {
            vec![plain("nothing urgent is carrying forward")]
        });
        if counts.events_tomorrow > 0 {
            clauses.push(vec![plain(format!(
                "{} tomorrow",
                plural(counts.events_tomorrow, "event", "events")
            ))]);
        }
        return join(clauses);
    }
    if counts.priorities > 0 {
        clauses.push(vec![
            bold(plural(counts.priorities, "priority", "priorities")),
            plain(" to move today"),
        ]);
    }
    if counts.due_soon > 0 {
        clauses.push(vec![
            bold(plural(counts.due_soon, "thing", "things")),
            plain(" due soon"),
        ]);
    }
    if counts.events_today > 0 {
        clauses.push(vec![plain(format!(
            "{} on the calendar",
            plural(counts.events_today, "event", "events")
        ))]);
    }
    let mut out = Vec::new();
    if counts.needs_you == 0 {
        out.push(plain("Nothing pressing right now."));
    }
    if !clauses.is_empty() {
        out.push(plain(if out.is_empty() {
            "You have "
        } else {
            " You have "
        }));
        out.extend(join(clauses));
    }
    if counts.overdue > 0 {
        if !out.is_empty() {
            out.push(plain(" "));
        }
        out.push(bold(plural(counts.overdue, "thing", "things")));
        out.push(plain(format!(
            " slipped. We can reset {} without rushing.",
            if counts.overdue == 1 { "it" } else { "them" }
        )));
    }
    out
}

/// "Good morning", "Good afternoon" or "Good evening" for an hour 0 to 23.
pub fn greeting(hour: u32) -> &'static str {
    match hour {
        0..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    }
}

/// The first word of a display name with a capital first letter, or "there".
pub fn first_name(name: &str) -> String {
    let word = name.split_whitespace().next().unwrap_or("there");
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_else(|| "there".into())
}

/// The line above the headline. A briefing title follows the greeting only while that
/// briefing is switched on.
pub fn eyebrow(mode: Mode, name: &str, hour: u32, morning_on: bool) -> String {
    let who = |hello: &str| {
        if name.trim().is_empty() {
            hello.to_string()
        } else {
            format!("{hello}, {}", first_name(name))
        }
    };
    if mode == Mode::Evening {
        return format!("{} / Evening wind-down", who("Good evening"));
    }
    let hello = who(greeting(hour));
    if morning_on {
        let title = if hour < 12 {
            "Morning briefing"
        } else {
            "Today's briefing"
        };
        format!("{hello} / {title}")
    } else {
        hello
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day_of(instant: &str) -> Option<String> {
        instant.get(..10).map(str::to_string)
    }

    fn millis_of(instant: &str) -> Option<i64> {
        // Test instants are `YYYY-MM-DDTHH:MM`; whole minutes since the epoch.
        let day = day_number(instant)?;
        let hour: i64 = instant.get(11..13).unwrap_or("00").parse().ok()?;
        let minute: i64 = instant.get(14..16).unwrap_or("00").parse().ok()?;
        Some(((day * 24 + hour) * 60 + minute) * 60_000)
    }

    fn clock(today: &str, hour: i64) -> (String, i64) {
        let at = millis_of(&format!("{today}T{hour:02}:00")).unwrap();
        (today.to_string(), at)
    }

    fn run(tasks: &[RawTask], events: &[RawEvent]) -> Counts {
        let (today, now_ms) = clock("2027-01-15", 8);
        count(
            tasks,
            events,
            &Clock {
                now_ms,
                today,
                day_of: &day_of,
                millis_of: &millis_of,
            },
        )
    }

    fn day_text(counts: &Counts) -> String {
        lede(Mode::Day, counts)
            .into_iter()
            .map(|s| s.text)
            .collect()
    }

    fn task(id: &str, status: &str, priority: Option<i64>, due: Option<&str>) -> RawTask {
        RawTask {
            id: id.into(),
            status: status.into(),
            priority,
            due_at: due.map(Into::into),
            ..RawTask::default()
        }
    }

    fn event(start: &str, end: &str) -> RawEvent {
        RawEvent {
            starts_at: start.into(),
            ends_at: end.into(),
            all_day: false,
        }
    }

    #[test]
    fn an_empty_account_is_all_clear() {
        let counts = run(&[], &[]);
        assert_eq!(counts, Counts::default());
        assert_eq!(
            headline(Mode::Day, &counts),
            ("ALL CLEAR".into(), "TODAY".into())
        );
        assert_eq!(
            lede(Mode::Day, &counts),
            vec![plain("Nothing pressing right now.")]
        );
    }

    #[test]
    fn a_task_due_today_needs_you_once_even_when_it_is_also_a_priority() {
        let tasks = [
            task("a", "todo", Some(5), Some("2027-01-15T17:00")),
            task("b", "todo", None, Some("2027-01-17T09:00")),
        ];
        let counts = run(&tasks, &[]);
        assert_eq!(
            (counts.priorities, counts.at_risk, counts.needs_you),
            (1, 2, 2)
        );
        assert_eq!(
            headline(Mode::Day, &counts),
            ("TWO".into(), "NEED YOU".into())
        );
    }

    #[test]
    fn one_needs_you_is_singular() {
        let counts = run(&[task("a", "todo", None, Some("2027-01-15T17:00"))], &[]);
        assert_eq!(
            headline(Mode::Day, &counts),
            ("ONE".into(), "NEEDS YOU".into())
        );
    }

    #[test]
    fn a_task_three_days_out_does_not_count_and_an_overdue_one_does() {
        let counts = run(
            &[
                task("far", "todo", None, Some("2027-01-18T09:00")),
                task("late", "todo", None, Some("2027-01-10T09:00")),
            ],
            &[],
        );
        assert_eq!((counts.at_risk, counts.overdue, counts.due_soon), (1, 1, 0));
    }

    #[test]
    fn a_task_due_soon_has_not_slipped() {
        let counts = run(&[task("a", "todo", None, Some("2027-01-16T09:00"))], &[]);
        assert_eq!((counts.overdue, counts.due_soon), (0, 1));
        assert_eq!(day_text(&counts), "You have 1 thing due soon.");
    }

    #[test]
    fn start_with_takes_the_most_important_then_the_earliest() {
        let named = |id: &str, priority, due| RawTask {
            title: format!("Task {id}"),
            ..task(id, "todo", priority, Some(due))
        };
        let (today, now_ms) = clock("2027-01-15", 8);
        let clock = Clock {
            now_ms,
            today,
            day_of: &day_of,
            millis_of: &millis_of,
        };
        let late = named("late", Some(3), "2027-01-10T09:00");
        let later = named("later", Some(3), "2027-01-12T09:00");
        let top = named("top", Some(5), "2027-01-15T17:00");
        let far = named("far", Some(5), "2027-02-15T17:00");
        let start = |tasks: &[RawTask]| start_with(tasks, &clock).map(|s| (s.title, s.when));
        assert_eq!(
            start(&[later.clone(), late.clone(), top, far.clone()]),
            Some(("Task top".into(), "Due today"))
        );
        assert_eq!(start(&[later, late]), Some(("Task late".into(), "Slipped")));
        assert_eq!(start(&[far]), None);
    }

    #[test]
    fn subtasks_and_finished_tasks_are_not_open_work() {
        let mut child = task("c", "todo", Some(5), Some("2027-01-15T17:00"));
        child.parent_task_id = Some("p".into());
        let counts = run(
            &[child, task("d", "done", Some(5), Some("2027-01-15T17:00"))],
            &[],
        );
        assert_eq!((counts.needs_you, counts.open_top_level), (0, 0));
    }

    #[test]
    fn events_left_counts_only_events_still_to_start() {
        let events = [
            event("2027-01-15T06:00", "2027-01-15T07:00"),
            event("2027-01-15T14:00", "2027-01-15T15:00"),
        ];
        let counts = run(&[], &events);
        assert_eq!((counts.events_today, counts.events_left), (2, 1));
        assert_eq!(
            headline(Mode::Day, &counts),
            ("ONE".into(), "ON THE BOOKS".into())
        );
    }

    #[test]
    fn an_all_day_event_covers_each_day_up_to_its_exclusive_end() {
        let all_day = RawEvent {
            starts_at: "2027-01-14".into(),
            ends_at: "2027-01-16".into(),
            all_day: true,
        };
        assert_eq!(run(&[], std::slice::from_ref(&all_day)).events_today, 1);
        let ended = RawEvent {
            ends_at: "2027-01-15".into(),
            ..all_day
        };
        assert_eq!(run(&[], &[ended]).events_today, 0);
    }

    #[test]
    fn the_lede_never_says_nothing_is_pressing_when_something_is() {
        let counts = Counts {
            priorities: 2,
            needs_you: 3,
            at_risk: 1,
            overdue: 1,
            events_today: 3,
            ..Counts::default()
        };
        assert_eq!(
            day_text(&counts),
            "You have 2 priorities to move today and 3 events on the calendar. 1 thing slipped. We can reset it without rushing."
        );
        let slipped = Counts {
            needs_you: 5,
            overdue: 5,
            ..Counts::default()
        };
        assert_eq!(
            day_text(&slipped),
            "5 things slipped. We can reset them without rushing."
        );
        let quiet = Counts {
            events_today: 1,
            ..Counts::default()
        };
        assert_eq!(
            day_text(&quiet),
            "Nothing pressing right now. You have 1 event on the calendar."
        );
    }

    #[test]
    fn evening_reads_what_was_done() {
        let counts = Counts {
            done_today: 3,
            events_tomorrow: 1,
            ..Counts::default()
        };
        assert_eq!(
            headline(Mode::Evening, &counts),
            ("THREE".into(), "THINGS DONE".into())
        );
        let text: String = lede(Mode::Evening, &counts)
            .into_iter()
            .map(|s| s.text)
            .collect();
        assert_eq!(
            text,
            "3 things are complete, nothing urgent is carrying forward, and 1 event tomorrow."
        );
        assert_eq!(
            headline(Mode::Evening, &Counts::default()),
            ("THE DAY,".into(), "REVIEWED".into())
        );
    }

    #[test]
    fn done_today_counts_only_tasks_finished_today() {
        let mut yesterday = task("y", "done", None, None);
        yesterday.completed_at = Some("2027-01-14T20:00".into());
        let mut today = task("t", "done", None, None);
        today.completed_at = Some("2027-01-15T07:00".into());
        assert_eq!(run(&[yesterday, today], &[]).done_today, 1);
    }

    #[test]
    fn the_eyebrow_names_a_briefing_only_while_it_is_on() {
        assert_eq!(
            eyebrow(Mode::Day, "sam jones", 9, true),
            "Good morning, Sam / Morning briefing"
        );
        assert_eq!(
            eyebrow(Mode::Day, "sam jones", 14, true),
            "Good afternoon, Sam / Today's briefing"
        );
        assert_eq!(
            eyebrow(Mode::Day, "sam jones", 9, false),
            "Good morning, Sam"
        );
        assert_eq!(
            eyebrow(Mode::Evening, "", 20, true),
            "Good evening / Evening wind-down"
        );
    }

    #[test]
    fn next_day_rolls_months_and_years() {
        assert_eq!(next_day("2026-12-31").as_deref(), Some("2027-01-01"));
        assert_eq!(next_day("2028-02-28").as_deref(), Some("2028-02-29"));
    }
}

#[cfg(test)]
mod empty_name_tests {
    use super::*;

    #[test]
    fn an_empty_display_name_drops_the_name() {
        assert_eq!(eyebrow(Mode::Day, "  ", 9, false), "Good morning");
        assert_eq!(
            eyebrow(Mode::Evening, "", 20, false),
            "Good evening / Evening wind-down"
        );
        assert_eq!(
            eyebrow(Mode::Day, "ann lee", 9, true),
            "Good morning, Ann / Morning briefing"
        );
    }
}
