//! Ephemeral agent credentials. The server opens its sealed provider row and sends this over
//! the private runner socket. It is never part of accounts.json or an agent command line.
use serde::Deserialize;

#[derive(Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Credential {
    Subscription {
        token: String,
    },
    /// The owner's own provider, reached directly at its saved address.
    Compatible {
        key: String,
        address: String,
    },
    /// A scoped bearer for the server's local relay. The address must be loopback.
    CompatibleRelay {
        key: String,
        address: String,
    },
    ClaudeRelay {
        token: String,
        address: String,
    },
}

/// A relay address the agent may talk to: plain HTTP on a loopback host only. A remote or
/// malformed address is refused before launch, so a mislabelled route never reaches the agent.
pub fn is_loopback_relay_address(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('?')
        || authority.contains('#')
    {
        return false;
    }
    let host = if let Some(v6) = authority.strip_prefix('[') {
        let Some((host, tail)) = v6.split_once(']') else {
            return false;
        };
        if !tail.is_empty()
            && !tail
                .strip_prefix(':')
                .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        {
            return false;
        }
        host
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => {
                if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                    return false;
                }
                host
            }
            None => authority,
        }
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

impl Credential {
    /// The secret itself, for scrubbing it out of what an agent says.
    pub fn secret(&self) -> &str {
        match self {
            Self::Subscription { token } | Self::ClaudeRelay { token, .. } => token,
            Self::Compatible { key, .. } | Self::CompatibleRelay { key, .. } => key,
        }
    }

    pub fn apply(&self, spec: &mut crate::driver::LaunchSpec) -> std::io::Result<()> {
        use crate::driver::AgentKind;
        match (self, spec.kind) {
            (Self::Subscription { token }, AgentKind::Claude) => {
                spec.env
                    .push(("CLAUDE_CODE_OAUTH_TOKEN".into(), token.clone()));
                spec.env.push(("DISABLE_AUTOUPDATER".into(), "1".into()));
            }
            (Self::ClaudeRelay { token, address }, AgentKind::Claude) => {
                if !is_loopback_relay_address(address) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "relay address must be loopback HTTP",
                    ));
                }
                // The Anthropic SDK's configured-base bearer path, not the owner's OAuth
                // token. Only this account's scoped relay authorization reaches the agent.
                spec.env
                    .push(("ANTHROPIC_AUTH_TOKEN".into(), token.clone()));
                spec.env
                    .push(("ANTHROPIC_BASE_URL".into(), address.clone()));
                spec.env.push(("DISABLE_AUTOUPDATER".into(), "1".into()));
            }
            (
                Self::Compatible { key, address } | Self::CompatibleRelay { key, address },
                AgentKind::Acp,
            ) if spec.record.as_ref().is_some_and(|r| r.is_opencode()) => {
                let relayed = matches!(self, Self::CompatibleRelay { .. });
                if relayed && !is_loopback_relay_address(address) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "relay address must be loopback HTTP",
                    ));
                }
                // Pass an environment reference in the inline configuration, following
                // legacy acp-launch-credential.ts. The key is a separate environment value.
                // Merge into the launch config so the ask rules Moss set stay in place.
                let mut provider = serde_json::json!({"moss":{"npm":"@ai-sdk/openai-compatible",
                    "name":"Moss", "options":{"baseURL":format!("{}/v1", address.trim_end_matches('/').trim_end_matches("/v1")),
                    "apiKey":"{env:MOSS_AI_KEY}"}, "models":{spec.model.as_deref().unwrap_or_default():{}}}});
                if relayed {
                    // The relay answers only once the reply is whole, and OpenCode's default
                    // gives up after five minutes. Outlast the relay's nine minute limit.
                    provider["moss"]["options"]["headerTimeout"] = 570_000.into();
                }
                crate::opencode_config::update(&mut spec.env, |config| {
                    config["provider"] = provider;
                });
                spec.env.push(("MOSS_AI_KEY".into(), key.clone()));
                spec.env
                    .push(("OPENCODE_DISABLE_MODELS_FETCH".into(), "true".into()));
                if let Some(model) = &mut spec.model {
                    *model = format!("moss/{model}");
                }
            }
            _ => return Err(std::io::Error::other("credential does not match agent")),
        }
        Ok(())
    }
}

impl Drop for Credential {
    fn drop(&mut self) {
        let text = match self {
            Self::Subscription { token } | Self::ClaudeRelay { token, .. } => token,
            Self::Compatible { key, .. } | Self::CompatibleRelay { key, .. } => key,
        };
        // Keep this crate independent of the database/cipher; erase owned bytes on drop.
        unsafe { text.as_bytes_mut().fill(0) };
    }
}

/// Applied before anything an agent says crosses back to the app, including tool arguments.
pub fn scrub(value: &mut serde_json::Value, secret: &str) {
    if secret.is_empty() {
        return;
    }
    match value {
        serde_json::Value::String(text) => *text = text.replace(secret, "[hidden]"),
        serde_json::Value::Array(items) => items.iter_mut().for_each(|v| scrub(v, secret)),
        serde_json::Value::Object(items) => {
            *items = std::mem::take(items)
                .into_iter()
                .map(|(key, mut value)| {
                    scrub(&mut value, secret);
                    (key.replace(secret, "[hidden]"), value)
                })
                .collect();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shared_claude_launch_uses_only_the_local_relay_authorization() {
        let credential = super::Credential::ClaudeRelay {
            token: "local-relay-bearer".into(),
            address: "http://127.0.0.1:1".into(),
        };
        let mut spec = crate::driver::LaunchSpec {
            kind: crate::driver::AgentKind::Claude,
            record: None,
            program: "/unused".into(),
            cwd: "/unused".into(),
            env: vec![],
            model: Some("selected-model".into()),
            effort: None,
            decision_id: None,
            tools: None,
            confinement: None,
        };
        credential.apply(&mut spec).unwrap();
        assert!(spec
            .env
            .iter()
            .any(|(name, value)| name == "ANTHROPIC_AUTH_TOKEN" && value == "local-relay-bearer"));
        assert!(spec
            .env
            .iter()
            .any(|(name, _)| name == "ANTHROPIC_BASE_URL"));
        assert!(!spec
            .env
            .iter()
            .any(|(name, _)| name == "CLAUDE_CODE_OAUTH_TOKEN" || name == "ANTHROPIC_API_KEY"));
        assert!(!format!("{spec:?}").contains("local-relay-bearer"));
    }

    #[test]
    fn relay_credentials_refuse_non_loopback_addresses_before_launch() {
        for good in [
            "http://127.0.0.1:4180",
            "http://localhost:9/v1",
            "http://[::1]:4180",
        ] {
            assert!(super::is_loopback_relay_address(good), "{good}");
        }
        for bad in [
            "https://127.0.0.1:4180",
            "http://model.example:4180",
            "http://127.0.0.1@model.example:4180",
            "http://10.0.0.5:4180",
            "http://[2001:db8::1]:4180",
            "http://127.0.0.1.evil.example:4180",
        ] {
            assert!(!super::is_loopback_relay_address(bad), "{bad}");
        }
        // A path after a loopback authority is allowed; the relay listens on the origin.
        assert!(super::is_loopback_relay_address("http://127.0.0.1:4180/v1"));
        // A bare "localhost" with no port is still loopback.
        assert!(super::is_loopback_relay_address("http://localhost"));
        let mut spec = crate::driver::LaunchSpec {
            kind: crate::driver::AgentKind::Claude,
            record: None,
            program: "/unused".into(),
            cwd: "/unused".into(),
            env: vec![],
            model: Some("selected-model".into()),
            effort: None,
            decision_id: None,
            tools: None,
            confinement: None,
        };
        let remote = super::Credential::ClaudeRelay {
            token: "bearer".into(),
            address: "https://model.example".into(),
        };
        assert!(remote.apply(&mut spec).is_err());
        assert!(
            spec.env.is_empty(),
            "refused launch changed the environment"
        );

        let mut spec = crate::driver::LaunchSpec {
            kind: crate::driver::AgentKind::Acp,
            record: Some(crate::launch::built_in(crate::launch::OPENCODE).unwrap()),
            program: "/unused".into(),
            cwd: "/unused".into(),
            env: vec![],
            model: Some("m".into()),
            effort: None,
            decision_id: None,
            tools: None,
            confinement: None,
        };
        let remote = super::Credential::CompatibleRelay {
            key: "key".into(),
            address: "http://model.example:4180".into(),
        };
        assert!(remote.apply(&mut spec).is_err());
        assert!(
            spec.env.is_empty(),
            "refused launch changed the environment"
        );

        // The owner's own remote provider is not a relay and still launches.
        let direct = super::Credential::Compatible {
            key: "key".into(),
            address: "https://model.example/v1".into(),
        };
        direct.apply(&mut spec).unwrap();
        assert!(spec
            .env
            .iter()
            .any(|(name, value)| name == "OPENCODE_CONFIG_CONTENT"
                && value.contains("https://model.example/v1")));
        assert!(!spec
            .env
            .iter()
            .any(|(_, value)| value.contains("headerTimeout")));

        // A relayed reply may take longer than OpenCode waits by default.
        spec.env.clear();
        super::Credential::CompatibleRelay {
            key: "key".into(),
            address: "http://127.0.0.1:4180".into(),
        }
        .apply(&mut spec)
        .unwrap();
        assert!(spec
            .env
            .iter()
            .any(|(_, value)| value.contains("\"headerTimeout\":570000")));
    }

    #[test]
    fn an_echoed_credential_cannot_become_a_reply_or_tool_argument() {
        let mut value =
            serde_json::json!({"text":"opaque-sentinel", "args":[{"key":"opaque-sentinel"}]});
        super::scrub(&mut value, "opaque-sentinel");
        assert!(
            !value.to_string().contains("opaque-sentinel"),
            "credential echo escaped"
        );
        assert!(value.to_string().contains("[hidden]"));
    }
}
