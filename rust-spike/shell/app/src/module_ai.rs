//! Server AI wiring onto the unified model router (Phase 1: shadow candidate ranking with live
//! privacy bounds, transport loopback verification, safety caps, explicit pins, receipts, spend
//! ledger, and `direct_probe` + `local_ledger` allowance readings).
//!
//! All table reads and writes run inside the signed-in account's `DataContext` so row rules apply.
//! Nothing here is reachable from an unauthenticated guest request.
pub(crate) mod agent_tasks;
mod catalog;
#[cfg(test)]
mod gate_extra_tests;
#[cfg(test)]
mod gate_p2a_tests;
#[cfg(test)]
mod gate_p2b_tests;
#[cfg(test)]
mod gate_tests;
mod jobs;
mod telemetry;
#[cfg(test)]
mod tests;

use anyhow::{ensure, Context, Result};
use async_trait::async_trait;
use moss_module_host::{
    ai::{
        answer_labels, failure_code_for, usage_columns, EmbeddingActivity, EmbeddingCall,
        EmbeddingEndpoint, EmbeddingStore, Intelligence, RouterIntelligence,
    },
    runtime::{CallScope, Request},
    transcribe::{TranscriptionRoute, TranscriptionStore},
};
use moss_platform_adapters::{
    default_host_resolver, resolve_loopback_addrs, AdapterReply, Endpoint, EndpointStore,
    HostResolver, HttpAdapters, Secret,
};
use moss_platform_contracts::{Actor, Error};
use moss_platform_routing::{
    router::{
        decide_shadow, Choice as RouterChoice, DecideError, DecisionReceipt, InvocationMode,
        PrivacyClass, RoutingError, RoutingRequest, TaskType,
    },
    Capability, CapabilityTransport, Configuration, ConfigurationStore, Generated, Model, Tier,
    Turn, TurnRole,
};
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database, RuntimeRole},
    secret::SecretCipher,
};
use serde_json::{json, Value};
use std::{cmp::Ordering, collections::BTreeMap, path::Path, sync::Arc};
use tokio::{runtime::Runtime, sync::OnceCell};
use uuid::Uuid;

pub(crate) use catalog::{http_protocol, parse_privacy_class, parse_route_privacy_class};
use catalog::{task_type_for_capability, BindingMeta, RouteMeta};
use telemetry::unix_now;

pub(crate) const PIN_MODEL: &str = "ai.admin_pinned_model_id";
pub(crate) const PIN_PROVIDER: &str = "ai.admin_pinned_provider_id";
const POLICY_VERSION: u32 = 1;

#[derive(Clone)]
pub struct AiStore {
    database: Database,
    worker_lazy: Option<(String, Arc<OnceCell<Database>>)>,
    cipher: Option<Arc<SecretCipher>>,
    resolver: HostResolver,
}

impl AiStore {
    pub fn new(database: Database, cipher: Option<Arc<SecretCipher>>) -> Self {
        Self {
            database,
            worker_lazy: None,
            cipher,
            resolver: default_host_resolver(),
        }
    }
    pub fn with_worker_url(mut self, worker_url: Option<String>) -> Self {
        if let Some(url) = worker_url.filter(|u| !u.trim().is_empty()) {
            self.worker_lazy = Some((url, Arc::new(OnceCell::new())));
        }
        self
    }
    #[cfg(test)]
    pub fn with_resolver(mut self, resolver: HostResolver) -> Self {
        self.resolver = resolver;
        self
    }
    pub(crate) async fn open(&self, actor: Actor) -> Result<DataContext, Error> {
        DataContext::open(
            &self.database,
            &AccessContext::new(actor.user_id(), "module-ai"),
        )
        .await
        .map_err(|_| Error::Unavailable)
    }
    pub(crate) async fn open_allowance_writer(&self, actor: Actor) -> Result<DataContext, Error> {
        let pool = if let Some((url, cell)) = &self.worker_lazy {
            cell.get_or_try_init(|| async { Database::connect(url, 2, RuntimeRole::Worker).await })
                .await
                .map_err(|_| Error::Unavailable)?
        } else {
            &self.database
        };
        DataContext::open(
            pool,
            &AccessContext::new(actor.user_id(), "module-ai-allowance"),
        )
        .await
        .map_err(|_| Error::Unavailable)
    }

    /// Executes a live background call through the unified model router with shadow candidate
    /// ranking, persisting the decision receipt, rate-limit header observations, and spend ledger.
    pub async fn generate_background(
        &self,
        actor: Actor,
        capability: Capability,
        tier: Tier,
        messages: &[Turn],
        max_output_tokens: u32,
    ) -> (Option<String>, Result<Generated, Error>) {
        let now = unix_now();
        let loaded = match self
            .load_catalog(
                actor,
                None,
                InvocationMode::Background,
                None,
                capability,
                false,
            )
            .await
        {
            Ok(loaded) => loaded,
            Err(e) => return (None, Err(e)),
        };
        let request = RoutingRequest {
            decision_id: Uuid::new_v4(),
            capability,
            task_type: task_type_for_capability(capability),
            tier,
            mode: InvocationMode::Background,
            preview_of: None,
            space_id: None,
            task_key: None,
            max_privacy: None,
            min_effort: None,
            effort: None,
            user_override: loaded.user_override.clone(),
            exclude_family: None,
            best: false,
            retry: None,
            policy_version: POLICY_VERSION,
        };
        let receipt = match decide_shadow(self, actor, &request, &loaded.catalog, now, |a, b| {
            background_incumbent_cmp(a, b, tier, &loaded.bindings_meta)
        })
        .await
        {
            Ok(r) => r,
            Err(DecideError::Store(e)) => return (None, Err(e)),
            Err(DecideError::Routing(
                RoutingError::PrivacyBoundUnsatisfied { .. }
                | RoutingError::PinnedProviderUnavailable { .. }
                | RoutingError::NoEligibleRoute { .. },
            )) => return (None, Err(Error::Unavailable)),
        };

        let chosen = &receipt.chosen;
        let model_name = chosen.provider_model_id.clone();
        let adapters = match HttpAdapters::with_resolver(self.clone(), self.resolver.clone()) {
            Ok(a) => a,
            Err(e) => return (Some(model_name), Err(e)),
        };
        let started = std::time::Instant::now();
        match adapters
            .generate_observed(
                actor,
                chosen.route.id,
                &chosen.provider_model_id,
                messages,
                max_output_tokens,
                now,
            )
            .await
        {
            Ok(AdapterReply {
                generated,
                protocol,
                rate_limits,
            }) => {
                self.record_allowances(actor, chosen.route, &rate_limits, "direct_probe")
                    .await;
                let rm = loaded.routes_meta.get(&chosen.route.id);
                let bm = loaded.bindings_meta.get(&chosen.binding_id);
                let pricing = bm
                    .and_then(|m| m.price_override)
                    .or_else(|| rm.and_then(|m| m.pricing));
                let safety_cap = rm.and_then(|m| m.safety_cap_usd);
                self.record_spend_and_ledger_window(
                    actor,
                    receipt.decision_id,
                    chosen.route,
                    chosen.logical_model_id.as_deref(),
                    protocol,
                    generated.usage,
                    pricing,
                    safety_cap,
                    "http_adapter",
                    receipt.decision_id.to_string(),
                    now,
                )
                .await;
                let tokens = generated
                    .usage
                    .and_then(|u| Some(i64::from(u.input_tokens?) + i64::from(u.output_tokens?)));
                self.record_call_outcome(actor, &receipt, None, started.elapsed(), tokens)
                    .await;
                (Some(model_name), Ok(generated))
            }
            Err((err, rate_limits)) => {
                self.record_allowances(actor, chosen.route, &rate_limits, "direct_probe")
                    .await;
                let code = failure_code_for(&err, false);
                self.record_call_outcome(actor, &receipt, Some(&code), started.elapsed(), None)
                    .await;
                (Some(model_name), Err(err))
            }
        }
    }

    /// Records whether a module's call worked. A failed write never fails the call.
    async fn record_call_outcome(
        &self,
        actor: Actor,
        receipt: &DecisionReceipt,
        failure_code: Option<&str>,
        took: std::time::Duration,
        tokens: Option<i64>,
    ) {
        let outcome = if failure_code.is_none() {
            "ok"
        } else {
            "error"
        };
        let duration_ms = i64::try_from(took.as_millis()).ok();
        let written = async {
            let cx = self.open(actor).await?;
            cx.db()
                .execute(
                    "INSERT INTO app.ai_task_outcomes \
                       (owner_user_id, decision_id, logical_model_id, route_source, route_id, \
                        task_type, effort, outcome, failure_code, duration_ms, tokens) \
                     SELECT owner_user_id, decision_id, chosen_logical_model_id, \
                            chosen_route_source, chosen_route_id, task_type, chosen_effort, \
                            $2, $3, $4, $5 \
                     FROM app.ai_decision_receipts \
                     WHERE decision_id = $1 AND owner_user_id = app.current_actor_user_id()",
                    &[
                        &receipt.decision_id,
                        &outcome,
                        &failure_code,
                        &duration_ms,
                        &tokens,
                    ],
                )
                .await
                .map_err(|_| Error::Database)?;
            cx.commit().await.map_err(|_| Error::Database)
        };
        if let Err(error) = written.await {
            eprintln!("moss-server: module AI outcome record failed: {error}");
        }
    }

    pub async fn preview_background(
        &self,
        actor: Actor,
        capability: Capability,
        tier: Tier,
    ) -> Option<DecisionReceipt> {
        let now = unix_now();
        let loaded = self
            .load_catalog(
                actor,
                None,
                InvocationMode::PreviewNoLog,
                Some(InvocationMode::Background),
                capability,
                false,
            )
            .await
            .ok()?;
        let request = RoutingRequest {
            decision_id: Uuid::new_v4(),
            capability,
            task_type: task_type_for_capability(capability),
            tier,
            mode: InvocationMode::PreviewNoLog,
            preview_of: Some(InvocationMode::Background),
            space_id: None,
            task_key: None,
            max_privacy: None,
            min_effort: None,
            effort: None,
            user_override: loaded.user_override.clone(),
            exclude_family: None,
            best: false,
            retry: None,
            policy_version: POLICY_VERSION,
        };
        decide_shadow(self, actor, &request, &loaded.catalog, now, |a, b| {
            background_incumbent_cmp(a, b, tier, &loaded.bindings_meta)
        })
        .await
        .ok()
    }
}

fn background_tier_rank(want: Tier, have: Tier) -> u8 {
    let ladder: &[Tier] = match want {
        Tier::Economy => &[Tier::Economy, Tier::Interactive, Tier::Reasoning],
        Tier::Interactive => &[Tier::Interactive, Tier::Reasoning],
        Tier::Reasoning => &[Tier::Reasoning],
    };
    ladder
        .iter()
        .position(|t| *t == have)
        .map_or(3, |i| i as u8)
}

fn background_incumbent_cmp(
    a: &RouterChoice,
    b: &RouterChoice,
    want_tier: Tier,
    bindings_meta: &BTreeMap<Uuid, BindingMeta>,
) -> Ordering {
    let ma = bindings_meta.get(&a.binding_id);
    let mb = bindings_meta.get(&b.binding_id);
    let ta = ma.map_or(3, |m| background_tier_rank(want_tier, m.tier));
    let tb = mb.map_or(3, |m| background_tier_rank(want_tier, m.tier));
    let key_a = (
        ma.and_then(|m| m.released_at.as_deref()),
        ma.map_or("", |m| m.created_at.as_str()),
        a.binding_id,
    );
    let key_b = (
        mb.and_then(|m| m.released_at.as_deref()),
        mb.map_or("", |m| m.created_at.as_str()),
        b.binding_id,
    );
    ta.cmp(&tb).then_with(|| key_b.cmp(&key_a))
}

fn chat_incumbent_cmp(
    a: &RouterChoice,
    b: &RouterChoice,
    actor_id: Uuid,
    routes_meta: &BTreeMap<Uuid, RouteMeta>,
    bindings_meta: &BTreeMap<Uuid, BindingMeta>,
) -> Ordering {
    let ra = routes_meta.get(&a.route.id);
    let rb = routes_meta.get(&b.route.id);
    let own_a = ra.is_some_and(|r| r.owner_user_id == actor_id);
    let own_b = rb.is_some_and(|r| r.owner_user_id == actor_id);
    let def_a = ra.is_some_and(|r| r.is_instance_default);
    let def_b = rb.is_some_and(|r| r.is_instance_default);
    let cli_a = ra.is_some_and(|r| r.auth_method == "cli");
    let cli_b = rb.is_some_and(|r| r.auth_method == "cli");
    let up_a = ra.map_or(0, |r| r.updated_at_micros);
    let up_b = rb.map_or(0, |r| r.updated_at_micros);
    let ca = bindings_meta
        .get(&a.binding_id)
        .map_or("", |m| m.created_at.as_str());
    let cb = bindings_meta
        .get(&b.binding_id)
        .map_or("", |m| m.created_at.as_str());
    own_b
        .cmp(&own_a)
        .then(def_b.cmp(&def_a))
        .then(cli_b.cmp(&cli_a))
        .then(up_b.cmp(&up_a))
        .then(a.route.id.cmp(&b.route.id))
        .then(ca.cmp(cb))
        .then(a.binding_id.cmp(&b.binding_id))
}

/// Unified chat runner selection through the model router, shared by `runner_config::read_choice`
/// (`InvocationMode::Interactive`) and `runner_config::preview_choice`
/// (`InvocationMode::PreviewNoLog`).
pub(crate) async fn select_chat_choice(
    db: &Database,
    access: &AccessContext,
    runner: Option<&Path>,
    mode: InvocationMode,
) -> Option<crate::runner_config::Choice> {
    let cipher = runner
        .and_then(|root| crate::runner_credential::cipher(root).ok())
        .map(Arc::new);
    let store = AiStore::new(db.clone(), cipher);
    let actor = Actor::from_authenticated_session(access.actor_user_id(), Uuid::new_v4());
    let now = unix_now();
    let preview_of = (mode == InvocationMode::PreviewNoLog).then_some(InvocationMode::Interactive);

    let loaded = store
        .load_catalog(actor, runner, mode, preview_of, Capability::Chat, true)
        .await
        .ok()?;
    let request = RoutingRequest {
        decision_id: Uuid::new_v4(),
        capability: Capability::Chat,
        task_type: TaskType::Chat,
        tier: Tier::Interactive,
        mode,
        preview_of,
        space_id: None,
        task_key: None,
        max_privacy: None,
        min_effort: None,
        effort: None,
        user_override: loaded.user_override.clone(),
        exclude_family: None,
        best: false,
        retry: None,
        policy_version: POLICY_VERSION,
    };

    match decide_shadow(&store, actor, &request, &loaded.catalog, now, |a, b| {
        chat_incumbent_cmp(
            a,
            b,
            access.actor_user_id(),
            &loaded.routes_meta,
            &loaded.bindings_meta,
        )
    })
    .await
    {
        Ok(receipt) => {
            return to_runner_choice(&receipt, access.actor_user_id(), &loaded.routes_meta);
        }
        Err(DecideError::Store(_)) => return None,
        Err(DecideError::Routing(RoutingError::PrivacyBoundUnsatisfied { .. })) => return None,
        Err(DecideError::Routing(RoutingError::PinnedProviderUnavailable { reason, .. }))
            if reason != moss_platform_routing::router::Rejection::Inactive =>
        {
            return None;
        }
        Err(DecideError::Routing(_)) => {}
    }

    // No signed-in ready entry passed: preview unready active entries (still enforcing all hard
    // privacy bounds, safety caps and pins) so a lone imported sign-in can ask for reconnection.
    let unready = store
        .load_catalog(
            actor,
            runner,
            InvocationMode::PreviewNoLog,
            Some(InvocationMode::Interactive),
            Capability::Chat,
            false,
        )
        .await
        .ok()?;
    let fallback_req = RoutingRequest {
        mode: InvocationMode::PreviewNoLog,
        preview_of: Some(InvocationMode::Interactive),
        user_override: unready.user_override.clone(),
        ..request
    };
    let receipt = decide_shadow(
        &store,
        actor,
        &fallback_req,
        &unready.catalog,
        now,
        |a, b| {
            chat_incumbent_cmp(
                a,
                b,
                access.actor_user_id(),
                &unready.routes_meta,
                &unready.bindings_meta,
            )
        },
    )
    .await
    .ok()?;
    to_runner_choice(&receipt, access.actor_user_id(), &unready.routes_meta)
}

fn to_runner_choice(
    receipt: &DecisionReceipt,
    actor_id: Uuid,
    routes_meta: &BTreeMap<Uuid, RouteMeta>,
) -> Option<crate::runner_config::Choice> {
    let meta = routes_meta.get(&receipt.chosen.route.id)?;
    let (kind, program_name) = meta.chat_agent?;
    Some(crate::runner_config::Choice {
        kind,
        program_name,
        model: Some(receipt.chosen.provider_model_id.clone()),
        provider: Some(receipt.chosen.route.id),
        shared: meta.owner_user_id != actor_id,
        ready: meta.chat_ready,
        effort: receipt.chosen.effort,
        decision_id: Some(receipt.decision_id),
        privacy_class: meta.privacy_class,
    })
}

/// Picks the route and model for an agent launched inside a space. `InvocationMode::AgentSpawn`
/// applies the space's privacy bound and provider pin fail-closed before any agent starts.
/// Task launches pick through `agent_tasks`, which also handles review and retry.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) async fn select_agent_spawn_choice(
    db: &Database,
    access: &AccessContext,
    runner: Option<&Path>,
    space_id: Option<&str>,
    task_type: moss_platform_routing::router::TaskType,
    effort: Option<moss_platform_routing::router::EffortLevel>,
) -> Result<crate::runner_config::Choice, DecideError> {
    let cipher = runner
        .and_then(|root| crate::runner_credential::cipher(root).ok())
        .map(Arc::new);
    let store = AiStore::new(db.clone(), cipher);
    let actor = Actor::from_authenticated_session(access.actor_user_id(), Uuid::new_v4());
    let loaded = store
        .load_catalog(
            actor,
            runner,
            InvocationMode::AgentSpawn,
            None,
            Capability::Chat,
            true,
        )
        .await
        .map_err(DecideError::Store)?;
    let request = RoutingRequest {
        decision_id: Uuid::new_v4(),
        capability: Capability::Chat,
        task_type,
        tier: Tier::Interactive,
        mode: InvocationMode::AgentSpawn,
        preview_of: None,
        space_id: space_id.map(str::to_owned),
        task_key: None,
        max_privacy: None,
        min_effort: effort,
        effort,
        user_override: loaded.user_override.clone(),
        exclude_family: None,
        best: false,
        retry: None,
        policy_version: POLICY_VERSION,
    };
    let receipt = decide_shadow(
        &store,
        actor,
        &request,
        &loaded.catalog,
        unix_now(),
        |a, b| {
            chat_incumbent_cmp(
                a,
                b,
                access.actor_user_id(),
                &loaded.routes_meta,
                &loaded.bindings_meta,
            )
        },
    )
    .await?;
    let meta = loaded
        .routes_meta
        .get(&receipt.chosen.route.id)
        .ok_or(DecideError::Routing(RoutingError::NoEligibleRoute {
            rejected: BTreeMap::new(),
        }))?;
    let (kind, program_name) =
        meta.chat_agent
            .ok_or(DecideError::Routing(RoutingError::NoEligibleRoute {
                rejected: BTreeMap::new(),
            }))?;
    Ok(crate::runner_config::Choice {
        kind,
        program_name,
        model: Some(receipt.chosen.provider_model_id.clone()),
        provider: Some(receipt.chosen.route.id),
        shared: meta.owner_user_id != access.actor_user_id(),
        ready: meta.chat_ready,
        effort: receipt.chosen.effort,
        decision_id: Some(receipt.decision_id),
        privacy_class: meta.privacy_class,
    })
}

#[async_trait]
impl EndpointStore for AiStore {
    async fn for_model(&self, actor: Actor, provider: Uuid) -> Result<Endpoint, Error> {
        let cx = self.open(actor).await?;
        let row = cx
            .db()
            .query_opt(
                "SELECT provider_kind::text, base_url, encrypted_credential, auth_method, \
                        privacy_class \
                 FROM app.ai_provider_configs WHERE id = $1 AND status = 'active'",
                &[&provider],
            )
            .await
            .map_err(|_| Error::Database)?
            .ok_or(Error::Unavailable)?;
        cx.commit().await.map_err(|_| Error::Database)?;
        let cipher = self.cipher.as_deref().ok_or(Error::Unavailable)?;
        let stored: Value = row.get(2);
        let auth_method: String = row.get(3);
        let base_url: Option<String> = row.get(1);
        let protocol = http_protocol(
            &row.get::<_, String>(0),
            &auth_method,
            &stored,
            Some(cipher),
        )
        .ok_or(Error::Unavailable)?;
        let privacy_class =
            parse_privacy_class(&row.get::<_, String>(4), &auth_method, base_url.as_deref());
        let fields = cipher.open(&stored).map_err(|_| Error::Unavailable)?;
        let key = fields.get("apiKey").ok_or(Error::Unavailable)?;
        Ok(Endpoint {
            protocol,
            base_url: base_url.unwrap_or_default(),
            credential: Secret::from_cipher_plaintext(key.expose_secret().to_owned()),
            privacy_class,
        })
    }
}

/// The speech route is picked through the unified model router for `Capability::Transcription`.
/// Only OpenAI-compatible providers take the transcription request.
#[async_trait]
impl TranscriptionStore for AiStore {
    async fn route(&self, actor: Actor) -> Result<TranscriptionRoute> {
        let now = unix_now();
        let loaded = self
            .load_catalog(
                actor,
                None,
                InvocationMode::Background,
                None,
                Capability::Transcription,
                false,
            )
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let request = RoutingRequest {
            decision_id: Uuid::new_v4(),
            capability: Capability::Transcription,
            task_type: TaskType::Transcription,
            tier: Tier::Interactive,
            mode: InvocationMode::Background,
            preview_of: None,
            space_id: None,
            task_key: None,
            max_privacy: None,
            min_effort: None,
            effort: None,
            user_override: loaded.user_override.clone(),
            exclude_family: None,
            best: false,
            retry: None,
            policy_version: POLICY_VERSION,
        };
        let receipt = decide_shadow(self, actor, &request, &loaded.catalog, now, |a, b| {
            let ca = loaded
                .bindings_meta
                .get(&a.binding_id)
                .map_or("", |m| m.created_at.as_str());
            let cb = loaded
                .bindings_meta
                .get(&b.binding_id)
                .map_or("", |m| m.created_at.as_str());
            cb.cmp(ca).then_with(|| a.binding_id.cmp(&b.binding_id))
        })
        .await
        .map_err(|_| anyhow::anyhow!("No speech model is configured"))?;
        let provider_id = receipt.chosen.route.id;
        let cx = self.open(actor).await.map_err(|e| anyhow::anyhow!("{e}"))?;
        let row = cx
            .db()
            .query_opt(
                "SELECT provider_kind::text, base_url, encrypted_credential, auth_method, \
                        privacy_class \
                 FROM app.ai_provider_configs WHERE id = $1 AND status = 'active'",
                &[&provider_id],
            )
            .await?
            .ok_or_else(|| anyhow::anyhow!("The speech provider is not available"))?;
        cx.commit()
            .await
            .map_err(|_| anyhow::anyhow!("The speech provider is not available"))?;
        ensure!(
            row.get::<_, String>(0) == "openai-compatible",
            "The speech provider does not take this request"
        );
        let cipher = self
            .cipher
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("The speech credential is not available"))?;
        let stored: Value = row.get(2);
        let fields = cipher
            .open(&stored)
            .map_err(|_| anyhow::anyhow!("The speech credential is not available"))?;
        let key = fields
            .get("apiKey")
            .ok_or_else(|| anyhow::anyhow!("The speech credential is not available"))?;
        let base_opt: Option<String> = row.get(1);
        let auth_method: String = row.get(3);
        let privacy_class =
            parse_privacy_class(&row.get::<_, String>(4), &auth_method, base_opt.as_deref());
        let base: reqwest::Url = base_opt.unwrap_or_default().parse()?;
        if privacy_class == PrivacyClass::LocalOnly {
            resolve_loopback_addrs(&base, &self.resolver)
                .map_err(|_| anyhow::anyhow!("The speech provider is not available"))?;
        }
        Ok(TranscriptionRoute {
            base,
            model: receipt.chosen.provider_model_id,
            provider: provider_id.to_string(),
            credential: safety_core::secret::Secret::new(key.expose_secret().to_owned()),
            privacy_class,
            resolver: self.resolver.clone(),
        })
    }
}

struct NoEmbeddings;
#[async_trait]
impl EmbeddingStore for NoEmbeddings {
    async fn for_actor(&self, _: Actor) -> Result<EmbeddingEndpoint> {
        anyhow::bail!("Module embeddings are not configured on this server")
    }
}

struct UnusedStore;
#[async_trait]
impl ConfigurationStore for UnusedStore {
    async fn for_actor(&self, _: Actor) -> std::result::Result<Configuration, Error> {
        Err(Error::Unavailable)
    }
}
#[async_trait]
impl CapabilityTransport for UnusedStore {
    async fn generate(
        &self,
        _: Actor,
        _: &Model,
        _: &[Turn],
        _: u32,
    ) -> std::result::Result<String, Error> {
        Err(Error::Unavailable)
    }
}

struct ServerIntelligence {
    store: AiStore,
    activity: Arc<dyn EmbeddingActivity>,
    ports: RouterIntelligence<UnusedStore, UnusedStore, NoEmbeddings>,
    runtime: Runtime,
}

impl Intelligence for ServerIntelligence {
    fn generate(&self, scope: &CallScope, r: &Request) -> Result<Value> {
        let capability = match r.resource.as_str() {
            "summarization" => Capability::Summarization,
            "structured" => Capability::Json,
            "chat" => Capability::Chat,
            "tool-use" => Capability::ToolUse,
            "vision" => Capability::Vision,
            "web-search" => Capability::WebSearch,
            _ => anyhow::bail!("Unknown AI capability"),
        };
        let prompt = r.parameters["prompt"]
            .as_str()
            .context("AI prompt required")?;
        ensure!(prompt.len() <= 64 * 1024, "AI prompt too large");
        let max = r.parameters["maxOutputTokens"].as_u64().unwrap_or(4096);
        ensure!(max > 0 && max <= 32768, "Invalid output limit");
        let actor =
            Actor::from_authenticated_session(scope.access().actor_user_id(), Uuid::new_v4());
        let started = std::time::Instant::now();
        let (model, timed, done) = self.runtime.block_on(async {
            let traced = tokio::time::timeout(
                scope.remaining(),
                self.store.generate_background(
                    actor,
                    capability,
                    Tier::Interactive,
                    &[Turn {
                        role: TurnRole::User,
                        content: prompt.into(),
                    }],
                    max as u32,
                ),
            )
            .await;
            match traced {
                Ok((model, done)) => (model, false, done),
                Err(_) => (None, true, Err(Error::Unavailable)),
            }
        });
        let (kind, action, code) = answer_labels(&r.resource);
        let (input_tokens, output_tokens) = match &done {
            Ok(g) => usage_columns(g.usage),
            Err(_) => (None, None),
        };
        self.runtime.block_on(self.activity.record(EmbeddingCall {
            actor: scope.access().actor_user_id(),
            model: model.unwrap_or_else(|| "unavailable".into()),
            action,
            outcome: if done.is_ok() { "ok" } else { "error" },
            result: if done.is_ok() { "completed" } else { "failed" }.into(),
            kind,
            action_code: Some(code),
            failure_code: done.as_ref().err().map(|e| failure_code_for(e, timed)),
            duration_ms: i32::try_from(started.elapsed().as_millis()).ok(),
            input_tokens,
            output_tokens,
            ..Default::default()
        }));
        let done = done.map_err(|_| {
            if timed {
                anyhow::anyhow!("AI deadline exceeded")
            } else {
                anyhow::anyhow!("The configured AI service could not complete the request")
            }
        })?;
        let mut reply = json!({"text": done.text});
        if let Some(usage) = done.usage {
            reply["usage"] =
                json!({"inputTokens": usage.input_tokens, "outputTokens": usage.output_tokens});
        }
        Ok(reply)
    }

    fn embed(&self, scope: &CallScope, r: &Request) -> Result<Value> {
        self.ports.embed(scope, r)
    }

    fn transcribe(&self, scope: &CallScope, r: &Request) -> Result<Value> {
        self.ports.transcribe(scope, r)
    }

    fn embedding_model(&self, scope: &CallScope) -> Result<(String, String)> {
        self.ports.embedding_model(scope)
    }

    fn chat_capabilities(&self, scope: &CallScope) -> Result<Value> {
        let actor =
            Actor::from_authenticated_session(scope.access().actor_user_id(), Uuid::new_v4());
        let loaded = self
            .runtime
            .block_on(self.store.load_catalog(
                actor,
                None,
                InvocationMode::PreviewNoLog,
                Some(InvocationMode::Interactive),
                Capability::Chat,
                false,
            ))
            .map_err(|_| anyhow::anyhow!("The AI settings could not be read"))?;
        let now = unix_now();
        let request = RoutingRequest {
            decision_id: Uuid::new_v4(),
            capability: Capability::Chat,
            task_type: TaskType::Chat,
            tier: Tier::Interactive,
            mode: InvocationMode::PreviewNoLog,
            preview_of: Some(InvocationMode::Interactive),
            space_id: None,
            task_key: None,
            max_privacy: None,
            min_effort: None,
            effort: None,
            user_override: loaded.user_override.clone(),
            exclude_family: None,
            best: false,
            retry: None,
            policy_version: POLICY_VERSION,
        };
        let picked = self.runtime.block_on(decide_shadow(
            &self.store,
            actor,
            &request,
            &loaded.catalog,
            now,
            |a, b| {
                chat_incumbent_cmp(
                    a,
                    b,
                    scope.access().actor_user_id(),
                    &loaded.routes_meta,
                    &loaded.bindings_meta,
                )
            },
        ));
        Ok(match picked {
            Ok(receipt) => {
                let web_search = loaded
                    .catalog
                    .bindings
                    .iter()
                    .find(|b| b.id == receipt.chosen.binding_id)
                    .is_some_and(|b| b.capabilities.contains(&Capability::WebSearch));
                json!({"model": {"webSearch": web_search}})
            }
            Err(_) => json!({"model": null}),
        })
    }
}

pub fn intelligence(
    database: Database,
    cipher: SecretCipher,
    worker_url: Option<String>,
) -> Result<Arc<dyn Intelligence>> {
    let activity: Arc<dyn EmbeddingActivity> = Arc::new(crate::module_embedding::ActivityRows {
        database: database.clone(),
    });
    let store = AiStore::new(database, Some(Arc::new(cipher))).with_worker_url(worker_url);
    let speech = Arc::new(store.clone());
    let ports = RouterIntelligence::new(UnusedStore, UnusedStore, NoEmbeddings)?
        .with_transcription(speech)
        .with_activity(activity.clone());
    Ok(Arc::new(ServerIntelligence {
        store,
        activity,
        ports,
        runtime: Runtime::new()?,
    }))
}

pub use jobs::{job_model, probe};
