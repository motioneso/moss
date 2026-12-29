//! Module AI through the capability router. Models and provider credentials come from the
//! instance's own AI tables, read as the signed-in account so row rules apply. Nothing here
//! is reachable from a guest request.
use anyhow::Result;
use async_trait::async_trait;
use moss_module_host::ai::{EmbeddingEndpoint, EmbeddingStore, Intelligence, RouterIntelligence};
use moss_module_host::transcribe::{TranscriptionRoute, TranscriptionStore};
use moss_platform_adapters::{Endpoint, EndpointStore, HttpAdapters, Protocol, Secret};
use moss_platform_contracts::{Actor, Error};
use moss_platform_routing::{Capability, Configuration, ConfigurationStore, Model, Provider, Tier};
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
    secret::SecretCipher,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::Arc};
use uuid::Uuid;

const PIN_MODEL: &str = "ai.admin_pinned_model_id";
const PIN_PROVIDER: &str = "ai.admin_pinned_provider_id";

#[derive(Clone)]
pub struct AiStore {
    database: Database,
    cipher: Arc<SecretCipher>,
}

/// The four transports an automatic request may use. Every other kind is choice-only.
fn protocol(kind: &str) -> Option<Protocol> {
    match kind {
        "openai-compatible" => Some(Protocol::OpenaiCompatible),
        "anthropic" => Some(Protocol::Anthropic),
        "google" => Some(Protocol::Google),
        "ollama" => Some(Protocol::Ollama),
        _ => None,
    }
}

fn tier(text: &str) -> Tier {
    match text {
        "economy" => Tier::Economy,
        "reasoning" => Tier::Reasoning,
        _ => Tier::Interactive,
    }
}

impl AiStore {
    async fn open(&self, actor: Actor) -> Result<DataContext, Error> {
        DataContext::open(
            &self.database,
            &AccessContext::new(actor.user_id(), "module-ai"),
        )
        .await
        .map_err(|_| Error::Unavailable)
    }
}

#[async_trait]
impl ConfigurationStore for AiStore {
    async fn for_actor(&self, actor: Actor) -> Result<Configuration, Error> {
        let cx = self.open(actor).await?;
        let db = cx.db();
        let providers = db
            .query(
                "SELECT id, status::text, purpose, provider_kind::text, is_instance_default, \
                        app.owner_is_active_admin(owner_user_id) \
                 FROM app.ai_provider_configs",
                &[],
            )
            .await
            .map_err(|_| Error::Database)?;
        struct Row {
            active: bool,
            assistant: bool,
            kind: String,
        }
        let mut rows = BTreeMap::new();
        let mut config = Configuration::default();
        for p in &providers {
            let id: Uuid = p.get(0);
            let active = p.get::<_, String>(1) == "active";
            let assistant = p.get::<_, String>(2) == "assistant";
            if p.get::<_, bool>(4) && assistant {
                config.default_provider = Some(id);
            }
            config.providers.push(Provider {
                id,
                active,
                assistant,
                admin_owned: p.get(5),
            });
            rows.insert(
                id,
                Row {
                    active,
                    assistant,
                    kind: p.get(3),
                },
            );
        }
        let models = db
            .query(
                "SELECT id, provider_config_id, provider_model_id, capabilities, \
                        status::text, tier, \
                        to_char(released_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'), \
                        to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'), allow_user_override \
                 FROM app.ai_configured_models",
                &[],
            )
            .await
            .map_err(|_| Error::Database)?;
        for m in &models {
            let provider: Uuid = m.get(1);
            let Some(owner) = rows.get(&provider) else {
                continue;
            };
            let capabilities: Vec<String> = m.get(3);
            config.models.push(Model {
                id: m.get(0),
                provider_id: provider,
                provider_model_id: m.get(2),
                capabilities: capabilities
                    .into_iter()
                    .filter_map(|c| serde_json::from_value::<Capability>(json!(c)).ok())
                    .collect(),
                tier: tier(&m.get::<_, String>(5)),
                active: m.get::<_, String>(4) == "active",
                provider_active: owner.active,
                assistant: owner.assistant,
                automatic_eligible: protocol(&owner.kind).is_some(),
                default_sentinel: false,
                shared_transcription_eligible: false,
                voice_endpoint: !owner.assistant,
                allow_user_override: m.get(8),
                released_at: m.get(6),
                created_at: m.get(7),
            });
        }
        let pins = db
            .query(
                "SELECT key, value_json FROM app.preferences WHERE key = ANY($1)",
                &[&vec![
                    PIN_MODEL,
                    PIN_PROVIDER,
                    crate::ai_settings::MODEL_KEY,
                ]],
            )
            .await
            .map_err(|_| Error::Database)?;
        let mut selected_model = None;
        for pin in &pins {
            let id = pin
                .get::<_, Value>(1)
                .as_str()
                .and_then(|s| s.parse::<Uuid>().ok());
            match pin.get::<_, String>(0).as_str() {
                PIN_MODEL => config.pinned_model = id,
                PIN_PROVIDER => config.pinned_provider = id,
                _ => selected_model = id,
            }
        }
        config.override_enabled = crate::ai_settings::overrides_enabled(&cx)
            .await
            .map_err(|_| Error::Database)?;
        apply_chat_selection(&mut config, selected_model);
        cx.commit().await.map_err(|_| Error::Database)?;
        Ok(config)
    }
}

// The router's personal override path enforces the administrator switch and model flag.
fn apply_chat_selection(config: &mut Configuration, model: Option<Uuid>) {
    config.chat_override = model;
}

#[async_trait]
impl EndpointStore for AiStore {
    async fn for_model(&self, actor: Actor, provider: Uuid) -> Result<Endpoint, Error> {
        let cx = self.open(actor).await?;
        let row = cx
            .db()
            .query_opt(
                "SELECT provider_kind::text, base_url, encrypted_credential, auth_method \
                 FROM app.ai_provider_configs WHERE id = $1 AND status = 'active'",
                &[&provider],
            )
            .await
            .map_err(|_| Error::Database)?
            .ok_or(Error::Unavailable)?;
        cx.commit().await.map_err(|_| Error::Database)?;
        let protocol = match (
            row.get::<_, String>(0).as_str(),
            row.get::<_, String>(3).as_str(),
        ) {
            ("anthropic", "cli") => Protocol::AnthropicSubscription,
            (kind, _) => protocol(kind).ok_or(Error::Unavailable)?,
        };
        let stored: Value = row.get(2);
        let fields = self.cipher.open(&stored).map_err(|_| Error::Unavailable)?;
        let key = fields.get("apiKey").ok_or(Error::Unavailable)?;
        Ok(Endpoint {
            protocol,
            base_url: row.get::<_, Option<String>>(1).unwrap_or_default(),
            credential: Secret::from_cipher_plaintext(key.expose_secret().to_owned()),
        })
    }
}

/// The speech route is the model the routing table picks for transcription, on its own
/// provider. Only OpenAI-compatible providers take the transcription request.
#[async_trait]
impl TranscriptionStore for AiStore {
    async fn route(&self, actor: Actor) -> Result<TranscriptionRoute> {
        let config = ConfigurationStore::for_actor(self, actor)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let model =
            moss_platform_routing::resolve(&config, Capability::Transcription, Tier::Interactive)
                .model
                .ok_or_else(|| anyhow::anyhow!("No speech model is configured"))?;
        let cx = self.open(actor).await.map_err(|e| anyhow::anyhow!("{e}"))?;
        let row = cx
            .db()
            .query_opt(
                "SELECT provider_kind::text, base_url, encrypted_credential \
                 FROM app.ai_provider_configs WHERE id = $1 AND status = 'active'",
                &[&model.provider_id],
            )
            .await?
            .ok_or_else(|| anyhow::anyhow!("The speech provider is not available"))?;
        cx.commit()
            .await
            .map_err(|_| anyhow::anyhow!("The speech provider is not available"))?;
        anyhow::ensure!(
            row.get::<_, String>(0) == "openai-compatible",
            "The speech provider does not take this request"
        );
        let stored: Value = row.get(2);
        let fields = self
            .cipher
            .open(&stored)
            .map_err(|_| anyhow::anyhow!("The speech credential is not available"))?;
        let key = fields
            .get("apiKey")
            .ok_or_else(|| anyhow::anyhow!("The speech credential is not available"))?;
        let base = row.get::<_, Option<String>>(1).unwrap_or_default();
        Ok(TranscriptionRoute {
            base: base.parse()?,
            model: model.provider_model_id,
            provider: model.provider_id.to_string(),
            credential: safety_core::secret::Secret::new(key.expose_secret().to_owned()),
        })
    }
}

/// Embeddings have no configured source on this server yet, so they fail closed.
struct NoEmbeddings;
#[async_trait]
impl EmbeddingStore for NoEmbeddings {
    async fn for_actor(&self, _: Actor) -> Result<EmbeddingEndpoint> {
        anyhow::bail!("Module embeddings are not configured on this server")
    }
}

pub fn intelligence(database: Database, cipher: SecretCipher) -> Result<Arc<dyn Intelligence>> {
    let activity = Arc::new(crate::module_embedding::ActivityRows {
        database: database.clone(),
    });
    let store = AiStore {
        database,
        cipher: Arc::new(cipher),
    };
    let transport = HttpAdapters::new(store.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
    let speech = Arc::new(store.clone());
    Ok(Arc::new(
        RouterIntelligence::new(store, transport, NoEmbeddings)?
            .with_transcription(speech)
            .with_activity(activity),
    ))
}

/// The model access background jobs use. Text goes through the capability router and vectors
/// through the account's embedding source, so a job never names a provider or a model.
struct JobModel<E> {
    activity: Arc<dyn moss_module_host::ai::EmbeddingActivity>,
    router: moss_platform_routing::Router<AiStore, HttpAdapters<AiStore>>,
    embeddings: E,
}

#[async_trait]
impl<E: EmbeddingStore> moss_host_jobs::model_jobs::ModelPort for JobModel<E> {
    async fn generate(
        &self,
        actor: Uuid,
        ability: moss_host_jobs::model_jobs::Ability,
        prompt: &str,
        max_tokens: u32,
    ) -> Result<String, Error> {
        self.generate_counted(actor, ability, prompt, max_tokens)
            .await
            .map(|a| a.text)
    }

    async fn generate_counted(
        &self,
        actor: Uuid,
        ability: moss_host_jobs::model_jobs::Ability,
        prompt: &str,
        max_tokens: u32,
    ) -> Result<moss_host_jobs::model_jobs::Answer, Error> {
        use moss_host_jobs::model_jobs::{Ability, Answer, ModelUsage};
        // Summaries ask for the economy tier, as the old job did.
        let (capability, tier) = match ability {
            Ability::Summarization => (Capability::Summarization, Tier::Economy),
            Ability::Json => (Capability::Json, Tier::Interactive),
            Ability::JsonEconomy => (Capability::Json, Tier::Economy),
        };
        let turn = moss_platform_routing::Turn {
            role: moss_platform_routing::TurnRole::User,
            content: prompt.to_owned(),
        };
        let started = std::time::Instant::now();
        let (model, done) = self
            .router
            .generate_traced(
                Actor::from_authenticated_session(actor, Uuid::new_v4()),
                capability,
                tier,
                &[turn],
                max_tokens,
            )
            .await;
        let (input_tokens, output_tokens) = match &done {
            Ok(g) => moss_module_host::ai::usage_columns(g.usage),
            Err(_) => (None, None),
        };
        self.activity
            .record(moss_module_host::ai::EmbeddingCall {
                actor,
                model: model.unwrap_or_else(|| "unavailable".into()),
                action: match ability {
                    Ability::Summarization => "summarization",
                    _ => "structured",
                },
                outcome: if done.is_ok() { "ok" } else { "error" },
                result: if done.is_ok() { "completed" } else { "failed" }.into(),
                kind: "structured",
                action_code: Some(match ability {
                    Ability::Summarization => "structured.summarization",
                    _ => "structured.task",
                }),
                failure_code: done
                    .as_ref()
                    .err()
                    .map(|e| moss_module_host::ai::failure_code_for(e, false)),
                duration_ms: i32::try_from(started.elapsed().as_millis()).ok(),
                input_tokens,
                output_tokens,
                ..Default::default()
            })
            .await;
        let done = done?;
        Ok(Answer {
            text: done.text,
            usage: done.usage.map(|u| ModelUsage {
                input_tokens: u.input_tokens,
                output_tokens: u.output_tokens,
            }),
        })
    }

    async fn json_model(&self, actor: Uuid) -> Option<String> {
        let config = self
            .router
            .store
            .for_actor(Actor::from_authenticated_session(actor, Uuid::new_v4()))
            .await
            .ok()?;
        moss_platform_routing::resolve(&config, Capability::Json, Tier::Interactive)
            .model
            .map(|m| m.provider_model_id)
    }

    async fn can_summarize(&self, actor: Uuid) -> bool {
        match self
            .router
            .store
            .for_actor(Actor::from_authenticated_session(actor, Uuid::new_v4()))
            .await
        {
            Ok(config) => {
                moss_platform_routing::resolve(&config, Capability::Summarization, Tier::Economy)
                    .model
                    .is_some()
            }
            Err(_) => false,
        }
    }

    async fn embed_query(
        &self,
        actor: Uuid,
        text: &str,
    ) -> Result<moss_host_jobs::model_jobs::Embedded, Error> {
        let done = moss_module_host::ai::embed_query_text(
            &self.embeddings,
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            text,
            std::time::Duration::from_secs(20),
        )
        .await
        .map_err(|_| Error::Unavailable)?;
        Ok(moss_host_jobs::model_jobs::Embedded {
            vector: done.vector,
            model: done.model,
            version: done.version,
        })
    }

    async fn embed_document(
        &self,
        actor: Uuid,
        text: &str,
    ) -> Result<moss_host_jobs::model_jobs::Embedded, Error> {
        let done = moss_module_host::ai::embed_document(
            &self.embeddings,
            Actor::from_authenticated_session(actor, Uuid::new_v4()),
            text,
            std::time::Duration::from_secs(60),
        )
        .await
        .map_err(|_| Error::Unavailable)?;
        Ok(moss_host_jobs::model_jobs::Embedded {
            vector: done.vector,
            model: done.model,
            version: done.version,
        })
    }
}

pub fn job_model<E: EmbeddingStore + 'static>(
    database: Database,
    cipher: SecretCipher,
    embeddings: E,
) -> Result<Arc<dyn moss_host_jobs::model_jobs::ModelPort>> {
    let activity = Arc::new(crate::module_embedding::ActivityRows {
        database: database.clone(),
    });
    let store = AiStore {
        database,
        cipher: Arc::new(cipher),
    };
    let transport = HttpAdapters::new(store.clone()).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(Arc::new(JobModel {
        activity,
        router: moss_platform_routing::Router { store, transport },
        embeddings,
    }))
}

/// Reasoning models spend this budget on thinking first, so a small one can leave the reply empty.
const PROBE_TOKENS: u32 = 1024;

/// Check a discovered owned model through the same transport used by module jobs. The checks
/// return only success/failure, never the provider reply or its credential.
pub async fn probe(
    database: Database,
    cipher: Arc<SecretCipher>,
    access: &AccessContext,
    id: Uuid,
) -> Result<()> {
    use moss_platform_routing::{CapabilityTransport, Turn};
    let cx = DataContext::open(&database, access)
        .await
        .map_err(|_| anyhow::anyhow!("Model unavailable"))?;
    anyhow::ensure!(
        cx.db()
            .query_one("SELECT app.current_actor_is_admin()", &[])
            .await?
            .get::<_, bool>(0),
        "Administrator required"
    );
    anyhow::ensure!(
        cx.db()
            .query_opt(
                "SELECT id FROM app.ai_configured_models WHERE id=$1 AND owner_user_id=$2",
                &[&id, &access.actor_user_id()]
            )
            .await?
            .is_some(),
        "Model unavailable"
    );
    cx.commit()
        .await
        .map_err(|_| anyhow::anyhow!("Model unavailable"))?;
    let store = AiStore { database, cipher };
    let actor = Actor::from_authenticated_session(access.actor_user_id(), Uuid::new_v4());
    let config = store.for_actor(actor).await?;
    let model = config
        .models
        .iter()
        .find(|m| m.id == id)
        .ok_or_else(|| anyhow::anyhow!("Model unavailable"))?;
    let transport = HttpAdapters::new(store)?;
    for prompt in [
        "Say OK in one short sentence.",
        "Summarize in one sentence: A team agreed to meet next week.",
    ] {
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(25),
            transport.generate(
                actor,
                model,
                &[Turn {
                    role: moss_platform_routing::TurnRole::User,
                    content: prompt.into(),
                }],
                PROBE_TOKENS,
            ),
        )
        .await??;
        anyhow::ensure!(!result.trim().is_empty(), "Model unavailable");
    }
    Ok(())
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    fn model(id: Uuid, provider: Uuid, capabilities: Vec<Capability>) -> Model {
        Model {
            id,
            provider_id: provider,
            provider_model_id: id.to_string(),
            capabilities,
            tier: Tier::Interactive,
            active: true,
            provider_active: true,
            assistant: true,
            automatic_eligible: true,
            default_sentinel: false,
            shared_transcription_eligible: false,
            voice_endpoint: false,
            allow_user_override: false,
            released_at: None,
            created_at: "2026-12-09".into(),
        }
    }

    #[test]
    fn personal_chat_choice_respects_gates_and_falls_back_without_blocking_json() {
        let chat = Uuid::new_v4();
        let fallback = Uuid::new_v4();
        let provider = Uuid::new_v4();
        let mut config = Configuration {
            models: vec![
                model(chat, Uuid::new_v4(), vec![Capability::Chat]),
                model(fallback, provider, vec![Capability::Chat, Capability::Json]),
            ],
            default_provider: Some(provider),
            override_enabled: true,
            ..Configuration::default()
        };
        config.models[0].allow_user_override = true;
        apply_chat_selection(&mut config, Some(chat));
        assert_eq!(moss_platform_routing::chat_model(&config).unwrap().id, chat);
        assert_eq!(
            moss_platform_routing::resolve(&config, Capability::Json, Tier::Interactive)
                .model
                .unwrap()
                .id,
            fallback
        );
        config.override_enabled = false;
        assert_eq!(
            moss_platform_routing::chat_model(&config).unwrap().id,
            fallback
        );
        config.override_enabled = true;
        config.models[0].allow_user_override = false;
        assert_eq!(
            moss_platform_routing::chat_model(&config).unwrap().id,
            fallback
        );
        config.models[0].allow_user_override = true;
        config.models[0].active = false;
        assert_eq!(
            moss_platform_routing::chat_model(&config).unwrap().id,
            fallback
        );
        config.models[0].active = true;
        config.pinned_model = Some(fallback);
        assert_eq!(
            moss_platform_routing::chat_model(&config).unwrap().id,
            fallback
        );
    }
}
