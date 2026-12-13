//! The priority scorer and the signal tables the proactive scanner uses.
//!
//! Ported from `packages/priority/src/scoring.ts` and `packages/proactive-monitoring/src/
//! signal-mapper.ts`. Nothing here reads a clock or a time zone. The caller works out how many
//! local days away each date is and passes that in, so the same code runs natively and as
//! WebAssembly.

use serde_json::Value;
use std::cmp::Ordering;

/// Most candidates one scan may rank.
pub const MAX_CANDIDATES: usize = 200;

const HIGH_PRESSURE: [&str; 6] = [
    "needs_reply",
    "time_sensitive",
    "follow_up_risk",
    "prep_needed",
    "high_stakes_meeting",
    "schedule_density_overload",
];
const MEDIUM_PRESSURE: [&str; 3] = [
    "planning_impact",
    "travel_transition_pressure",
    "usable_open_gap",
];

const MODES: [&str; 3] = ["balanced", "deadline_first", "energy_protective"];
const SOURCES: [&str; 6] = ["tasks", "calendar", "email", "notes", "memory", "wellness"];
const KINDS: [&str; 5] = ["project", "person", "domain", "goal", "obligation"];
const MODEL_KEYS: [&str; 5] = ["version", "mode", "anchors", "mutedSources", "updatedAt"];
const ANCHOR_KEYS: [&str; 8] = [
    "id",
    "kind",
    "label",
    "aliases",
    "weight",
    "enabled",
    "createdAt",
    "updatedAt",
];

/// An anchor the person set: a label and aliases that lift a matching candidate.
#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub label: String,
    pub aliases: Vec<String>,
    pub weight: i64,
    pub enabled: bool,
}

/// The person's priority preference, or the default when none is saved or it is malformed.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub mode: String,
    pub anchors: Vec<Anchor>,
    pub muted_sources: Vec<String>,
}

impl Default for Model {
    fn default() -> Self {
        Model {
            mode: "balanced".into(),
            anchors: Vec::new(),
            muted_sources: Vec::new(),
        }
    }
}

fn only_keys(map: &serde_json::Map<String, Value>, allowed: &[&str]) -> bool {
    map.keys().all(|k| allowed.contains(&k.as_str()))
}

fn anchor(value: &Value) -> Option<Anchor> {
    let a = value.as_object().filter(|a| only_keys(a, &ANCHOR_KEYS))?;
    let aliases: Vec<String> = a
        .get("aliases")?
        .as_array()?
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect::<Option<_>>()?;
    let weight = a.get("weight")?.as_f64()?;
    (a.get("id")?.is_string()
        && KINDS.contains(&a.get("kind")?.as_str()?)
        && a.get("createdAt")?.is_string()
        && a.get("updatedAt")?.is_string()
        && [-2.0, -1.0, 0.0, 1.0, 2.0].contains(&weight))
    .then(|| Anchor {
        label: a["label"].as_str().map(str::to_owned).unwrap_or_default(),
        aliases,
        weight: weight as i64,
        enabled: a["enabled"].as_bool().unwrap_or(false),
    })
    .filter(|_| {
        a.get("label").is_some_and(Value::is_string)
            && a.get("enabled").is_some_and(Value::is_boolean)
    })
}

/// Reads the stored `priority.model.v1` value. A missing or invalid one means the default.
pub fn parse_model(stored: Option<&Value>) -> Model {
    let parsed = (|| {
        let m = stored?.as_object().filter(|m| only_keys(m, &MODEL_KEYS))?;
        if m.get("version") != Some(&Value::from(1)) || !m.get("updatedAt")?.is_string() {
            return None;
        }
        let mode = m.get("mode")?.as_str().filter(|s| MODES.contains(s))?;
        let anchors = m
            .get("anchors")?
            .as_array()?
            .iter()
            .map(anchor)
            .collect::<Option<Vec<_>>>()?;
        let muted = m
            .get("mutedSources")?
            .as_array()?
            .iter()
            .map(|v| {
                v.as_str()
                    .filter(|s| SOURCES.contains(s))
                    .map(str::to_owned)
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Model {
            mode: mode.to_owned(),
            anchors,
            muted_sources: muted,
        })
    })();
    parsed.unwrap_or_default()
}

/// One thing the scorer ranks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Candidate {
    pub source: String,
    pub title: String,
    /// Local days from today to the due, start and do dates. Negative means past.
    pub due_diff: Option<i64>,
    pub starts_diff: Option<i64>,
    pub do_diff: Option<i64>,
    /// The earliest of due, start, do and occurred-at, in milliseconds, for tie-breaks.
    pub time_ms: Option<i64>,
    pub effort: Option<String>,
    pub explicit_priority: Option<i64>,
    pub signal_type: Option<String>,
    pub text_for_anchor_match: Vec<String>,
    /// Carried through untouched so a result finds its own candidate.
    pub key: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ranked {
    pub key: usize,
    pub score: i64,
    pub band: &'static str,
    pub reasons: Vec<String>,
}

fn band(score: i64) -> &'static str {
    match score {
        85.. => "critical",
        65..=84 => "high",
        35..=64 => "normal",
        _ => "low",
    }
}

fn tokens(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|t| t.len() >= 2)
        .map(str::to_owned)
        .collect()
}

fn contains_sequence(haystack: &[String], needle: &[String]) -> bool {
    !needle.is_empty()
        && needle.len() <= haystack.len()
        && haystack.windows(needle.len()).any(|w| w == needle)
}

fn match_anchors(c: &Candidate, anchors: &[&Anchor]) -> (usize, i64) {
    let text: Vec<String> = c
        .text_for_anchor_match
        .iter()
        .flat_map(|t| tokens(t))
        .collect();
    let (mut score, mut matched) = (0, 0);
    for a in anchors {
        let hit = std::iter::once(&a.label)
            .chain(a.aliases.iter())
            .any(|term| contains_sequence(&text, &tokens(term)));
        if hit {
            score += a.weight * 10;
            matched += 1;
        }
    }
    (matched, score.clamp(-20, 20))
}

fn score_of(c: &Candidate, model: &Model, readiness: f64) -> (i64, Vec<String>) {
    let mut score = 0;
    let mut reasons: Vec<String> = Vec::new();
    let p = c.explicit_priority.unwrap_or(0);
    let weight = usize::try_from(p)
        .ok()
        .and_then(|i| [0, 0, 6, 14, 22, 30].get(i).copied())
        .unwrap_or(0);
    score += weight;
    if weight > 0 {
        reasons.push(format!("priority {p}"));
    }
    let earliest = [c.due_diff, c.starts_diff, c.do_diff]
        .into_iter()
        .flatten()
        .min();
    match earliest {
        Some(d) if d < 0 => {
            score += 35;
            reasons.push("overdue".into());
        }
        Some(0) => {
            score += 28;
            reasons.push("due today".into());
        }
        Some(1) => {
            score += 18;
            reasons.push("due tomorrow".into());
        }
        Some(d) if d <= 7 => {
            score += 8;
            reasons.push("due within 7 days".into());
        }
        _ => {}
    }
    if let Some(s) = c.signal_type.as_deref() {
        if HIGH_PRESSURE.contains(&s) {
            score += 20;
            reasons.push(s.to_owned());
        } else if MEDIUM_PRESSURE.contains(&s) {
            score += 10;
            reasons.push(s.to_owned());
        }
    }
    let enabled: Vec<&Anchor> = model.anchors.iter().filter(|a| a.enabled).collect();
    let (matched, anchor_score) = match_anchors(c, &enabled);
    score += anchor_score;
    if matched > 0 {
        reasons.push(format!(
            "{matched} anchor match{}",
            if matched > 1 { "es" } else { "" }
        ));
    }
    let effort = c.effort.as_deref().unwrap_or("medium");
    if model.mode == "energy_protective" && readiness < 0.45 {
        if effort == "quick" {
            score += 8;
            reasons.push("quick work, low energy".into());
        } else if effort == "large" {
            score -= 12;
        }
    } else if model.mode == "balanced" && readiness < 0.45 && effort == "large" {
        score -= 6;
    }
    if model.mode == "deadline_first"
        && earliest.map_or(true, |d| d > 0)
        && readiness < 0.45
        && effort == "large"
    {
        score -= 10;
    }
    (score.clamp(0, 100), reasons)
}

fn effort_order(effort: Option<&str>) -> i64 {
    match effort.unwrap_or("medium") {
        "quick" => 0,
        "medium" => 1,
        "large" => 2,
        _ => 3,
    }
}

/// A close stand-in for `localeCompare` on titles: letters compare ignoring case first.
fn locale_compare(a: &str, b: &str) -> Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| b.cmp(a))
}

/// Scores and sorts candidates, highest first. `None` means more than [`MAX_CANDIDATES`].
/// Titles that tie on everything else use a plain stand-in order.
pub fn rank(model: &Model, candidates: &[Candidate], readiness: f64) -> Option<Vec<Ranked>> {
    rank_with(model, candidates, readiness, &locale_compare)
}

/// As [`rank`], with the order for titles that tie on everything else supplied by the caller.
pub fn rank_with(
    model: &Model,
    candidates: &[Candidate],
    readiness: f64,
    title_order: &dyn Fn(&str, &str) -> Ordering,
) -> Option<Vec<Ranked>> {
    if candidates.len() > MAX_CANDIDATES {
        return None;
    }
    let mut scored: Vec<(&Candidate, Ranked)> = candidates
        .iter()
        .filter(|c| !model.muted_sources.contains(&c.source))
        .map(|c| {
            let (score, mut reasons) = score_of(c, model, readiness);
            reasons.truncate(4);
            (
                c,
                Ranked {
                    key: c.key,
                    score,
                    band: band(score),
                    reasons,
                },
            )
        })
        .collect();
    scored.sort_by(|(a, ra), (b, rb)| {
        rb.score
            .cmp(&ra.score)
            .then_with(|| {
                a.time_ms
                    .unwrap_or(i64::MAX)
                    .cmp(&b.time_ms.unwrap_or(i64::MAX))
            })
            .then_with(|| {
                b.explicit_priority
                    .unwrap_or(0)
                    .cmp(&a.explicit_priority.unwrap_or(0))
            })
            .then_with(|| effort_order(a.effort.as_deref()).cmp(&effort_order(b.effort.as_deref())))
            .then_with(|| title_order(&a.title, &b.title))
    });
    Some(scored.into_iter().map(|(_, r)| r).collect())
}

/// Signal types a source may report.
pub fn allowed_signal(source: &str, signal_type: &str) -> bool {
    let allowed: &[&str] = match source {
        "tasks" => &[
            "overdue_high_priority",
            "due_soon_high_priority",
            "at_risk_focus",
        ],
        "calendar" => &[
            "event_changed_soon",
            "event_cancelled_soon",
            "prep_needed",
            "dense_schedule",
        ],
        "email" => &[
            "needs_reply_soon",
            "time_sensitive_follow_up",
            "priority_sender_waiting",
        ],
        "notes" => &[
            "decision_changed",
            "priority_anchor_changed",
            "open_loop_added",
        ],
        _ => &[],
    };
    allowed.contains(&signal_type)
}

/// The scorer's signal type for a provider's signal type. An unknown one passes through.
pub fn map_signal(signal_type: &str) -> &str {
    match signal_type {
        "overdue_high_priority"
        | "due_soon_high_priority"
        | "at_risk_focus"
        | "event_changed_soon"
        | "event_cancelled_soon"
        | "time_sensitive_follow_up" => "time_sensitive",
        "prep_needed" => "prep_needed",
        "dense_schedule" => "schedule_density_overload",
        "needs_reply_soon" | "priority_sender_waiting" => "needs_reply",
        "decision_changed" | "priority_anchor_changed" | "open_loop_added" => "planning_impact",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(priority: i64, due_diff: i64) -> Candidate {
        Candidate {
            source: "tasks".into(),
            title: "Ship it".into(),
            due_diff: Some(due_diff),
            explicit_priority: Some(priority),
            signal_type: Some("time_sensitive".into()),
            text_for_anchor_match: vec!["Ship it".into()],
            ..Candidate::default()
        }
    }

    fn one(c: Candidate) -> Ranked {
        rank(&Model::default(), &[c], 1.0).unwrap().remove(0)
    }

    #[test]
    fn bands_follow_the_old_scorer() {
        // 30 + 28 + 20 = 78, high.
        assert_eq!((one(task(5, 0)).score, one(task(5, 0)).band), (78, "high"));
        // 30 + 35 + 20 = 85, critical.
        assert_eq!(one(task(5, -1)).band, "critical");
        // 14 + 28 + 20 = 62, normal: priority 3 due today makes no card.
        assert_eq!(
            (one(task(3, 0)).score, one(task(3, 0)).band),
            (62, "normal")
        );
        assert_eq!(
            one(task(5, 3)).reasons,
            ["priority 5", "due within 7 days", "time_sensitive"]
        );
    }

    #[test]
    fn anchors_lift_and_clamp() {
        let model = Model {
            anchors: vec![Anchor {
                label: "Ship".into(),
                aliases: vec![],
                weight: 2,
                enabled: true,
            }],
            ..Model::default()
        };
        let r = rank(&model, &[task(2, 20)], 1.0).unwrap().remove(0);
        assert_eq!(r.score, 6 + 20 + 20);
        assert!(r.reasons.contains(&"1 anchor match".to_owned()));
    }

    #[test]
    fn muted_sources_drop_out_and_ties_break_by_time_then_title() {
        let model = Model {
            muted_sources: vec!["tasks".into()],
            ..Model::default()
        };
        assert!(rank(&model, &[task(5, 0)], 1.0).unwrap().is_empty());
        let (mut a, mut b) = (task(5, 0), task(5, 0));
        (a.key, a.time_ms, a.title) = (0, Some(20), "B".into());
        (b.key, b.time_ms, b.title) = (1, Some(10), "A".into());
        let keys: Vec<usize> = rank(&Model::default(), &[a, b], 1.0)
            .unwrap()
            .iter()
            .map(|r| r.key)
            .collect();
        assert_eq!(keys, [1, 0]);
    }

    #[test]
    fn model_parse_rejects_extra_keys_and_bad_values() {
        let ok = serde_json::json!({"version":1,"mode":"deadline_first","anchors":[],"mutedSources":["email"],"updatedAt":"x"});
        assert_eq!(parse_model(Some(&ok)).mode, "deadline_first");
        let extra = serde_json::json!({"version":1,"mode":"balanced","anchors":[],"mutedSources":[],"updatedAt":"x","z":1});
        assert_eq!(parse_model(Some(&extra)), Model::default());
        assert_eq!(parse_model(None), Model::default());
    }

    #[test]
    fn signal_tables() {
        assert!(allowed_signal("tasks", "overdue_high_priority"));
        assert!(!allowed_signal("tasks", "needs_reply_soon"));
        assert_eq!(map_signal("dense_schedule"), "schedule_density_overload");
        assert_eq!(map_signal("whatever"), "whatever");
    }
}
