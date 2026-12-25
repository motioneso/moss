//! Route-level chat classification metadata for "Moss acts through its own app" (F116).
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteChatClass {
    Read,
    Write,
    Destructive,
    Blocked,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteContentOrigin {
    #[default]
    Own,
    Outside,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteConsentGate {
    #[default]
    None,
    Ai,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockedReason {
    AuthSession,
    SecretBearing,
    SelfAuthority,
    PrivacyPromise,
    BinaryStream,
    CompanionProtocol,
    InternalTransport,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RouteChat {
    pub class: RouteChatClass,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_because: Option<BlockedReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<RouteContentOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent: Option<RouteConsentGate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outbound: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub covered_by: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RouteChatDefaults {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<RouteContentOrigin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent: Option<RouteConsentGate>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_chat_round_trips_and_rejects_unknown_fields() {
        let parsed: RouteChat = serde_json::from_str(
            r#"{"class":"write","title":"Set weather temperature unit","content":"own"}"#,
        )
        .expect("valid RouteChat");
        assert_eq!(parsed.class, RouteChatClass::Write);
        assert_eq!(
            parsed.title.as_deref(),
            Some("Set weather temperature unit")
        );
        assert_eq!(parsed.content, Some(RouteContentOrigin::Own));

        let unknown = serde_json::from_str::<RouteChat>(r#"{"class":"read","extra":true}"#);
        assert!(unknown.is_err(), "unknown fields must be rejected");
    }
}
