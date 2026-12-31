//! Actor-scoped routing catalog loader: merges SQL routing policies, legacy preferences, and
//! login-subscription eligibility onto `moss_platform_routing::router::RoutingCatalog`.
use moss_platform_adapters::Protocol;
use moss_platform_contracts::{Actor, Error};
use moss_platform_routing::{
    router::{
        Benchmarks, CallClass, EffortLevel, InvocationMode, LogicalModel, PaymentRoute, Pin,
        PolicyScope, Pricing, PrivacyClass, RouteId, RouteKind, RouteModelBinding, RouteSource,
        RoutingCatalog, RoutingPolicy, TaskType,
    },
    Capability, Tier,
};
use safety_core::secret::SecretCipher;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use uuid::Uuid;

use super::{AiStore, PIN_MODEL, PIN_PROVIDER};

/// Resolves the direct HTTP protocol for background calls. CLI subscriptions only have a direct
/// HTTP path for `AnthropicSubscription` holding a usable sealed token; CLI-only `codex-acp`,
/// `antigravity-acp`, and arbitrary ACP agents return `None` (`no_background_path`).
pub(crate) fn http_protocol(
    provider_kind: &str,
    auth_method: &str,
    stored_credential: &Value,
    cipher: Option<&SecretCipher>,
) -> Option<Protocol> {
    if auth_method == "cli" {
        if provider_kind == "anthropic"
            && !crate::runner_credential::needs_sign_in("cli", stored_credential, cipher)
        {
            return Some(Protocol::AnthropicSubscription);
        }
        return None;
    }
    match provider_kind {
        "openai-compatible" => Some(Protocol::OpenaiCompatible),
        "anthropic" => Some(Protocol::Anthropic),
        "google" => Some(Protocol::Google),
        "ollama" => Some(Protocol::Ollama),
        _ => None,
    }
}

/// Parses a route's stored privacy label. Command-line logins are self-connecting and always
/// `Cloud`. Home-network addresses remain `Cloud` until Phase 3's explicit home-network switch.
/// `Enclave` is an owner-assigned label that Moss filters on without verifying.
pub(crate) fn parse_privacy_class(
    raw: &str,
    auth_method: &str,
    base_url: Option<&str>,
) -> PrivacyClass {
    parse_route_privacy_class(raw, auth_method, None, base_url)
}

/// CLI-subscription agents connect directly to cloud vendor endpoints and can never be
/// confined, so they are always `Cloud` whatever label their row carries.
pub(crate) fn is_self_connecting_cli_agent(auth_method: &str, acp_agent_id: Option<&str>) -> bool {
    auth_method == "cli"
        || matches!(
            acp_agent_id,
            Some("claude-acp" | "codex-acp" | "antigravity-acp")
        )
}

pub(crate) fn parse_route_privacy_class(
    raw: &str,
    auth_method: &str,
    acp_agent_id: Option<&str>,
    base_url: Option<&str>,
) -> PrivacyClass {
    let _ = base_url;
    if is_self_connecting_cli_agent(auth_method, acp_agent_id) {
        return PrivacyClass::Cloud;
    }
    match raw {
        "local_only" => PrivacyClass::LocalOnly,
        "enclave" => PrivacyClass::Enclave,
        _ => PrivacyClass::Cloud,
    }
}

pub(crate) fn parse_effort(text: &str) -> Option<EffortLevel> {
    match text {
        "low" => Some(EffortLevel::Low),
        "medium" => Some(EffortLevel::Medium),
        "high" => Some(EffortLevel::High),
        "xhigh" => Some(EffortLevel::XHigh),
        "max" => Some(EffortLevel::Max),
        _ => None,
    }
}

pub(crate) fn effort_str(effort: EffortLevel) -> &'static str {
    match effort {
        EffortLevel::Low => "low",
        EffortLevel::Medium => "medium",
        EffortLevel::High => "high",
        EffortLevel::XHigh => "xhigh",
        EffortLevel::Max => "max",
    }
}

pub(crate) fn parse_task_type(text: &str) -> Option<TaskType> {
    serde_json::from_value::<TaskType>(json!(text)).ok()
}

pub(crate) fn task_type_for_capability(cap: Capability) -> TaskType {
    match cap {
        Capability::Chat => TaskType::Chat,
        Capability::Summarization => TaskType::Summarization,
        Capability::Json => TaskType::Json,
        Capability::Vision => TaskType::Vision,
        Capability::Transcription => TaskType::Transcription,
        Capability::WebSearch => TaskType::WebSearch,
        Capability::ToolUse => TaskType::ToolUse,
    }
}

pub(crate) fn parse_route_source(raw: &str) -> Option<RouteSource> {
    match raw {
        "provider" => Some(RouteSource::Provider),
        "agent_user" => Some(RouteSource::AgentUser),
        _ => None,
    }
}

pub(crate) fn route_source_str(source: RouteSource) -> &'static str {
    match source {
        RouteSource::Provider => "provider",
        RouteSource::AgentUser => "agent_user",
    }
}

pub(crate) fn privacy_str(p: PrivacyClass) -> &'static str {
    match p {
        PrivacyClass::LocalOnly => "local_only",
        PrivacyClass::Enclave => "enclave",
        PrivacyClass::Cloud => "cloud",
    }
}

fn parse_tier(text: &str) -> Tier {
    match text {
        "economy" => Tier::Economy,
        "reasoning" => Tier::Reasoning,
        _ => Tier::Interactive,
    }
}

fn parse_route_kind(raw: &str, auth_method: &str, provider_kind: &str) -> RouteKind {
    match raw {
        "subscription" => RouteKind::Subscription,
        "api_key" => RouteKind::ApiKey,
        "local" => RouteKind::Local,
        "enclave" => RouteKind::Enclave,
        "free_deal" => RouteKind::FreeDeal,
        _ if auth_method == "cli" => RouteKind::Subscription,
        _ if provider_kind == "ollama" => RouteKind::Local,
        _ => RouteKind::ApiKey,
    }
}

fn parse_call_classes(items: &[String]) -> Vec<CallClass> {
    let mut out = Vec::new();
    for item in items {
        let parsed = match item.as_str() {
            "interactive_chat" => Some(CallClass::InteractiveChat),
            "background_module" => Some(CallClass::BackgroundModule),
            "agent_spawn" => Some(CallClass::AgentSpawn),
            "transcription" => Some(CallClass::Transcription),
            _ => None,
        };
        if let Some(c) = parsed {
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

fn json_num(v: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|k| v.get(*k).and_then(Value::as_f64))
        .filter(|n| n.is_finite() && *n >= 0.0)
}

pub(super) fn parse_pricing(raw: Option<&Value>, locked_col: bool) -> Option<Pricing> {
    let v = raw?;
    if v.as_object()?.is_empty() {
        return None;
    }
    let price_locked = locked_col
        || v.get("priceLocked")
            .or_else(|| v.get("price_locked"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
    Some(Pricing {
        fresh_in_usd: json_num(v, &["freshInUsd", "fresh_in_usd"]).unwrap_or(0.0),
        cached_in_usd: json_num(v, &["cachedInUsd", "cached_in_usd"]).unwrap_or(0.0),
        out_usd: json_num(v, &["outUsd", "out_usd"]).unwrap_or(0.0),
        reasoning_usd: json_num(v, &["reasoningUsd", "reasoning_usd"]).unwrap_or(0.0),
        price_locked,
    })
}

fn parse_benchmarks(v: &Value) -> Benchmarks {
    Benchmarks {
        coding: json_num(v, &["coding", "codingAgentIndex", "coding_agent_index"]),
        intelligence: json_num(
            v,
            &["intelligence", "intelligenceIndex", "intelligence_index"],
        ),
    }
}

fn parse_effort_deltas(v: &Value) -> BTreeMap<EffortLevel, f64> {
    let mut out = BTreeMap::new();
    if let Some(obj) = v.as_object() {
        for (k, val) in obj {
            if let (Some(eff), Some(num)) = (parse_effort(k), val.as_f64()) {
                if num.is_finite() {
                    out.insert(eff, num);
                }
            }
        }
    }
    out
}

#[derive(Clone)]
pub(crate) struct RouteMeta {
    pub auth_method: String,
    pub owner_user_id: Uuid,
    pub is_instance_default: bool,
    pub assistant: bool,
    pub chat_agent: Option<(&'static str, &'static str)>,
    pub chat_ready: bool,
    pub has_http_path: bool,
    pub pricing: Option<Pricing>,
    pub safety_cap_usd: Option<f64>,
    pub updated_at_micros: i64,
    pub privacy_class: PrivacyClass,
}

#[derive(Clone)]
pub(crate) struct BindingMeta {
    pub tier: Tier,
    pub allow_user_override: bool,
    pub released_at: Option<String>,
    pub created_at: String,
    pub price_override: Option<Pricing>,
}

pub(crate) struct LoadedCatalog {
    pub catalog: RoutingCatalog,
    pub user_override: Option<Pin>,
    pub routes_meta: BTreeMap<Uuid, RouteMeta>,
    pub bindings_meta: BTreeMap<Uuid, BindingMeta>,
}

fn effective_mode(mode: InvocationMode, preview_of: Option<InvocationMode>) -> InvocationMode {
    match mode {
        InvocationMode::PreviewNoLog => preview_of.unwrap_or(InvocationMode::Interactive),
        other => other,
    }
}

fn normalize_policy_pin(
    pin_provider: Option<String>,
    pin_route_source: Option<String>,
    pin_route_id: Option<Uuid>,
    pin_logical_model_id: Option<String>,
    pin_effort: Option<String>,
    known_routes: &BTreeMap<Uuid, RouteMeta>,
) -> Pin {
    let mut route = match (
        pin_route_source.as_deref().and_then(parse_route_source),
        pin_route_id,
    ) {
        (Some(source), Some(id)) => Some(RouteId { source, id }),
        _ => None,
    };
    let mut provider = None;
    if let Some(p) = pin_provider.filter(|s| !s.trim().is_empty()) {
        if route.is_none() {
            if let Ok(uuid) = p.parse::<Uuid>() {
                if known_routes.contains_key(&uuid) {
                    route = Some(RouteId {
                        source: RouteSource::Provider,
                        id: uuid,
                    });
                } else {
                    provider = Some(p);
                }
            } else {
                provider = Some(p);
            }
        } else {
            provider = Some(p);
        }
    }
    Pin {
        provider,
        route,
        model: pin_logical_model_id.filter(|s| !s.trim().is_empty()),
        effort: pin_effort.as_deref().and_then(parse_effort),
    }
}

impl AiStore {
    pub(crate) async fn load_catalog(
        &self,
        actor: Actor,
        runner: Option<&Path>,
        mode: InvocationMode,
        preview_of: Option<InvocationMode>,
        capability: Capability,
        require_chat_ready: bool,
    ) -> Result<LoadedCatalog, Error> {
        let eff_mode = effective_mode(mode, preview_of);
        let cx = self.open(actor).await?;
        let db = cx.db();
        let actor_is_admin: bool = db
            .query_one("SELECT app.current_actor_is_admin()", &[])
            .await
            .map_err(|_| Error::Database)?
            .get(0);

        let logical_rows = db
            .query(
                "SELECT id, family, supported_efforts, score_anchor_effort, \
                        effort_score_delta, benchmarks \
                 FROM app.ai_logical_models",
                &[],
            )
            .await
            .map_err(|_| Error::Database)?;
        let mut logical_models = Vec::with_capacity(logical_rows.len());
        for r in &logical_rows {
            let efforts: Vec<String> = r.get(2);
            logical_models.push(LogicalModel {
                id: r.get(0),
                family: r.get(1),
                supported_efforts: efforts.iter().filter_map(|e| parse_effort(e)).collect(),
                score_anchor_effort: r
                    .get::<_, Option<String>>(3)
                    .as_deref()
                    .and_then(parse_effort)
                    .unwrap_or(EffortLevel::Medium),
                effort_score_delta: parse_effort_deltas(&r.get::<_, Value>(4)),
                benchmarks: parse_benchmarks(&r.get::<_, Value>(5)),
            });
        }

        let provider_rows = db
            .query(
                "SELECT id, owner_user_id, status::text, purpose, provider_kind::text, \
                        auth_method, acp_agent_id, base_url, encrypted_credential, \
                        is_instance_default, route_kind, privacy_class, eligibility, \
                        pricing, price_locked, trial_cap_usd::float8, safety_cap_usd::float8, \
                        priority, backs_up_route_id, \
                        (EXTRACT(EPOCH FROM updated_at) * 1000000)::bigint \
                 FROM app.ai_provider_configs",
                &[],
            )
            .await
            .map_err(|_| Error::Database)?;

        let mut routes = Vec::with_capacity(provider_rows.len());
        let mut routes_meta = BTreeMap::new();
        for p in &provider_rows {
            let id: Uuid = p.get(0);
            let owner_user_id: Uuid = p.get(1);
            let status_active = p.get::<_, String>(2) == "active";
            let assistant = p.get::<_, String>(3) == "assistant";
            let provider_kind: String = p.get(4);
            let auth_method: String = p.get(5);
            let acp_agent_id: Option<String> = p.get(6);
            let base_url: Option<String> = p.get(7);
            let stored: Value = p.get(8);
            let is_instance_default: bool = p.get(9);
            let route_kind_raw: String = p.get(10);
            let privacy_raw: String = p.get(11);
            let eligibility_raw: Vec<String> = p.get(12);
            let pricing_json: Option<Value> = p.get(13);
            let price_locked: bool = p.get(14);
            let trial_cap_usd: Option<f64> = p.get(15);
            let safety_cap_usd: Option<f64> = p.get(16);
            let priority: i32 = p.get(17);
            let backs_up_id: Option<Uuid> = p.get(18);
            let updated_at_micros: i64 = p.get(19);

            let has_http_path = http_protocol(
                &provider_kind,
                &auth_method,
                &stored,
                self.cipher.as_deref(),
            )
            .is_some();
            let compatible = provider_kind == "openai-compatible";
            let agent_id = acp_agent_id.as_deref().or(compatible.then_some("opencode"));
            let chat_agent = if assistant && (auth_method == "cli" || compatible) {
                agent_id.and_then(crate::runner_config::agent)
            } else {
                None
            };
            let entry = crate::runner_config::Entry {
                agent: acp_agent_id.as_deref(),
                kind: &provider_kind,
                auth: &auth_method,
                stored: &stored,
                owner: owner_user_id,
            };
            let chat_ready = crate::runner_config::ready(&entry, runner, self.cipher.as_deref());

            let kind = parse_route_kind(&route_kind_raw, &auth_method, &provider_kind);
            let self_connecting =
                is_self_connecting_cli_agent(&auth_method, acp_agent_id.as_deref());
            let privacy_class = parse_route_privacy_class(
                &privacy_raw,
                &auth_method,
                acp_agent_id.as_deref(),
                base_url.as_deref(),
            );
            let mut eligibility = parse_call_classes(&eligibility_raw);
            if !assistant {
                eligibility.retain(|c| *c == CallClass::Transcription && compatible);
            } else {
                eligibility.retain(|c| *c != CallClass::Transcription);
                if chat_agent.is_none() {
                    eligibility.retain(|c| *c != CallClass::InteractiveChat);
                }
            }
            let pricing = parse_pricing(pricing_json.as_ref(), price_locked);
            let automatic = match kind {
                RouteKind::Subscription | RouteKind::Local | RouteKind::FreeDeal => true,
                RouteKind::ApiKey | RouteKind::Enclave => pricing_json
                    .as_ref()
                    .and_then(|v| v.get("automatic"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
            };
            let active = if eff_mode == InvocationMode::Interactive && require_chat_ready {
                status_active && chat_ready
            } else {
                status_active
            };

            routes.push(PaymentRoute {
                id: RouteId {
                    source: RouteSource::Provider,
                    id,
                },
                provider: provider_kind,
                kind,
                privacy_class,
                self_connecting,
                active,
                eligibility,
                has_background_path: has_http_path,
                metered: kind == RouteKind::Subscription,
                pricing,
                automatic,
                trial_cap_usd,
                safety_cap_usd,
                priority,
                backs_up: backs_up_id.map(|bid| RouteId {
                    source: RouteSource::Provider,
                    id: bid,
                }),
                expires_at: None,
                hold_back_pct: None,
            });
            routes_meta.insert(
                id,
                RouteMeta {
                    auth_method,
                    owner_user_id,
                    is_instance_default,
                    assistant,
                    chat_agent,
                    chat_ready,
                    has_http_path,
                    pricing,
                    safety_cap_usd,
                    updated_at_micros,
                    privacy_class,
                },
            );
        }

        let model_rows = db
            .query(
                "SELECT id, provider_config_id, provider_model_id, logical_model_id, \
                        capabilities, status::text, tier, allow_user_override, \
                        min_effort, min_failed, route_pricing_override, \
                        to_char(released_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"'), \
                        to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') \
                 FROM app.ai_configured_models",
                &[],
            )
            .await
            .map_err(|_| Error::Database)?;

        let mut active_providers = BTreeSet::new();
        for m in &model_rows {
            if m.get::<_, String>(5) == "active" {
                active_providers.insert(m.get::<_, Uuid>(1));
            }
        }

        let mut bindings = Vec::with_capacity(model_rows.len());
        let mut bindings_meta = BTreeMap::new();
        for m in &model_rows {
            let id: Uuid = m.get(0);
            let provider_id: Uuid = m.get(1);
            let Some(route) = routes.iter().find(|r| r.id.id == provider_id) else {
                continue;
            };
            let cap_strings: Vec<String> = m.get(4);
            let mut caps: Vec<Capability> = cap_strings
                .into_iter()
                .filter_map(|c| serde_json::from_value::<Capability>(json!(c)).ok())
                .collect();
            let raw_active = m.get::<_, String>(5) == "active";
            let sub_bg_eligible = route.kind == RouteKind::Subscription
                && route.has_background_path
                && route.eligibility.contains(&CallClass::BackgroundModule);
            if sub_bg_eligible && caps.contains(&Capability::Chat) {
                for extra in [Capability::Summarization, Capability::Json] {
                    if !caps.contains(&extra) {
                        caps.push(extra);
                    }
                }
            }
            let active = raw_active
                || (eff_mode == InvocationMode::Background
                    && sub_bg_eligible
                    && !active_providers.contains(&provider_id)
                    && caps.contains(&Capability::Chat));

            let tier = parse_tier(&m.get::<_, String>(6));
            let allow_user_override: bool = m.get(7);
            let min_effort = m
                .get::<_, Option<String>>(8)
                .as_deref()
                .and_then(parse_effort);
            let min_failed = u32::try_from(m.get::<_, i32>(9).max(0)).unwrap_or(0);
            let price_override = parse_pricing(m.get::<_, Option<Value>>(10).as_ref(), false);
            let released_at: Option<String> = m.get(11);
            let created_at: String = m.get(12);

            bindings.push(RouteModelBinding {
                id,
                route: RouteId {
                    source: RouteSource::Provider,
                    id: provider_id,
                },
                provider_model_id: m.get(2),
                logical_model_id: m.get(3),
                capabilities: caps,
                tier,
                active,
                min_effort,
                min_failed,
                price_override,
            });
            bindings_meta.insert(
                id,
                BindingMeta {
                    tier,
                    allow_user_override,
                    released_at,
                    created_at,
                    price_override,
                },
            );
        }

        let mut policies = Vec::new();
        let instance_rows = db
            .query(
                "SELECT task_type, max_privacy, min_effort, pin_provider, \
                        pin_route_source, pin_route_id, pin_logical_model_id, pin_effort \
                 FROM app.ai_instance_routing_defaults",
                &[],
            )
            .await
            .map_err(|_| Error::Database)?;
        for r in &instance_rows {
            let task_type = match r.get::<_, Option<String>>(0) {
                Some(ref t) => match parse_task_type(t) {
                    Some(parsed) => Some(parsed),
                    None => continue,
                },
                None => None,
            };
            policies.push(RoutingPolicy {
                scope: PolicyScope::Instance { task_type },
                max_privacy: r
                    .get::<_, Option<String>>(1)
                    .as_deref()
                    .map(|p| parse_privacy_class(p, "api_key", None)),
                min_effort: r
                    .get::<_, Option<String>>(2)
                    .as_deref()
                    .and_then(parse_effort),
                pin: normalize_policy_pin(
                    r.get(3),
                    r.get(4),
                    r.get(5),
                    r.get(6),
                    r.get(7),
                    &routes_meta,
                ),
            });
        }

        let user_policy_rows = db
            .query(
                "SELECT space_id, task_type, max_privacy, min_effort, pin_provider, \
                        pin_route_source, pin_route_id, pin_logical_model_id, pin_effort \
                 FROM app.ai_routing_policies",
                &[],
            )
            .await
            .map_err(|_| Error::Database)?;
        for r in &user_policy_rows {
            let space_id: Option<String> = r.get(0);
            let task_type = match r.get::<_, Option<String>>(1) {
                Some(ref t) => match parse_task_type(t) {
                    Some(parsed) => Some(parsed),
                    None => continue,
                },
                None => None,
            };
            let scope = match space_id {
                Some(space_id) => PolicyScope::Space {
                    space_id,
                    task_type,
                },
                None => PolicyScope::Everywhere { task_type },
            };
            policies.push(RoutingPolicy {
                scope,
                max_privacy: r
                    .get::<_, Option<String>>(2)
                    .as_deref()
                    .map(|p| parse_privacy_class(p, "api_key", None)),
                min_effort: r
                    .get::<_, Option<String>>(3)
                    .as_deref()
                    .and_then(parse_effort),
                pin: normalize_policy_pin(
                    r.get(4),
                    r.get(5),
                    r.get(6),
                    r.get(7),
                    r.get(8),
                    &routes_meta,
                ),
            });
        }

        let pref_rows = db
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
        let (mut pinned_model, mut pinned_provider, mut selected_model) = (None, None, None);
        for row in &pref_rows {
            let id = row
                .get::<_, Value>(1)
                .as_str()
                .and_then(|s| s.parse::<Uuid>().ok());
            match row.get::<_, String>(0).as_str() {
                PIN_MODEL => pinned_model = id,
                PIN_PROVIDER => pinned_provider = id,
                _ => selected_model = id,
            }
        }
        let override_enabled = crate::ai_settings::overrides_enabled(&cx)
            .await
            .map_err(|_| Error::Database)?;
        cx.commit().await.map_err(|_| Error::Database)?;

        // Speech has no default to fall back to, so it keeps the pin and refuses.
        let skip_admin_pin = actor_is_admin
            && eff_mode == InvocationMode::Background
            && capability != Capability::Transcription;

        let mut user_override = None;
        let saved_pin = if let Some(mid) = pinned_model {
            match bindings.iter().find(|b| b.id == mid) {
                Some(b) => {
                    let has_http = routes_meta
                        .get(&b.route.id)
                        .is_some_and(|rm| rm.has_http_path);
                    if skip_admin_pin && !has_http {
                        None
                    } else if capability == Capability::Chat || b.capabilities.contains(&capability)
                    {
                        Some(Pin {
                            route: Some(b.route),
                            model: Some(b.model_key()),
                            ..Default::default()
                        })
                    } else if !actor_is_admin || capability == Capability::Transcription {
                        Some(Pin {
                            route: Some(b.route),
                            ..Default::default()
                        })
                    } else {
                        None
                    }
                }
                None => Some(Pin {
                    model: Some(format!("missing:{mid}")),
                    ..Default::default()
                }),
            }
        } else if let Some(pid) = pinned_provider {
            let has_http = routes_meta.get(&pid).is_some_and(|rm| rm.has_http_path);
            if skip_admin_pin && !has_http {
                None
            } else {
                Some(Pin {
                    route: Some(RouteId {
                        source: RouteSource::Provider,
                        id: pid,
                    }),
                    ..Default::default()
                })
            }
        } else {
            None
        };

        if let Some(pin) = saved_pin {
            if !actor_is_admin {
                for p in &mut policies {
                    if !matches!(p.scope, PolicyScope::Instance { .. }) {
                        p.pin = Pin::default();
                    }
                }
                policies.push(RoutingPolicy {
                    scope: PolicyScope::Everywhere { task_type: None },
                    max_privacy: None,
                    min_effort: None,
                    pin,
                });
            } else {
                user_override = Some(pin);
            }
        } else if capability == Capability::Chat {
            if let Some(mid) = selected_model {
                if let Some(b) = bindings.iter().find(|b| b.id == mid) {
                    let route_ok = routes
                        .iter()
                        .find(|r| r.id == b.route)
                        .is_some_and(|r| r.active);
                    let bm = bindings_meta.get(&mid);
                    let rm = routes_meta.get(&b.route.id);
                    let own_route = rm.is_some_and(|m| m.owner_user_id == actor.user_id());
                    let allowed = own_route
                        || (override_enabled && bm.is_some_and(|m| m.allow_user_override));
                    if b.active
                        && route_ok
                        && rm.is_some_and(|m| {
                            m.assistant
                                && (eff_mode != InvocationMode::Background || m.has_http_path)
                        })
                        && b.capabilities.contains(&Capability::Chat)
                        && allowed
                    {
                        user_override = Some(Pin {
                            route: Some(b.route),
                            model: Some(b.model_key()),
                            ..Default::default()
                        });
                    }
                }
            }
        }

        if capability == Capability::Chat && eff_mode == InvocationMode::Background {
            let has_instance_chat_pin = policies.iter().any(|p| {
                matches!(
                    p.scope,
                    PolicyScope::Instance {
                        task_type: None | Some(TaskType::Chat)
                    }
                ) && p.pin.names_target()
            });
            if !has_instance_chat_pin && user_override.is_none() {
                let explicit_default = routes_meta
                    .iter()
                    .find(|(_, m)| m.assistant && m.is_instance_default && m.has_http_path)
                    .map(|(id, _)| *id);
                if let Some(default_id) = explicit_default {
                    policies.push(RoutingPolicy {
                        scope: PolicyScope::Instance {
                            task_type: Some(TaskType::Chat),
                        },
                        max_privacy: None,
                        min_effort: None,
                        pin: Pin {
                            route: Some(RouteId {
                                source: RouteSource::Provider,
                                id: default_id,
                            }),
                            ..Default::default()
                        },
                    });
                }
            }
        }

        Ok(LoadedCatalog {
            catalog: RoutingCatalog {
                models: logical_models,
                routes,
                bindings,
                policies,
            },
            user_override,
            routes_meta,
            bindings_meta,
        })
    }
}

#[cfg(test)]
mod privacy_class_tests {
    use super::*;

    #[test]
    fn a_vendor_connected_agent_is_cloud_whatever_its_label_says() {
        for (auth, agent) in [
            ("cli", None),
            ("api_key", Some("claude-acp")),
            ("api_key", Some("codex-acp")),
        ] {
            assert_eq!(
                parse_route_privacy_class("local_only", auth, agent, None),
                PrivacyClass::Cloud,
                "{auth} {agent:?}"
            );
        }
        assert_eq!(
            parse_route_privacy_class("local_only", "api_key", None, None),
            PrivacyClass::LocalOnly
        );
    }
}
