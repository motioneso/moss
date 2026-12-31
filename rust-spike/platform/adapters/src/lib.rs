//! HTTP protocol adapters. Credentials have no Debug/Display/Serialize implementation.
mod headers;

use async_trait::async_trait;
use moss_platform_contracts::{Actor, Error};
use moss_platform_routing::{
    router::{PrivacyClass, UnixSecs, Window},
    CapabilityTransport, Generated, Model, Turn, Usage,
};
use reqwest::{
    header::{HeaderMap, HeaderValue, AUTHORIZATION},
    Client, Url,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;
use zeroize::Zeroizing;

pub use headers::{parse_rate_limit_headers, DIRECT_PROBE_STALE_SECS};

pub struct Secret(Zeroizing<String>);
impl Secret {
    pub fn from_cipher_plaintext(value: String) -> Self {
        Self(Zeroizing::new(value))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
    OpenaiCompatible,
    Anthropic,
    AnthropicSubscription,
    Google,
    Ollama,
}

pub struct Endpoint {
    pub protocol: Protocol,
    pub base_url: String,
    pub credential: Secret,
    pub privacy_class: PrivacyClass,
}

/// Resolves a domain and port to peer socket addresses before any `LocalOnly` connection opens.
pub type HostResolver = Arc<dyn Fn(&str, u16) -> Result<Vec<SocketAddr>, Error> + Send + Sync>;

pub fn default_host_resolver() -> HostResolver {
    Arc::new(|host, port| {
        (host, port)
            .to_socket_addrs()
            .map(Iterator::collect)
            .map_err(|_| Error::Transport)
    })
}

/// Transport-level URL host guard for `LocalOnly` routes. Removing this must turn the loopback
/// negative control red.
pub fn verify_loopback_host(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if let Some(v6) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        return v6.parse::<Ipv6Addr>().is_ok_and(|ip| ip.is_loopback());
    }
    host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback())
}

/// Transport-level peer IP guard for `LocalOnly` routes. Every resolved address must be loopback;
/// removing this must turn the DNS-rebinding negative control red.
pub fn all_ips_loopback(addrs: &[SocketAddr]) -> bool {
    !addrs.is_empty() && addrs.iter().all(|addr| addr.ip().is_loopback())
}

/// Verifies `url` is loopback-only and returns `(domain, verified_addrs)` when DNS resolution is
/// required, so the caller binds its HTTP client to the exact checked addresses.
pub fn resolve_loopback_addrs(
    url: &Url,
    resolver: &HostResolver,
) -> Result<Option<(String, Vec<SocketAddr>)>, Error> {
    if !verify_loopback_host(url) {
        return Err(Error::InvalidDeclaration);
    }
    let host = url.host_str().ok_or(Error::InvalidDeclaration)?;
    let is_ip_literal = host.parse::<Ipv4Addr>().is_ok()
        || host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .and_then(|h| h.parse::<Ipv6Addr>().ok())
            .is_some();
    if is_ip_literal {
        return Ok(None);
    }
    let port = url
        .port_or_known_default()
        .ok_or(Error::InvalidDeclaration)?;
    let addrs = resolver(host, port)?;
    if !all_ips_loopback(&addrs) {
        return Err(Error::Transport);
    }
    Ok(Some((host.to_ascii_lowercase(), addrs)))
}

/// Builds a proxy-free client pinned to the verified loopback addresses of `url`.
pub fn build_local_only_client(
    url: &Url,
    timeout: Duration,
    connect_timeout: Duration,
    resolver: &HostResolver,
) -> Result<Client, Error> {
    let pinned = resolve_loopback_addrs(url, resolver)?;
    let mut builder = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .connect_timeout(connect_timeout);
    if let Some((domain, addrs)) = pinned {
        builder = builder.resolve_to_addrs(&domain, &addrs);
    }
    builder.build().map_err(|_| Error::Transport)
}

/// Implement with the safety core's cipher and actor-scoped provider lookup.
#[async_trait]
pub trait EndpointStore: Send + Sync {
    async fn for_model(&self, actor: Actor, provider: Uuid) -> Result<Endpoint, Error>;
}

/// A verified provider reply together with any rate-limit window readings observed on its headers.
#[derive(Clone, Debug)]
pub struct AdapterReply {
    pub generated: Generated,
    pub protocol: Protocol,
    pub rate_limits: Vec<Window>,
}

pub struct HttpAdapters<S> {
    store: S,
    client: Client,
    resolver: HostResolver,
}
impl<S: EndpointStore> HttpAdapters<S> {
    pub fn new(store: S) -> Result<Self, Error> {
        Self::with_resolver(store, default_host_resolver())
    }
    pub fn with_resolver(store: S, resolver: HostResolver) -> Result<Self, Error> {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(120))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| Error::Transport)?;
        Ok(Self {
            store,
            client,
            resolver,
        })
    }
    pub async fn generate_observed(
        &self,
        actor: Actor,
        provider_id: Uuid,
        provider_model_id: &str,
        messages: &[Turn],
        max: u32,
        now: UnixSecs,
    ) -> Result<AdapterReply, (Error, Vec<Window>)> {
        let endpoint = self
            .store
            .for_model(actor, provider_id)
            .await
            .map_err(|e| (e, Vec::new()))?;
        let req =
            request(&endpoint, provider_model_id, messages, max).map_err(|e| (e, Vec::new()))?;
        let client = if endpoint.privacy_class == PrivacyClass::LocalOnly {
            build_local_only_client(
                &req.url,
                Duration::from_secs(120),
                Duration::from_secs(10),
                &self.resolver,
            )
            .map_err(|e| (e, Vec::new()))?
        } else {
            self.client.clone()
        };
        let mut response = client
            .post(req.url)
            .headers(req.headers)
            .json(&req.body)
            .send()
            .await
            .map_err(|_| (Error::Transport, Vec::new()))?;
        let status = response.status().as_u16();
        let rate_limits = parse_rate_limit_headers(response.headers(), status, now);
        if !response.status().is_success() {
            return Err((Error::Transport, rate_limits));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| (Error::Transport, rate_limits.clone()))?
        {
            if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
                return Err((Error::Transport, rate_limits));
            }
            bytes.extend_from_slice(&chunk);
        }
        let value: Value =
            serde_json::from_slice(&bytes).map_err(|_| (Error::Transport, rate_limits.clone()))?;
        let generated = guarded_reply(&endpoint, &value).map_err(|e| (e, rate_limits.clone()))?;
        Ok(AdapterReply {
            generated,
            protocol: endpoint.protocol,
            rate_limits,
        })
    }
}

struct Request {
    url: Url,
    headers: HeaderMap,
    body: Value,
}
fn request(
    endpoint: &Endpoint,
    model: &str,
    messages: &[Turn],
    max: u32,
) -> Result<Request, Error> {
    if max == 0 || max > 1_000_000 || messages.len() > 1024 {
        return Err(Error::InvalidPayload);
    }
    let normalized = endpoint
        .base_url
        .trim()
        .trim_end_matches('/')
        .trim_end_matches("/v1")
        .trim_end_matches('/');
    let normalized = if normalized.is_empty() {
        match endpoint.protocol {
            Protocol::Anthropic | Protocol::AnthropicSubscription => "https://api.anthropic.com",
            Protocol::OpenaiCompatible => "https://api.openai.com",
            Protocol::Google => "https://generativelanguage.googleapis.com",
            _ => return Err(Error::InvalidDeclaration),
        }
    } else {
        normalized
    };
    let base = Url::parse(normalized).map_err(|_| Error::InvalidDeclaration)?;
    if !matches!(base.scheme(), "http" | "https")
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
    {
        return Err(Error::InvalidDeclaration);
    }
    let mut headers = HeaderMap::new();
    let mut set_secret = |name: &'static str, value: String| -> Result<(), Error> {
        let mut value = HeaderValue::from_str(&value).map_err(|_| Error::Transport)?;
        value.set_sensitive(true);
        headers.insert(name, value);
        Ok(())
    };
    let key = endpoint.credential.0.as_str();
    let (path, body) = match endpoint.protocol {
        Protocol::OpenaiCompatible => {
            set_secret(AUTHORIZATION.as_str(), format!("Bearer {key}"))?;
            (
                "v1/chat/completions".to_owned(),
                json!({"model":model,"messages":messages,"max_tokens":max}),
            )
        }
        Protocol::Anthropic | Protocol::AnthropicSubscription => {
            if matches!(endpoint.protocol, Protocol::AnthropicSubscription) {
                set_secret(AUTHORIZATION.as_str(), format!("Bearer {key}"))?;
                headers.insert(
                    "anthropic-beta",
                    HeaderValue::from_static("oauth-2025-04-20"),
                );
            } else {
                set_secret("x-api-key", key.to_owned())?;
            }
            headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
            (
                "v1/messages".to_owned(),
                json!({"model":model,"max_tokens":max,"messages":messages}),
            )
        }
        Protocol::Google => {
            set_secret("x-goog-api-key", key.to_owned())?;
            let mut path = base.clone();
            path.path_segments_mut()
                .map_err(|_| Error::InvalidDeclaration)?
                .pop_if_empty()
                .push("v1beta")
                .push("models")
                .push(&format!("{model}:generateContent"));
            let contents: Vec<_> = messages
                .iter()
                .map(|m| {
                    json!({
                        "role": match m.role {
                            moss_platform_routing::TurnRole::Assistant => "model",
                            _ => "user",
                        },
                        "parts": [{"text": m.content}],
                    })
                })
                .collect();
            return Ok(Request {
                url: path,
                headers,
                body: json!({"contents":contents,"generationConfig":{"maxOutputTokens":max}}),
            });
        }
        Protocol::Ollama => {
            if !key.is_empty() {
                set_secret(AUTHORIZATION.as_str(), format!("Bearer {key}"))?;
            }
            (
                "api/chat".to_owned(),
                json!({"model":model,"messages":messages,"stream":false,"options":{"num_predict":max}}),
            )
        }
    };
    let url =
        Url::parse(&format!("{}/{path}", normalized)).map_err(|_| Error::InvalidDeclaration)?;
    Ok(Request { url, headers, body })
}

pub fn extract(protocol: Protocol, value: &Value) -> Result<Generated, Error> {
    let text = match protocol {
        Protocol::OpenaiCompatible => value
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(str::to_owned),
        Protocol::Anthropic | Protocol::AnthropicSubscription => {
            value.get("content").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter(|v| v["type"] == "text")
                    .filter_map(|v| v["text"].as_str())
                    .collect::<String>()
            })
        }
        Protocol::Google => value
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(Value::as_str)
            .map(str::to_owned),
        Protocol::Ollama => value
            .pointer("/message/content")
            .and_then(Value::as_str)
            .map(str::to_owned),
    };
    let text = text.filter(|s| !s.is_empty()).ok_or(Error::Transport)?;
    Ok(Generated {
        text,
        usage: usage_of(protocol, value),
    })
}

fn count(value: &Value, pointer: &str) -> Option<u32> {
    value
        .pointer(pointer)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
}

/// Counts as the provider reported them. A reply with no token counts present has no usage.
fn usage_of(protocol: Protocol, value: &Value) -> Option<Usage> {
    let usage = match protocol {
        Protocol::OpenaiCompatible => Usage {
            input_tokens: count(value, "/usage/prompt_tokens"),
            output_tokens: count(value, "/usage/completion_tokens"),
            cached_input_tokens: count(value, "/usage/prompt_tokens_details/cached_tokens")
                .or_else(|| count(value, "/usage/prompt_cache_hit_tokens")),
            reasoning_tokens: count(value, "/usage/completion_tokens_details/reasoning_tokens"),
        },
        Protocol::Anthropic | Protocol::AnthropicSubscription => Usage {
            input_tokens: count(value, "/usage/input_tokens"),
            output_tokens: count(value, "/usage/output_tokens"),
            cached_input_tokens: count(value, "/usage/cache_read_input_tokens"),
            reasoning_tokens: count(value, "/usage/reasoning_tokens")
                .or_else(|| count(value, "/usage/thinking_tokens")),
        },
        Protocol::Google => Usage {
            input_tokens: count(value, "/usageMetadata/promptTokenCount"),
            output_tokens: count(value, "/usageMetadata/candidatesTokenCount"),
            cached_input_tokens: count(value, "/usageMetadata/cachedContentTokenCount"),
            reasoning_tokens: count(value, "/usageMetadata/thoughtsTokenCount"),
        },
        Protocol::Ollama => Usage {
            input_tokens: count(value, "/prompt_eval_count"),
            output_tokens: count(value, "/eval_count"),
            cached_input_tokens: count(value, "/prompt_cache_tokens")
                .or_else(|| count(value, "/usage/prompt_tokens_details/cached_tokens")),
            reasoning_tokens: count(value, "/reasoning_eval_count")
                .or_else(|| count(value, "/usage/completion_tokens_details/reasoning_tokens")),
        },
    };
    (usage.input_tokens.is_some()
        || usage.output_tokens.is_some()
        || usage.cached_input_tokens.is_some()
        || usage.reasoning_tokens.is_some())
    .then_some(usage)
}

fn unix_now() -> UnixSecs {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as UnixSecs)
}

#[async_trait]
impl<S: EndpointStore> CapabilityTransport for HttpAdapters<S> {
    async fn generate(
        &self,
        actor: Actor,
        model: &Model,
        messages: &[Turn],
        max: u32,
    ) -> Result<String, Error> {
        self.generate_counted(actor, model, messages, max)
            .await
            .map(|g| g.text)
    }
    async fn generate_counted(
        &self,
        actor: Actor,
        model: &Model,
        messages: &[Turn],
        max: u32,
    ) -> Result<Generated, Error> {
        self.generate_observed(
            actor,
            model.provider_id,
            &model.provider_model_id,
            messages,
            max,
            unix_now(),
        )
        .await
        .map(|reply| reply.generated)
        .map_err(|(err, _)| err)
    }
}

fn guarded_reply(endpoint: &Endpoint, value: &Value) -> Result<Generated, Error> {
    let generated = extract(endpoint.protocol, value)?;
    let key = endpoint.credential.0.as_str();
    if !key.is_empty() && generated.text.contains(key) {
        return Err(Error::Transport);
    }
    Ok(generated)
}

#[cfg(test)]
mod usage_tests {
    use super::*;
    use headers::parse_rfc3339_secs;
    use moss_platform_routing::router::WindowKind;

    type CountedReply = (String, Option<(Option<u32>, Option<u32>)>);

    fn counts(p: Protocol, v: Value) -> CountedReply {
        let g = extract(p, &v).unwrap();
        (g.text, g.usage.map(|u| (u.input_tokens, u.output_tokens)))
    }

    #[test]
    fn a_provider_cannot_echo_its_credential_into_a_module_result() {
        let endpoint = Endpoint {
            protocol: Protocol::OpenaiCompatible,
            base_url: "http://localhost".into(),
            credential: Secret::from_cipher_plaintext("provider-echo-sentinel".into()),
            privacy_class: PrivacyClass::LocalOnly,
        };
        assert!(
            guarded_reply(
                &endpoint,
                &json!({"choices":[{"message":{"content":"provider-echo-sentinel"}}]})
            )
            .is_err(),
            "provider credential escaped into a module result"
        );
        assert_eq!(
            guarded_reply(
                &endpoint,
                &json!({"choices":[{"message":{"content":"hello"}}]})
            )
            .unwrap()
            .text,
            "hello"
        );
    }

    #[test]
    fn subscription_auth_uses_a_sensitive_bearer_header() {
        let endpoint = Endpoint {
            protocol: Protocol::AnthropicSubscription,
            base_url: "http://localhost".into(),
            credential: Secret::from_cipher_plaintext("subscription-sentinel".into()),
            privacy_class: PrivacyClass::Cloud,
        };
        let request = request(&endpoint, "discovered-model", &[], 64).unwrap();
        assert_eq!(
            request.headers[AUTHORIZATION],
            "Bearer subscription-sentinel"
        );
        assert!(request.headers[AUTHORIZATION].is_sensitive());
        assert!(!request.headers.contains_key("x-api-key"));
        assert!(!request.body.to_string().contains("subscription-sentinel"));
    }

    #[test]
    fn openai_reply_carries_counts_including_cached_and_reasoning() {
        let v = json!({
            "choices": [{"message": {"content": "hi"}}],
            "usage": {
                "prompt_tokens": 25,
                "completion_tokens": 14,
                "prompt_tokens_details": {"cached_tokens": 20},
                "completion_tokens_details": {"reasoning_tokens": 9}
            }
        });
        let g = extract(Protocol::OpenaiCompatible, &v).unwrap();
        assert_eq!(g.text, "hi");
        assert_eq!(
            g.usage,
            Some(Usage {
                input_tokens: Some(25),
                output_tokens: Some(14),
                cached_input_tokens: Some(20),
                reasoning_tokens: Some(9),
            })
        );
        let v = json!({"choices":[{"message":{"content":"hi"}}]});
        assert_eq!(counts(Protocol::OpenaiCompatible, v), ("hi".into(), None));
    }

    #[test]
    fn anthropic_reply_carries_counts_including_cache_reads() {
        let v = json!({
            "content": [{"type": "text", "text": "hi"}],
            "usage": {
                "input_tokens": 7,
                "output_tokens": 12,
                "cache_read_input_tokens": 50,
                "thinking_tokens": 4
            }
        });
        let g = extract(Protocol::Anthropic, &v).unwrap();
        assert_eq!(
            g.usage,
            Some(Usage {
                input_tokens: Some(7),
                output_tokens: Some(12),
                cached_input_tokens: Some(50),
                reasoning_tokens: Some(4),
            })
        );
        let v = json!({"content":[{"type":"text","text":"hi"}]});
        assert_eq!(counts(Protocol::Anthropic, v), ("hi".into(), None));
    }

    #[test]
    fn google_reply_carries_counts_including_cached_and_thoughts() {
        let v = json!({
            "candidates": [{"content": {"parts": [{"text": "hi"}]}}],
            "usageMetadata": {
                "promptTokenCount": 30,
                "candidatesTokenCount": 5,
                "cachedContentTokenCount": 18,
                "thoughtsTokenCount": 11
            }
        });
        let g = extract(Protocol::Google, &v).unwrap();
        assert_eq!(
            g.usage,
            Some(Usage {
                input_tokens: Some(30),
                output_tokens: Some(5),
                cached_input_tokens: Some(18),
                reasoning_tokens: Some(11),
            })
        );
        let v = json!({"candidates":[{"content":{"parts":[{"text":"hi"}]}}]});
        assert_eq!(counts(Protocol::Google, v), ("hi".into(), None));
    }

    #[test]
    fn ollama_reply_carries_counts() {
        let v = json!({"message":{"content":"hi"},"prompt_eval_count":5,"eval_count":6});
        assert_eq!(
            counts(Protocol::Ollama, v),
            ("hi".into(), Some((Some(5), Some(6))))
        );
        let v = json!({"message":{"content":"hi"}});
        assert_eq!(counts(Protocol::Ollama, v), ("hi".into(), None));
    }

    #[test]
    fn one_side_only_keeps_the_other_none() {
        let v = json!({"choices":[{"message":{"content":"hi"}}],"usage":{"prompt_tokens":3}});
        assert_eq!(
            counts(Protocol::OpenaiCompatible, v),
            ("hi".into(), Some((Some(3), None)))
        );
    }

    #[test]
    fn rate_limit_headers_parse_across_unified_rfc3339_durations_and_429() {
        let now = 1_798_500_000_i64;
        let mut h = HeaderMap::new();
        h.insert(
            "anthropic-ratelimit-unified-5h-utilization",
            HeaderValue::from_static("0.4"),
        );
        h.insert(
            "anthropic-ratelimit-unified-5h-reset",
            HeaderValue::from_str(&(now + 9_000).to_string()).unwrap(),
        );
        h.insert(
            "anthropic-ratelimit-unified-7d-utilization",
            HeaderValue::from_static("0.25"),
        );
        h.insert(
            "anthropic-ratelimit-unified-7d-reset",
            HeaderValue::from_str(&(now + 3 * 86_400).to_string()).unwrap(),
        );
        let windows = parse_rate_limit_headers(&h, 200, now);
        assert_eq!(windows.len(), 2);
        let five = windows
            .iter()
            .find(|w| w.kind == WindowKind::FiveHour)
            .unwrap();
        assert_eq!(five.used_pct, Some(40.0));
        assert_eq!(five.elapsed_pct, Some(50.0));
        assert_eq!(five.reset_at, Some(now + 9_000));

        let mut h2 = HeaderMap::new();
        h2.insert(
            "x-ratelimit-limit-requests",
            HeaderValue::from_static("100"),
        );
        h2.insert(
            "x-ratelimit-remaining-requests",
            HeaderValue::from_static("80"),
        );
        h2.insert(
            "x-ratelimit-reset-requests",
            HeaderValue::from_static("6m0s"),
        );
        h2.insert("x-ratelimit-limit-tokens", HeaderValue::from_static("1000"));
        h2.insert(
            "x-ratelimit-remaining-tokens",
            HeaderValue::from_static("100"),
        );
        h2.insert(
            "x-ratelimit-reset-tokens",
            HeaderValue::from_static("1h30m"),
        );
        let w2 = parse_rate_limit_headers(&h2, 200, now);
        assert_eq!(w2.len(), 1);
        assert_eq!(w2[0].kind, WindowKind::FiveHour);
        assert_eq!(w2[0].used_pct, Some(90.0));
        assert_eq!(w2[0].reset_at, Some(now + 5_400));

        let mut h3 = HeaderMap::new();
        h3.insert(
            "anthropic-ratelimit-requests-limit",
            HeaderValue::from_static("50"),
        );
        h3.insert(
            "anthropic-ratelimit-requests-remaining",
            HeaderValue::from_static("5"),
        );
        h3.insert(
            "anthropic-ratelimit-requests-reset",
            HeaderValue::from_static("2026-12-29T12:00:00Z"),
        );
        let ts = parse_rfc3339_secs("2026-12-29T12:00:00Z").unwrap();
        assert!(parse_rfc3339_secs("2026-12-29T-1:00:00Z").is_none());
        assert!(parse_rfc3339_secs("2026-12-29T12:00:00+-1:00").is_none());
        assert!(parse_rfc3339_secs("2026-12-29T+12:00:00Z").is_none());
        assert!(parse_rfc3339_secs("+2026-12-29T12:00:00Z").is_none());
        let w3 = parse_rate_limit_headers(&h3, 200, ts - 43_200);
        assert_eq!(w3[0].kind, WindowKind::Daily);
        assert_eq!(w3[0].used_pct, Some(90.0));
        assert_eq!(w3[0].elapsed_pct, Some(50.0));

        let mut h4 = HeaderMap::new();
        h4.insert("retry-after", HeaderValue::from_static("120"));
        let w4 = parse_rate_limit_headers(&h4, 429, now);
        assert_eq!(w4.len(), 1);
        assert_eq!(w4[0].used_pct, Some(100.0));
        assert_eq!(w4[0].reset_at, Some(now + 120));
    }
}
