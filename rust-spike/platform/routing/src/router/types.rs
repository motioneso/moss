//! Catalog, request and telemetry types for the model router.
//!
//! Nothing here names a provider, model or agent. Those arrive as opaque ids and data.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Capability, Tier};

/// Seconds since the Unix epoch. A plain number keeps this crate free of a date library.
pub type UnixSecs = i64;

/// Ordered strictest first, so `min` of several bounds is the effective bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyClass {
    LocalOnly,
    Enclave,
    Cloud,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EffortLevel {
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskType {
    Chat,
    Summarization,
    Json,
    Vision,
    Transcription,
    WebSearch,
    ToolUse,
    Plan,
    BuildQuick,
    Build,
    BuildHard,
    Debug,
    Review,
    ReviewFinal,
    Bulk,
}
impl TaskType {
    /// Coding tasks are ranked on the coding benchmark, the rest on the general one.
    pub fn is_coding(self) -> bool {
        matches!(
            self,
            Self::Plan
                | Self::BuildQuick
                | Self::Build
                | Self::BuildHard
                | Self::Debug
                | Self::Review
                | Self::ReviewFinal
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvocationMode {
    Interactive,
    Background,
    AgentSpawn,
    PreviewNoLog,
}

/// The kinds of call a route may serve.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallClass {
    InteractiveChat,
    BackgroundModule,
    AgentSpawn,
    Transcription,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteKind {
    Subscription,
    ApiKey,
    Local,
    Enclave,
    FreeDeal,
}

/// Which table a route id belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteSource {
    Provider,
    AgentUser,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteId {
    pub source: RouteSource,
    pub id: Uuid,
}

/// USD per million tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pricing {
    pub fresh_in_usd: f64,
    pub cached_in_usd: f64,
    pub out_usd: f64,
    pub reasoning_usd: f64,
    pub price_locked: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentRoute {
    pub id: RouteId,
    /// Opaque key that provider pins compare.
    pub provider: String,
    pub kind: RouteKind,
    pub privacy_class: PrivacyClass,
    /// The route's client reaches its vendor on its own, so Moss cannot confine it.
    pub self_connecting: bool,
    pub active: bool,
    pub eligibility: Vec<CallClass>,
    pub has_background_path: bool,
    /// Usage comes from allowance readings. A metered route with none reads as no data.
    pub metered: bool,
    pub pricing: Option<Pricing>,
    /// Automatic ranking includes this route without a trial budget.
    pub automatic: bool,
    pub trial_cap_usd: Option<f64>,
    pub safety_cap_usd: Option<f64>,
    #[serde(default)]
    pub priority: i32,
    pub backs_up: Option<RouteId>,
    pub expires_at: Option<UnixSecs>,
    /// Percent of each window kept back from the router.
    pub hold_back_pct: Option<f64>,
}
impl PaymentRoute {
    /// The class the privacy filter reads. Unconfinable routes are always cloud.
    pub fn effective_privacy(&self) -> PrivacyClass {
        if self.self_connecting || self.id.source == RouteSource::AgentUser {
            PrivacyClass::Cloud
        } else {
            self.privacy_class
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Benchmarks {
    pub coding: Option<f64>,
    pub intelligence: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogicalModel {
    pub id: String,
    pub family: String,
    /// Empty means the model has no effort control.
    pub supported_efforts: Vec<EffortLevel>,
    /// The effort the benchmarks were measured at.
    pub score_anchor_effort: EffortLevel,
    #[serde(default)]
    pub effort_score_delta: BTreeMap<EffortLevel, f64>,
    #[serde(default)]
    pub benchmarks: Benchmarks,
}

/// One model reachable over one route.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteModelBinding {
    pub id: Uuid,
    pub route: RouteId,
    pub provider_model_id: String,
    pub logical_model_id: Option<String>,
    pub capabilities: Vec<Capability>,
    pub tier: Tier,
    pub active: bool,
    pub min_effort: Option<EffortLevel>,
    /// Failed attempts needed before an escalation model is offered.
    #[serde(default)]
    pub min_failed: u32,
    pub price_override: Option<Pricing>,
}
impl RouteModelBinding {
    /// Identity used for retry exclusion and report cards.
    pub fn model_key(&self) -> String {
        match &self.logical_model_id {
            Some(id) => id.clone(),
            None => format!("{}:{}", self.route.id, self.provider_model_id),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RoutingCatalog {
    pub models: Vec<LogicalModel>,
    pub routes: Vec<PaymentRoute>,
    pub bindings: Vec<RouteModelBinding>,
    #[serde(default)]
    pub policies: Vec<RoutingPolicy>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pin {
    pub provider: Option<String>,
    pub route: Option<RouteId>,
    pub model: Option<String>,
    pub effort: Option<EffortLevel>,
}
impl Pin {
    pub fn names_target(&self) -> bool {
        self.provider.is_some() || self.route.is_some() || self.model.is_some()
    }
}

/// Where a policy applies. `Instance` is the administrator's row, the rest are the person's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PolicyScope {
    Instance {
        task_type: Option<TaskType>,
    },
    Everywhere {
        task_type: Option<TaskType>,
    },
    Space {
        space_id: String,
        task_type: Option<TaskType>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingPolicy {
    pub scope: PolicyScope,
    pub max_privacy: Option<PrivacyClass>,
    pub min_effort: Option<EffortLevel>,
    #[serde(default)]
    pub pin: Pin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetryReason {
    ModelFailed,
    ProviderError,
    RateLimited,
    Timeout,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriorAttempt {
    /// Attempts on another task do not count.
    pub task_key: Option<Uuid>,
    pub route: RouteId,
    pub model_key: String,
    pub effort: Option<EffortLevel>,
    pub reason: RetryReason,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryContext {
    pub parent_decision_id: Uuid,
    pub prior: Vec<PriorAttempt>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingRequest {
    pub decision_id: Uuid,
    pub capability: Capability,
    pub task_type: TaskType,
    pub tier: Tier,
    pub mode: InvocationMode,
    /// The kind of call a preview stands in for.
    pub preview_of: Option<InvocationMode>,
    pub space_id: Option<String>,
    pub task_key: Option<Uuid>,
    pub max_privacy: Option<PrivacyClass>,
    pub min_effort: Option<EffortLevel>,
    pub effort: Option<EffortLevel>,
    /// The person's own model choice. Pass it only when the server allows personal choice.
    pub user_override: Option<Pin>,
    pub exclude_family: Option<String>,
    /// Accept only measured scores on a final review.
    #[serde(default)]
    pub best: bool,
    pub retry: Option<RetryContext>,
    pub policy_version: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowKind {
    FiveHour,
    Daily,
    Weekly,
    Monthly,
    Credits,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub kind: WindowKind,
    pub used_pct: Option<f64>,
    pub elapsed_pct: Option<f64>,
    pub reset_at: Option<UnixSecs>,
    pub observed_at: UnixSecs,
    pub stale_after_secs: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RouteReading {
    pub windows: Vec<Window>,
    pub errored: bool,
    /// A pace-based plan that has not been touched this period.
    pub unused_quota: bool,
}

/// Spend on a route across everyone who uses it.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Spend {
    pub total_usd: f64,
    pub month_usd: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportCard {
    pub model_key: String,
    pub task_type: TaskType,
    pub effort: Option<EffortLevel>,
    /// 0 to 100, on the same scale as the benchmarks.
    pub score: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub readings: Vec<(RouteId, RouteReading)>,
    pub spend: Vec<(RouteId, Spend)>,
    pub report_cards: Vec<ReportCard>,
}
impl TelemetrySnapshot {
    pub fn reading(&self, route: RouteId) -> Option<&RouteReading> {
        self.readings.iter().find(|r| r.0 == route).map(|r| &r.1)
    }
    pub fn spend_on(&self, route: RouteId) -> Spend {
        self.spend
            .iter()
            .find(|s| s.0 == route)
            .map(|s| s.1)
            .unwrap_or_default()
    }
}
