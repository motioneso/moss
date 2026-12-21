//! `chat.extract-facts`: turns one saved chat turn into memory. The job stores a source
//! episode, asks the model for candidate facts, files each candidate, and promotes only the
//! low-risk volunteered ones. Payloads carry ids only. The turn text is read inside the job.
//! Like the old app, a failed extraction never fails the job.
//!
//! The old rules are regular expressions, and this crate has no regex engine. Postgres
//! evaluates them (`\y` is its word boundary), as the chat store does for sensitive text.

use chrono::{DateTime, Utc};
use moss_platform_contracts::Error;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::chat_jobs::{db, uuid_param};
use crate::model_jobs::Ability;
use crate::HostJobs;

pub const EXTRACT_FACTS: &str = "chat.extract-facts";

/// The payload and key for one saved turn's extraction run. Ids only. The key comes from the
/// reply's id, so one reply queues at most one run.
pub fn extract_facts_job(
    actor: Uuid,
    thread: Uuid,
    user_message: Uuid,
    assistant_message: Uuid,
) -> (Value, Uuid) {
    let params = json!({ "threadId": thread, "userMessageId": user_message, "assistantMessageId": assistant_message });
    (
        crate::payload_with(actor, EXTRACT_FACTS, params),
        Uuid::new_v5(&assistant_message, b"extract-facts"),
    )
}

/// Queues one extraction run for a saved turn.
pub async fn enqueue_extract_facts(
    queue: &moss_platform_jobs::Queue,
    actor: Uuid,
    thread: Uuid,
    user_message: Uuid,
    assistant_message: Uuid,
) -> Result<(), Error> {
    let (payload, key) = extract_facts_job(actor, thread, user_message, assistant_message);
    queue
        .enqueue(
            moss_platform_contracts::Actor::from_authenticated_session(actor, Uuid::new_v4()),
            EXTRACT_FACTS,
            payload,
            key,
            Utc::now(),
        )
        .await
        .map(|_| ())
}

const MAX_OUTPUT_TOKENS: u32 = 512;
const MAX_CANDIDATES_PER_TURN: usize = 8;
const SENSITIVE: &str = moss_chat_store::SENSITIVE;

const SOCIAL_CHATTER: &str = r"^(hi|hello|hey|thanks|thank you|ok|okay|cool|sounds good)[\s!.]*$";
const EXPLICIT_TRIGGER: &str = r"\y(remember|don't forget|note that|save this|i prefer|i like|i hate|i want you to|we decided|decision|let's go with|approved|my goal|priority|focus|deadline|actually|that's wrong|i will|i need to|remind me|follow up)\y|(^|\W)no,\s";
const CONCRETE_MARKER: &str = r"\y(approved|decided|deadline|today|tomorrow|yesterday|\d{4}-\d{2}-\d{2}|january|february|march|april|may|june|july|august|september|october|november|december|need to|will|shipped|blocked)\y";
const NAMED_SUBJECT: &str = r"\y(project|person|client|team|ben|jarvis|rfa-\d+|#[0-9]+)\y";
const MEMORY_COMMAND: &str = r"\y(remember|don't forget|note that|save this)\y";
const CORRECTION: &str = r"\y(actually|correction|correcting|that's wrong|that is wrong|instead|rather than)\y|(^|\W)no,\s|not\s+[^.?!\n]{1,80}\y(?:but|use|prefer|go with)\y";

const ENTITY_KINDS: &[&str] = &[
    "person",
    "project",
    "preference",
    "goal",
    "constraint",
    "decision",
    "topic",
    "place",
    "organization",
    "self",
];
const FACT_PREDICATES: &[&str] = &[
    "prefers",
    "works_on",
    "has_goal",
    "has_constraint",
    "decided",
    "related_to",
    "owes",
    "waiting_on",
    "mentioned_in",
    "alias_of",
];
const KINDS: &[&str] = &["entity", "fact", "alias", "supersession", "conflict"];
const ACTIONS: &[&str] = &["create", "update", "link", "supersede", "reject"];
const SELF_SUBJECTS: &[&str] = &["self", "user", "me", "myself", "i", "the user"];

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fact {
    pub subject: String,
    pub predicate: String,
    pub object_text: Option<String>,
    pub object_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Candidate {
    pub kind: String,
    pub action: String,
    /// kind, name, summary
    pub entity: Option<(String, String, Option<String>)>,
    pub fact: Option<Fact>,
    /// alias, target name
    pub alias: Option<(String, String)>,
    pub volunteered: bool,
    pub confidence: f64,
    pub importance: f64,
    pub source_excerpt: String,
    pub rationale: String,
    pub is_sensitive: bool,
    pub supersedes_ids: Option<Vec<String>>,
}

impl Candidate {
    /// Every text field the sensitive-text check reads.
    fn texts(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some((_, name, summary)) = &self.entity {
            out.push(name.clone());
            out.extend(summary.clone());
        }
        if let Some(f) = &self.fact {
            out.push(f.subject.clone());
            out.extend(f.object_text.clone());
            out.extend(f.object_name.clone());
        }
        if let Some((alias, target)) = &self.alias {
            out.push(alias.clone());
            out.push(target.clone());
        }
        out.push(self.source_excerpt.clone());
        out.push(self.rationale.clone());
        out
    }

    /// The stored candidate document, with the old app's key names and omissions.
    fn payload(&self) -> Value {
        let mut m = Map::new();
        m.insert("kind".into(), json!(self.kind));
        m.insert("action".into(), json!(self.action));
        if let Some((kind, name, summary)) = &self.entity {
            let mut e = Map::new();
            e.insert("kind".into(), json!(kind));
            e.insert("name".into(), json!(name));
            if let Some(s) = summary {
                e.insert("summary".into(), json!(s));
            }
            m.insert("entity".into(), Value::Object(e));
        }
        if let Some(f) = &self.fact {
            let mut o = Map::new();
            o.insert("subject".into(), json!(f.subject));
            o.insert("predicate".into(), json!(f.predicate));
            if let Some(t) = &f.object_text {
                o.insert("objectText".into(), json!(t));
            }
            if let Some(n) = &f.object_name {
                o.insert("objectName".into(), json!(n));
            }
            m.insert("fact".into(), Value::Object(o));
        }
        if let Some((alias, target)) = &self.alias {
            m.insert(
                "alias".into(),
                json!({"alias": alias, "targetName": target}),
            );
        }
        m.insert(
            "provenance".into(),
            json!(if self.volunteered {
                "volunteered"
            } else {
                "inferred"
            }),
        );
        m.insert("confidence".into(), json!(self.confidence));
        m.insert("importance".into(), json!(self.importance));
        m.insert("sourceExcerpt".into(), json!(self.source_excerpt));
        m.insert("rationale".into(), json!(self.rationale));
        m.insert("isSensitive".into(), json!(self.is_sensitive));
        if let Some(ids) = &self.supersedes_ids {
            m.insert("supersedesIds".into(), json!(ids));
        }
        Value::Object(m)
    }

    /// Dedupe key. The same tuple the old app hashed, so filed candidates keep matching.
    fn signature(&self) -> String {
        let part = |s: &str| {
            s.trim()
                .to_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let fact = self.fact.as_ref();
        let tuple = [
            self.kind.clone(),
            self.action.clone(),
            fact.map(|f| f.subject.clone())
                .or_else(|| self.entity.as_ref().map(|e| e.1.clone()))
                .unwrap_or_default(),
            fact.map(|f| f.predicate.clone()).unwrap_or_default(),
            fact.and_then(|f| f.object_name.clone().or_else(|| f.object_text.clone()))
                .unwrap_or_default(),
            self.alias.as_ref().map(|a| a.0.clone()).unwrap_or_default(),
            self.alias.as_ref().map(|a| a.1.clone()).unwrap_or_default(),
        ]
        .iter()
        .map(|s| part(s))
        .collect::<Vec<_>>()
        .join("|");
        format!("{:x}", Sha256::digest(tuple.as_bytes()))
    }

    fn record_kind(&self) -> &'static str {
        if self.kind == "alias" {
            return "alias";
        }
        match self.fact.as_ref().map(|f| f.predicate.as_str()) {
            Some("prefers") => "preference",
            Some("has_goal") => "goal",
            Some("has_constraint") => "constraint",
            Some("decided") => "decision",
            Some("alias_of") => "alias",
            Some("related_to") => "relationship",
            _ if !self.volunteered => "inference",
            _ => "fact",
        }
    }
}

/// The first `n` UTF-16 units of `s`, cut on a character edge. The old app counted that way.
fn utf16_prefix(s: &str, n: usize) -> String {
    let mut used = 0;
    let mut out = String::new();
    for c in s.chars() {
        used += c.len_utf16();
        if used > n {
            break;
        }
        out.push(c);
    }
    out
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

pub(crate) fn build_prompt(
    user: &str,
    assistant: &str,
    title: &str,
    active: &[(Uuid, String)],
) -> String {
    let active = active
        .iter()
        .take(30)
        .map(|(id, text)| format!("{id}: {}", utf16_prefix(text, 180)))
        .collect::<Vec<_>>()
        .join("\n");
    [
        "Extract durable memory candidates from one chat turn.".to_owned(),
        "Return ONLY JSON matching MemoryCandidate[]. No markdown, prose, or code fences.".to_owned(),
        "Discard credentials, tokens, passwords, OAuth data, financial account numbers, and secrets.".to_owned(),
        "Do not create commitments, reminders, tasks, or follow-up jobs.".to_owned(),
        "Use volunteered only for direct user statements; otherwise inferred.".to_owned(),
        "supersedesIds may reference only ids from ACTIVE MEMORY.".to_owned(),
        "Fact subject is \"self\" when the fact is about the user, otherwise the name of the person or thing it describes.".to_owned(),
        String::new(),
        format!("THREAD: {title}"),
        format!("ACTIVE MEMORY:\n{}", if active.is_empty() { "(none)" } else { &active }),
        String::new(),
        format!("USER:\n{user}"),
        String::new(),
        format!("ASSISTANT:\n{assistant}"),
    ]
    .join("\n")
}

fn text_of(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
}

fn object_of(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| v.is_object())
}

fn parse_entity(v: Option<&Value>) -> Option<(String, String, Option<String>)> {
    let v = object_of(v)?;
    let kind = v.get("kind")?.as_str()?;
    if !ENTITY_KINDS.contains(&kind) {
        return None;
    }
    let name = text_of(v, "name").filter(|n| !n.is_empty())?;
    Some((kind.to_owned(), name, text_of(v, "summary")))
}

fn parse_fact(v: Option<&Value>) -> Option<Fact> {
    let v = object_of(v)?;
    let subject = text_of(v, "subject").filter(|s| !s.is_empty())?;
    let predicate = v.get("predicate")?.as_str()?;
    if !FACT_PREDICATES.contains(&predicate) {
        return None;
    }
    let text = text_of(v, "objectText").unwrap_or_default();
    let name = text_of(v, "objectName").unwrap_or_default();
    if text.is_empty() == name.is_empty() {
        return None;
    }
    Some(if text.is_empty() {
        Fact {
            subject,
            predicate: predicate.to_owned(),
            object_text: None,
            object_name: Some(name),
        }
    } else {
        Fact {
            subject,
            predicate: predicate.to_owned(),
            object_text: Some(text),
            object_name: None,
        }
    })
}

fn parse_alias(v: Option<&Value>) -> Option<(String, String)> {
    let v = object_of(v)?;
    let alias = text_of(v, "alias").filter(|s| !s.is_empty())?;
    let target = text_of(v, "targetName").filter(|s| !s.is_empty())?;
    Some((alias, target))
}

fn parse_candidate(v: &Value) -> Option<Candidate> {
    if !v.is_object() {
        return None;
    }
    let kind = v.get("kind")?.as_str().filter(|k| KINDS.contains(k))?;
    let action = v.get("action")?.as_str().filter(|a| ACTIONS.contains(a))?;
    let entity = parse_entity(v.get("entity"));
    let fact = parse_fact(v.get("fact"));
    let alias = parse_alias(v.get("alias"));
    if entity.is_none() && fact.is_none() && alias.is_none() {
        return None;
    }
    let source_excerpt = text_of(v, "sourceExcerpt").unwrap_or_default();
    let rationale = text_of(v, "rationale").unwrap_or_default();
    if source_excerpt.is_empty() || rationale.is_empty() {
        return None;
    }
    let number = |key: &str, default: f64| {
        v.get(key)
            .and_then(Value::as_f64)
            .unwrap_or(default)
            .clamp(0.0, 1.0)
    };
    Some(Candidate {
        kind: kind.to_owned(),
        action: action.to_owned(),
        entity,
        fact,
        alias,
        volunteered: v.get("provenance").and_then(Value::as_str) == Some("volunteered"),
        confidence: number("confidence", 0.0),
        importance: number("importance", 0.5),
        source_excerpt: utf16_prefix(&source_excerpt, 1200),
        rationale: utf16_prefix(&rationale, 500),
        is_sensitive: v.get("isSensitive") == Some(&Value::Bool(true)),
        supersedes_ids: v.get("supersedesIds").and_then(Value::as_array).map(|a| {
            a.iter()
                .filter_map(|i| i.as_str().map(str::to_owned))
                .collect()
        }),
    })
}

/// The candidates in the model's answer. Anything that is not a JSON array gives none. Sensitive
/// text is checked later, in the database.
pub(crate) fn parse_candidates(text: &str) -> Vec<Candidate> {
    match serde_json::from_str::<Value>(text.trim()) {
        Ok(Value::Array(items)) => items.iter().filter_map(parse_candidate).collect(),
        _ => Vec::new(),
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Decision {
    Promote(&'static str),
    Pending(&'static str),
}

pub(crate) fn decide(
    c: &Candidate,
    explicit_command: bool,
    explicit_correction: bool,
    grounded: bool,
) -> Decision {
    use Decision::*;
    if !c.volunteered {
        return Pending("inferred");
    }
    if c.is_sensitive {
        return Pending("sensitive");
    }
    if matches!(
        c.fact.as_ref().map(|f| f.predicate.as_str()),
        Some("owes" | "waiting_on")
    ) {
        return Pending("commitment_pending_537");
    }
    if c.kind == "supersession" {
        return if grounded && explicit_correction && c.confidence >= 0.85 {
            Promote("grounded_correction")
        } else {
            Pending("ungrounded_correction")
        };
    }
    if c.kind == "alias" {
        return if c.confidence >= 0.9 {
            Promote("existing_entity_alias")
        } else {
            Pending("low_confidence")
        };
    }
    if explicit_command && c.confidence >= 0.7 {
        return Promote("explicit_memory_command");
    }
    let profile = c.kind == "entity"
        || matches!(
            c.fact.as_ref().map(|f| f.predicate.as_str()),
            Some("prefers" | "has_goal" | "has_constraint" | "decided")
        );
    if profile && c.confidence >= 0.8 {
        return Promote("explicit_profile");
    }
    Pending("low_confidence")
}

struct Pg<'a>(&'a tokio_postgres::Client);

impl Pg<'_> {
    async fn matches(&self, text: &str, pattern: &str) -> Result<bool, Error> {
        let row = self
            .0
            .query_one("SELECT $1::text ~* $2::text", &[&text, &pattern])
            .await
            .map_err(db)?;
        Ok(row.get(0))
    }

    async fn any_sensitive(&self, texts: &[String]) -> Result<bool, Error> {
        let row = self
            .0
            .query_one(
                "SELECT COALESCE(bool_or(t ~* $2::text), false) FROM unnest($1::text[]) t",
                &[&texts, &SENSITIVE],
            )
            .await
            .map_err(db)?;
        Ok(row.get(0))
    }

    async fn should_distill(&self, user: &str, assistant: &str) -> Result<bool, Error> {
        let user = user.trim();
        if format!("{user}\n{assistant}").trim().is_empty()
            || self.matches(user, SOCIAL_CHATTER).await?
        {
            return Ok(false);
        }
        if self.matches(user, EXPLICIT_TRIGGER).await? {
            return Ok(true);
        }
        if self.matches(user, NAMED_SUBJECT).await? && self.matches(user, CONCRETE_MARKER).await? {
            return Ok(true);
        }
        Ok(utf16_len(user) >= 240 && self.matches(user, CONCRETE_MARKER).await?)
    }

    async fn upsert_search(&self, kind: &str, id: Uuid, text: &str) -> Result<(), Error> {
        self.0
            .execute(
                "INSERT INTO app.memory_search_documents(owner_user_id,target_kind,target_id,search_text,embedding,embed_model_name,embed_model_version,status,updated_at)
                 VALUES(app.current_actor_user_id(),$1,$2,$3,NULL,NULL,NULL,'active',now())
                 ON CONFLICT (owner_user_id,target_kind,target_id) DO UPDATE SET
                   search_text = EXCLUDED.search_text, embedding = EXCLUDED.embedding,
                   embed_model_name = EXCLUDED.embed_model_name, embed_model_version = EXCLUDED.embed_model_version,
                   status = 'active', updated_at = now()",
                &[&kind, &id, &text],
            )
            .await
            .map_err(db)?;
        Ok(())
    }

    async fn find_entities(&self, name: &str) -> Result<Vec<Uuid>, Error> {
        let normalized = name.trim().to_lowercase();
        let rows = self
            .0
            .query(
                "SELECT e.id FROM app.memory_entities e
                  WHERE e.owner_user_id = app.current_actor_user_id() AND e.status = 'active' AND e.kind <> 'self'
                    AND (lower(e.name) = $1 OR EXISTS (
                          SELECT 1 FROM app.memory_aliases a
                           WHERE a.owner_user_id = e.owner_user_id AND a.entity_id = e.id AND a.normalized_alias = $1))
                  ORDER BY e.created_at, e.id",
                &[&normalized],
            )
            .await
            .map_err(db)?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    async fn create_entity(
        &self,
        kind: &str,
        name: &str,
        summary: &str,
        importance: f64,
    ) -> Result<Uuid, Error> {
        let row = self
            .0
            .query_one(
                "INSERT INTO app.memory_entities(owner_user_id,kind,name,summary,importance,pinned)
                 VALUES(app.current_actor_user_id(),$1,$2,$3,$4::float8,false) RETURNING id",
                &[&kind, &name, &summary, &importance],
            )
            .await
            .map_err(db)?;
        let id: Uuid = row.get(0);
        self.upsert_search("entity", id, format!("{name} {summary}").trim())
            .await?;
        Ok(id)
    }

    async fn self_entity(&self) -> Result<Uuid, Error> {
        self.0
            .execute(
                "INSERT INTO app.memory_entities(owner_user_id,kind,name,summary)
                 VALUES(app.current_actor_user_id(),'self','Self','Owner self memory root')
                 ON CONFLICT (owner_user_id) WHERE kind = 'self' DO NOTHING",
                &[],
            )
            .await
            .map_err(db)?;
        let row = self
            .0
            .query_one("SELECT id FROM app.memory_entities WHERE owner_user_id = app.current_actor_user_id() AND kind = 'self'", &[])
            .await
            .map_err(db)?;
        Ok(row.get(0))
    }

    /// The entity a fact is about. None when several entities share the name.
    async fn subject(&self, subject: &str) -> Result<Option<Uuid>, Error> {
        let name = subject.trim();
        if SELF_SUBJECTS.contains(&name.to_lowercase().as_str()) {
            return Ok(Some(self.self_entity().await?));
        }
        let found = self.find_entities(name).await?;
        match found.as_slice() {
            [] => Ok(Some(self.create_entity("topic", name, "", 0.5).await?)),
            [one] => Ok(Some(*one)),
            _ => Ok(None),
        }
    }

    async fn active_fact(&self, id: Uuid) -> Result<bool, Error> {
        let row = self
            .0
            .query_opt(
                "SELECT 1 FROM app.memory_facts
                  WHERE owner_user_id = app.current_actor_user_id()
                    AND (recording_side IS NULL OR app.memory_recording_fact_eligible(owner_user_id,id,recording_side))
                    AND id = $1 AND status = 'active' AND (valid_to IS NULL OR valid_to > now())",
                &[&id],
            )
            .await
            .map_err(db)?;
        Ok(row.is_some())
    }

    async fn supersede(&self, id: Uuid) -> Result<(), Error> {
        let done = self
            .0
            .execute(
                "UPDATE app.memory_facts SET status = 'superseded', valid_to = now(), updated_at = now()
                  WHERE owner_user_id = app.current_actor_user_id() AND id = $1",
                &[&id],
            )
            .await
            .map_err(db)?;
        if done > 0 {
            self.0
                .execute(
                    "UPDATE app.memory_search_documents SET status = 'inactive', updated_at = now()
                      WHERE owner_user_id = app.current_actor_user_id() AND target_kind = 'fact' AND target_id = $1",
                    &[&id],
                )
                .await
                .map_err(db)?;
        }
        Ok(())
    }

    async fn create_fact(
        &self,
        episode: Uuid,
        subject: Uuid,
        c: &Candidate,
        agent_space_id: Option<&str>,
    ) -> Result<(), Error> {
        let f = c.fact.as_ref().ok_or(Error::InvalidPayload)?;
        let object = f.object_text.clone().or_else(|| f.object_name.clone());
        let provenance = if c.volunteered {
            "volunteered"
        } else {
            "inferred"
        };
        let row = self
            .0
            .query_one(
                "INSERT INTO app.memory_facts(owner_user_id,subject_entity_id,predicate,object_entity_id,object_text,record_kind,confidence,provenance,importance,pinned,agent_space_id)
                 VALUES(app.current_actor_user_id(),$1,$2,NULL,$3,$4,$5::float8,$6,$7::float8,false,$8) RETURNING id",
                &[&subject, &f.predicate, &object, &c.record_kind(), &c.confidence, &provenance, &c.importance, &agent_space_id],
            )
            .await
            .map_err(db)?;
        let id: Uuid = row.get(0);
        self.0
            .execute(
                "INSERT INTO app.memory_fact_sources(owner_user_id,fact_id,episode_id) VALUES(app.current_actor_user_id(),$1,$2)",
                &[&id, &episode],
            )
            .await
            .map_err(db)?;
        let subject_name: Option<String> = self
            .0
            .query_opt(
                "SELECT name FROM app.memory_entities WHERE owner_user_id = app.current_actor_user_id() AND kind <> 'self' AND id = $1",
                &[&subject],
            )
            .await
            .map_err(db)?
            .map(|r| r.get(0));
        let text = [subject_name, Some(f.predicate.clone()), object.clone()]
            .into_iter()
            .flatten()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        self.upsert_search("fact", id, &text).await
    }

    async fn promote(
        &self,
        episode: Uuid,
        c: &Candidate,
        record: Uuid,
        command: bool,
        correction: bool,
        agent_space_id: Option<&str>,
    ) -> Result<(), Error> {
        let allows_supersession =
            agent_space_id.is_none() && correction && c.kind == "supersession" && c.action == "supersede";
        let mut grounded = None;
        if allows_supersession {
            for id in c.supersedes_ids.as_deref().unwrap_or_default() {
                let id: Uuid = id.parse().map_err(|_| Error::InvalidPayload)?;
                if self.active_fact(id).await? {
                    grounded = Some(id);
                    break;
                }
            }
        }
        let decision = decide(c, command, correction, grounded.is_some());
        let Decision::Promote(reason) = decision else {
            return Ok(());
        };
        if let (true, Some(id)) = (allows_supersession, grounded) {
            self.supersede(id).await?;
        }
        if let (Some((kind, name, summary)), "entity") = (&c.entity, c.kind.as_str()) {
            if self.find_entities(name).await?.is_empty() {
                self.create_entity(kind, name, summary.as_deref().unwrap_or(""), c.importance)
                    .await?;
            }
            return self.mark_promoted(record, reason).await;
        }
        if let Some(f) = &c.fact {
            let Some(subject) = self.subject(&f.subject).await? else {
                return Ok(());
            };
            self.create_fact(episode, subject, c, agent_space_id).await?;
            self.mark_promoted(record, reason).await?;
        }
        Ok(())
    }

    async fn mark_promoted(&self, id: Uuid, reason: &str) -> Result<(), Error> {
        self.0
            .execute(
                "UPDATE app.memory_candidates SET status = 'promoted', promotion_reason = $2, resolved_at = now(), updated_at = now()
                  WHERE owner_user_id = app.current_actor_user_id() AND id = $1 AND status = 'pending'",
                &[&id, &reason],
            )
            .await
            .map_err(db)?;
        Ok(())
    }
}

struct Read {
    user: String,
    assistant: String,
    title: String,
    occurred: DateTime<Utc>,
}

impl HostJobs {
    /// Never fails the job, because a flaky extraction must not look like a chat failure.
    pub(crate) async fn extract_facts(
        &self,
        actor: Uuid,
        params: &serde_json::Value,
    ) -> Result<(), Error> {
        let thread = uuid_param(params, "threadId")?;
        let user = uuid_param(params, "userMessageId")?;
        let assistant = uuid_param(params, "assistantMessageId")?;
        let _ = self
            .extract_facts_inner(actor, thread, user, assistant)
            .await;
        Ok(())
    }

    /// Public entry point for integration tests and direct execution of fact extraction on one turn.
    pub async fn extract_facts_for_turn(
        &self,
        actor: Uuid,
        thread: Uuid,
        user: Uuid,
        assistant: Uuid,
    ) -> Result<(), Error> {
        self.extract_facts_inner(actor, thread, user, assistant).await
    }

    /// Promotes one pending candidate from an agent-thread episode into `app.memory_facts`,
    /// recording `agent_space_id` from `app.agent_threads` (never auto-called during extraction).
    pub async fn promote_pending_agent_candidate(
        &self,
        actor: Uuid,
        candidate_id: Uuid,
    ) -> Result<bool, Error> {
        let cx = self.open_cx(actor).await?;
        let row = cx
            .db()
            .query_opt(
                "SELECT c.episode_id, c.kind, c.action, c.payload_json, c.confidence::float8,
                        c.importance::float8, c.provenance, at.space_id
                   FROM app.memory_candidates c
                   JOIN app.memory_episodes e
                     ON e.id = c.episode_id AND e.owner_user_id = app.current_actor_user_id()
                   JOIN app.agent_threads at
                     ON at.thread_id::text = e.source_ref AND at.owner_user_id = app.current_actor_user_id()
                  WHERE c.id = $1
                    AND c.owner_user_id = app.current_actor_user_id()
                    AND c.status = 'pending'",
                &[&candidate_id],
            )
            .await
            .map_err(db)?;
        let Some(row) = row else {
            cx.commit().await.map_err(db)?;
            return Ok(false);
        };
        let episode: Uuid = row.get(0);
        let kind: String = row.get(1);
        let action: String = row.get(2);
        let payload: Value = row.get(3);
        let confidence: f64 = row.get(4);
        let importance: f64 = row.get(5);
        let provenance: String = row.get(6);
        let space_id: String = row.get(7);

        let fact = parse_fact(payload.get("fact"));
        let Some(ref f) = fact else {
            cx.commit().await.map_err(db)?;
            return Ok(false);
        };
        let candidate = Candidate {
            kind,
            action,
            entity: None,
            fact: fact.clone(),
            alias: None,
            volunteered: provenance == "volunteered",
            confidence,
            importance,
            source_excerpt: String::new(),
            rationale: String::new(),
            is_sensitive: false,
            supersedes_ids: None,
        };
        let pg = Pg(cx.db());
        let Some(subject) = pg.subject(&f.subject).await? else {
            cx.commit().await.map_err(db)?;
            return Ok(false);
        };
        pg.create_fact(episode, subject, &candidate, Some(&space_id))
            .await?;
        pg.mark_promoted(candidate_id, "confirmed_agent_candidate")
            .await?;
        cx.commit().await.map_err(db)?;
        Ok(true)
    }

    async fn extract_facts_inner(
        &self,
        actor: Uuid,
        thread: Uuid,
        user: Uuid,
        assistant: Uuid,
    ) -> Result<(), Error> {
        let model = self.model_port()?;
        let cx = self.open_cx(actor).await?;
        let thread_row = cx
            .db()
            .query_opt(
                "SELECT title, surface FROM app.chat_threads WHERE id = $1 AND owner_user_id = app.current_actor_user_id()",
                &[&thread],
            )
            .await
            .map_err(db)?;
        let Some(thread_row) = thread_row else {
            return cx.commit().await.map_err(db);
        };
        let raw_title: String = thread_row.get(0);
        let surface: String = thread_row.get(1);

        // Agent threads extract facts only when their space's learn_facts switch is on.
        let agent_space_id: Option<String> = if surface == "agent" {
            let space_row = cx
                .db()
                .query_opt(
                    "SELECT at.space_id, s.learn_facts
                       FROM app.agent_threads at
                       JOIN app.agent_spaces s
                         ON s.owner_user_id = at.owner_user_id
                        AND s.space_id = at.space_id
                      WHERE at.thread_id = $1
                        AND at.owner_user_id = app.current_actor_user_id()",
                    &[&thread],
                )
                .await
                .map_err(db)?;
            match space_row {
                Some(r) if r.get::<_, bool>(1) => Some(r.get(0)),
                _ => return cx.commit().await.map_err(db),
            }
        } else {
            None
        };

        let rows = cx
            .db()
            .query(
                "SELECT id, role::text, body, created_at, tool_metadata ? 'meetingChatV1'
                   FROM app.chat_messages
                  WHERE thread_id = $1 AND owner_user_id = app.current_actor_user_id() AND status = 'stored' AND id = ANY($2)",
                &[&thread, &vec![user, assistant]],
            )
            .await
            .map_err(db)?;
        let mut read = Read {
            user: String::new(),
            assistant: String::new(),
            title: String::new(),
            occurred: Utc::now(),
        };
        let (mut have_user, mut have_assistant) = (false, false);
        for r in &rows {
            if r.get::<_, bool>(4) {
                return cx.commit().await.map_err(db);
            }
            let id: Uuid = r.get(0);
            if agent_space_id.is_some() {
                if user == assistant && id == assistant {
                    read.assistant = r.get(2);
                    read.occurred = r.get(3);
                    have_user = true;
                    have_assistant = true;
                } else if id == user {
                    read.user = r.get(2);
                    have_user = true;
                } else if id == assistant {
                    read.assistant = r.get(2);
                    read.occurred = r.get(3);
                    have_assistant = true;
                }
            } else {
                match r.get::<_, String>(1).as_str() {
                    "user" if id == user => {
                        read.user = r.get(2);
                        have_user = true;
                    }
                    "assistant" if id == assistant => {
                        read.assistant = r.get(2);
                        read.occurred = r.get(3);
                        have_assistant = true;
                    }
                    _ => {}
                }
            }
        }
        if !have_user || !have_assistant {
            return cx.commit().await.map_err(db);
        }
        let pg = Pg(cx.db());
        if pg
            .any_sensitive(&[read.user.clone(), read.assistant.clone()])
            .await?
        {
            return cx.commit().await.map_err(db);
        }
        read.title = if pg.any_sensitive(std::slice::from_ref(&raw_title)).await? {
            "[redacted]".to_owned()
        } else {
            raw_title
        };
        let excerpt = utf16_prefix(
            &format!("User: {}\nAssistant: {}", read.user, read.assistant),
            2000,
        );
        let episode: Uuid = cx
            .db()
            .query_one(
                "INSERT INTO app.memory_episodes(owner_user_id,source_kind,source_ref,source_label,occurred_at,excerpt)
                 VALUES(app.current_actor_user_id(),'chat',$1,$2,$3,$4) RETURNING id",
                &[&thread.to_string(), &read.title, &read.occurred, &excerpt],
            )
            .await
            .map_err(db)?
            .get(0);
        pg.upsert_search("episode", episode, &excerpt).await?;
        if !pg.should_distill(&read.user, &read.assistant).await? {
            return cx.commit().await.map_err(db);
        }
        let core = cx
            .db()
            .query(
                "SELECT id, predicate, COALESCE(object_text, object_entity_id::text, '') FROM app.memory_facts
                  WHERE owner_user_id = app.current_actor_user_id()
                    AND (recording_side IS NULL OR app.memory_recording_fact_eligible(owner_user_id,id,recording_side))
                    AND status = 'active' AND (valid_to IS NULL OR valid_to > now()) AND (stale_at IS NULL OR stale_at > now())
                    AND ((pinned = true AND confidence >= 0.70) OR provenance = 'confirmed' OR confidence >= 0.80)
                  ORDER BY pinned DESC, importance DESC, last_confirmed_at DESC NULLS LAST, updated_at DESC LIMIT 30",
                &[],
            )
            .await
            .map_err(db)?;
        let active: Vec<(Uuid, String)> = core
            .iter()
            .map(|r| {
                (
                    r.get(0),
                    format!("{} {}", r.get::<_, String>(1), r.get::<_, String>(2))
                        .trim()
                        .to_owned(),
                )
            })
            .collect();
        let explicit_command = if agent_space_id.is_some() {
            false
        } else {
            pg.matches(&read.user, MEMORY_COMMAND).await?
        };
        let explicit_correction = if agent_space_id.is_some() {
            false
        } else {
            pg.matches(&read.user, CORRECTION).await?
        };
        let prompt = build_prompt(&read.user, &read.assistant, &read.title, &active);
        cx.commit().await.map_err(db)?;

        let text = model
            .generate(actor, Ability::Summarization, &prompt, MAX_OUTPUT_TOKENS)
            .await?;
        let mut candidates = parse_candidates(&text);
        candidates.truncate(MAX_CANDIDATES_PER_TURN);

        let cx = self.open_cx(actor).await?;
        let pg = Pg(cx.db());
        for mut c in candidates {
            // Sender labels in an agent chat are a guide only: every fact learned from an agent
            // thread is forced to inferred provenance, never volunteered.
            if agent_space_id.is_some() {
                c.volunteered = false;
            }
            if !c.is_sensitive {
                c.is_sensitive = pg.any_sensitive(&c.texts()).await?;
            }
            if c.is_sensitive {
                continue;
            }
            let row = cx
                .db()
                .query_one(
                    "INSERT INTO app.memory_candidates(owner_user_id,episode_id,kind,action,payload_json,candidate_signature,confidence,importance,provenance)
                     VALUES(app.current_actor_user_id(),$1,$2,$3,$4,$5,$6::float8,$7::float8,$8)
                     ON CONFLICT (owner_user_id,candidate_signature) DO UPDATE SET candidate_signature = app.memory_candidates.candidate_signature
                     RETURNING id, status",
                    &[&episode, &c.kind, &c.action, &c.payload(), &c.signature(), &c.confidence, &c.importance, &if c.volunteered { "volunteered" } else { "inferred" }],
                )
                .await
                .map_err(db)?;
            let (record, status): (Uuid, String) = (row.get(0), row.get(1));
            if status != "pending" {
                continue;
            }
            pg.promote(
                episode,
                &c,
                record,
                explicit_command,
                explicit_correction,
                agent_space_id.as_deref(),
            )
            .await?;
        }
        cx.commit().await.map_err(db)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(kind: &str, predicate: &str, volunteered: bool, confidence: f64) -> Candidate {
        Candidate {
            kind: kind.into(),
            action: "create".into(),
            entity: None,
            fact: Some(Fact {
                subject: "self".into(),
                predicate: predicate.into(),
                object_text: Some("tea".into()),
                object_name: None,
            }),
            alias: None,
            volunteered,
            confidence,
            importance: 0.5,
            source_excerpt: "x".into(),
            rationale: "y".into(),
            is_sensitive: false,
            supersedes_ids: None,
        }
    }

    #[test]
    fn parses_a_valid_candidate_and_drops_bad_ones() {
        let text = r#"[{"kind":"fact","action":"create","fact":{"subject":" self ","predicate":"prefers","objectText":"tea"},"provenance":"volunteered","confidence":1.5,"sourceExcerpt":"I prefer tea","rationale":"said so"},
          {"kind":"fact","action":"create","fact":{"subject":"self","predicate":"prefers","objectText":"a","objectName":"b"},"sourceExcerpt":"x","rationale":"y"},
          {"kind":"fact","action":"create","fact":{"subject":"self","predicate":"likes","objectText":"a"},"sourceExcerpt":"x","rationale":"y"},
          {"kind":"fact","action":"create","fact":{"subject":"self","predicate":"prefers","objectText":"a"},"sourceExcerpt":"","rationale":"y"}]"#;
        let got = parse_candidates(text);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].fact.as_ref().unwrap().subject, "self");
        assert_eq!(got[0].confidence, 1.0);
        assert_eq!(got[0].importance, 0.5);
        assert!(got[0].volunteered);
        assert!(parse_candidates("not json").is_empty());
        assert!(parse_candidates("{}").is_empty());
    }

    #[test]
    fn signature_matches_the_old_hash_of_the_joined_tuple() {
        // Hash taken from the old createMemoryCandidateSignature for the same input.
        let mut c = cand("fact", "prefers", true, 0.9);
        c.fact.as_mut().unwrap().object_text = Some("  Dark   Mode ".into());
        assert_eq!(
            c.signature(),
            "9b2cec00f9ea2821a664dc8201a521a7d8f4c2b2dc169e31a56ee64f8c207c87"
        );
    }

    #[test]
    fn promotion_follows_the_old_rules() {
        use Decision::*;
        assert_eq!(
            decide(&cand("fact", "prefers", false, 0.99), true, false, false),
            Pending("inferred")
        );
        assert_eq!(
            decide(&cand("fact", "owes", true, 0.99), true, false, false),
            Pending("commitment_pending_537")
        );
        assert_eq!(
            decide(&cand("fact", "works_on", true, 0.7), true, false, false),
            Promote("explicit_memory_command")
        );
        assert_eq!(
            decide(&cand("fact", "works_on", true, 0.69), true, false, false),
            Pending("low_confidence")
        );
        assert_eq!(
            decide(&cand("fact", "prefers", true, 0.8), false, false, false),
            Promote("explicit_profile")
        );
        assert_eq!(
            decide(&cand("fact", "prefers", true, 0.79), false, false, false),
            Pending("low_confidence")
        );
        assert_eq!(
            decide(&cand("fact", "works_on", true, 0.99), false, false, false),
            Pending("low_confidence")
        );
        assert_eq!(
            decide(&cand("alias", "alias_of", true, 0.9), false, false, false),
            Promote("existing_entity_alias")
        );
        assert_eq!(
            decide(
                &cand("supersession", "prefers", true, 0.85),
                false,
                true,
                true
            ),
            Promote("grounded_correction")
        );
        assert_eq!(
            decide(
                &cand("supersession", "prefers", true, 0.85),
                false,
                true,
                false
            ),
            Pending("ungrounded_correction")
        );
        let mut s = cand("fact", "prefers", true, 0.99);
        s.is_sensitive = true;
        assert_eq!(decide(&s, true, false, false), Pending("sensitive"));
    }

    #[test]
    fn record_kinds_follow_the_predicate() {
        assert_eq!(
            cand("fact", "prefers", true, 1.0).record_kind(),
            "preference"
        );
        assert_eq!(
            cand("fact", "related_to", true, 1.0).record_kind(),
            "relationship"
        );
        assert_eq!(cand("fact", "works_on", true, 1.0).record_kind(), "fact");
        assert_eq!(
            cand("fact", "works_on", false, 1.0).record_kind(),
            "inference"
        );
        assert_eq!(cand("alias", "works_on", true, 1.0).record_kind(), "alias");
    }

    #[test]
    fn prompt_has_the_old_shape() {
        let p = build_prompt("u", "a", "T", &[]);
        assert!(p.starts_with("Extract durable memory candidates from one chat turn.\n"));
        assert!(p.contains("THREAD: T\nACTIVE MEMORY:\n(none)\n\nUSER:\nu\n\nASSISTANT:\na"));
    }
}
