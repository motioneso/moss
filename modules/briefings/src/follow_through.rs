//! The calendar choices a morning run follows, and the automatic actions it attaches to signals.
//! Calendar owns the saved choices and Tasks owns the task rows, so both go through their public
//! calls. The attached object carries ids and times only, which the day plan step reads.
use crate::gather::api;
use crate::runs::signal_item_id;
use crate::signals::CalendarSettings;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use moss_module_sdk::{Error, Host, Result};
use serde_json::{json, Value};

/// The person's saved prep task mode, time block mode and look-ahead. A person who saved nothing,
/// or a Calendar that is not installed or switched off (the call is refused), reads as the
/// defaults, which only suggest. Calendar answers `readFailed` when it is there but cannot read
/// the saved choices, and that fails the run so the job retries, as the old briefing did.
pub fn read_settings<H: Host + ?Sized>(host: &H) -> Result<CalendarSettings> {
    let reply = api(host, "calendar", "getBriefingSettings", json!({})).ok();
    if reply.as_ref().is_some_and(|r| r["readFailed"] == true) {
        return Err(Error::new(
            "Calendar could not read the saved briefing choices",
        ));
    }
    let saved = reply.map(|r| r["settings"].clone());
    let mut settings = CalendarSettings::default();
    let Some(saved) = saved else {
        return Ok(settings);
    };
    let mode = |value: &Value, fallback: &'static str| match value.as_str() {
        Some("off") => "off",
        Some("suggest") => "suggest",
        Some("auto") => "auto",
        _ => fallback,
    };
    settings.prep_task_mode = mode(&saved["prepTaskMode"], settings.prep_task_mode);
    settings.time_block_mode = mode(&saved["timeBlockMode"], settings.time_block_mode);
    if let Some(days @ 0..=2) = saved["lookaheadDays"].as_i64() {
        settings.lookahead_days = days;
    }
    Ok(settings)
}

fn instant(value: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value.as_str()?)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

fn iso(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Window for a block_time intent. Prep takes the hour before the meeting. Other signals take
/// the meeting window, capped to 15..120 minutes.
fn window(signal: &Value) -> Option<Value> {
    let start = instant(&signal["startsAt"])?;
    if signal["type"] == "prep_needed" {
        return Some(
            json!({"start": iso(start - Duration::minutes(60)), "end": iso(start), "durationMinutes": 60}),
        );
    }
    let end = instant(&signal["endsAt"]).filter(|e| *e > start)?;
    let minutes = ((end - start).num_milliseconds() / 60_000).clamp(15, 120);
    Some(json!({"start": iso(start), "end": iso(end), "durationMinutes": minutes}))
}

fn wants(signal: &Value, action: &str) -> bool {
    signal["suggestedActions"]
        .as_array()
        .is_some_and(|a| a.iter().any(|v| v == action))
}

/// Attaches `followThrough` to every signal that asks for a task or a time block. One signal at
/// a time, in order. A task that cannot be made fails the run, so no signal keeps a guessed id.
pub fn attach<H: Host + ?Sized>(host: &H, signals: Vec<Value>) -> Result<Vec<Value>> {
    let mut out = Vec::with_capacity(signals.len());
    for mut signal in signals {
        let (create, block) = (wants(&signal, "create_task"), wants(&signal, "block_time"));
        if !create && !block {
            out.push(signal);
            continue;
        }
        let summary = signal["summary"].as_str().unwrap_or("").to_owned();
        let target = signal_item_id("calendar", signal["type"].as_str().unwrap_or(""), &summary);
        let mut through = json!({"targetRef": target});
        let mut intents = vec![];
        if create {
            let made = api(
                host,
                "tasks",
                "createCalendarTask",
                json!({"title": summary, "sourceRef": format!("calendar:briefing-item:{target}")}),
            )?;
            through["taskId"] = made["task"]["id"].clone();
            intents.push(json!({"kind": "create_task", "targetRef": target, "title": summary}));
        }
        if block {
            if let Some(window) = window(&signal) {
                intents.push(json!({"kind": "block_time", "targetRef": target, "title": summary, "window": window}));
            }
        }
        through["intents"] = json!(intents);
        signal["followThrough"] = through;
        out.push(signal);
    }
    Ok(out)
}
