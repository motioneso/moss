//! The Calendar, Notes and Email readers of the proactive scan.
//!
//! Each reader reaches its data only through another module's public call and never reads that
//! module's tables. Calendar uses `listEvents`, Notes uses Memory's `listRecentFiles`, and Email
//! asks Connectors `listGrantedAccounts` and then calls Email's `collectMonitorSignals`.
//!
//! Ported from `packages/{calendar,notes,email}/src/monitor-provider.ts`.

use std::sync::OnceLock;

use async_trait::async_trait;
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use moss_host_jobs::{
    locale,
    proactive_scan::{AnchorTerm, Hints, ProviderInput, ProviderOutput, Signal, SignalProvider},
};
use regex::Regex;
use safety_core::access::AccessContext;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::modules::Slot;

/// Events starting within this many hours count as soon.
const SOON_HOURS: i64 = 24;
/// Notes indexed within this many hours count as recently changed.
const NOTES_LOOKBACK_HOURS: i64 = 72;
const NOTES_MAX_FILES: i64 = 50;
const NOTES_CHUNKS_PER_FILE: i64 = 5;

fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))[..16].to_owned()
}

/// Calls another module's public API as the owner. A failure is named by `class`.
async fn call(
    modules: &Slot,
    owner: Uuid,
    module: &'static str,
    class: &'static str,
    name: &str,
    parameters: Value,
) -> Result<Value, String> {
    let application = modules
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|m| m.application.clone()))
        .ok_or("ModulesUnavailable")?;
    let access = AccessContext::new(owner, Uuid::new_v4());
    let request = json!({ "name": name, "parameters": parameters }).to_string();
    let reply = tokio::task::spawn_blocking(move || {
        application.installer.call(module, access, "api", &request)
    })
    .await
    .map_err(|_| "JoinError")?
    .map_err(|_| class)?;
    serde_json::from_str(&reply).map_err(|_| "ReplyInvalid".to_owned())
}

fn millis(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn instant(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// The first `count` UTF-16 units, as `String.prototype.slice(0, count)` takes them.
fn slice_units(text: &str, count: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().take(count).collect();
    String::from_utf16_lossy(&units)
}

/// JavaScript treats U+FEFF as white space and ends a line at CR, LF, U+2028 and U+2029. The
/// patterns spell that out because the regex crate does neither.
const WS: &str = r"[\s\x{FEFF}]";
const NOT_WS: &str = r"[^\s\x{FEFF}]";
const NOT_EOL: &str = r"[^\n\r\x{2028}\x{2029}]";

fn patterns() -> &'static [Regex; 3] {
    static PATTERNS: OnceLock<[Regex; 3]> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let (ws, non_ws, non_eol) = (WS, NOT_WS, NOT_EOL);
        [
            Regex::new(&format!(
                r"(?i)https?://{non_ws}*[?&](token|access_token|session|auth|api_key|apikey|secret|client_secret|code|refresh_token){non_ws}*"
            )),
            Regex::new(&format!(r"(?i)(?-u:\b)bearer{ws}+{non_ws}{{6,}}")),
            // Group 1 keeps the line break the line starts after, so only the line is replaced.
            Regex::new(&format!(
                r"(?im)(^|[\r\x{{2028}}\x{{2029}}]){non_eol}*(password|passwd|api[_\s\x{{FEFF}}-]?key|secret[_\s\x{{FEFF}}-]?key|auth[_\s\x{{FEFF}}-]?token|session[_\s\x{{FEFF}}-]?token|bearer{ws}+{non_ws}{{6,}}|private[_\s\x{{FEFF}}-]?key|access[_\s\x{{FEFF}}-]?token){ws}*[:=]{ws}*{non_ws}+{non_eol}*"
            )),
        ]
        .map(|p| p.expect("the redaction patterns are valid"))
    })
}

/// Removes links that carry credentials, bearer values and lines that assign a secret.
pub fn sanitize_snippet(text: &str) -> String {
    let [link, bearer, line] = patterns();
    let text = link.replace_all(text, "[link removed]");
    let text = bearer.replace_all(&text, "[redacted]");
    line.replace_all(&text, "${1}[redacted]").into_owned()
}

fn at_location(location: Option<&str>) -> String {
    location
        .filter(|l| !l.is_empty())
        .map(|l| format!(" \u{2014} {}", sanitize_snippet(l)))
        .unwrap_or_default()
}

/// JavaScript's `Math.round` for a non-negative number.
fn round_half_up(value: f64) -> i64 {
    (value + 0.5).floor() as i64
}

pub struct CalendarSignals {
    pub modules: Slot,
}

/// Turns the Calendar module's event list into signals: one dense-schedule card per local day
/// when three or more events start within 24 hours, then one signal per event starting soon.
pub fn calendar_signals(reply: &Value, input: &ProviderInput) -> Vec<Signal> {
    let Some(now) = instant(&input.now) else {
        return Vec::new();
    };
    let cutoff = now + Duration::hours(SOON_HOURS);
    let upcoming: Vec<(&Value, DateTime<Utc>)> = reply["events"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|e| Some((e, instant(e["startsAt"].as_str()?)?)))
        .filter(|(_, starts)| *starts >= now && *starts <= cutoff)
        .collect();

    let mut signals = Vec::new();
    if upcoming.len() >= 3 && signals.len() < input.max_signals {
        let today = locale::local_day(&input.now, &input.time_zone);
        signals.push(Signal {
            stable_key: format!("dense-schedule:{}", hash(&today)),
            source_ref_hash: hash(&format!("dense:{}:{today}", upcoming.len())),
            signal_type: "dense_schedule".into(),
            title: "Dense schedule ahead".into(),
            summary: format!("{} events in the next 24 hours", upcoming.len()),
            occurred_at: Some(input.now.clone()),
            target_at: None,
            expires_at: None,
            hints: Hints::default(),
        });
    }
    for (event, starts) in upcoming {
        if signals.len() >= input.max_signals {
            break;
        }
        let reference = event["externalId"]
            .as_str()
            .or(event["id"].as_str())
            .unwrap_or("");
        let hours_until = (starts - now).num_milliseconds() as f64 / 3_600_000.0;
        let soon = hours_until <= 2.0;
        let place = at_location(event["location"].as_str());
        let starts_text = millis(starts);
        signals.push(Signal {
            stable_key: format!("event-soon:{}", hash(reference)),
            source_ref_hash: hash(reference),
            signal_type: if soon {
                "prep_needed"
            } else {
                "event_changed_soon"
            }
            .into(),
            title: slice_units(
                &sanitize_snippet(event["title"].as_str().unwrap_or("")),
                200,
            ),
            summary: if soon {
                format!(
                    "Upcoming in {} min{place}",
                    round_half_up(hours_until * 60.0)
                )
            } else {
                let when = locale::format_date_time(
                    &starts_text,
                    &input.time_zone,
                    &input.region,
                    input.hour12,
                );
                format!("Starts {when}{place}")
            },
            occurred_at: Some(
                event["updatedAt"]
                    .as_str()
                    .and_then(instant)
                    .map_or_else(|| input.now.clone(), millis),
            ),
            target_at: Some(starts_text.clone()),
            expires_at: None,
            hints: Hints {
                starts_at: Some(starts_text),
                ..Hints::default()
            },
        });
    }
    signals
}

#[async_trait]
impl SignalProvider for CalendarSignals {
    async fn collect(&self, input: &ProviderInput) -> Result<ProviderOutput, String> {
        let reply = call(
            &self.modules,
            input.owner,
            "calendar",
            "CalendarCallFailed",
            "listEvents",
            json!({}),
        )
        .await?;
        Ok(ProviderOutput {
            signals: calendar_signals(&reply, input),
            next_cursor: json!({ "checkedAt": input.now }),
        })
    }
}

/// Whether the text holds an anchor label or alias as a whole word or a `#tag`, ignoring case.
/// Returns the label of the first anchor that matches.
pub fn matching_anchor<'a>(text: &str, anchors: &'a [AnchorTerm]) -> Option<&'a str> {
    let text = text.to_lowercase();
    let boundary_before = |at: usize| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || c == '#')
    };
    let boundary_after = |at: usize| {
        text[at..]
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || matches!(c, ',' | ';' | '.' | '!' | '?'))
    };
    for anchor in anchors {
        for term in std::iter::once(&anchor.label).chain(&anchor.aliases) {
            let term = term.to_lowercase();
            if term.is_empty() {
                continue;
            }
            let found = text.char_indices().any(|(at, _)| {
                text[at..].starts_with(&term)
                    && boundary_before(at)
                    && boundary_after(at + term.len())
            });
            if found {
                return Some(&anchor.label);
            }
        }
    }
    None
}

pub struct NotesSignals {
    pub modules: Slot,
}

/// Turns Memory's recently indexed note files into signals for notes that mention an anchor.
pub fn notes_signals(reply: &Value, input: &ProviderInput) -> Vec<Signal> {
    let mut signals = Vec::new();
    for file in reply["files"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        if signals.len() >= input.max_signals {
            break;
        }
        let Some(path) = file["sourcePath"].as_str() else {
            continue;
        };
        let chunks = file["chunks"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if chunks.is_empty() {
            continue;
        }
        let text = chunks
            .iter()
            .map(|c| c["text"].as_str().unwrap_or(""))
            .collect::<Vec<_>>()
            .join(" ");
        let Some(label) = matching_anchor(&text, &input.anchors) else {
            continue;
        };
        let name = path.rsplit('/').next().unwrap_or(path);
        let title = match name
            .len()
            .checked_sub(3)
            .filter(|&at| name.is_char_boundary(at))
        {
            Some(at) if name[at..].eq_ignore_ascii_case(".md") => &name[..at],
            _ => name,
        };
        signals.push(Signal {
            stable_key: format!("note-changed:{}", hash(path)),
            source_ref_hash: hash(path),
            signal_type: "priority_anchor_changed".into(),
            title: title.to_owned(),
            summary: format!("Note matching \"{label}\" was recently updated"),
            occurred_at: file["ingestedAt"].as_str().and_then(instant).map(millis),
            target_at: None,
            expires_at: None,
            hints: Hints::default(),
        });
    }
    signals
}

#[async_trait]
impl SignalProvider for NotesSignals {
    async fn collect(&self, input: &ProviderInput) -> Result<ProviderOutput, String> {
        let next_cursor = json!({ "checkedAt": input.now });
        if input.anchors.is_empty() {
            return Ok(ProviderOutput {
                signals: Vec::new(),
                next_cursor,
            });
        }
        let now = instant(&input.now).ok_or("NowInvalid")?;
        let since = millis(now - Duration::hours(NOTES_LOOKBACK_HOURS));
        let reply = call(
            &self.modules,
            input.owner,
            "memory",
            "NotesCallFailed",
            "listRecentFiles",
            json!({ "sourceKind": "notes", "since": since, "limit": NOTES_MAX_FILES, "chunksPerFile": NOTES_CHUNKS_PER_FILE }),
        )
        .await?;
        if !reply["error"].is_null() {
            return Err("NotesCallFailed".into());
        }
        Ok(ProviderOutput {
            signals: notes_signals(&reply["ok"], input),
            next_cursor,
        })
    }
}

pub struct EmailSignals {
    pub modules: Slot,
}

/// Turns Email's monitor reply into signals. Email decides what needs a reply or is urgent and
/// removes credentials from the text.
pub fn email_signals(reply: &Value) -> Vec<Signal> {
    reply["signals"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|s| {
            Some(Signal {
                stable_key: s["stableKey"].as_str()?.to_owned(),
                source_ref_hash: s["sourceRefHash"].as_str()?.to_owned(),
                signal_type: s["signalType"].as_str()?.to_owned(),
                title: s["title"].as_str()?.to_owned(),
                summary: s["summary"].as_str().unwrap_or("").to_owned(),
                occurred_at: s["occurredAt"].as_str().map(str::to_owned),
                target_at: None,
                expires_at: s["expiresAt"].as_str().map(str::to_owned),
                hints: Hints::default(),
            })
        })
        .collect()
}

#[async_trait]
impl SignalProvider for EmailSignals {
    async fn collect(&self, input: &ProviderInput) -> Result<ProviderOutput, String> {
        let granted = call(
            &self.modules,
            input.owner,
            "connectors",
            "EmailCallFailed",
            "listGrantedAccounts",
            json!({ "feature": "email" }),
        )
        .await?;
        let accounts = granted["accountIds"].clone();
        if accounts.as_array().is_none_or(Vec::is_empty) {
            return Ok(ProviderOutput {
                signals: Vec::new(),
                next_cursor: input.since_cursor.clone(),
            });
        }
        let reply = call(
            &self.modules,
            input.owner,
            "email",
            "EmailCallFailed",
            "collectMonitorSignals",
            json!({ "accountIds": accounts, "maxSignals": input.max_signals }),
        )
        .await?;
        Ok(ProviderOutput {
            signals: email_signals(&reply),
            next_cursor: json!({ "checkedAt": input.now }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_line_is_redacted_where_javascript_ends_lines() {
        assert_eq!(
            sanitize_snippet("title\r\npassword: x"),
            "title\r\n[redacted]"
        );
        assert_eq!(sanitize_snippet("a\rpassword: x\rb"), "a\r[redacted]\rb");
        assert_eq!(
            sanitize_snippet("a\u{2028}api key=1\u{2029}b"),
            "a\u{2028}[redacted]\u{2029}b"
        );
        assert_eq!(
            sanitize_snippet("meeting about passwords"),
            "meeting about passwords"
        );
    }

    fn input(region: &str, hour12: bool) -> ProviderInput {
        ProviderInput {
            owner: Uuid::nil(),
            since_cursor: json!({}),
            now: "2026-12-07T12:00:00.000Z".into(),
            time_zone: "America/Los_Angeles".into(),
            region: region.into(),
            hour12,
            anchors: vec![AnchorTerm {
                label: "Atlas".into(),
                aliases: vec!["proj-a".into()],
            }],
            max_signals: 20,
        }
    }

    fn event(id: &str, starts: &str, place: Option<&str>) -> Value {
        json!({ "id": id, "externalId": null, "title": format!("Event {id}"), "startsAt": starts,
                "location": place, "updatedAt": "2026-12-06T08:00:00.000Z" })
    }

    #[test]
    fn an_event_inside_two_hours_asks_for_prep_with_minutes_and_place() {
        let reply = json!({ "events": [event("a", "2026-12-07T13:30:00.000Z", Some("Room 4"))] });
        let s = calendar_signals(&reply, &input("en-US", false));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].signal_type, "prep_needed");
        assert_eq!(s[0].summary, "Upcoming in 90 min \u{2014} Room 4");
        assert_eq!(
            s[0].hints.starts_at.as_deref(),
            Some("2026-12-07T13:30:00.000Z")
        );
        assert_eq!(
            s[0].occurred_at.as_deref(),
            Some("2026-12-06T08:00:00.000Z")
        );
        assert_eq!(s[0].stable_key, format!("event-soon:{}", hash("a")));
    }

    #[test]
    fn a_later_event_says_when_it_starts_in_the_owners_clock() {
        // Expected strings come from Intl.DateTimeFormat in the owner's zone, region and clock.
        let reply = json!({ "events": [event("b", "2026-12-08T03:30:00.000Z", None)] });
        let at = |region: &str, hour12: bool| {
            calendar_signals(&reply, &input(region, hour12))[0]
                .summary
                .clone()
        };
        assert_eq!(at("en-US", true), "Starts Dec 7, 2026, 7:30 PM");
        assert_eq!(at("en-US", false), "Starts Dec 7, 2026, 19:30");
        assert_eq!(at("en-GB", false), "Starts 7 Dec 2026, 19:30");
        assert_eq!(
            calendar_signals(&reply, &input("en-US", true))[0].signal_type,
            "event_changed_soon"
        );
    }

    #[test]
    fn midnight_reads_as_twelve_am_or_zero_hundred_hours() {
        let reply = json!({ "events": [event("c", "2026-12-08T08:00:00.000Z", None)] });
        assert_eq!(
            calendar_signals(&reply, &input("en-US", true))[0].summary,
            "Starts Dec 8, 2026, 12:00 AM"
        );
        assert_eq!(
            calendar_signals(&reply, &input("en-GB", false))[0].summary,
            "Starts 8 Dec 2026, 0:00"
        );
    }

    #[test]
    fn events_outside_the_next_day_or_already_started_are_ignored() {
        let reply = json!({ "events": [
            event("past", "2026-12-07T11:59:59.000Z", None),
            event("far", "2026-12-08T12:00:01.000Z", None),
            event("edge", "2026-12-08T12:00:00.000Z", None),
        ] });
        let s = calendar_signals(&reply, &input("en-US", false));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].title, "Event edge");
    }

    #[test]
    fn three_events_add_one_dense_schedule_signal_first() {
        let events: Vec<Value> = (0..3)
            .map(|i| event(&format!("e{i}"), "2026-12-07T20:00:00.000Z", None))
            .collect();
        let s = calendar_signals(&json!({ "events": events }), &input("en-US", false));
        assert_eq!(s.len(), 4);
        assert_eq!(s[0].signal_type, "dense_schedule");
        assert_eq!(s[0].title, "Dense schedule ahead");
        assert_eq!(s[0].summary, "3 events in the next 24 hours");
        assert_eq!(
            s[0].occurred_at.as_deref(),
            Some("2026-12-07T12:00:00.000Z")
        );
        assert_eq!(
            s[0].stable_key,
            format!("dense-schedule:{}", hash("2026-12-07"))
        );
        assert_eq!(s[0].source_ref_hash, hash("dense:3:2026-12-07"));
    }

    #[test]
    fn the_cap_counts_the_dense_signal() {
        let events: Vec<Value> = (0..30)
            .map(|i| event(&format!("e{i}"), "2026-12-07T20:00:00.000Z", None))
            .collect();
        assert_eq!(
            calendar_signals(&json!({ "events": events }), &input("en-US", false)).len(),
            20
        );
    }

    #[test]
    fn credentials_in_a_title_or_place_are_removed() {
        let mut e = event(
            "d",
            "2026-12-07T13:00:00.000Z",
            Some("Call https://x.test/j?token=abc now"),
        );
        e["title"] = json!("Review\npassword: hunter2");
        let s = calendar_signals(&json!({ "events": [e] }), &input("en-US", false));
        assert_eq!(s[0].title, "Review\n[redacted]");
        assert!(
            s[0].summary.ends_with("Call [link removed] now"),
            "{}",
            s[0].summary
        );
    }

    #[test]
    fn a_title_is_cut_at_two_hundred_units() {
        let mut e = event("e", "2026-12-07T13:00:00.000Z", None);
        e["title"] = json!("x".repeat(250));
        assert_eq!(
            calendar_signals(&json!({ "events": [e] }), &input("en-US", false))[0]
                .title
                .len(),
            200
        );
    }

    #[test]
    fn rounding_matches_javascript_at_the_half_minute() {
        assert_eq!(round_half_up(0.5), 1);
        assert_eq!(round_half_up(89.5), 90);
        assert_eq!(round_half_up(89.49), 89);
    }

    #[test]
    fn anchors_match_whole_words_and_tags_only() {
        let anchors = input("en-US", false).anchors;
        assert_eq!(
            matching_anchor("Kickoff for ATLAS, next week", &anchors),
            Some("Atlas")
        );
        assert_eq!(matching_anchor("tagged #atlas.", &anchors), Some("Atlas"));
        assert_eq!(matching_anchor("see proj-a!", &anchors), Some("Atlas"));
        assert_eq!(matching_anchor("atlases and xatlas", &anchors), None);
        assert_eq!(matching_anchor("atlas", &anchors), Some("Atlas"));
    }

    #[test]
    fn a_note_that_mentions_an_anchor_becomes_a_signal() {
        let reply = json!({ "files": [
            { "sourcePath": "work/Plan.MD", "ingestedAt": "2026-12-07T10:00:00.000Z",
              "chunks": [{ "text": "Notes on" }, { "text": "the atlas launch" }] },
            { "sourcePath": "work/other.md", "ingestedAt": "2026-12-07T09:00:00.000Z", "chunks": [{ "text": "nothing" }] },
            { "sourcePath": "work/empty.md", "ingestedAt": "2026-12-07T09:00:00.000Z", "chunks": [] },
        ] });
        let s = notes_signals(&reply, &input("en-US", false));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].title, "Plan");
        assert_eq!(s[0].summary, "Note matching \"Atlas\" was recently updated");
        assert_eq!(s[0].signal_type, "priority_anchor_changed");
        assert_eq!(
            s[0].occurred_at.as_deref(),
            Some("2026-12-07T10:00:00.000Z")
        );
        assert_eq!(
            s[0].stable_key,
            format!("note-changed:{}", hash("work/Plan.MD"))
        );
    }

    #[test]
    fn email_signals_pass_through_with_their_expiry() {
        let reply = json!({ "signals": [{
            "stableKey": "email:h1", "sourceRefHash": "h1", "signalType": "needs_reply_soon", "title": "Hi",
            "summary": "Message likely needs a reply", "occurredAt": "2026-12-07T10:00:00.000Z",
            "expiresAt": "2026-12-14T10:00:00.000Z" }] });
        let s = email_signals(&reply);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].expires_at.as_deref(), Some("2026-12-14T10:00:00.000Z"));
        assert_eq!(s[0].signal_type, "needs_reply_soon");
    }
}
