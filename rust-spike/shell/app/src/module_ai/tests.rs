//! Unit and socket negative-control tests for Phase 1 model router server wiring.
use super::*;
use moss_platform_adapters::{Endpoint, EndpointStore, HttpAdapters, Protocol};
use moss_platform_contracts::{Actor, Error};
use moss_platform_routing::{
    router::{
        resolve_shadow, CallClass, InvocationMode, PaymentRoute, PolicyScope, Pricing,
        PrivacyClass, RouteId, RouteKind, RouteModelBinding, RouteSource, RoutingCatalog,
        RoutingPolicy, RoutingRequest, TaskType, TelemetrySnapshot, WindowKind,
    },
    Capability, Tier, Turn, TurnRole, Usage,
};
use safety_core::secret::{Secret as CoreSecret, SecretCipher, SecretFields};
use serde_json::json;
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener},
    sync::{
        atomic::{AtomicUsize, Ordering as AtomicOrdering},
        Arc,
    },
    time::Duration,
};
use telemetry::{compute_local_ledger_window, compute_spend_row};
use uuid::Uuid;

#[test]
fn http_protocol_includes_usable_anthropic_subscription_and_skips_cli_only_agents() {
    let cipher = SecretCipher::ai(&crate::modules::ai_keyring_env(&"42".repeat(32))).unwrap();
    let token =
        cipher.seal(&SecretFields::new().with("apiKey", CoreSecret::new("synthetic-sub-token")));
    let empty = json!({});

    assert_eq!(
        http_protocol("anthropic", "cli", &token, Some(&cipher)),
        Some(Protocol::AnthropicSubscription)
    );
    assert_eq!(
        http_protocol("anthropic", "cli", &empty, Some(&cipher)),
        None
    );
    assert_eq!(
        http_protocol("openai-compatible", "cli", &token, Some(&cipher)),
        None,
        "codex-acp must never reach HTTP adapter"
    );
    assert_eq!(
        http_protocol("google", "cli", &token, Some(&cipher)),
        None,
        "antigravity-acp and unknown CLI logins have no HTTP background path"
    );
    assert_eq!(
        http_protocol("ollama", "api_key", &empty, Some(&cipher)),
        Some(Protocol::Ollama)
    );
}

#[test]
fn spend_and_local_ledger_calculations_handle_cached_and_reasoning_tokens() {
    let pricing = Pricing {
        fresh_in_usd: 10.0,
        cached_in_usd: 1.0,
        out_usd: 20.0,
        reasoning_usd: 30.0,
        price_locked: true,
    };
    let usage = Usage {
        input_tokens: Some(1_000),
        output_tokens: Some(500),
        cached_input_tokens: Some(800),
        reasoning_tokens: Some(200),
    };
    let (fresh, cached, out, reasoning, usd) =
        compute_spend_row(Protocol::OpenaiCompatible, Some(usage), Some(pricing));
    assert_eq!(
        (fresh, cached, out, reasoning),
        (Some(200), Some(800), Some(300), Some(200))
    );
    let expected = (200.0 * 10.0 + 800.0 * 1.0 + 300.0 * 20.0 + 200.0 * 30.0) / 1_000_000.0;
    assert!((usd - expected).abs() < 1e-12);

    // Anthropic reports `input_tokens` already excluding `cache_read_input_tokens`.
    let (afresh, acached, aout, areason, _) =
        compute_spend_row(Protocol::AnthropicSubscription, Some(usage), Some(pricing));
    assert_eq!(
        (afresh, acached, aout, areason),
        (Some(1_000), Some(800), Some(500), Some(200))
    );

    let dec_15 = 1_797_292_800_i64;
    let (win, reserve) = compute_local_ledger_window(4.5, 10.0, dec_15).unwrap();
    assert_eq!(win.kind, WindowKind::Monthly);
    assert_eq!(win.used_pct, Some(45.0));
    assert!(win.elapsed_pct.unwrap() > 45.0 && win.elapsed_pct.unwrap() < 46.0);
    assert!((reserve - (win.elapsed_pct.unwrap() - 45.0)).abs() < 1e-9);
}

struct CloudStandInEndpoint {
    base_url: String,
}

#[async_trait]
impl EndpointStore for CloudStandInEndpoint {
    async fn for_model(&self, _actor: Actor, _provider: Uuid) -> Result<Endpoint, Error> {
        Ok(Endpoint {
            protocol: Protocol::OpenaiCompatible,
            base_url: self.base_url.clone(),
            credential: Secret::from_cipher_plaintext("cloud-standin-key".into()),
            privacy_class: PrivacyClass::Cloud,
        })
    }
}

/// Label negative control: an `Enclave` bound refuses a `Cloud`-labelled route with zero bytes
/// sent even while shadow ranking is active, and no string on this path claims Moss verified the
/// `Enclave` label. Removing `within_privacy_bound` causes this test to send HTTP bytes and fail.
#[tokio::test]
async fn enclave_bound_refuses_cloud_route_with_zero_bytes_sent_and_claims_no_verification() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let received = Arc::new(AtomicUsize::new(0));
    let sink = received.clone();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
            let mut buf = [0_u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            sink.fetch_add(n.max(1), AtomicOrdering::SeqCst);
            let reply = r#"{"choices":[{"message":{"content":"cloud reply"}}]}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
        }
    });

    let route_id = RouteId {
        source: RouteSource::Provider,
        id: Uuid::new_v4(),
    };
    let binding_id = Uuid::new_v4();
    let catalog = RoutingCatalog {
        models: Vec::new(),
        routes: vec![PaymentRoute {
            id: route_id,
            provider: "openai-compatible".into(),
            kind: RouteKind::ApiKey,
            privacy_class: PrivacyClass::Cloud,
            self_connecting: false,
            active: true,
            eligibility: vec![CallClass::BackgroundModule],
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
        }],
        bindings: vec![RouteModelBinding {
            id: binding_id,
            route: route_id,
            provider_model_id: "cloud-m".into(),
            logical_model_id: None,
            capabilities: vec![Capability::Summarization],
            tier: Tier::Interactive,
            active: true,
            min_effort: None,
            min_failed: 0,
            price_override: None,
        }],
        policies: vec![RoutingPolicy {
            scope: PolicyScope::Everywhere { task_type: None },
            max_privacy: Some(PrivacyClass::Enclave),
            min_effort: None,
            pin: Default::default(),
        }],
    };
    let request = RoutingRequest {
        decision_id: Uuid::new_v4(),
        capability: Capability::Summarization,
        task_type: TaskType::Summarization,
        tier: Tier::Interactive,
        mode: InvocationMode::Background,
        preview_of: None,
        space_id: None,
        task_key: None,
        max_privacy: None,
        min_effort: None,
        effort: None,
        user_override: None,
        exclude_family: None,
        best: false,
        retry: None,
        policy_version: 1,
    };

    let adapters = HttpAdapters::new(CloudStandInEndpoint {
        base_url: format!("http://127.0.0.1:{}", addr.port()),
    })
    .unwrap();
    let actor = Actor::from_authenticated_session(Uuid::new_v4(), Uuid::new_v4());
    let decision = resolve_shadow(
        &request,
        &catalog,
        &TelemetrySnapshot::default(),
        1_798_500_000,
        |a, b| a.binding_id.cmp(&b.binding_id),
    );
    if let Ok(ref receipt) = decision {
        let _ = adapters
            .generate_observed(
                actor,
                receipt.chosen.route.id,
                &receipt.chosen.provider_model_id,
                &[Turn {
                    role: TurnRole::User,
                    content: "private enclave text".into(),
                }],
                32,
                1_798_500_000,
            )
            .await;
    }

    assert_eq!(
        received.load(AtomicOrdering::SeqCst),
        0,
        "enclave bound sent bytes to a cloud-labelled route"
    );
    let err = decision.expect_err("enclave bound must refuse cloud-labelled route");
    let err_json = serde_json::to_string(&err).unwrap();
    let err_display = err.to_string();
    let app_map = include_str!("../../../../../packages/shared/src/app-map-rust-ai.ts");
    assert!(
        app_map.contains("never verified by Moss"),
        "app map must state Moss does not verify the owner's enclave label"
    );
    for text in [err_json.as_str(), err_display.as_str(), app_map] {
        let lower = text.to_ascii_lowercase();
        for forbidden in [
            "verified enclave",
            "attested enclave",
            "moss verified",
            "verified the label",
            "enclave verified",
            "verified privacy",
        ] {
            assert!(
                !lower.contains(forbidden),
                "unexpected verification claim `{forbidden}` in `{text}`"
            );
        }
    }
}

#[test]
fn cli_subscription_agents_are_strictly_cloud_whatever_their_label_says() {
    for agent in [
        Some("claude-acp"),
        Some("codex-acp"),
        Some("antigravity-acp"),
    ] {
        assert_eq!(
            parse_route_privacy_class("local_only", "api_key", agent, Some("http://127.0.0.1:1")),
            PrivacyClass::Cloud,
            "{agent:?} must be Cloud even with a local label"
        );
        assert_eq!(
            parse_route_privacy_class("enclave", "api_key", agent, None),
            PrivacyClass::Cloud,
            "{agent:?} must be Cloud even with an enclave label"
        );
    }
    assert_eq!(
        parse_route_privacy_class("local_only", "cli", None, None),
        PrivacyClass::Cloud
    );
    assert_eq!(
        parse_route_privacy_class(
            "local_only",
            "api_key",
            Some("opencode"),
            Some("http://127.0.0.1:1")
        ),
        PrivacyClass::LocalOnly
    );
}
