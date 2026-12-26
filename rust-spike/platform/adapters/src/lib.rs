//! HTTP protocol adapters. Credentials have no Debug/Display/Serialize implementation.
use async_trait::async_trait;
use moss_platform_contracts::{Actor, Error};
use moss_platform_routing::{CapabilityTransport, Generated, Model, Turn, Usage};
use reqwest::{
    header::{HeaderMap, HeaderValue, AUTHORIZATION, USER_AGENT},
    Client, Url,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
use uuid::Uuid;
use zeroize::Zeroizing;

pub struct Secret(Zeroizing<String>);
impl Secret {
    pub fn from_cipher_plaintext(value: String) -> Self {
        Self(Zeroizing::new(value))
    }
}
#[derive(Clone, Copy, Serialize, Deserialize)]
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
}
/// Implement with the safety core's cipher and actor-scoped provider lookup.
#[async_trait]
pub trait EndpointStore: Send + Sync {
    async fn for_model(&self, actor: Actor, provider: Uuid) -> Result<Endpoint, Error>;
}
pub struct HttpAdapters<S> {
    store: S,
    client: Client,
}
impl<S: EndpointStore> HttpAdapters<S> {
    pub fn new(store: S) -> Result<Self, Error> {
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(120))
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| Error::Transport)?;
        Ok(Self { store, client })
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
            // Some gateways (OpenCode Go) refuse inference without a conversation id and a
            // client name. Other compatible services ignore both.
            let session = format!("ses_{}", Uuid::new_v4().simple());
            headers.insert(
                "x-opencode-session",
                HeaderValue::from_str(&session).map_err(|_| Error::Transport)?,
            );
            headers.insert(USER_AGENT, HeaderValue::from_static("moss"));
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
            let contents:Vec<_>=messages.iter().map(|m|json!({"role":match m.role {moss_platform_routing::TurnRole::Assistant=>"model",_=>"user"},"parts":[{"text":m.content}]})).collect();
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
/// Counts as the provider reported them. A reply with neither side present has no usage.
fn usage_of(protocol: Protocol, value: &Value) -> Option<Usage> {
    let (input, output) = match protocol {
        Protocol::OpenaiCompatible => ("/usage/prompt_tokens", "/usage/completion_tokens"),
        Protocol::Anthropic | Protocol::AnthropicSubscription => {
            ("/usage/input_tokens", "/usage/output_tokens")
        }
        Protocol::Google => (
            "/usageMetadata/promptTokenCount",
            "/usageMetadata/candidatesTokenCount",
        ),
        Protocol::Ollama => ("/prompt_eval_count", "/eval_count"),
    };
    let usage = Usage {
        input_tokens: count(value, input),
        output_tokens: count(value, output),
    };
    (usage.input_tokens.is_some() || usage.output_tokens.is_some()).then_some(usage)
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
        let endpoint = self.store.for_model(actor, model.provider_id).await?;
        let request = request(&endpoint, &model.provider_model_id, messages, max)?;
        let mut response = self
            .client
            .post(request.url)
            .headers(request.headers)
            .json(&request.body)
            .send()
            .await
            .map_err(|_| Error::Transport)?;
        if !response.status().is_success() {
            return Err(Error::Transport);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Transport)? {
            if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
                return Err(Error::Transport);
            }
            bytes.extend_from_slice(&chunk);
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Transport)?;
        guarded_reply(&endpoint, &value)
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
    fn openai_reply_carries_counts() {
        let v = json!({"choices":[{"message":{"content":"hi"}}],"usage":{"prompt_tokens":11,"completion_tokens":4}});
        assert_eq!(
            counts(Protocol::OpenaiCompatible, v),
            ("hi".into(), Some((Some(11), Some(4))))
        );
        let v = json!({"choices":[{"message":{"content":"hi"}}]});
        assert_eq!(counts(Protocol::OpenaiCompatible, v), ("hi".into(), None));
    }
    #[test]
    fn anthropic_reply_carries_counts() {
        let v = json!({"content":[{"type":"text","text":"hi"}],"usage":{"input_tokens":7,"output_tokens":2}});
        assert_eq!(
            counts(Protocol::Anthropic, v),
            ("hi".into(), Some((Some(7), Some(2))))
        );
        let v = json!({"content":[{"type":"text","text":"hi"}]});
        assert_eq!(counts(Protocol::Anthropic, v), ("hi".into(), None));
    }
    #[test]
    fn google_reply_carries_counts() {
        let v = json!({"candidates":[{"content":{"parts":[{"text":"hi"}]}}],"usageMetadata":{"promptTokenCount":9,"candidatesTokenCount":3}});
        assert_eq!(
            counts(Protocol::Google, v),
            ("hi".into(), Some((Some(9), Some(3))))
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
}

#[cfg(test)]
mod session_header_tests {
    use super::*;
    use std::io::{Read, Write};

    struct Stub(String);
    #[async_trait]
    impl EndpointStore for Stub {
        async fn for_model(&self, _: Actor, _: Uuid) -> Result<Endpoint, Error> {
            Ok(Endpoint {
                protocol: Protocol::OpenaiCompatible,
                base_url: self.0.clone(),
                credential: Secret::from_cipher_plaintext("key".to_owned()),
            })
        }
    }

    /// Replays OpenCode Go, which answers 400 MissingSessionID without the header.
    fn gateway() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            let mut byte = [0];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                head.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&head).to_lowercase();
            let length = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .map_or(0, |v| v.parse().unwrap());
            stream.read_exact(&mut vec![0; length]).unwrap();
            let (status, body) =
                if head.contains("x-opencode-session: ses_") && head.contains("user-agent: moss") {
                    ("200 OK", r#"{"choices":[{"message":{"content":"OK"}}]}"#)
                } else {
                    (
                        "400 Bad Request",
                        r#"{"error":{"type":"MissingSessionID"}}"#,
                    )
                };
            write!(
                stream,
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        address
    }

    #[tokio::test]
    async fn compatible_requests_carry_a_conversation_id() {
        let actor = Actor::from_authenticated_session(Uuid::new_v4(), Uuid::new_v4());
        let model: Model = serde_json::from_value(json!({
            "id": Uuid::new_v4(), "providerId": Uuid::new_v4(), "providerModelId": "go-model",
            "capabilities": [], "tier": "economy", "active": true, "providerActive": true,
            "assistant": true, "automaticEligible": true, "defaultSentinel": false,
            "sharedTranscriptionEligible": false, "voiceEndpoint": false,
            "releasedAt": null, "createdAt": ""
        }))
        .unwrap();
        let transport = HttpAdapters::new(Stub(gateway())).unwrap();
        let reply = transport.generate(actor, &model, &[], 64).await;
        assert_eq!(reply.ok().as_deref(), Some("OK"));
    }
}
