//! Pure route selection. Hard filters run first, pins never fall through, then ranking.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::Serialize;

use super::availability::{availability, summarize, Availability};
use super::receipt::{Choice, DecisionReceipt};
use super::types::*;
use crate::{Capability, Tier};

const CANDIDATES_KEPT: usize = 5;

/// Why a binding was left out. The first failing check is the one recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    Inactive,
    Capability,
    NoBackgroundPath,
    Eligibility,
    PrivacyBound,
    OutsidePin,
    EffortUnsupported,
    EscalationLocked,
    ModelFailed,
    RouteFailed,
    Exhausted,
    Expired,
    HeldBack,
    SafetyCapReached,
    TrialBudgetExhausted,
    OptInOnly,
    Unmeasured,
    BackupNotNeeded,
    /// Nothing configured matches the pin.
    NotConfigured,
}

pub type Rejected = BTreeMap<Rejection, u32>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "code")]
pub enum RoutingError {
    PrivacyBoundUnsatisfied {
        bound: PrivacyClass,
        rejected: Rejected,
    },
    PinnedProviderUnavailable {
        reason: Rejection,
        rejected: Rejected,
    },
    NoEligibleRoute {
        rejected: Rejected,
    },
}
impl std::fmt::Display for RoutingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::PrivacyBoundUnsatisfied { .. } => "privacy_bound_unsatisfied",
            Self::PinnedProviderUnavailable { .. } => "pinned_provider_unavailable",
            Self::NoEligibleRoute { .. } => "no_eligible_route",
        })
    }
}
impl std::error::Error for RoutingError {}

/// The privacy filter. Removing it must turn the privacy tests red.
pub fn within_privacy_bound(route: &PaymentRoute, bound: PrivacyClass) -> bool {
    route.effective_privacy() <= bound
}

/// The pin filter. Removing it must turn the strict pin tests red.
pub fn within_pin(pins: &[Pin], route: &PaymentRoute, binding: &RouteModelBinding) -> bool {
    pins.iter().all(|pin| {
        pin.provider.as_ref().is_none_or(|p| *p == route.provider)
            && pin.route.is_none_or(|r| r == route.id)
            && pin.model.as_ref().is_none_or(|m| *m == binding.model_key())
    })
}

struct Constraints {
    bound: PrivacyClass,
    min_effort: Option<EffortLevel>,
    pins: Vec<Pin>,
    pin_effort: Option<EffortLevel>,
}
impl Constraints {
    /// A pin that names a provider or route is the person's consent to spend on it.
    fn explicit_route(&self) -> bool {
        self.pins
            .iter()
            .any(|p| p.provider.is_some() || p.route.is_some())
    }
}

/// Precedence of a policy's pin, lowest number first. `None` when the policy does not apply.
fn precedence(scope: &PolicyScope, request: &RoutingRequest) -> Option<u8> {
    let (task, specific, general) = match scope {
        PolicyScope::Space {
            space_id,
            task_type,
        } => {
            if request.space_id.as_ref() != Some(space_id) {
                return None;
            }
            (task_type, 0, 1)
        }
        PolicyScope::Everywhere { task_type } => (task_type, 2, 3),
        PolicyScope::Instance { task_type } => (task_type, 4, 5),
    };
    match task {
        Some(t) if *t == request.task_type => Some(specific),
        Some(_) => None,
        None => Some(general),
    }
}

fn constraints(request: &RoutingRequest, catalog: &RoutingCatalog) -> Constraints {
    let mut applicable: Vec<(u8, &RoutingPolicy)> = catalog
        .policies
        .iter()
        .filter_map(|p| Some((precedence(&p.scope, request)?, p)))
        .collect();
    applicable.sort_by_key(|p| p.0);

    let bound = applicable
        .iter()
        .filter_map(|p| p.1.max_privacy)
        .chain(request.max_privacy)
        .min()
        .unwrap_or(PrivacyClass::Cloud);
    let min_effort = applicable
        .iter()
        .filter_map(|p| p.1.min_effort)
        .chain(request.min_effort)
        .max();

    let ranked = applicable
        .iter()
        .map(|p| &p.1.pin)
        .chain(request.user_override.as_ref());
    let pin_effort = ranked.clone().find_map(|p| p.effort);

    // The space's provider pin always holds, while a (space + task_type) pin may override
    // the space's default model or route inside that provider.
    let mut pins: Vec<Pin> = Vec::new();
    let has_space_task_pin = applicable
        .iter()
        .any(|p| p.0 == 0 && p.1.pin.names_target());
    if has_space_task_pin {
        for p in applicable.iter().filter(|p| p.0 == 1) {
            if let Some(provider) = &p.1.pin.provider {
                pins.push(Pin {
                    provider: Some(provider.clone()),
                    ..Default::default()
                });
            }
        }
    }
    if let Some(top) = ranked.clone().find(|p| p.names_target()) {
        pins.push(top.clone());
    }
    Constraints {
        bound,
        min_effort,
        pins,
        pin_effort,
    }
}

/// The privacy bound in force and whether a saved rule names a provider, route or model.
pub fn policy_limits(request: &RoutingRequest, catalog: &RoutingCatalog) -> (PrivacyClass, bool) {
    let limits = constraints(request, catalog);
    (limits.bound, !limits.pins.is_empty())
}

fn call_class(request: &RoutingRequest) -> CallClass {
    if request.capability == Capability::Transcription {
        return CallClass::Transcription;
    }
    match invocation(request) {
        InvocationMode::Background => CallClass::BackgroundModule,
        InvocationMode::AgentSpawn => CallClass::AgentSpawn,
        InvocationMode::Interactive | InvocationMode::PreviewNoLog => CallClass::InteractiveChat,
    }
}

fn invocation(request: &RoutingRequest) -> InvocationMode {
    match request.mode {
        InvocationMode::PreviewNoLog => request.preview_of.unwrap_or(InvocationMode::Interactive),
        mode => mode,
    }
}

/// The effort to use and whether it differs from what was asked. `Err` when none is high enough.
fn pick_effort(
    model: Option<&LogicalModel>,
    asked: Option<EffortLevel>,
    floor: Option<EffortLevel>,
) -> Result<(Option<EffortLevel>, bool), Rejection> {
    let Some(model) = model.filter(|m| !m.supported_efforts.is_empty()) else {
        return Ok((None, false));
    };
    let wanted = asked.unwrap_or(model.score_anchor_effort);
    let target = floor.map_or(wanted, |f| wanted.max(f));
    let allowed = |e: &&EffortLevel| floor.is_none_or(|f| **e >= f);
    let chosen = model
        .supported_efforts
        .iter()
        .filter(allowed)
        .filter(|e| **e >= target)
        .min()
        .or_else(|| model.supported_efforts.iter().filter(allowed).max())
        .copied()
        .ok_or(Rejection::EffortUnsupported)?;
    let clamped = chosen != wanted && (asked.is_some() || floor.is_some_and(|f| f > wanted));
    Ok((Some(chosen), clamped))
}

/// Report card if there is one, else the benchmark moved from its anchor effort to this one.
pub fn quality(
    model: Option<&LogicalModel>,
    model_key: &str,
    task: TaskType,
    effort: Option<EffortLevel>,
    cards: &[ReportCard],
) -> Option<f64> {
    if let Some(card) = cards
        .iter()
        .find(|c| c.model_key == model_key && c.task_type == task && c.effort == effort)
    {
        return Some(card.score).filter(|s| s.is_finite());
    }
    let model = model?;
    let base = if task.is_coding() {
        model.benchmarks.coding
    } else {
        model.benchmarks.intelligence
    }?;
    let delta = |e: EffortLevel| model.effort_score_delta.get(&e).copied().unwrap_or(0.0);
    let shift = effort.map_or(0.0, |e| delta(e) - delta(model.score_anchor_effort));
    Some(base + shift).filter(|s| s.is_finite())
}

fn tier_rank(want: Tier, have: Tier) -> u8 {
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

struct Candidate<'a> {
    route: &'a PaymentRoute,
    binding: &'a RouteModelBinding,
    family: &'a str,
    effort: Option<EffortLevel>,
    clamped: bool,
    availability: Availability,
    tier_rank: u8,
    quality: f64,
    payment_rank: u8,
    reserve: f64,
    cost: f64,
}
impl Candidate<'_> {
    fn choice(&self) -> Choice {
        Choice {
            route: self.route.id,
            binding_id: self.binding.id,
            logical_model_id: self.binding.logical_model_id.clone(),
            model_key: self.binding.model_key(),
            provider_model_id: self.binding.provider_model_id.clone(),
            effort: self.effort,
            availability: self.availability,
        }
    }
    fn compare(&self, other: &Self) -> Ordering {
        let unsure = |c: &Self| c.availability != Availability::Available;
        unsure(self)
            .cmp(&unsure(other))
            .then(self.tier_rank.cmp(&other.tier_rank))
            .then(other.quality.total_cmp(&self.quality))
            .then(self.payment_rank.cmp(&other.payment_rank))
            .then(other.reserve.total_cmp(&self.reserve))
            .then(self.cost.total_cmp(&other.cost))
            .then(other.route.priority.cmp(&self.route.priority))
            .then(self.route.id.cmp(&other.route.id))
            .then(self.binding.id.cmp(&other.binding.id))
    }
}

fn trial_open(route: &PaymentRoute, spend: Spend) -> bool {
    route.trial_cap_usd.is_some_and(|cap| spend.total_usd < cap)
}

fn consider<'a>(
    request: &RoutingRequest,
    limits: &Constraints,
    catalog: &'a RoutingCatalog,
    telemetry: &TelemetrySnapshot,
    now: UnixSecs,
    route: &'a PaymentRoute,
    binding: &'a RouteModelBinding,
) -> Result<Candidate<'a>, Rejection> {
    if !binding.active || !route.active {
        return Err(Rejection::Inactive);
    }
    if !binding.capabilities.contains(&request.capability) {
        return Err(Rejection::Capability);
    }
    if invocation(request) == InvocationMode::Background && !route.has_background_path {
        return Err(Rejection::NoBackgroundPath);
    }
    if !route.eligibility.contains(&call_class(request)) {
        return Err(Rejection::Eligibility);
    }
    if !within_privacy_bound(route, limits.bound) {
        return Err(Rejection::PrivacyBound);
    }
    if !within_pin(&limits.pins, route, binding) {
        return Err(Rejection::OutsidePin);
    }

    let model = binding
        .logical_model_id
        .as_ref()
        .and_then(|id| catalog.models.iter().find(|m| m.id == *id));
    let floor = limits.min_effort.max(binding.min_effort);
    let (effort, clamped) = pick_effort(model, limits.pin_effort.or(request.effort), floor)?;

    let key = binding.model_key();
    let prior = request
        .retry
        .iter()
        .flat_map(|r| &r.prior)
        .filter(|a| a.task_key == request.task_key);
    if (prior.clone().count() as u32) < binding.min_failed && limits.pins.is_empty() {
        return Err(Rejection::EscalationLocked);
    }
    for attempt in prior {
        match attempt.reason {
            RetryReason::ModelFailed => {
                if attempt.model_key == key && attempt.effort == effort {
                    return Err(Rejection::ModelFailed);
                }
            }
            RetryReason::ProviderError | RetryReason::RateLimited | RetryReason::Timeout => {
                if attempt.route == route.id {
                    return Err(Rejection::RouteFailed);
                }
            }
        }
    }

    let reading = telemetry.reading(route.id);
    let status = availability(route, reading, now);
    match status {
        Availability::Exhausted => return Err(Rejection::Exhausted),
        Availability::Expired => return Err(Rejection::Expired),
        Availability::HeldBack => return Err(Rejection::HeldBack),
        Availability::Available | Availability::NearCap | Availability::NoData => {}
    }
    let spend = telemetry.spend_on(route.id);
    // A spend figure that is not a number counts as over the cap.
    if route
        .safety_cap_usd
        .is_some_and(|cap| spend.month_usd.partial_cmp(&cap) != Some(std::cmp::Ordering::Less))
    {
        return Err(Rejection::SafetyCapReached);
    }
    if !limits.explicit_route() {
        if route.trial_cap_usd.is_some() {
            if !trial_open(route, spend) {
                return Err(Rejection::TrialBudgetExhausted);
            }
        } else if !route.automatic {
            return Err(Rejection::OptInOnly);
        }
    }

    let score = quality(
        model,
        &key,
        request.task_type,
        effort,
        &telemetry.report_cards,
    );
    if score.is_none() && request.best && request.task_type == TaskType::ReviewFinal {
        return Err(Rejection::Unmeasured);
    }

    let reserve = if status == Availability::NoData {
        None
    } else {
        summarize(reading, now).reserve_pct
    };
    let payment_rank = if trial_open(route, spend) {
        0
    } else {
        match route.kind {
            RouteKind::Local | RouteKind::FreeDeal => 1,
            RouteKind::Subscription if reserve.is_none_or(|r| r >= 0.0) => 1,
            RouteKind::Subscription => 2,
            RouteKind::ApiKey | RouteKind::Enclave => 3,
        }
    };
    let cost = match route.kind {
        RouteKind::ApiKey | RouteKind::Enclave => binding
            .price_override
            .or(route.pricing)
            .map_or(f64::INFINITY, |p| p.fresh_in_usd + p.out_usd),
        RouteKind::Local | RouteKind::FreeDeal | RouteKind::Subscription => 0.0,
    };

    Ok(Candidate {
        route,
        binding,
        family: model.map_or(route.provider.as_str(), |m| m.family.as_str()),
        effort,
        clamped,
        availability: status,
        tier_rank: tier_rank(request.tier, binding.tier),
        quality: score.unwrap_or(-1.0),
        payment_rank,
        reserve: reserve.unwrap_or(0.0),
        cost,
    })
}

fn refusal(
    limits: &Constraints,
    catalog: &RoutingCatalog,
    outcomes: &[(&PaymentRoute, &RouteModelBinding, Option<Rejection>)],
    rejected: Rejected,
) -> RoutingError {
    let bound = limits.bound;
    if limits.pins.is_empty() {
        return if bound < PrivacyClass::Cloud {
            RoutingError::PrivacyBoundUnsatisfied { bound, rejected }
        } else {
            RoutingError::NoEligibleRoute { rejected }
        };
    }
    let pinned: Vec<Rejection> = outcomes
        .iter()
        .filter(|(route, binding, _)| within_pin(&limits.pins, route, binding))
        .filter_map(|o| o.2)
        .collect();
    let breaks_bound = pinned.iter().max() == Some(&Rejection::PrivacyBound);
    // A pinned route with no usable binding can still be known to break the bound.
    let pinned_routes_break_bound = pinned.is_empty()
        && limits
            .pins
            .iter()
            .any(|p| p.route.is_some() || p.provider.is_some())
        && catalog
            .routes
            .iter()
            .filter(|r| {
                limits.pins.iter().all(|p| {
                    p.provider.as_ref().is_none_or(|x| *x == r.provider)
                        && p.route.is_none_or(|x| x == r.id)
                })
            })
            .any(|r| !within_privacy_bound(r, bound));
    if breaks_bound || pinned_routes_break_bound {
        return RoutingError::PrivacyBoundUnsatisfied { bound, rejected };
    }
    // Report the latest check any pinned binding reached.
    let reason = pinned
        .into_iter()
        .filter(|r| *r != Rejection::PrivacyBound)
        .max()
        .unwrap_or(Rejection::NotConfigured);
    RoutingError::PinnedProviderUnavailable { reason, rejected }
}

/// Picks a route and model. The same inputs always give the same receipt.
pub fn resolve_v2(
    request: &RoutingRequest,
    catalog: &RoutingCatalog,
    telemetry: &TelemetrySnapshot,
    now: UnixSecs,
) -> Result<DecisionReceipt, RoutingError> {
    resolve_inner(
        request,
        catalog,
        telemetry,
        now,
        None::<fn(&Choice, &Choice) -> Ordering>,
    )
}

/// Enforces every hard filter, privacy bound, safety cap and explicit pin live, while executing
/// the incumbent selector among eligible survivors and recording the v2 ranker's top pick as
/// `shadow_choice`.
pub fn resolve_shadow<F>(
    request: &RoutingRequest,
    catalog: &RoutingCatalog,
    telemetry: &TelemetrySnapshot,
    now: UnixSecs,
    incumbent: F,
) -> Result<DecisionReceipt, RoutingError>
where
    F: Fn(&Choice, &Choice) -> Ordering,
{
    resolve_inner(request, catalog, telemetry, now, Some(incumbent))
}

fn resolve_inner<F>(
    request: &RoutingRequest,
    catalog: &RoutingCatalog,
    telemetry: &TelemetrySnapshot,
    now: UnixSecs,
    incumbent: Option<F>,
) -> Result<DecisionReceipt, RoutingError>
where
    F: Fn(&Choice, &Choice) -> Ordering,
{
    let limits = constraints(request, catalog);

    let mut survivors: Vec<Candidate> = Vec::new();
    let mut outcomes = Vec::new();
    for binding in &catalog.bindings {
        let Some(route) = catalog.routes.iter().find(|r| r.id == binding.route) else {
            continue;
        };
        match consider(request, &limits, catalog, telemetry, now, route, binding) {
            Ok(candidate) => {
                survivors.push(candidate);
                outcomes.push((route, binding, None));
            }
            Err(reason) => outcomes.push((route, binding, Some(reason))),
        }
    }

    // A backup stands in only while its primary has nothing left to offer. An unsure
    // primary still counts as present, so missing readings never open the backup. A pin
    // keeps this rule, and a primary outside the pin is already gone.
    let present: Vec<RouteId> = survivors.iter().map(|c| c.route.id).collect();
    survivors.retain(|c| {
        let needed = c.route.backs_up.is_none_or(|p| !present.contains(&p));
        if !needed {
            if let Some(o) = outcomes.iter_mut().find(|o| o.1.id == c.binding.id) {
                o.2 = Some(Rejection::BackupNotNeeded);
            }
        }
        needed
    });

    let mut rejected = Rejected::new();
    for reason in outcomes.iter().filter_map(|o| o.2) {
        *rejected.entry(reason).or_default() += 1;
    }
    if survivors.is_empty() {
        return Err(refusal(&limits, catalog, &outcomes, rejected));
    }

    // Preferring another family never causes a refusal.
    let mut diversity_skipped = false;
    if let Some(family) = &request.exclude_family {
        if survivors.iter().any(|c| c.family != family) {
            survivors.retain(|c| c.family != family);
        } else {
            diversity_skipped = true;
        }
    }
    survivors.sort_by(Candidate::compare);

    let mut seen = std::collections::BTreeSet::new();
    let usage: Vec<_> = survivors
        .iter()
        .map(|c| c.route.id)
        .filter(|id| seen.insert(*id))
        .take(CANDIDATES_KEPT * 2)
        .map(|id| (id, summarize(telemetry.reading(id), now)))
        .collect();

    let ranked_top = &survivors[0];
    let (chosen, clamped, shadow_choice) = match incumbent {
        Some(cmp) => {
            let shadow = ranked_top.choice();
            let picked = survivors
                .iter()
                .min_by(|a, b| cmp(&a.choice(), &b.choice()))
                .unwrap_or(ranked_top);
            (picked.choice(), picked.clamped, Some(shadow))
        }
        None => (ranked_top.choice(), ranked_top.clamped, None),
    };
    let retry = request.retry.as_ref();
    Ok(DecisionReceipt {
        decision_id: request.decision_id,
        parent_decision_id: retry.map(|r| r.parent_decision_id),
        retry_reason: retry.and_then(|r| r.prior.last()).map(|a| a.reason),
        space_id: request.space_id.clone(),
        task_type: request.task_type,
        invocation_mode: request.mode,
        policy_version: request.policy_version,
        effective_privacy: limits.bound,
        chosen,
        effort_clamped: clamped,
        diversity_skipped,
        usage,
        candidates: survivors
            .iter()
            .take(CANDIDATES_KEPT)
            .map(Candidate::choice)
            .collect(),
        rejected,
        shadow_choice,
        experiment: None,
        created_at: now,
    })
}
