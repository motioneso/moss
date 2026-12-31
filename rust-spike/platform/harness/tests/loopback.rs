//! Transport-level loopback negative controls and live header/token capture tests for HTTP adapters.
use async_trait::async_trait;
use moss_platform_adapters::{
    Endpoint, EndpointStore, HostResolver, HttpAdapters, Protocol, Secret,
};
use moss_platform_contracts::{Actor, Error};
use moss_platform_routing::{
    router::{
        resolve_shadow, CallClass, InvocationMode, PaymentRoute, PolicyScope, PrivacyClass,
        RouteId, RouteKind, RouteModelBinding, RouteSource, RoutingCatalog, RoutingPolicy,
        RoutingRequest, TaskType, TelemetrySnapshot, WindowKind,
    },
    Capability, Tier, Turn, TurnRole, Usage,
};
use std::{
    io::{Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use uuid::Uuid;

struct FixedEndpoint {
    protocol: Protocol,
    base_url: String,
    privacy_class: PrivacyClass,
}

#[async_trait]
impl EndpointStore for FixedEndpoint {
    async fn for_model(&self, _actor: Actor, _provider: Uuid) -> Result<Endpoint, Error> {
        Ok(Endpoint {
            protocol: self.protocol,
            base_url: self.base_url.clone(),
            credential: Secret::from_cipher_plaintext("sentinel-local-key".into()),
            privacy_class: self.privacy_class,
        })
    }
}

fn spawn_byte_counter(
    bind_ip: IpAddr,
    response_headers: &'static str,
    body: &'static str,
) -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind((bind_ip, 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let bytes = Arc::new(AtomicUsize::new(0));
    let sink = bytes.clone();
    std::thread::spawn(move || {
        while let Ok((mut stream, _)) = listener.accept() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
            let mut buf = [0_u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            sink.fetch_add(n.max(1), Ordering::SeqCst);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n{response_headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (addr, bytes)
}

fn local_non_loopback_ip() -> IpAddr {
    let sock = UdpSocket::bind("0.0.0.0:0").expect("bind ephemeral udp");
    sock.connect("198.51.100.1:80")
        .expect("route local non-loopback interface");
    let ip = sock.local_addr().expect("local addr").ip();
    assert!(
        !ip.is_loopback() && !ip.is_unspecified(),
        "expected a local non-loopback interface IP"
    );
    ip
}

fn actor() -> Actor {
    Actor::from_authenticated_session(Uuid::new_v4(), Uuid::new_v4())
}

fn turns() -> Vec<Turn> {
    vec![Turn {
        role: TurnRole::User,
        content: "ping".into(),
    }]
}

#[tokio::test]
async fn local_only_refuses_remote_url_with_zero_bytes_sent() {
    let (addr, received) = spawn_byte_counter(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "",
        r#"{"choices":[{"message":{"content":"ok"}}]}"#,
    );
    // Point `remote.example` at the local listener so removing `verify_loopback_host`
    // actually delivers bytes over loopback without touching the outside network.
    let resolver: HostResolver = Arc::new(move |_host, _port| Ok(vec![addr]));
    let adapters = HttpAdapters::with_resolver(
        FixedEndpoint {
            protocol: Protocol::OpenaiCompatible,
            base_url: format!("http://remote.example:{}", addr.port()),
            privacy_class: PrivacyClass::LocalOnly,
        },
        resolver,
    )
    .unwrap();

    let result = adapters
        .generate_observed(
            actor(),
            Uuid::new_v4(),
            "local-model",
            &turns(),
            32,
            1_798_500_000,
        )
        .await;
    assert_eq!(
        received.load(Ordering::SeqCst),
        0,
        "local_only sent bytes to a remote URL"
    );
    assert!(result.is_err(), "local_only accepted a remote URL");
}

#[tokio::test]
async fn local_only_refuses_non_loopback_resolved_ip_with_zero_bytes_sent() {
    let non_loopback = local_non_loopback_ip();
    let (addr, received) = spawn_byte_counter(
        non_loopback,
        "",
        r#"{"choices":[{"message":{"content":"ok"}}]}"#,
    );
    // Simulate DNS rebinding: URL says `localhost`, resolver answers with a non-loopback IP.
    let resolver: HostResolver = Arc::new(move |_host, _port| Ok(vec![addr]));
    let adapters = HttpAdapters::with_resolver(
        FixedEndpoint {
            protocol: Protocol::OpenaiCompatible,
            base_url: format!("http://localhost:{}", addr.port()),
            privacy_class: PrivacyClass::LocalOnly,
        },
        resolver,
    )
    .unwrap();

    let result = adapters
        .generate_observed(
            actor(),
            Uuid::new_v4(),
            "local-model",
            &turns(),
            32,
            1_798_500_000,
        )
        .await;
    assert_eq!(
        received.load(Ordering::SeqCst),
        0,
        "local_only sent bytes to a non-loopback resolved IP"
    );
    assert!(
        result.is_err(),
        "local_only accepted a non-loopback resolved IP"
    );
}

#[tokio::test]
async fn local_only_allows_verified_loopback_and_captures_headers_and_tokens() {
    let (addr, received) = spawn_byte_counter(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "anthropic-ratelimit-unified-5h-utilization: 0.35\r\nanthropic-ratelimit-unified-5h-reset: 1798509000\r\n",
        r#"{"content":[{"type":"text","text":"verified local reply"}],"usage":{"input_tokens":10,"output_tokens":6,"cache_read_input_tokens":40,"thinking_tokens":3}}"#,
    );
    let adapters = HttpAdapters::new(FixedEndpoint {
        protocol: Protocol::AnthropicSubscription,
        base_url: format!("http://localhost:{}", addr.port()),
        privacy_class: PrivacyClass::LocalOnly,
    })
    .unwrap();

    let reply = adapters
        .generate_observed(
            actor(),
            Uuid::new_v4(),
            "sub-model",
            &turns(),
            32,
            1_798_500_000,
        )
        .await
        .expect("verified loopback call should succeed");
    assert!(received.load(Ordering::SeqCst) > 0);
    assert_eq!(reply.generated.text, "verified local reply");
    assert_eq!(
        reply.generated.usage,
        Some(Usage {
            input_tokens: Some(10),
            output_tokens: Some(6),
            cached_input_tokens: Some(40),
            reasoning_tokens: Some(3),
        })
    );
    assert_eq!(reply.rate_limits.len(), 1);
    assert_eq!(reply.rate_limits[0].kind, WindowKind::FiveHour);
    assert_eq!(reply.rate_limits[0].used_pct, Some(35.0));
}

#[tokio::test]
async fn enclave_bound_refuses_cloud_labelled_route_with_zero_bytes_sent() {
    let (addr, received) = spawn_byte_counter(
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        "",
        r#"{"choices":[{"message":{"content":"cloud reply"}}]}"#,
    );
    let route_id = RouteId {
        source: RouteSource::Provider,
        id: Uuid::new_v4(),
    };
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
            id: Uuid::new_v4(),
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

    let adapters = HttpAdapters::new(FixedEndpoint {
        protocol: Protocol::OpenaiCompatible,
        base_url: format!("http://127.0.0.1:{}", addr.port()),
        privacy_class: PrivacyClass::Cloud,
    })
    .unwrap();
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
                actor(),
                receipt.chosen.route.id,
                &receipt.chosen.provider_model_id,
                &turns(),
                32,
                1_798_500_000,
            )
            .await;
    }

    assert_eq!(
        received.load(Ordering::SeqCst),
        0,
        "enclave bound sent bytes to a cloud-labelled route"
    );
    let err = decision.expect_err("enclave bound must refuse cloud-labelled route");
    for text in [serde_json::to_string(&err).unwrap(), err.to_string()] {
        let lower = text.to_ascii_lowercase();
        for forbidden in [
            "verified enclave",
            "attested enclave",
            "moss verified",
            "verified the label",
            "enclave verified",
        ] {
            assert!(
                !lower.contains(forbidden),
                "unexpected verification claim `{forbidden}` in `{text}`"
            );
        }
    }
}
