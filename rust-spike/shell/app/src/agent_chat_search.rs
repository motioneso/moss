//! Owner-scoped read-only chat tool (`app_searchAgentChats`) for searching stored agent and
//! coordinator chats by semantic similarity.
//!
//! Reads only `app.memory_chunks` with `source_kind = 'agent_chat'` under the caller's
//! `DataContext` (RLS + explicit `owner_user_id` filter). Main-chat automatic recall searches
//! `source_kind = 'chat'` only, so agent chatter never pollutes automatic recall.

use std::sync::Arc;

use moss_agents::approvals::{FamilyFacts, Risk, Tier, ToolFacts};
use moss_agents::gateway::ToolDef;
use moss_host_jobs::agents_embed::AGENT_CHAT_SOURCE_KIND;
use moss_host_jobs::model_jobs::ModelPort;
use safety_core::access::AccessContext;
use safety_core::db::{DataContext, Database};
use safety_core::redact::redact_text;
use serde_json::{json, Value};

use crate::app_actions::APP_MODULE_ID;

pub const SEARCH_AGENT_CHATS_WIRE: &str = "app_searchAgentChats";

const DEFAULT_LIMIT: i64 = 5;
const MAX_LIMIT: i64 = 10;
const MAX_QUESTION_LEN: usize = 500;
const MAX_SPACE_LEN: usize = 120;
const MAX_QUOTE_CHARS: usize = 400;

/// Same sensitive-text pattern used by `moss-chat-store` recall to keep credentials out of quotes.
const SENSITIVE: &str = r"(api[_-]?key|password|secret|bearer\s+[a-z0-9._-]{12,}|sk-[a-z0-9]{16,}|-----begin\s+[a-z\s]*private\s+key-----)";

fn read_facts() -> ToolFacts {
    ToolFacts {
        risk: Risk::Read,
        is_external: false,
        execution_auto: true,
        confirm_under_yolo: false,
        switch: None,
        family: Some(Some(FamilyFacts {
            default_tier: Tier::TrustedAuto,
            allowed_tiers: vec![Tier::TrustedAuto],
            stored_tier: None,
        })),
    }
}

/// Tool definition exposed to main Moss. Description stays well under 150 words.
pub fn tool_def() -> ToolDef {
    ToolDef {
        name: SEARCH_AGENT_CHATS_WIRE.to_owned(),
        module: Some(APP_MODULE_ID.to_owned()),
        description: "Search your stored agent and coordinator chats by question, optionally filtered to one space. Returns short quotes with links to each conversation.".to_owned(),
        input_schema: json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["question"],
            "properties": {
                "question": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_QUESTION_LEN,
                    "description": "What to look for in your agent and coordinator chats."
                },
                "space": {
                    "type": "string",
                    "maxLength": MAX_SPACE_LEN,
                    "description": "Optional space id or name to narrow the search."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_LIMIT,
                    "description": "Maximum quotes to return (default 5, max 10)."
                }
            }
        }),
        facts: read_facts(),
    }
}

fn truncate_quote(text: &str, max_chars: usize) -> String {
    let cleaned = redact_text(text.trim());
    let mut chars = cleaned.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", prefix.trim_end())
    } else {
        prefix
    }
}

fn encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

fn conversation_link(space_id: &str, chat_key: &str) -> String {
    format!(
        "/agents/space/{}?chat={}",
        encode_query_component(space_id),
        encode_query_component(chat_key)
    )
}

/// Runs the owner-scoped semantic search across `app.memory_chunks` (`source_kind = 'agent_chat'`).
pub async fn search_agent_chats(
    database: &Database,
    model: Option<Arc<dyn ModelPort>>,
    access: &AccessContext,
    arguments: &Value,
) -> Result<String, String> {
    let Some(obj) = arguments.as_object() else {
        return Ok(json!({
            "ok": false,
            "error": "invalid_input",
            "message": "Arguments must be a JSON object."
        })
        .to_string());
    };
    let Some(question) = obj
        .get("question")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= MAX_QUESTION_LEN)
    else {
        return Ok(json!({
            "ok": false,
            "error": "invalid_input",
            "message": "Provide a non-empty question up to 500 characters."
        })
        .to_string());
    };
    let space = match obj.get("space") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.len() > MAX_SPACE_LEN {
                return Ok(json!({
                    "ok": false,
                    "error": "invalid_input",
                    "message": "Space filter is too long."
                })
                .to_string());
            } else {
                Some(trimmed.to_owned())
            }
        }
        _ => {
            return Ok(json!({
                "ok": false,
                "error": "invalid_input",
                "message": "Space filter must be a string."
            })
            .to_string());
        }
    };
    let limit = obj
        .get("limit")
        .and_then(Value::as_i64)
        .unwrap_or(DEFAULT_LIMIT)
        .clamp(1, MAX_LIMIT);

    let Some(model) = model else {
        return Ok(json!({
            "ok": false,
            "error": "embedding_unavailable",
            "message": "No embedding model is available to search agent chats."
        })
        .to_string());
    };

    let (embedded, embed_model) = match model.embed_query(access.actor_user_id(), question).await {
        Ok(emb) if !emb.vector.is_empty() => (emb.vector, emb.model),
        _ => {
            return Ok(json!({
                "ok": false,
                "error": "embedding_unavailable",
                "message": "Could not embed the search question right now."
            })
            .to_string());
        }
    };
    let vector = format!(
        "[{}]",
        embedded
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",")
    );

    let cx = DataContext::open(database, access)
        .await
        .map_err(|_| "Could not open database".to_owned())?;
    let rows = cx
        .db()
        .query(
            "SELECT at.thread_id,
                    at.chat_key,
                    at.space_id,
                    coalesce(s.name, at.space_id) AS space_name,
                    at.task_ref,
                    t.title,
                    c.text,
                    1 - (c.embedding <=> $1::text::vector) AS similarity
               FROM app.memory_chunks c
               JOIN app.agent_threads at
                 ON at.thread_id::text = split_part(c.source_path, '/', 1)
                AND at.owner_user_id = app.current_actor_user_id()
               JOIN app.chat_threads t
                 ON t.id = at.thread_id
                AND t.owner_user_id = app.current_actor_user_id()
               LEFT JOIN app.agent_spaces s
                 ON s.space_id = at.space_id
                AND s.owner_user_id = app.current_actor_user_id()
              WHERE c.owner_user_id = app.current_actor_user_id()
                AND c.source_kind = $2
                AND c.embedding IS NOT NULL
                AND c.embed_model_name = $6
                AND c.text !~* $3
                AND ($4::text IS NULL
                     OR lower(at.space_id) = lower($4)
                     OR lower(coalesce(s.name, '')) = lower($4))
              ORDER BY c.embedding <=> $1::text::vector
              LIMIT $5",
            &[
                &vector,
                &AGENT_CHAT_SOURCE_KIND,
                &SENSITIVE,
                &space,
                &limit,
                &embed_model,
            ],
        )
        .await
        .map_err(|_| "Could not search agent chats".to_owned())?;
    cx.commit()
        .await
        .map_err(|_| "Could not finish agent chat search".to_owned())?;

    let matches: Vec<Value> = rows
        .iter()
        .map(|r| {
            let thread_id: uuid::Uuid = r.get(0);
            let chat_key: String = r.get(1);
            let space_id: String = r.get(2);
            let space_name: String = r.get(3);
            let task_ref: Option<String> = r.get(4);
            let title: String = r.get(5);
            let text: String = r.get(6);
            let similarity: f64 = r.get(7);
            json!({
                "threadId": thread_id.to_string(),
                "chatKey": chat_key,
                "spaceId": space_id,
                "spaceName": redact_text(&space_name),
                "taskRef": task_ref,
                "title": redact_text(&title),
                "link": conversation_link(&space_id, &chat_key),
                "quote": truncate_quote(&text, MAX_QUOTE_CHARS),
                "similarity": (similarity * 1000.0).round() / 1000.0,
            })
        })
        .collect();

    Ok(json!({
        "ok": true,
        "count": matches.len(),
        "matches": matches,
    })
    .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_description_stays_under_150_words() {
        let def = tool_def();
        let words = def.description.split_whitespace().count();
        assert!(
            words < 150,
            "tool description has {words} words, expected < 150"
        );
        assert_eq!(def.name, SEARCH_AGENT_CHATS_WIRE);
        assert_eq!(def.facts.risk, Risk::Read);
        assert!(def.facts.execution_auto);
    }

    #[test]
    fn conversation_link_encodes_space_and_chat_key() {
        assert_eq!(
            conversation_link("my space", "p:my space/1"),
            "/agents/space/my%20space?chat=p%3Amy%20space%2F1"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore]
    async fn search_agent_chats_returns_owner_chunks_filters_space_and_isolates_owners() {
        assert_eq!(std::env::var("JARVIS_GATE_RUN").as_deref(), Ok("1"));
        let boot = std::env::var("JS48_BOOTSTRAP_URL").expect("JS48_BOOTSTRAP_URL");
        let app_url = std::env::var("JS48_APP_URL").expect("JS48_APP_URL");
        let worker_url = std::env::var("JS48_WORKER_URL").expect("JS48_WORKER_URL");

        let (root, conn) = tokio_postgres::connect(&boot, tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(async move {
            let _ = conn.await;
        });

        let owner_a = uuid::Uuid::new_v4();
        let owner_b = uuid::Uuid::new_v4();
        for (id, name) in [(owner_a, "Owner A"), (owner_b, "Owner B")] {
            root.execute(
                "INSERT INTO app.users(id,email,name,is_instance_admin,status) VALUES($1,$2,$3,false,'active')",
                &[&id, &format!("p7-search-{id}@example.test"), &name],
            )
            .await
            .unwrap();
        }

        let app_db = Database::connect(&app_url, 4, safety_core::db::RuntimeRole::App)
            .await
            .unwrap();
        let worker_db = Database::connect(&worker_url, 4, safety_core::db::RuntimeRole::Worker)
            .await
            .unwrap();

        struct FixedEmbed;
        #[async_trait::async_trait]
        impl ModelPort for FixedEmbed {
            async fn can_summarize(&self, _: uuid::Uuid) -> bool {
                false
            }
            async fn generate(
                &self,
                _: uuid::Uuid,
                _: moss_host_jobs::model_jobs::Ability,
                _: &str,
                _: u32,
            ) -> Result<String, moss_platform_contracts::Error> {
                Ok("[]".into())
            }
            async fn embed_document(
                &self,
                _: uuid::Uuid,
                _: &str,
            ) -> Result<moss_host_jobs::model_jobs::Embedded, moss_platform_contracts::Error>
            {
                let mut v = vec![0.0_f64; 768];
                v[0] = 1.0;
                Ok(moss_host_jobs::model_jobs::Embedded {
                    vector: v,
                    model: "fake".into(),
                    version: "1".into(),
                })
            }
            async fn embed_query(
                &self,
                _: uuid::Uuid,
                _: &str,
            ) -> Result<moss_host_jobs::model_jobs::Embedded, moss_platform_contracts::Error>
            {
                let mut v = vec![0.0_f64; 768];
                v[0] = 1.0;
                Ok(moss_host_jobs::model_jobs::Embedded {
                    vector: v,
                    model: "fake".into(),
                    version: "1".into(),
                })
            }
        }
        let model: Arc<dyn ModelPort> = Arc::new(FixedEmbed);

        let access_a = AccessContext::new(owner_a, uuid::Uuid::new_v4());
        let cx = DataContext::open(&worker_db, &access_a).await.unwrap();
        moss_chat_store::agents::upsert_space(cx.db(), "sp-alpha", "Alpha")
            .await
            .unwrap();
        moss_chat_store::agents::upsert_space(cx.db(), "sp-beta", "Beta")
            .await
            .unwrap();
        let t_alpha = moss_chat_store::agents::ensure_thread(
            cx.db(),
            &moss_chat_store::agents::NewAgentThread {
                chat_key: "p:sp-alpha",
                space_id: "sp-alpha",
                task_ref: None,
                kind: moss_chat_store::agents::ThreadKind::Coordinator,
                title: "Alpha coordinator",
            },
        )
        .await
        .unwrap();
        let t_beta = moss_chat_store::agents::ensure_thread(
            cx.db(),
            &moss_chat_store::agents::NewAgentThread {
                chat_key: "p:sp-beta",
                space_id: "sp-beta",
                task_ref: None,
                kind: moss_chat_store::agents::ThreadKind::Coordinator,
                title: "Beta coordinator",
            },
        )
        .await
        .unwrap();
        let m_alpha = moss_chat_store::agents::store_message(
            cx.db(),
            &moss_chat_store::agents::NewAgentMessage {
                thread_id: t_alpha,
                source: moss_chat_store::agents::MessageSource::Service,
                source_id: "a-1",
                sender: moss_chat_store::agents::AgentSender::Coordinator,
                body: "We agreed to ship the blue pelican release on Friday.",
                created_at: None,
            },
        )
        .await
        .unwrap();
        let m_beta = moss_chat_store::agents::store_message(
            cx.db(),
            &moss_chat_store::agents::NewAgentMessage {
                thread_id: t_beta,
                source: moss_chat_store::agents::MessageSource::Service,
                source_id: "b-1",
                sender: moss_chat_store::agents::AgentSender::Coordinator,
                body: "Beta space is upgrading its widget pipeline.",
                created_at: None,
            },
        )
        .await
        .unwrap();
        cx.commit().await.unwrap();

        moss_host_jobs::agents_embed::embed_agent_message(
            &worker_db,
            model.as_ref(),
            owner_a,
            t_alpha,
            m_alpha.message_id,
        )
        .await
        .unwrap();
        moss_host_jobs::agents_embed::embed_agent_message(
            &worker_db,
            model.as_ref(),
            owner_a,
            t_beta,
            m_beta.message_id,
        )
        .await
        .unwrap();

        // Main-chat automatic recall must return zero agent chunks.
        let cx = DataContext::open(&app_db, &access_a).await.unwrap();
        let mut qv = vec![0.0_f32; 768];
        qv[0] = 1.0;
        let qv_str = format!(
            "[{}]",
            qv.iter()
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(",")
        );
        let main_recall = moss_chat_store::recall_candidates(cx.db(), &qv_str)
            .await
            .unwrap();
        cx.commit().await.unwrap();
        assert!(main_recall.is_empty());

        // Tool search across all spaces returns both quotes with links.
        let all: Value = serde_json::from_str(
            &search_agent_chats(
                &app_db,
                Some(model.clone()),
                &access_a,
                &json!({ "question": "blue pelican release" }),
            )
            .await
            .unwrap(),
        )
        .unwrap();
        assert_eq!(all["ok"], true);
        assert_eq!(all["count"], 2);
        let matches = all["matches"].as_array().unwrap();
        assert!(matches
            .iter()
            .any(|m| m["quote"].as_str().unwrap().contains("blue pelican")
                && m["link"].as_str().unwrap() == "/agents/space/sp-alpha?chat=p%3Asp-alpha"));

        // Space filter narrows to Alpha only.
        let filtered: Value = serde_json::from_str(
            &search_agent_chats(
                &app_db,
                Some(model.clone()),
                &access_a,
                &json!({ "question": "release", "space": "Alpha" }),
            )
            .await
            .unwrap(),
        )
        .unwrap();
        assert_eq!(filtered["count"], 1);
        assert_eq!(filtered["matches"][0]["spaceId"], "sp-alpha");

        // Owner B sees zero of Owner A's agent chats under RLS.
        let access_b = AccessContext::new(owner_b, uuid::Uuid::new_v4());
        let other: Value = serde_json::from_str(
            &search_agent_chats(
                &app_db,
                Some(model),
                &access_b,
                &json!({ "question": "blue pelican" }),
            )
            .await
            .unwrap(),
        )
        .unwrap();
        assert_eq!(other["ok"], true);
        assert_eq!(other["count"], 0);
    }
}
