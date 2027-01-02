//! Model routing for agent tasks, and the outcomes that routing learns from.
//!
//! An agent signs in to its provider itself, so it is always a cloud route. A rule that asks for
//! more privacy than that, or a pin the backend cannot follow, refuses the launch.

use super::{
    catalog::LoadedCatalog, chat_incumbent_cmp, telemetry::unix_now, AiStore, POLICY_VERSION,
};
use moss_agent_backend::SpawnRoutingPlan;
use moss_platform_contracts::{Actor, Error};
use moss_platform_routing::{
    router::{
        decide_shadow, policy_limits, DecideError, DecisionReceipt, EffortLevel, InvocationMode,
        PriorAttempt, PrivacyClass, RetryContext, RetryReason, RouteId, RouteSource,
        RoutingRequest, TaskType,
    },
    Capability, Tier,
};
use safety_core::{access::AccessContext, db::Database};
use serde_json::{json, Value};
use std::collections::HashMap;
use tokio_postgres::Client;
use uuid::Uuid;

/// Why no agent may start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpawnBlock {
    PrivateOnly,
    Pinned,
    NoFit,
    NoEarlierPick,
    Unavailable,
}

impl SpawnBlock {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::PrivateOnly => {
                "This space only allows private AI. Agents use online services, so nothing was started."
            }
            Self::Pinned => {
                "This space only allows one AI provider or model. Herdr can't follow that yet, so nothing was started."
            }
            Self::NoFit => "No AI that fits this space's rules is available, so nothing was started.",
            Self::NoEarlierPick => {
                "Moss didn't choose the model for that earlier task, so it can't retry with another one."
            }
            Self::Unavailable => "Moss couldn't check this space's AI rules, so nothing was started.",
        }
    }
}

/// An earlier task that is being tried again.
#[derive(Clone, Debug)]
pub(crate) struct Retry {
    pub task_ref: String,
    pub reason: RetryReason,
}

/// How a person settled a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Accepted,
    Abandoned,
}

/// The rules alone decide whether an agent may start. Moss cannot confine an agent, so anything
/// short of cloud refuses, and a pin holds only when the backend takes the pick.
pub(crate) fn gate(bound: PrivacyClass, pinned: bool, applies: bool) -> Result<(), SpawnBlock> {
    if bound < PrivacyClass::Cloud {
        Err(SpawnBlock::PrivateOnly)
    } else if pinned && !applies {
        Err(SpawnBlock::Pinned)
    } else {
        Ok(())
    }
}

fn request(space_id: &str, task_type: TaskType) -> RoutingRequest {
    RoutingRequest {
        decision_id: Uuid::new_v4(),
        capability: Capability::Chat,
        task_type,
        tier: Tier::Interactive,
        mode: InvocationMode::AgentSpawn,
        preview_of: None,
        space_id: Some(space_id.to_owned()),
        task_key: None,
        max_privacy: None,
        min_effort: None,
        effort: None,
        // The chat model picker is about chat, so it never restricts an agent.
        user_override: None,
        exclude_family: None,
        best: false,
        retry: None,
        policy_version: POLICY_VERSION,
    }
}

struct Session {
    store: AiStore,
    actor: Actor,
    access: AccessContext,
    catalog: LoadedCatalog,
}

impl Session {
    async fn open(db: &Database, access: &AccessContext) -> Result<Self, Error> {
        let store = AiStore::new(db.clone(), None);
        let actor = Actor::from_authenticated_session(access.actor_user_id(), Uuid::new_v4());
        let catalog = store
            .load_catalog(
                actor,
                None,
                InvocationMode::AgentSpawn,
                None,
                Capability::Chat,
                false,
            )
            .await?;
        Ok(Self {
            store,
            actor,
            access: access.clone(),
            catalog,
        })
    }

    fn gate(&self, space_id: &str, task_type: TaskType, applies: bool) -> Result<(), SpawnBlock> {
        let (bound, pinned) = policy_limits(&request(space_id, task_type), &self.catalog.catalog);
        gate(bound, pinned, applies)
    }

    /// Leaves only the routes an agent can sign in to by itself.
    fn keep_agent_routes(&mut self) {
        let meta = &self.catalog.routes_meta;
        self.catalog.catalog.routes.retain(|r| {
            r.self_connecting && meta.get(&r.id.id).is_some_and(|m| m.chat_agent.is_some())
        });
    }

    async fn decide(&self, request: &RoutingRequest) -> Result<DecisionReceipt, DecideError> {
        decide_shadow(
            &self.store,
            self.actor,
            request,
            &self.catalog.catalog,
            unix_now(),
            |a, b| {
                chat_incumbent_cmp(
                    a,
                    b,
                    self.access.actor_user_id(),
                    &self.catalog.routes_meta,
                    &self.catalog.bindings_meta,
                )
            },
        )
        .await
    }

    fn plan(&self, receipt: &DecisionReceipt) -> Option<SpawnRoutingPlan> {
        let meta = self.catalog.routes_meta.get(&receipt.chosen.route.id)?;
        let (_, program_name) = meta.chat_agent?;
        Some(SpawnRoutingPlan {
            agent_kind: program_name.to_owned(),
            route_id: receipt.chosen.route.id,
            provider_model_id: receipt.chosen.provider_model_id.clone(),
            effort: receipt.chosen.effort.map(effort_word),
            privacy_class: privacy_word(receipt.effective_privacy).to_owned(),
            receipt_id: receipt.decision_id,
            reviewer: None,
        })
    }

    /// The model family a review should avoid.
    fn family(&self, receipt: &DecisionReceipt) -> Option<String> {
        let catalog = &self.catalog.catalog;
        receipt
            .chosen
            .logical_model_id
            .as_ref()
            .and_then(|id| catalog.models.iter().find(|m| m.id == *id))
            .map(|m| m.family.clone())
            .or_else(|| {
                catalog
                    .routes
                    .iter()
                    .find(|r| r.id == receipt.chosen.route)
                    .map(|r| r.provider.clone())
            })
    }
}

fn effort_word(effort: EffortLevel) -> String {
    serde_json::to_value(effort)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn privacy_word(class: PrivacyClass) -> &'static str {
    match class {
        PrivacyClass::LocalOnly => "local_only",
        PrivacyClass::Enclave => "enclave",
        PrivacyClass::Cloud => "cloud",
    }
}

/// Refuses work that would start an agent without a model pick, such as resume and autopilot.
pub(crate) async fn check_space(
    db: &Database,
    access: &AccessContext,
    space_id: &str,
) -> Result<(), SpawnBlock> {
    let session = Session::open(db, access)
        .await
        .map_err(|_| SpawnBlock::Unavailable)?;
    session.gate(space_id, TaskType::Build, false)
}

/// Picks the model for a new task, and for its review. `None` means the task starts on the
/// backend's own default.
pub(crate) async fn plan_task(
    db: &Database,
    access: &AccessContext,
    space_id: &str,
    applies: bool,
    retry: Option<&Retry>,
) -> Result<Option<SpawnRoutingPlan>, SpawnBlock> {
    let mut session = Session::open(db, access)
        .await
        .map_err(|_| SpawnBlock::Unavailable)?;
    session.gate(space_id, TaskType::Build, applies)?;
    if !applies {
        return Ok(None);
    }
    session.keep_agent_routes();
    // With no route an agent can use, the backend's default is all there is. A pin never
    // falls back to it.
    if session.catalog.catalog.routes.is_empty() && retry.is_none() {
        let (_, pinned) = policy_limits(
            &request(space_id, TaskType::Build),
            &session.catalog.catalog,
        );
        return if pinned {
            Err(SpawnBlock::NoFit)
        } else {
            Ok(None)
        };
    }

    let mut build = request(space_id, TaskType::Build);
    if let Some(retry) = retry {
        build.retry = Some(
            retry_context(db, access, retry)
                .await
                .map_err(|_| SpawnBlock::Unavailable)?
                .ok_or(SpawnBlock::NoEarlierPick)?,
        );
    }
    let receipt = match session.decide(&build).await {
        Ok(receipt) => receipt,
        Err(DecideError::Store(_)) => return Err(SpawnBlock::Unavailable),
        // Routes exist and the rules let none through.
        Err(DecideError::Routing(_)) => return Err(SpawnBlock::NoFit),
    };
    let Some(mut plan) = session.plan(&receipt) else {
        return Err(SpawnBlock::Unavailable);
    };
    // A review prefers another model family. A space pin still wins.
    let mut review = request(space_id, TaskType::Review);
    review.exclude_family = session.family(&receipt);
    session.gate(space_id, TaskType::Review, applies)?;
    match session.decide(&review).await {
        Ok(receipt) => plan.reviewer = session.plan(&receipt).map(Box::new),
        Err(DecideError::Store(_)) => return Err(SpawnBlock::Unavailable),
        Err(DecideError::Routing(_)) => return Err(SpawnBlock::NoFit),
    }
    Ok(Some(plan))
}

/// Remembers which decisions a task was started with.
pub(crate) async fn link_task(
    db: &Database,
    access: &AccessContext,
    space_id: &str,
    task_ref: &str,
    plan: &SpawnRoutingPlan,
    retry: Option<&Retry>,
) -> Result<(), Error> {
    let store = AiStore::new(db.clone(), None);
    let actor = Actor::from_authenticated_session(access.actor_user_id(), Uuid::new_v4());
    let cx = store.open(actor).await?;
    let reviewer = plan.reviewer.as_ref().map(|r| r.receipt_id);
    cx.db()
        .execute(
            "INSERT INTO app.ai_task_routes \
               (owner_user_id, task_ref, space_id, decision_id, reviewer_decision_id) \
             VALUES (app.current_actor_user_id(), $1, $2, $3, $4) \
             ON CONFLICT (owner_user_id, task_ref) DO UPDATE SET \
               space_id = EXCLUDED.space_id, decision_id = EXCLUDED.decision_id, \
               reviewer_decision_id = EXCLUDED.reviewer_decision_id, send_backs = 0, \
               created_at = now()",
            &[&task_ref, &space_id, &plan.receipt_id, &reviewer],
        )
        .await
        .map_err(|_| Error::Database)?;
    cx.commit().await.map_err(|_| Error::Database)?;
    // A model that failed on the earlier attempt is marked down.
    if let Some(retry) = retry.filter(|r| r.reason == RetryReason::ModelFailed) {
        if let Some(earlier) = linked(db, access, &retry.task_ref).await? {
            record_verdict(db, access, earlier.decision_id, "escalated", None).await?;
        }
    }
    Ok(())
}

struct Linked {
    decision_id: Uuid,
    send_backs: i32,
}

async fn linked(
    db: &Database,
    access: &AccessContext,
    task_ref: &str,
) -> Result<Option<Linked>, Error> {
    let store = AiStore::new(db.clone(), None);
    let actor = Actor::from_authenticated_session(access.actor_user_id(), Uuid::new_v4());
    let cx = store.open(actor).await?;
    let row = cx
        .db()
        .query_opt(
            "SELECT decision_id, send_backs FROM app.ai_task_routes \
             WHERE owner_user_id = app.current_actor_user_id() AND task_ref = $1",
            &[&task_ref],
        )
        .await
        .map_err(|_| Error::Database)?;
    cx.commit().await.map_err(|_| Error::Database)?;
    Ok(row.map(|r| Linked {
        decision_id: r.get(0),
        send_backs: r.get(1),
    }))
}

/// The earlier attempts behind a task, oldest first. A receipt's retry reason says why its
/// parent failed, so the newest attempt takes the reason given now.
async fn retry_context(
    db: &Database,
    access: &AccessContext,
    retry: &Retry,
) -> Result<Option<RetryContext>, Error> {
    let Some(link) = linked(db, access, &retry.task_ref).await? else {
        return Ok(None);
    };
    let store = AiStore::new(db.clone(), None);
    let actor = Actor::from_authenticated_session(access.actor_user_id(), Uuid::new_v4());
    let cx = store.open(actor).await?;
    let mut prior = Vec::new();
    let mut next = Some(link.decision_id);
    let mut reason = Some(retry.reason);
    // The bound stops a broken chain from looping.
    while let (Some(id), Some(why), true) = (next, reason, prior.len() < 16) {
        let Some(row) = cx
            .db()
            .query_opt(
                "SELECT parent_decision_id, retry_reason, chosen_route_source, chosen_route_id, \
                        chosen_logical_model_id, chosen_provider_model_id, chosen_effort \
                 FROM app.ai_decision_receipts WHERE decision_id = $1",
                &[&id],
            )
            .await
            .map_err(|_| Error::Database)?
        else {
            break;
        };
        let route_id: Uuid = row.get(3);
        let source = if row.get::<_, String>(2) == "agent_user" {
            RouteSource::AgentUser
        } else {
            RouteSource::Provider
        };
        let model_key = row
            .get::<_, Option<String>>(4)
            .unwrap_or_else(|| format!("{route_id}:{}", row.get::<_, String>(5)));
        prior.push(PriorAttempt {
            task_key: None,
            route: RouteId {
                source,
                id: route_id,
            },
            model_key,
            effort: row
                .get::<_, Option<String>>(6)
                .and_then(|e| serde_json::from_value(e.into()).ok()),
            reason: why,
        });
        next = row.get(0);
        reason = row
            .get::<_, Option<String>>(1)
            .and_then(|r| serde_json::from_value(r.into()).ok());
    }
    cx.commit().await.map_err(|_| Error::Database)?;
    prior.reverse();
    Ok((!prior.is_empty()).then_some(RetryContext {
        parent_decision_id: link.decision_id,
        prior,
    }))
}

/// Writes the one verdict a decision gets. Token and time figures stay unknown.
async fn record_verdict(
    db: &Database,
    access: &AccessContext,
    decision_id: Uuid,
    outcome: &str,
    send_backs: Option<i32>,
) -> Result<(), Error> {
    let store = AiStore::new(db.clone(), None);
    let actor = Actor::from_authenticated_session(access.actor_user_id(), Uuid::new_v4());
    let cx = store.open(actor).await?;
    cx.db()
        .execute(
            "INSERT INTO app.ai_task_outcomes \
               (owner_user_id, decision_id, logical_model_id, route_source, route_id, task_type, \
                effort, outcome, review_rounds) \
             SELECT owner_user_id, decision_id, chosen_logical_model_id, chosen_route_source, \
                    chosen_route_id, task_type, chosen_effort, \
                    CASE WHEN $2 = 'accepted' AND parent_decision_id IS NOT NULL \
                         THEN 'accepted_with_fixes' ELSE $2 END, \
                    $3 \
             FROM app.ai_decision_receipts \
             WHERE decision_id = $1 AND owner_user_id = app.current_actor_user_id() \
             ON CONFLICT (owner_user_id, decision_id) WHERE outcome IN \
               ('accepted', 'accepted_with_fixes', 'escalated', 'failed', 'abandoned') \
             DO NOTHING",
            &[&decision_id, &outcome, &send_backs],
        )
        .await
        .map_err(|_| Error::Database)?;
    cx.commit().await.map_err(|_| Error::Database)
}

pub(crate) async fn settle_task(
    db: &Database,
    access: &AccessContext,
    task_ref: &str,
    verdict: Verdict,
) -> Result<(), Error> {
    let Some(link) = linked(db, access, task_ref).await? else {
        return Ok(());
    };
    let outcome = match verdict {
        Verdict::Accepted if link.send_backs > 0 => "accepted_with_fixes",
        Verdict::Accepted => "accepted",
        Verdict::Abandoned => "abandoned",
    };
    record_verdict(db, access, link.decision_id, outcome, Some(link.send_backs)).await
}

pub(crate) async fn count_send_back(
    db: &Database,
    access: &AccessContext,
    task_ref: &str,
) -> Result<(), Error> {
    let store = AiStore::new(db.clone(), None);
    let actor = Actor::from_authenticated_session(access.actor_user_id(), Uuid::new_v4());
    let cx = store.open(actor).await?;
    cx.db()
        .execute(
            "UPDATE app.ai_task_routes SET send_backs = send_backs + 1 \
             WHERE owner_user_id = app.current_actor_user_id() AND task_ref = $1",
            &[&task_ref],
        )
        .await
        .map_err(|_| Error::Database)?;
    cx.commit().await.map_err(|_| Error::Database)
}

/// Changes to one space's rules. An absent field stays as it is and `null` clears it.
#[derive(Default, serde::Deserialize)]
pub(crate) struct RoutingPatch {
    #[serde(default, deserialize_with = "given")]
    pub max_privacy: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    pub min_effort: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    pub pin_provider: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    pub pin_model: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    pub pin_effort: Option<Option<String>>,
}

fn given<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    <Option<String> as serde::Deserialize>::deserialize(d).map(Some)
}

impl RoutingPatch {
    pub(crate) fn is_empty(&self) -> bool {
        [
            &self.max_privacy,
            &self.min_effort,
            &self.pin_provider,
            &self.pin_model,
            &self.pin_effort,
        ]
        .iter()
        .all(|field| field.is_none())
    }

    pub(crate) fn is_valid(&self) -> bool {
        let among = |field: &Option<Option<String>>, words: &[&str]| {
            field.iter().flatten().all(|v| words.contains(&v.as_str()))
        };
        let named = |field: &Option<Option<String>>| {
            field
                .iter()
                .flatten()
                .all(|v| !v.trim().is_empty() && v.len() <= 128)
        };
        const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
        among(&self.max_privacy, &["local_only", "enclave", "cloud"])
            && among(&self.min_effort, &EFFORTS)
            && among(&self.pin_effort, &EFFORTS)
            && named(&self.pin_provider)
            && named(&self.pin_model)
    }
}

pub(crate) async fn save_space_routing(
    db: &Client,
    space_id: &str,
    patch: &RoutingPatch,
) -> Result<(), Error> {
    fn value(field: &Option<Option<String>>) -> Option<&str> {
        field.as_ref().and_then(|v| v.as_deref())
    }
    db.execute(
        "INSERT INTO app.ai_routing_policies AS p \
           (owner_user_id, space_id, max_privacy, min_effort, pin_provider, \
            pin_logical_model_id, pin_effort) \
         VALUES (app.current_actor_user_id(), $1, $2, $3, $4, $5, $6) \
         ON CONFLICT (owner_user_id, space_id, task_type) DO UPDATE SET \
           max_privacy = CASE WHEN $7 THEN EXCLUDED.max_privacy ELSE p.max_privacy END, \
           min_effort = CASE WHEN $8 THEN EXCLUDED.min_effort ELSE p.min_effort END, \
           pin_provider = CASE WHEN $9 THEN EXCLUDED.pin_provider ELSE p.pin_provider END, \
           pin_logical_model_id = CASE WHEN $10 THEN EXCLUDED.pin_logical_model_id \
             ELSE p.pin_logical_model_id END, \
           pin_effort = CASE WHEN $11 THEN EXCLUDED.pin_effort ELSE p.pin_effort END, \
           updated_at = now()",
        &[
            &space_id,
            &value(&patch.max_privacy),
            &value(&patch.min_effort),
            &value(&patch.pin_provider),
            &value(&patch.pin_model),
            &value(&patch.pin_effort),
            &patch.max_privacy.is_some(),
            &patch.min_effort.is_some(),
            &patch.pin_provider.is_some(),
            &patch.pin_model.is_some(),
            &patch.pin_effort.is_some(),
        ],
    )
    .await
    .map_err(|_| Error::Database)?;
    Ok(())
}

/// The actor's rules for each space that has any.
pub(crate) async fn space_routing(db: &Client) -> Result<HashMap<String, Value>, Error> {
    let rows = db
        .query(
            "SELECT space_id, max_privacy, min_effort, pin_provider, pin_logical_model_id, \
                    pin_effort \
             FROM app.ai_routing_policies \
             WHERE owner_user_id = app.current_actor_user_id() \
               AND space_id IS NOT NULL AND task_type IS NULL",
            &[],
        )
        .await
        .map_err(|_| Error::Database)?;
    Ok(rows
        .iter()
        .map(|r| {
            let field = |i: usize| r.get::<_, Option<String>>(i);
            (
                r.get(0),
                json!({
                    "max_privacy": field(1),
                    "min_effort": field(2),
                    "pin_provider": field(3),
                    "pin_model": field(4),
                    "pin_effort": field(5),
                }),
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anything_short_of_cloud_refuses_and_a_pin_needs_a_backend_that_takes_it() {
        use PrivacyClass::{Cloud, Enclave, LocalOnly};
        for applies in [false, true] {
            assert_eq!(
                gate(LocalOnly, false, applies),
                Err(SpawnBlock::PrivateOnly)
            );
            assert_eq!(gate(Enclave, false, applies), Err(SpawnBlock::PrivateOnly));
            assert_eq!(gate(Cloud, false, applies), Ok(()));
        }
        assert_eq!(gate(Cloud, true, false), Err(SpawnBlock::Pinned));
        assert_eq!(gate(Cloud, true, true), Ok(()));
    }
}
