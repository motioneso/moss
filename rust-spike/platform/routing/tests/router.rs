//! Invariants of the model router. Every id and provider key here is made up.

use std::collections::BTreeMap;
use std::sync::Mutex;

use async_trait::async_trait;
use moss_platform_contracts::{Actor, Error};
use moss_platform_routing::router::*;
use moss_platform_routing::{Capability, Tier};
use uuid::Uuid;

fn now() -> UnixSecs {
    1_894_708_800
}

fn rid(n: u128) -> RouteId {
    RouteId {
        source: RouteSource::Provider,
        id: Uuid::from_u128(n),
    }
}

/// Route `n` under provider key `p{n}`: active, unmetered, cloud, automatic.
fn route(n: u128) -> PaymentRoute {
    PaymentRoute {
        id: rid(n),
        provider: format!("p{n}"),
        kind: RouteKind::Subscription,
        privacy_class: PrivacyClass::Cloud,
        self_connecting: false,
        active: true,
        eligibility: vec![
            CallClass::InteractiveChat,
            CallClass::BackgroundModule,
            CallClass::AgentSpawn,
            CallClass::Transcription,
        ],
        has_background_path: true,
        metered: false,
        pricing: None,
        automatic: true,
        trial_cap_usd: None,
        safety_cap_usd: None,
        priority: 0,
        backs_up: None,
        expires_at: None,
        hold_back_pct: None,
    }
}

fn binding(n: u128) -> RouteModelBinding {
    RouteModelBinding {
        id: Uuid::from_u128(1000 + n),
        route: rid(n),
        provider_model_id: format!("m{n}"),
        logical_model_id: None,
        capabilities: vec![Capability::Chat],
        tier: Tier::Interactive,
        active: true,
        min_effort: None,
        min_failed: 0,
        price_override: None,
    }
}

fn catalog(routes: Vec<PaymentRoute>) -> RoutingCatalog {
    let bindings = routes.iter().map(|r| binding(r.id.id.as_u128())).collect();
    RoutingCatalog {
        routes,
        bindings,
        ..Default::default()
    }
}

fn request() -> RoutingRequest {
    RoutingRequest {
        decision_id: Uuid::from_u128(99),
        capability: Capability::Chat,
        task_type: TaskType::Chat,
        tier: Tier::Interactive,
        mode: InvocationMode::Interactive,
        preview_of: None,
        space_id: Some("space".into()),
        task_key: None,
        max_privacy: None,
        min_effort: None,
        effort: None,
        user_override: None,
        exclude_family: None,
        best: false,
        retry: None,
        policy_version: 1,
    }
}

fn pin_provider(p: &str) -> Pin {
    Pin {
        provider: Some(p.into()),
        ..Default::default()
    }
}

fn policy(scope: PolicyScope, pin: Pin) -> RoutingPolicy {
    RoutingPolicy {
        scope,
        max_privacy: None,
        min_effort: None,
        pin,
    }
}

fn space(task_type: Option<TaskType>) -> PolicyScope {
    PolicyScope::Space {
        space_id: "space".into(),
        task_type,
    }
}

fn window(used: f64, elapsed: f64) -> Window {
    Window {
        kind: WindowKind::Weekly,
        used_pct: Some(used),
        elapsed_pct: Some(elapsed),
        reset_at: Some(now() + 2 * 86_400),
        observed_at: now(),
        stale_after_secs: 600,
    }
}

fn reading(n: u128, windows: Vec<Window>) -> (RouteId, RouteReading) {
    (
        rid(n),
        RouteReading {
            windows,
            ..Default::default()
        },
    )
}

fn run(
    request: &RoutingRequest,
    catalog: &RoutingCatalog,
    telemetry: &TelemetrySnapshot,
) -> Result<DecisionReceipt, RoutingError> {
    resolve_v2(request, catalog, telemetry, now())
}

fn chosen(c: &RoutingCatalog, t: &TelemetrySnapshot) -> u128 {
    run(&request(), c, t).unwrap().chosen.route.id.as_u128()
}

#[test]
fn privacy_bound_refuses_cloud_fallback() {
    for bound in [PrivacyClass::LocalOnly, PrivacyClass::Enclave] {
        let mut local = route(2);
        local.privacy_class = bound;
        local.active = false;
        let c = catalog(vec![route(1), local]);
        let mut r = request();
        r.max_privacy = Some(bound);
        let got = run(&r, &c, &Default::default());
        assert!(
            matches!(got, Err(RoutingError::PrivacyBoundUnsatisfied { .. })),
            "privacy bound fell back to cloud: {got:?}"
        );
    }
}

#[test]
fn inner_scopes_only_tighten_privacy() {
    let mut local = route(2);
    local.privacy_class = PrivacyClass::LocalOnly;
    let mut c = catalog(vec![route(1), local]);
    let mut admin = policy(PolicyScope::Instance { task_type: None }, Pin::default());
    admin.max_privacy = Some(PrivacyClass::LocalOnly);
    let mut mine = policy(space(None), Pin::default());
    mine.max_privacy = Some(PrivacyClass::Cloud);
    c.policies = vec![admin, mine];
    let got = run(&request(), &c, &Default::default()).unwrap();
    assert_eq!(got.chosen.route, rid(2));
    assert_eq!(got.effective_privacy, PrivacyClass::LocalOnly);
}

#[test]
fn unconfinable_routes_are_cloud_whatever_their_label() {
    let mut own_connection = route(1);
    own_connection.privacy_class = PrivacyClass::LocalOnly;
    own_connection.self_connecting = true;
    let mut sign_in = route(2);
    sign_in.id.source = RouteSource::AgentUser;
    sign_in.privacy_class = PrivacyClass::LocalOnly;
    let mut c = catalog(vec![own_connection, sign_in.clone()]);
    c.bindings[1].route = sign_in.id;
    let mut r = request();
    r.max_privacy = Some(PrivacyClass::Enclave);
    assert!(matches!(
        run(&r, &c, &Default::default()),
        Err(RoutingError::PrivacyBoundUnsatisfied { .. })
    ));
}

#[test]
fn pinned_route_outside_the_bound_fails_closed() {
    let mut local = route(2);
    local.privacy_class = PrivacyClass::LocalOnly;
    let mut c = catalog(vec![route(1), local]);
    c.policies = vec![policy(space(None), pin_provider("p1"))];
    let mut r = request();
    r.max_privacy = Some(PrivacyClass::LocalOnly);
    assert!(matches!(
        run(&r, &c, &Default::default()),
        Err(RoutingError::PrivacyBoundUnsatisfied { .. })
    ));
}

#[test]
fn spent_routes_are_never_picked() {
    let mut expired = route(1);
    expired.expires_at = Some(now());
    let exhausted = route(2);
    let mut capped = route(3);
    capped.safety_cap_usd = Some(10.0);
    let c = catalog(vec![expired, exhausted, capped, route(4)]);
    let t = TelemetrySnapshot {
        readings: vec![reading(2, vec![window(1.0, 50.0), window(100.0, 50.0)])],
        spend: vec![(
            rid(3),
            Spend {
                total_usd: 10.0,
                month_usd: 10.0,
            },
        )],
        ..Default::default()
    };
    let got = run(&request(), &c, &t).unwrap();
    assert_eq!(got.chosen.route, rid(4));
    assert_eq!(got.candidates.len(), 1);
    for reason in [
        Rejection::Expired,
        Rejection::Exhausted,
        Rejection::SafetyCapReached,
    ] {
        assert_eq!(got.rejected.get(&reason), Some(&1), "{reason:?}");
    }
}

#[test]
fn a_full_window_stays_full_until_it_resets() {
    let mut old = window(100.0, 50.0);
    old.observed_at = now() - 86_400;
    let t = TelemetrySnapshot {
        readings: vec![reading(1, vec![old])],
        ..Default::default()
    };
    assert_eq!(chosen(&catalog(vec![route(1), route(2)]), &t), 2);
}

#[test]
fn no_data_is_not_abundance_and_does_not_open_backups() {
    let mut primary = route(1);
    primary.metered = true;
    let mut backup = route(2);
    backup.backs_up = Some(rid(1));
    let c = catalog(vec![primary.clone(), backup.clone()]);

    let mut stale = window(1.0, 99.0);
    stale.observed_at = now() - 3_600;
    let mut errored = reading(1, vec![window(1.0, 99.0)]);
    errored.1.errored = true;
    for readings in [vec![], vec![reading(1, vec![stale])], vec![errored]] {
        assert_eq!(
            availability(&primary, readings.first().map(|r| &r.1), now()),
            Availability::NoData
        );
        let t = TelemetrySnapshot {
            readings,
            ..Default::default()
        };
        let got = run(&request(), &c, &t).unwrap();
        assert_eq!(got.chosen.route, rid(1));
        assert_eq!(got.rejected.get(&Rejection::BackupNotNeeded), Some(&1));
    }

    // A confirmed reading ranks ahead of the unsure one.
    let c2 = catalog(vec![primary.clone(), route(3)]);
    assert_eq!(chosen(&c2, &Default::default()), 3);

    // Only a confirmed outage opens the backup.
    let full = TelemetrySnapshot {
        readings: vec![reading(1, vec![window(100.0, 50.0)])],
        ..Default::default()
    };
    assert_eq!(chosen(&c, &full), 2);

    // Unused pace quota is not missing data.
    let unused = RouteReading {
        unused_quota: true,
        ..Default::default()
    };
    assert_eq!(
        availability(&primary, Some(&unused), now()),
        Availability::Available
    );
}

#[test]
fn more_reserve_and_lower_cost_never_rank_lower() {
    let mut metered = [route(1), route(2)];
    metered.iter_mut().for_each(|r| r.metered = true);
    let c = catalog(metered.to_vec());
    for mine in 0..=8 {
        let t = TelemetrySnapshot {
            readings: vec![
                reading(1, vec![window(50.0, 80.0)]),
                reading(2, vec![window(50.0, 50.0 + f64::from(mine) * 5.0)]),
            ],
            ..Default::default()
        };
        let reserve = f64::from(mine) * 5.0;
        let want = if reserve > 30.0 { 2 } else { 1 };
        assert_eq!(chosen(&c, &t), want, "reserve {reserve}");
    }

    for price in [1.0, 2.0, 3.0] {
        let priced = |n, usd: f64| {
            let mut r = route(n);
            r.kind = RouteKind::ApiKey;
            r.pricing = Some(Pricing {
                fresh_in_usd: usd,
                out_usd: usd,
                ..Default::default()
            });
            r
        };
        let c = catalog(vec![priced(1, 2.0), priced(2, price)]);
        let want = if price < 2.0 { 2 } else { 1 };
        assert_eq!(chosen(&c, &Default::default()), want, "price {price}");
    }
}

fn scored(anchor: EffortLevel, base: f64) -> LogicalModel {
    LogicalModel {
        id: "model".into(),
        family: "family".into(),
        supported_efforts: vec![EffortLevel::Low, EffortLevel::High, EffortLevel::Max],
        score_anchor_effort: anchor,
        effort_score_delta: BTreeMap::from([
            (EffortLevel::Low, -10.0),
            (EffortLevel::High, 0.0),
            (EffortLevel::Max, 5.0),
        ]),
        benchmarks: Benchmarks {
            coding: Some(base),
            intelligence: Some(base),
        },
    }
}

#[test]
fn effort_is_clamped_up_and_scores_are_re_centred_on_the_anchor() {
    let at = |m: &LogicalModel, e| quality(Some(m), "model", TaskType::Build, Some(e), &[]);
    let high = scored(EffortLevel::High, 50.0);
    assert_eq!(at(&high, EffortLevel::High), Some(50.0));
    assert_eq!(at(&high, EffortLevel::Low), Some(40.0));
    let max = scored(EffortLevel::Max, 50.0);
    assert_eq!(at(&max, EffortLevel::Max), Some(50.0));
    assert_eq!(at(&max, EffortLevel::High), Some(45.0));

    let mut c = catalog(vec![route(1)]);
    c.models = vec![high];
    c.bindings[0].logical_model_id = Some("model".into());
    let mut floor = policy(space(None), Pin::default());
    floor.min_effort = Some(EffortLevel::Medium);
    c.policies = vec![floor];
    let mut r = request();
    r.effort = Some(EffortLevel::Low);
    let got = run(&r, &c, &Default::default()).unwrap();
    assert_eq!(got.chosen.effort, Some(EffortLevel::High));
    assert!(got.effort_clamped);

    c.models[0].supported_efforts = vec![EffortLevel::Low];
    let got = run(&r, &c, &Default::default());
    assert!(got.is_err(), "no effort is high enough: {got:?}");
}

struct Recording(Mutex<Vec<Uuid>>);
#[async_trait]
impl RoutingTelemetryStore for Recording {
    async fn snapshot(&self, _: Actor) -> Result<TelemetrySnapshot, Error> {
        Ok(TelemetrySnapshot::default())
    }
    async fn record_receipt(&self, _: Actor, receipt: &DecisionReceipt) -> Result<(), Error> {
        self.0.lock().unwrap().push(receipt.decision_id);
        Ok(())
    }
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let waker = std::task::Waker::noop();
    let mut context = std::task::Context::from_waker(waker);
    match future.as_mut().poll(&mut context) {
        std::task::Poll::Ready(value) => value,
        std::task::Poll::Pending => panic!("the in-memory store never waits"),
    }
}

#[test]
fn same_inputs_give_the_same_receipt_and_previews_write_nothing() {
    let mut c = catalog(vec![route(3), route(1), route(2)]);
    let first = serde_json::to_string(&run(&request(), &c, &Default::default()).unwrap()).unwrap();
    c.routes.reverse();
    c.bindings.reverse();
    let second = serde_json::to_string(&run(&request(), &c, &Default::default()).unwrap()).unwrap();
    assert_eq!(first, second);

    let store = Recording(Mutex::new(Vec::new()));
    let actor = Actor::from_authenticated_session(Uuid::from_u128(5), Uuid::from_u128(6));
    let mut r = request();
    r.mode = InvocationMode::PreviewNoLog;
    let preview = block_on(decide(&store, actor, &r, &c, now())).unwrap();
    assert_eq!(preview.chosen.route, rid(1));
    assert!(store.0.lock().unwrap().is_empty(), "preview was recorded");
    block_on(decide(&store, actor, &request(), &c, now())).unwrap();
    assert_eq!(store.0.lock().unwrap().len(), 1);
}

#[test]
fn a_pinned_space_refuses_rather_than_use_another_provider() {
    let pinned = || {
        let mut r = route(1);
        r.metered = true;
        r.safety_cap_usd = Some(10.0);
        r
    };
    let other = || {
        let mut r = route(2);
        r.backs_up = Some(rid(1));
        r
    };
    let down = {
        let mut r = pinned();
        r.active = false;
        catalog(vec![r, other()])
    };
    let up = catalog(vec![pinned(), other()]);
    let full = TelemetrySnapshot {
        readings: vec![reading(1, vec![window(100.0, 50.0)])],
        ..Default::default()
    };
    let over = TelemetrySnapshot {
        spend: vec![(
            rid(1),
            Spend {
                total_usd: 11.0,
                month_usd: 11.0,
            },
        )],
        ..Default::default()
    };
    let retrying = |reason| {
        let mut r = request();
        r.retry = Some(RetryContext {
            parent_decision_id: Uuid::from_u128(7),
            prior: vec![PriorAttempt {
                task_key: None,
                route: rid(1),
                model_key: binding(1).model_key(),
                effort: None,
                reason,
            }],
        });
        r
    };
    let cases = [
        (
            "down",
            request(),
            down,
            TelemetrySnapshot::default(),
            Rejection::Inactive,
        ),
        (
            "exhausted",
            request(),
            up.clone(),
            full,
            Rejection::Exhausted,
        ),
        (
            "over cap",
            request(),
            up.clone(),
            over,
            Rejection::SafetyCapReached,
        ),
        (
            "provider error retry",
            retrying(RetryReason::ProviderError),
            up.clone(),
            Default::default(),
            Rejection::RouteFailed,
        ),
        (
            "model failed retry",
            retrying(RetryReason::ModelFailed),
            up,
            Default::default(),
            Rejection::ModelFailed,
        ),
    ];
    for (name, r, mut c, t, want) in cases {
        c.policies = vec![policy(space(None), pin_provider("p1"))];
        match run(&r, &c, &t) {
            Err(RoutingError::PinnedProviderUnavailable { reason, .. }) => {
                assert_eq!(reason, want, "{name}")
            }
            got => panic!("{name}: pinned space used another provider: {got:?}"),
        }
    }
}

#[test]
fn a_provider_pin_keeps_the_backup_rule() {
    let mut backup = route(2);
    backup.backs_up = Some(rid(1));
    let mut c = catalog(vec![route(1), backup]);
    c.policies = vec![policy(space(None), pin_provider("p1"))];
    c.routes[1].provider = "p1".into();

    // The backup has room and the primary has no reading. The pin must not open the backup.
    let t = TelemetrySnapshot {
        readings: vec![reading(2, vec![window(10.0, 50.0)])],
        ..Default::default()
    };
    let got = run(&request(), &c, &t).unwrap();
    assert_eq!(got.chosen.route, rid(1));
    assert_eq!(got.rejected.get(&Rejection::BackupNotNeeded), Some(&1));
}

#[test]
fn a_pin_on_the_backup_route_opens_it() {
    let mut backup = route(2);
    backup.backs_up = Some(rid(1));
    let mut c = catalog(vec![route(1), backup]);
    let mut pin = pin_provider("p1");
    pin.route = Some(rid(2));
    c.policies = vec![policy(space(None), pin)];
    c.routes[1].provider = "p1".into();

    // The primary sits outside the pin, so it cannot hold the backup shut.
    assert_eq!(chosen(&c, &Default::default()), 2);
}

#[test]
fn every_pin_is_strict_and_the_space_pin_outranks_task_pins() {
    let everywhere = PolicyScope::Everywhere {
        task_type: Some(TaskType::Chat),
    };
    let mut c = catalog(vec![route(1), route(2), route(3)]);
    c.policies = vec![
        policy(everywhere.clone(), pin_provider("p1")),
        policy(space(None), pin_provider("p2")),
    ];
    assert_eq!(chosen(&c, &Default::default()), 2, "space pin lost");

    // A task pin naming another provider cannot move a pinned space.
    c.policies = vec![
        policy(space(None), pin_provider("p2")),
        policy(space(Some(TaskType::Chat)), pin_provider("p3")),
    ];
    assert!(matches!(
        run(&request(), &c, &Default::default()),
        Err(RoutingError::PinnedProviderUnavailable { .. })
    ));

    for scope in [everywhere, PolicyScope::Instance { task_type: None }] {
        c.policies = vec![policy(scope, pin_provider("gone"))];
        assert!(matches!(
            run(&request(), &c, &Default::default()),
            Err(RoutingError::PinnedProviderUnavailable {
                reason: Rejection::NotConfigured,
                ..
            })
        ));
    }
    c.policies = vec![];
    let mut r = request();
    r.user_override = Some(pin_provider("p3"));
    assert_eq!(
        run(&r, &c, &Default::default()).unwrap().chosen.route,
        rid(3)
    );
}

#[test]
fn trial_budget_gates_automatic_use_but_not_an_explicit_pin() {
    let mut paid = route(1);
    paid.kind = RouteKind::ApiKey;
    paid.automatic = false;
    paid.trial_cap_usd = Some(5.0);
    paid.safety_cap_usd = Some(20.0);
    let c = catalog(vec![paid, route(2)]);
    let spent = |usd| TelemetrySnapshot {
        spend: vec![(
            rid(1),
            Spend {
                total_usd: usd,
                month_usd: usd,
            },
        )],
        ..Default::default()
    };
    // Inside the trial budget the route ranks first.
    assert_eq!(chosen(&c, &spent(4.0)), 1);
    let got = run(&request(), &c, &spent(5.0)).unwrap();
    assert_eq!(got.chosen.route, rid(2));
    assert_eq!(got.rejected.get(&Rejection::TrialBudgetExhausted), Some(&1));
    let mut pinned = c.clone();
    pinned.policies = vec![policy(space(None), pin_provider("p1"))];
    assert_eq!(chosen(&pinned, &spent(5.0)), 1);
    assert!(run(&request(), &pinned, &spent(20.0)).is_err());
}

#[test]
fn retry_skips_the_failed_model_or_route_and_unlocks_escalation() {
    let mut c = catalog(vec![route(1), route(2), route(3)]);
    c.bindings[2].min_failed = 2;
    c.bindings[2].tier = Tier::Interactive;
    let task = Some(Uuid::from_u128(11));
    let attempt = |n: u128, reason, task_key| PriorAttempt {
        task_key,
        route: rid(n),
        model_key: binding(n).model_key(),
        effort: None,
        reason,
    };
    let mut r = request();
    r.task_key = task;
    r.retry = Some(RetryContext {
        parent_decision_id: Uuid::from_u128(7),
        prior: vec![
            attempt(1, RetryReason::Timeout, task),
            attempt(2, RetryReason::ModelFailed, task),
        ],
    });
    let got = run(&r, &c, &Default::default()).unwrap();
    assert_eq!(got.chosen.route, rid(3));
    assert_eq!(got.parent_decision_id, Some(Uuid::from_u128(7)));

    // Attempts on a different task neither exclude nor escalate.
    r.task_key = Some(Uuid::from_u128(12));
    let got = run(&r, &c, &Default::default()).unwrap();
    assert_eq!(got.chosen.route, rid(1));
    assert_eq!(got.rejected.get(&Rejection::EscalationLocked), Some(&1));
}

#[test]
fn other_family_is_preferred_but_never_required() {
    let c = catalog(vec![route(1), route(2)]);
    let mut r = request();
    r.exclude_family = Some("p1".into());
    let got = run(&r, &c, &Default::default()).unwrap();
    assert_eq!(got.chosen.route, rid(2));
    assert!(!got.diversity_skipped);

    let mut pinned = c.clone();
    pinned.policies = vec![policy(space(None), pin_provider("p1"))];
    let got = run(&r, &pinned, &Default::default()).unwrap();
    assert_eq!(got.chosen.route, rid(1));
    assert!(got.diversity_skipped);
}

#[test]
fn background_calls_need_a_background_path() {
    let mut without = route(1);
    without.has_background_path = false;
    let c = catalog(vec![without, route(2)]);
    let mut r = request();
    r.mode = InvocationMode::Background;
    let got = run(&r, &c, &Default::default()).unwrap();
    assert_eq!(got.chosen.route, rid(2));
    assert_eq!(got.rejected.get(&Rejection::NoBackgroundPath), Some(&1));
}

#[test]
fn multi_model_pinned_provider_reports_privacy_bound_unsatisfied() {
    let mut c = catalog(vec![route(1)]);
    let mut vision_only = binding(2);
    vision_only.route = rid(1);
    vision_only.capabilities = vec![Capability::Vision];
    let mut inactive = binding(3);
    inactive.route = rid(1);
    inactive.active = false;
    c.bindings.push(vision_only);
    c.bindings.push(inactive);
    c.policies = vec![policy(space(None), pin_provider("p1"))];

    let mut r = request();
    r.max_privacy = Some(PrivacyClass::LocalOnly);
    let got = run(&r, &c, &Default::default());
    assert!(
        matches!(got, Err(RoutingError::PrivacyBoundUnsatisfied { .. })),
        "multi-model pinned provider masked privacy refusal: {got:?}"
    );

    // If the same pinned provider also has a compliant route that is exhausted, report Exhausted.
    let mut local = route(4);
    local.provider = "p1".into();
    local.privacy_class = PrivacyClass::LocalOnly;
    c.routes.push(local);
    c.bindings.push(binding(4));
    let full = TelemetrySnapshot {
        readings: vec![reading(4, vec![window(100.0, 50.0)])],
        ..Default::default()
    };
    let got = run(&r, &c, &full);
    assert!(
        matches!(
            got,
            Err(RoutingError::PinnedProviderUnavailable {
                reason: Rejection::Exhausted,
                ..
            })
        ),
        "expected Exhausted for compliant route on pinned provider: {got:?}"
    );
}

#[test]
fn space_task_pin_overrides_space_default_model_and_route_on_same_provider() {
    let mut r2 = route(2);
    r2.provider = "p1".into();
    let mut c = catalog(vec![route(1), r2, route(3)]);
    let mut alt_model = binding(4);
    alt_model.route = rid(1);
    alt_model.logical_model_id = Some("m2".into());
    c.bindings[0].logical_model_id = Some("m1".into());
    c.bindings.push(alt_model);

    let space_default = Pin {
        provider: Some("p1".into()),
        route: Some(rid(1)),
        model: Some("m1".into()),
        effort: None,
    };

    // Task pin picks a different model on the space's pinned provider.
    let task_model = Pin {
        model: Some("m2".into()),
        ..Default::default()
    };
    c.policies = vec![
        policy(space(None), space_default.clone()),
        policy(space(Some(TaskType::Chat)), task_model),
    ];
    let got = run(&request(), &c, &Default::default())
        .expect("space+task model pin on same provider should succeed");
    assert_eq!(got.chosen.model_key, "m2");
    assert_eq!(got.chosen.route, rid(1));

    // Task pin picks a different route on the space's pinned provider.
    let task_route = Pin {
        route: Some(rid(2)),
        ..Default::default()
    };
    c.policies = vec![
        policy(space(None), space_default.clone()),
        policy(space(Some(TaskType::Chat)), task_route),
    ];
    let got = run(&request(), &c, &Default::default())
        .expect("space+task route pin on same provider should succeed");
    assert_eq!(got.chosen.route, rid(2));

    // Task pin naming a route on a different provider is still refused.
    let other_provider_route = Pin {
        route: Some(rid(3)),
        ..Default::default()
    };
    c.policies = vec![
        policy(space(None), space_default),
        policy(space(Some(TaskType::Chat)), other_provider_route),
    ];
    assert!(matches!(
        run(&request(), &c, &Default::default()),
        Err(RoutingError::PinnedProviderUnavailable { .. })
    ));
}

#[test]
fn stale_or_errored_reading_does_not_boost_reserve_in_ranking() {
    let mut a = route(1);
    a.metered = true;
    let mut b = route(2);
    b.metered = true;
    let c = catalog(vec![a, b]);

    let mut stale_window = window(5.0, 90.0);
    stale_window.observed_at = now() - 700;
    let stale_t = TelemetrySnapshot {
        readings: vec![reading(2, vec![stale_window])],
        ..Default::default()
    };
    assert_eq!(
        chosen(&c, &stale_t),
        1,
        "stale high-reserve window must not outrank a NoData route"
    );

    let errored_t = TelemetrySnapshot {
        readings: vec![(
            rid(2),
            RouteReading {
                windows: vec![window(5.0, 90.0)],
                errored: true,
                unused_quota: false,
            },
        )],
        ..Default::default()
    };
    assert_eq!(
        chosen(&c, &errored_t),
        1,
        "errored high-reserve reading must not outrank a NoData route"
    );

    assert_eq!(serde_json::to_value(AbArm::A).unwrap(), "a");
    assert_eq!(serde_json::to_value(AbArm::B).unwrap(), "b");
}

#[test]
fn local_only_space_refuses_cli_subscription_agent_spawn() {
    let mut cli = route(1);
    cli.self_connecting = true;
    cli.privacy_class = PrivacyClass::LocalOnly;
    let c = RoutingCatalog {
        policies: vec![RoutingPolicy {
            scope: space(None),
            max_privacy: Some(PrivacyClass::LocalOnly),
            min_effort: None,
            pin: Pin::default(),
        }],
        ..catalog(vec![cli])
    };
    let mut r = request();
    r.mode = InvocationMode::AgentSpawn;
    match run(&r, &c, &TelemetrySnapshot::default()) {
        Err(RoutingError::PrivacyBoundUnsatisfied { bound, rejected }) => {
            assert_eq!(bound, PrivacyClass::LocalOnly);
            assert_eq!(rejected.get(&Rejection::PrivacyBound), Some(&1));
        }
        other => panic!("CLI subscription spawn escaped LocalOnly bound: {other:?}"),
    }
}
