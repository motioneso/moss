//! Owner-scoped background reads of each module's heartbeat tool, with no chat turn.
//!
//! Shared by the heartbeat beat and, later, the proactive checks. The host-side reader runs the
//! tool through the module host as the owner. This file holds the port, the tool map and the
//! strict parse of a tool reply, ported from `collect.ts`.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};
use uuid::Uuid;

/// The sources a heartbeat can read, in the order the old app read them.
pub const SOURCES: [&str; 5] = ["calendar", "tasks", "memory", "sports", "news"];

/// What one beat asks of each source.
pub const READ_HORIZON_HOURS: i64 = 24;
pub const READ_LIMIT: i64 = 20;

/// The read tool behind each source, as `module.tool`.
pub fn read_tool(source: &str) -> Option<&'static str> {
    Some(match source {
        "calendar" => "calendar.heartbeatWindow",
        "tasks" => "tasks.heartbeatWindow",
        "memory" => "commitments.heartbeatOpen",
        "sports" => "sports.heartbeatNextFixtures",
        "news" => "news.heartbeatHeadlines",
        _ => return None,
    })
}

/// Runs one read tool as the owner. The reply is the tool's own result object, with the module
/// host's envelope already removed. Any refusal or failure is an `Err`.
#[async_trait]
pub trait SourceReader: Send + Sync {
    async fn read(&self, actor: Uuid, tool: &str, input: Value) -> Result<Value, ()>;

    /// The same read, telling a refusal apart from a failure and a temporary failure from a lasting one.
    /// A reader that cannot tell reports every error as a lasting failure.
    async fn read_classified(
        &self,
        actor: Uuid,
        tool: &str,
        input: Value,
    ) -> Result<Value, ReadFailure> {
        self.read(actor, tool, input)
            .await
            .map_err(|()| ReadFailure::Failed { retryable: false })
    }
}

/// Why a read gave no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadFailure {
    /// The module refused the owner access.
    Refused,
    /// The read itself failed. A retryable failure may succeed on a later try.
    Failed { retryable: bool },
}

pub type Reader = Arc<dyn SourceReader>;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub entity_key: String,
    pub episode_key: String,
    pub title: String,
    pub at: Option<String>,
    pub kind: String,
    pub facts: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceRead {
    pub source: &'static str,
    pub revision: String,
    pub next_boundary_at: Option<String>,
    pub items: Vec<Item>,
}

fn parse_item(value: &Value) -> Option<Item> {
    let text = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_owned);
    let at = match value.get("at")? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        _ => return None,
    };
    let facts = value.get("facts")?;
    if !(facts.is_object() || facts.is_array()) {
        return None;
    }
    Some(Item {
        entity_key: text("entityKey")?,
        episode_key: text("episodeKey")?,
        title: text("title")?,
        at,
        kind: text("kind")?,
        facts: facts.clone(),
    })
}

/// A tool reply as a read, or `None` when its shape is wrong. One bad item rejects the whole read.
pub fn parse_read(source: &'static str, value: &Value) -> Option<SourceRead> {
    let revision = value.get("revision")?.as_str()?.to_owned();
    let items = value
        .get("items")?
        .as_array()?
        .iter()
        .map(parse_item)
        .collect::<Option<Vec<_>>>()?;
    let next_boundary_at = value
        .get("nextBoundaryAt")
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some(SourceRead {
        source,
        revision,
        next_boundary_at,
        items,
    })
}

pub struct Collected {
    pub reads: Vec<SourceRead>,
    pub unavailable: Vec<&'static str>,
}

/// Reads each source in order. A refused, failed or malformed read marks that source unavailable.
pub async fn collect_sources(
    reader: &dyn SourceReader,
    actor: Uuid,
    sources: &[&'static str],
) -> Collected {
    let mut out = Collected {
        reads: Vec::new(),
        unavailable: Vec::new(),
    };
    for &source in sources {
        let parsed = match read_tool(source) {
            Some(tool) => reader
                .read(
                    actor,
                    tool,
                    json!({ "horizonHours": READ_HORIZON_HOURS, "limit": READ_LIMIT }),
                )
                .await
                .ok()
                .and_then(|v| parse_read(source, &v)),
            None => None,
        };
        match parsed {
            Some(read) => out.reads.push(read),
            None => out.unavailable.push(source),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item() -> Value {
        json!({"entityKey":"t1","episodeKey":"e1","title":"Pay rent","at":"2026-12-09T09:00:00Z","kind":"task","facts":{"n":1}})
    }

    #[test]
    fn a_good_reply_parses() {
        let v = json!({"source":"tasks","revision":"r1","nextBoundaryAt":null,"freshness":"fresh","truncated":false,"items":[item()]});
        let read = parse_read("tasks", &v).unwrap();
        assert_eq!(read.revision, "r1");
        assert_eq!(read.items.len(), 1);
        assert_eq!(read.next_boundary_at, None);
    }

    #[test]
    fn a_malformed_item_or_reply_is_rejected() {
        let mut bad = item();
        bad["at"] = json!(5);
        assert!(parse_read("tasks", &json!({"revision":"r","items":[bad]})).is_none());
        let mut missing = item();
        missing.as_object_mut().unwrap().remove("at");
        assert!(parse_read("tasks", &json!({"revision":"r","items":[missing]})).is_none());
        let mut flat = item();
        flat["facts"] = json!("x");
        assert!(parse_read("tasks", &json!({"revision":"r","items":[flat]})).is_none());
        assert!(parse_read("tasks", &json!({"items":[]})).is_none());
        assert!(parse_read("tasks", &json!({"revision":"r"})).is_none());
        assert!(parse_read("tasks", &json!("x")).is_none());
    }

    struct Fake;
    #[async_trait]
    impl SourceReader for Fake {
        async fn read(&self, _: Uuid, tool: &str, input: Value) -> Result<Value, ()> {
            assert_eq!(input, json!({"horizonHours":24,"limit":20}));
            match tool {
                "tasks.heartbeatWindow" => Ok(json!({"revision":"r","items":[item()]})),
                "calendar.heartbeatWindow" => Ok(json!({"revision": 3, "items": []})),
                _ => Err(()),
            }
        }
    }

    #[tokio::test]
    async fn refused_and_malformed_reads_are_unavailable() {
        let got = collect_sources(&Fake, Uuid::new_v4(), &["calendar", "tasks", "news"]).await;
        assert_eq!(got.reads.len(), 1);
        assert_eq!(got.unavailable, vec!["calendar", "news"]);
    }
}
