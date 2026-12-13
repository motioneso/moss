//! The one web push sender. It opens the sealed signing key and each sealed device
//! subscription, posts one message per device and reports a per-device outcome. The
//! shell's test-push route and the host push jobs both call it.

use std::collections::HashMap;

use portability::secrets::{resolve_keyring, JsonSecretCipher};
use serde_json::Value;

const SUBJECT: &str = "mailto:push@jarv1s.local";

/// What happened to one device. Carries no endpoint, key or response text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Delivered,
    /// The service says the device is gone (404/410) or the endpoint is refused by policy.
    Gone,
    /// Worth retrying: 429, 5xx, timeout or no answer.
    Temporary,
    /// Will never work: other 4xx, or keys that cannot encrypt.
    Permanent,
    /// The sealed subscription could not be opened or is missing fields.
    Unreadable,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SendError {
    NotSetUp,
    KeyUnreadable,
    Internal,
}

fn cipher(ai_env: &HashMap<String, String>, label: &str) -> Result<JsonSecretCipher, SendError> {
    let mut env = ai_env.clone();
    env.insert("NODE_ENV".into(), "production".into());
    let keyring = resolve_keyring(
        "JARVIS_AI_SECRET_KEY",
        "JARVIS_AI_SECRET_KEY_ID",
        "JARVIS_AI_SECRET_KEYS",
        "",
        &env,
    )
    .map_err(|_| SendError::NotSetUp)?;
    Ok(JsonSecretCipher::new(keyring, label))
}

fn open(cipher: &JsonSecretCipher, sealed: &Value) -> Option<serde_json::Map<String, Value>> {
    let envelope = cipher.parse_envelope(sealed).ok()?;
    cipher.decrypt_json(&envelope).ok().map(|d| d.value)
}

/// TEST ONLY. `MOSS_TEST_ONLY_PUSH_PEER=<host>=<http://127.0.0.1:port>` sends pushes whose
/// endpoint host is exactly `<host>` to a stand-in on this machine. Anything but plain http
/// on a loopback address is ignored, and a release build ignores the setting.
fn test_peer(host: &str) -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let setting = std::env::var("MOSS_TEST_ONLY_PUSH_PEER").ok()?;
    let (peer_host, target) = setting.split_once('=')?;
    let ok = peer_host == host
        && (target.starts_with("http://127.0.0.1:") || target.starts_with("http://[::1]:"));
    ok.then(|| target.trim_end_matches('/').to_string())
}

/// Posts `message` to every sealed subscription. Outcomes come back in input order.
pub async fn send(
    ai_env: &HashMap<String, String>,
    public_key: &str,
    sealed_key: &Value,
    sealed_subs: &[Value],
    message: &[u8],
) -> Result<Vec<Outcome>, SendError> {
    let key_cipher = cipher(ai_env, "push signing key")?;
    let sub_cipher = cipher(ai_env, "push subscription")?;
    let private_key = open(&key_cipher, sealed_key)
        .and_then(|v| {
            v.get("privateKey")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .ok_or(SendError::KeyUnreadable)?;
    let vapid = moss_push::Vapid {
        public_key: public_key.to_string(),
        private_key,
    };
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|_| SendError::Internal)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut out = Vec::with_capacity(sealed_subs.len());
    for sealed in sealed_subs {
        out.push(send_one(&client, &sub_cipher, &vapid, sealed, message, now).await);
    }
    Ok(out)
}

async fn send_one(
    client: &reqwest::Client,
    sub_cipher: &JsonSecretCipher,
    vapid: &moss_push::Vapid,
    sealed: &Value,
    message: &[u8],
    now: u64,
) -> Outcome {
    let Some(creds) = open(sub_cipher, sealed) else {
        return Outcome::Unreadable;
    };
    let field = |n: &str| creds.get(n).and_then(Value::as_str).map(str::to_string);
    let (Some(endpoint), Some(p256dh), Some(auth)) =
        (field("endpoint"), field("p256dh"), field("auth"))
    else {
        return Outcome::Unreadable;
    };
    let sub = moss_push::Subscription {
        endpoint,
        p256dh,
        auth,
    };
    let request = match moss_push::request(vapid, SUBJECT, &sub, message, now) {
        Ok(r) => r,
        Err(moss_push::Refused::Endpoint) => return Outcome::Gone,
        Err(_) => return Outcome::Permanent,
    };
    let mut url = request.url.clone();
    if let Some(target) = test_peer(url.host_str().unwrap_or("")) {
        match format!("{target}{}", url.path()).parse() {
            Ok(u) => url = u,
            Err(_) => return Outcome::Permanent,
        }
    }
    let reply = client
        .post(url)
        .header("Authorization", &request.authorization)
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("TTL", "60")
        .body(request.body)
        .send()
        .await;
    match reply {
        Ok(r) => match r.status().as_u16() {
            200..=299 => Outcome::Delivered,
            404 | 410 => Outcome::Gone,
            429 | 500..=599 => Outcome::Temporary,
            _ => Outcome::Permanent,
        },
        Err(_) => Outcome::Temporary,
    }
}
