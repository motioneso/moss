//! F55: heartbeat source, mute, checkpoint and allowance decisions, without a database.
//! Each test has a nearby opposite input; the F55 report records removal controls as well.
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use async_trait::async_trait;
use chrono::{Duration, NaiveDate};
use moss_host_jobs::heartbeat::{
    changed_sources, filter_candidates, finding_key, is_muted, next_attempt, Candidate, Checkpoint,
    MuteRule,
};
use moss_host_jobs::source_read::{collect_sources, Item, SourceRead, SourceReader, SOURCES};
use serde_json::{json, Value};
use uuid::Uuid;

fn item() -> Item {
    Item {
        entity_key: "rent".into(),
        episode_key: "due-today".into(),
        title: "Pay RENT".into(),
        at: None,
        kind: "task".into(),
        facts: json!({}),
    }
}

struct Reader {
    actor: Uuid,
    tool: &'static str,
    reply: Result<Value, ()>,
    calls: Mutex<Vec<String>>,
}

#[async_trait]
impl SourceReader for Reader {
    async fn read(&self, actor: Uuid, tool: &str, input: Value) -> Result<Value, ()> {
        assert_eq!(actor, self.actor);
        assert_eq!(tool, self.tool);
        assert_eq!(input, json!({"horizonHours":24,"limit":20}));
        self.calls.lock().unwrap().push(tool.into());
        self.reply.clone()
    }
}

fn reply() -> Value {
    json!({"revision":"new","nextBoundaryAt":null,"items":[{
        "entityKey":"rent","episodeKey":"due-today","title":"Pay RENT","at":null,"kind":"task","facts":{}
    }]})
}

async fn source_pair(source: &'static str, tool: &'static str) {
    let actor = Uuid::new_v4();
    let reader = Reader {
        actor,
        tool,
        reply: Ok(reply()),
        calls: Mutex::new(vec![]),
    };
    // Disabled: no read, no item, no unavailable entry. Enabled: this source's exact tool.
    let disabled = collect_sources(&reader, actor, &[]).await;
    assert!(disabled.reads.is_empty() && disabled.unavailable.is_empty());
    assert!(reader.calls.lock().unwrap().is_empty());
    let enabled = collect_sources(&reader, actor, &[source]).await;
    assert_eq!(enabled.reads.len(), 1);
    assert_eq!(enabled.reads[0].source, source);
    assert_eq!(enabled.reads[0].items, vec![item()]);
    assert!(enabled.unavailable.is_empty());
    assert_eq!(*reader.calls.lock().unwrap(), vec![tool]);
}

macro_rules! source_test {
    ($test:ident, $source:literal, $tool:literal) => {
        #[tokio::test]
        async fn $test() {
            source_pair($source, $tool).await;
        }
    };
}
source_test!(source_calendar, "calendar", "calendar.heartbeatWindow");
source_test!(source_tasks, "tasks", "tasks.heartbeatWindow");
source_test!(source_memory, "memory", "commitments.heartbeatOpen");
source_test!(source_sports, "sports", "sports.heartbeatNextFixtures");
source_test!(source_news, "news", "news.heartbeatHeadlines");

#[test]
fn source_inventory_is_the_legacy_five_in_order() {
    assert_eq!(SOURCES, ["calendar", "tasks", "memory", "sports", "news"]);
}

#[tokio::test]
async fn unavailable_sources_never_become_evidence() {
    for source in SOURCES {
        let tool = moss_host_jobs::source_read::read_tool(source).unwrap();
        for bad in [
            Err(()),
            Ok(json!({"revision":7,"items":[]})),
            Ok(json!({"revision":"r","items":[{}]})),
        ] {
            let reader = Reader {
                actor: Uuid::new_v4(),
                tool,
                reply: bad,
                calls: Mutex::new(vec![]),
            };
            let got = collect_sources(&reader, reader.actor, &[source]).await;
            assert!(got.reads.is_empty());
            assert_eq!(got.unavailable, vec![source]);
            assert_eq!(reader.calls.lock().unwrap().len(), 1);
        }
    }
    source_pair("tasks", "tasks.heartbeatWindow").await;
}

fn item_rule() -> MuteRule {
    MuteRule {
        scope: "item".into(),
        source: Some("tasks".into()),
        entity_key: Some("rent".into()),
        topic: None,
    }
}

fn topic(topic: Option<&str>) -> MuteRule {
    MuteRule {
        scope: "topic".into(),
        source: None,
        entity_key: None,
        topic: topic.map(Into::into),
    }
}

#[test]
fn item_mute_requires_source() {
    assert!(is_muted(&[item_rule()], "tasks", &item()));
    assert!(!is_muted(&[item_rule()], "calendar", &item()));
}

#[test]
fn item_mute_requires_entity() {
    assert!(is_muted(&[item_rule()], "tasks", &item()));
    let mut other = item();
    other.entity_key = "other".into();
    assert!(!is_muted(&[item_rule()], "tasks", &other));
}

#[test]
fn topic_mute_matches_case_insensitive_substrings_across_sources() {
    for source in SOURCES {
        assert!(is_muted(&[topic(Some("rEnT"))], source, &item()));
        assert!(!is_muted(&[topic(Some("dentist"))], source, &item()));
    }
}

#[test]
fn topic_mute_ignores_null_and_empty() {
    for text in [None, Some("")] {
        assert!(!is_muted(&[topic(text)], "tasks", &item()));
    }
    assert!(is_muted(&[topic(Some("rent"))], "tasks", &item()));
}

#[test]
fn topic_mute_ignores_whitespace_without_trimming_nonblank_match() {
    assert!(!is_muted(
        &[topic(Some("  "))],
        "tasks",
        &Item {
            title: "Pay  RENT".into(),
            ..item()
        }
    ));
    assert!(!is_muted(&[topic(Some(" rent "))], "tasks", &item()));
    assert!(is_muted(&[topic(Some(" rent"))], "tasks", &item()));
}

#[test]
fn filter_drops_a_mute_but_keeps_an_unmuted_candidate() {
    let c = Candidate {
        finding_id: Uuid::new_v4(),
        source: "tasks",
        item: item(),
    };
    assert!(filter_candidates(vec![c.clone()], &[item_rule()], &HashSet::new()).is_empty());
    assert_eq!(filter_candidates(vec![c], &[], &HashSet::new()).len(), 1);
}

#[test]
fn settled_key_requires_source_entity_and_episode() {
    let c = Candidate {
        finding_id: Uuid::new_v4(),
        source: "tasks",
        item: item(),
    };
    let keys = HashSet::from([finding_key("tasks", "rent", "due-today")]);
    assert!(filter_candidates(vec![c.clone()], &[], &keys).is_empty());
    for changed in [
        Candidate {
            source: "calendar",
            ..c.clone()
        },
        Candidate {
            item: Item {
                entity_key: "other".into(),
                ..item()
            },
            ..c.clone()
        },
        Candidate {
            item: Item {
                episode_key: "tomorrow".into(),
                ..item()
            },
            ..c
        },
    ] {
        assert_eq!(filter_candidates(vec![changed], &[], &keys).len(), 1);
    }
}

fn checkpoint_pair(saved: Option<Checkpoint>, expected: bool) {
    let now = "2026-12-12T18:00:00Z".parse().unwrap();
    let read = SourceRead {
        source: "tasks",
        revision: "new".into(),
        next_boundary_at: None,
        items: vec![item()],
    };
    let checkpoints = saved
        .map(|s| HashMap::from([("tasks".into(), s)]))
        .unwrap_or_default();
    assert_eq!(
        changed_sources(&[read], &checkpoints, now).contains("tasks"),
        expected
    );
}

#[test]
fn checkpoint_missing_is_changed() {
    checkpoint_pair(None, true);
    checkpoint_pair(
        Some(Checkpoint {
            revision: "new".into(),
            next_boundary_at: None,
        }),
        false,
    );
}

#[test]
fn checkpoint_revision_is_changed() {
    checkpoint_pair(
        Some(Checkpoint {
            revision: "old".into(),
            next_boundary_at: None,
        }),
        true,
    );
    checkpoint_pair(
        Some(Checkpoint {
            revision: "new".into(),
            next_boundary_at: None,
        }),
        false,
    );
}

#[test]
fn checkpoint_elapsed_boundary_includes_equality() {
    let now = "2026-12-12T18:00:00Z".parse().unwrap();
    for boundary in [now - Duration::seconds(1), now] {
        checkpoint_pair(
            Some(Checkpoint {
                revision: "new".into(),
                next_boundary_at: Some(boundary),
            }),
            true,
        );
    }
    checkpoint_pair(
        Some(Checkpoint {
            revision: "new".into(),
            next_boundary_at: Some(now + Duration::seconds(1)),
        }),
        false,
    );
}

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 12).unwrap()
}

#[test]
fn allowance_first_and_last_attempt_then_local_cap() {
    let d = day();
    assert_eq!(next_attempt(&[], d, d), Some(1));
    assert_eq!(next_attempt(&[d; 5], d, d), Some(6));
    assert_eq!(next_attempt(&[d; 6], d, d), None);
    assert_eq!(next_attempt(&[d; 7], d, d), None);
}

#[test]
fn allowance_utc_cap_is_independent_of_local_cap() {
    let d = day();
    let mut charges = vec![d - Duration::days(1); 6];
    charges.extend([d + Duration::days(1); 5]);
    assert_eq!(next_attempt(&charges, d, d), Some(1));
    charges.push(d + Duration::days(1));
    assert_eq!(next_attempt(&charges, d, d), None);
}

#[test]
fn allowance_utc_window_includes_both_adjacent_days_only() {
    let d = day();
    for delta in [-1, 1] {
        let mut charges = vec![d + Duration::days(delta); 6];
        charges.extend([d; 5]);
        assert_eq!(next_attempt(&charges, d, d), Some(6));
        charges.push(d + Duration::days(delta));
        assert_eq!(next_attempt(&charges, d, d), None);
    }
    for delta in [-2, 2] {
        assert_eq!(
            next_attempt(&[d + Duration::days(delta); 12], d, d),
            Some(1)
        );
    }
}

#[test]
fn allowance_local_day_can_differ_from_utc_day() {
    let utc = day();
    for delta in [-1, 1] {
        let local = utc + Duration::days(delta);
        assert_eq!(next_attempt(&[utc; 6], local, utc), Some(1));
        assert_eq!(next_attempt(&[local; 6], local, utc), None);
    }
}
