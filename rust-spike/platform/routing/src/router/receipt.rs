//! The record of one decision and where it is kept. It holds ids, enums and counts only.

use async_trait::async_trait;
use moss_platform_contracts::{Actor, Error};
use serde::Serialize;
use uuid::Uuid;

use super::availability::{Availability, UsageSummary};
use super::resolve::{resolve_shadow, resolve_v2, Rejected, RoutingError};
use super::types::*;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub route: RouteId,
    pub binding_id: Uuid,
    pub logical_model_id: Option<String>,
    pub model_key: String,
    pub provider_model_id: String,
    pub effort: Option<EffortLevel>,
    pub availability: Availability,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AbArm {
    A,
    B,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Experiment {
    pub id: Uuid,
    pub arm: AbArm,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionReceipt {
    pub decision_id: Uuid,
    pub parent_decision_id: Option<Uuid>,
    pub retry_reason: Option<RetryReason>,
    pub space_id: Option<String>,
    pub task_type: TaskType,
    pub invocation_mode: InvocationMode,
    pub policy_version: u32,
    pub effective_privacy: PrivacyClass,
    pub chosen: Choice,
    pub effort_clamped: bool,
    pub diversity_skipped: bool,
    pub usage: Vec<(RouteId, UsageSummary)>,
    pub candidates: Vec<Choice>,
    pub rejected: Rejected,
    pub shadow_choice: Option<Choice>,
    pub experiment: Option<Experiment>,
    pub created_at: UnixSecs,
}

/// Join point: implementations read and write inside the actor's data context.
#[async_trait]
pub trait RoutingTelemetryStore: Send + Sync {
    async fn snapshot(&self, actor: Actor) -> Result<TelemetrySnapshot, Error>;
    async fn record_receipt(&self, actor: Actor, receipt: &DecisionReceipt) -> Result<(), Error>;
}

#[derive(Debug)]
pub enum DecideError {
    Store(Error),
    Routing(RoutingError),
}

/// Resolves against stored telemetry and keeps the receipt, except for a preview.
pub async fn decide<S: RoutingTelemetryStore + ?Sized>(
    store: &S,
    actor: Actor,
    request: &RoutingRequest,
    catalog: &RoutingCatalog,
    now: UnixSecs,
) -> Result<DecisionReceipt, DecideError> {
    let telemetry = store.snapshot(actor).await.map_err(DecideError::Store)?;
    let receipt = resolve_v2(request, catalog, &telemetry, now).map_err(DecideError::Routing)?;
    if request.mode != InvocationMode::PreviewNoLog {
        store
            .record_receipt(actor, &receipt)
            .await
            .map_err(DecideError::Store)?;
    }
    Ok(receipt)
}

/// Like `decide`, enforcing hard filters live while executing the incumbent selector among
/// eligible routes and persisting the v2 ranker's pick as `shadow_choice`.
pub async fn decide_shadow<S, F>(
    store: &S,
    actor: Actor,
    request: &RoutingRequest,
    catalog: &RoutingCatalog,
    now: UnixSecs,
    incumbent: F,
) -> Result<DecisionReceipt, DecideError>
where
    S: RoutingTelemetryStore + ?Sized,
    F: Fn(&Choice, &Choice) -> std::cmp::Ordering,
{
    let telemetry = store.snapshot(actor).await.map_err(DecideError::Store)?;
    let receipt = resolve_shadow(request, catalog, &telemetry, now, incumbent)
        .map_err(DecideError::Routing)?;
    if request.mode != InvocationMode::PreviewNoLog {
        store
            .record_receipt(actor, &receipt)
            .await
            .map_err(DecideError::Store)?;
    }
    Ok(receipt)
}
