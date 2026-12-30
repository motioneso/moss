//! Host job model port (`JobModel` / `job_model`) and admin-only model probe (`probe`) wired
//! onto `AiStore` and `HttpAdapters`.
use super::{telemetry::unix_now, AiStore};
use anyhow::{ensure, Result};
use async_trait::async_trait;
use moss_module_host::ai::{
    failure_code_for, usage_columns, EmbeddingActivity, EmbeddingCall, EmbeddingStore,
};
use moss_platform_adapters::HttpAdapters;
use moss_platform_contracts::{Actor, Error};
use moss_platform_routing::{Capability, Tier, Turn, TurnRole};
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
    secret::SecretCipher,
};
use std::sync::Arc;
use uuid::Uuid;

struct JobModel<E> {
    activity: Arc<dyn EmbeddingActivity>,
    store: AiStore,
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
        let (capability, tier) = match ability {
            Ability::Summarization => (Capability::Summarization, Tier::Economy),
            Ability::Json => (Capability::Json, Tier::Interactive),
            Ability::JsonEconomy => (Capability::Json, Tier::Economy),
        };
        let turn = Turn {
            role: TurnRole::User,
            content: prompt.to_owned(),
        };
        let started = std::time::Instant::now();
        let (model, done) = self
            .store
            .generate_background(
                Actor::from_authenticated_session(actor, Uuid::new_v4()),
                capability,
                tier,
                &[turn],
                max_tokens,
            )
            .await;
        let (input_tokens, output_tokens) = match &done {
            Ok(g) => usage_columns(g.usage),
            Err(_) => (None, None),
        };
        self.activity
            .record(EmbeddingCall {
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
                failure_code: done.as_ref().err().map(|e| failure_code_for(e, false)),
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
        self.store
            .preview_background(
                Actor::from_authenticated_session(actor, Uuid::new_v4()),
                Capability::Json,
                Tier::Interactive,
            )
            .await
            .map(|r| r.chosen.provider_model_id)
    }

    async fn can_summarize(&self, actor: Uuid) -> bool {
        self.store
            .preview_background(
                Actor::from_authenticated_session(actor, Uuid::new_v4()),
                Capability::Summarization,
                Tier::Economy,
            )
            .await
            .is_some()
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
    worker_url: Option<String>,
) -> Result<Arc<dyn moss_host_jobs::model_jobs::ModelPort>> {
    let activity = Arc::new(crate::module_embedding::ActivityRows {
        database: database.clone(),
    });
    let store = AiStore::new(database, Some(Arc::new(cipher))).with_worker_url(worker_url);
    Ok(Arc::new(JobModel {
        activity,
        store,
        embeddings,
    }))
}

/// Check a discovered owned model through the same transport used by module jobs. The checks
/// return only success/failure, never the provider reply or its credential.
pub async fn probe(
    database: Database,
    cipher: Arc<SecretCipher>,
    access: &AccessContext,
    id: Uuid,
) -> Result<()> {
    let cx = DataContext::open(&database, access)
        .await
        .map_err(|_| anyhow::anyhow!("Model unavailable"))?;
    ensure!(
        cx.db()
            .query_one("SELECT app.current_actor_is_admin()", &[])
            .await?
            .get::<_, bool>(0),
        "Administrator required"
    );
    let row = cx
        .db()
        .query_opt(
            "SELECT provider_config_id, provider_model_id \
             FROM app.ai_configured_models WHERE id = $1 AND owner_user_id = $2",
            &[&id, &access.actor_user_id()],
        )
        .await?
        .ok_or_else(|| anyhow::anyhow!("Model unavailable"))?;
    let provider_id: Uuid = row.get(0);
    let provider_model_id: String = row.get(1);
    cx.commit()
        .await
        .map_err(|_| anyhow::anyhow!("Model unavailable"))?;

    let store = AiStore::new(database, Some(cipher));
    let actor = Actor::from_authenticated_session(access.actor_user_id(), Uuid::new_v4());
    let transport = HttpAdapters::new(store)?;
    let now = unix_now();
    for prompt in [
        "Say OK in one short sentence.",
        "Summarize in one sentence: A team agreed to meet next week.",
    ] {
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(25),
            transport.generate_observed(
                actor,
                provider_id,
                &provider_model_id,
                &[Turn {
                    role: TurnRole::User,
                    content: prompt.into(),
                }],
                64,
                now,
            ),
        )
        .await?
        .map_err(|(e, _)| e)?;
        ensure!(
            !result.generated.text.trim().is_empty(),
            "Model unavailable"
        );
    }
    Ok(())
}
