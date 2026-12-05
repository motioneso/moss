//! Sends a web push to the signed-in owner's saved devices. The signing key and each device
//! subscription were sealed by the old app and carry over unchanged. They open under the
//! old app's current key or any retired key the import carried, so a device subscribed before
//! a key rotation keeps receiving pushes.

use std::{collections::HashMap, sync::Arc};

use axum::{extract::State, Extension, Json};
use portability::secrets::{resolve_keyring, JsonSecretCipher};
use safety_core::{access::AccessContext, error::ApiError};
use serde_json::{json, Value};

use crate::Accounts;

const SUBJECT: &str = "mailto:push@jarv1s.local";

fn cipher(ai_env: &HashMap<String, String>, label: &str) -> Result<JsonSecretCipher, ApiError> {
    let mut env = ai_env.clone();
    env.insert("NODE_ENV".into(), "production".into());
    let keyring = resolve_keyring("JARVIS_AI_SECRET_KEY", "JARVIS_AI_SECRET_KEY_ID", "JARVIS_AI_SECRET_KEYS", "", &env)
        .map_err(|_| ApiError::http(503, "Push is not set up on this install"))?;
    Ok(JsonSecretCipher::new(keyring, label))
}

fn open(cipher: &JsonSecretCipher, sealed: &Value) -> Option<serde_json::Map<String, Value>> {
    let envelope = cipher.parse_envelope(sealed).ok()?;
    cipher.decrypt_json(&envelope).ok().map(|d| d.value)
}

/// TEST ONLY. `MOSS_TEST_ONLY_PUSH_PEER=<host>=<http://127.0.0.1:port>` sends pushes whose
/// endpoint host is exactly `<host>` to a stand-in on this machine. Anything but plain http
/// on a loopback address is ignored.
fn test_peer(host: &str) -> Option<String> {
    // Refused in a release build, like the other test-only settings.
    if !cfg!(debug_assertions) {
        return None;
    }
    let setting = std::env::var("MOSS_TEST_ONLY_PUSH_PEER").ok()?;
    let (peer_host, target) = setting.split_once('=')?;
    let ok = peer_host == host
        && (target.starts_with("http://127.0.0.1:") || target.starts_with("http://[::1]:"));
    ok.then(|| target.trim_end_matches('/').to_string())
}

pub async fn send_test(
    State(data): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
) -> Result<Json<Value>, ApiError> {
    let secret = crate::modules::ai_secret().ok_or_else(|| ApiError::http(503, "Push is not set up on this install"))?;
    let cx = safety_core::db::DataContext::open(&data.platform.app, &access).await?;
    let key_row = cx
        .db()
        .query_opt("SELECT public_key, private_key_ciphertext FROM app.push_signing_key WHERE id='default'", &[])
        .await?;
    let subs = cx
        .db()
        .query(
            "SELECT credentials_ciphertext FROM app.push_subscriptions WHERE owner_user_id=$1 AND disabled_at IS NULL",
            &[&access.actor_user_id()],
        )
        .await?;
    cx.commit().await?;

    let Some(key_row) = key_row else {
        return Ok(Json(json!({"sent": 0, "skipped": 0})));
    };
    let subs: Vec<Value> = subs.iter().map(|row| row.get::<_, Value>(0)).collect();
    let (sent, skipped) = deliver(&crate::modules::ai_keyring_env(&secret), &key_row.get::<_, String>(0), &key_row.get::<_, Value>(1), &subs).await?;
    Ok(Json(json!({"sent": sent, "skipped": skipped})))
}

/// Opens the sealed signing key and each sealed subscription, then posts one push to each device.
/// Returns how many were sent and how many were skipped (could not be opened or refused).
pub(crate) async fn deliver(ai_env: &HashMap<String, String>, public_key: &str, sealed_key: &Value, sealed_subs: &[Value]) -> Result<(u32, u32), ApiError> {
    let key_cipher = cipher(ai_env, "push signing key")?;
    let sub_cipher = cipher(ai_env, "push subscription")?;
    let private_key = open(&key_cipher, sealed_key)
        .and_then(|v| v.get("privateKey").and_then(Value::as_str).map(str::to_string))
        .ok_or_else(|| ApiError::http(503, "The push signing key could not be opened"))?;
    let vapid = moss_push::Vapid { public_key: public_key.to_string(), private_key };
    let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(std::time::Duration::from_secs(15)).build().map_err(|e| ApiError::Internal(e.to_string()))?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let message = json!({"title": "Moss", "body": "Test notification", "url": "/"}).to_string();
    let (mut sent, mut skipped) = (0u32, 0u32);
    for sealed in sealed_subs {
        let Some(creds) = open(&sub_cipher, sealed) else { skipped += 1; continue };
        let field = |n: &str| creds.get(n).and_then(Value::as_str).map(str::to_string);
        let (Some(endpoint), Some(p256dh), Some(auth)) = (field("endpoint"), field("p256dh"), field("auth")) else { skipped += 1; continue };
        let sub = moss_push::Subscription { endpoint, p256dh, auth };
        let Ok(request) = moss_push::request(&vapid, SUBJECT, &sub, message.as_bytes(), now) else { skipped += 1; continue };
        let mut url = request.url.clone();
        if let Some(target) = test_peer(url.host_str().unwrap_or("")) {
            url = format!("{target}{}", url.path()).parse().map_err(|_| ApiError::http(500, "Bad test peer"))?;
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
            Ok(r) if r.status().is_success() => sent += 1,
            Ok(r) => {
                eprintln!("push refused by the service: {}", r.status());
                skipped += 1;
            }
            Err(e) => {
                eprintln!("push could not be delivered: {}", e.without_url());
                skipped += 1;
            }
        }
    }
    Ok((sent, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run only by the push proof: it holds a signing key and a subscription sealed by the old
    /// app's own code, the old app's credential bundle after a key rotation, and a stand-in push
    /// service on this machine that checks what arrives. The keys come through the real import
    /// step and the real credential reader, never straight from the fixture.
    #[tokio::test]
    #[ignore]
    async fn phase8_push_reaches_a_device_subscribed_before_the_move() {
        let fixture: Value = serde_json::from_slice(&std::fs::read(std::env::var("PHASE8_PUSH_FIXTURE").unwrap()).unwrap()).unwrap();
        let subs = [fixture["subscription"].clone()];
        let control = std::env::var("PHASE8_PUSH_CONTROL").ok();
        // One control swaps in a signing key the device never subscribed under. The other
        // exports without the retired key.
        let key = if control.as_deref() == Some("key") { "otherKey" } else { "key" };
        let bundle = if control.as_deref() == Some("retired") { "bundleWithoutRetired" } else { "bundle" };
        let mut payload = moss_backup::import::native_credentials(&fixture[bundle]).unwrap();
        payload["app_url"] = json!("unused");
        let secrets = moss_network::config::module_secrets_from_plain(&serde_json::to_vec(&payload).unwrap()).unwrap();
        let ai_env = crate::modules::ai_keyring_env_from(secrets.ai_key.as_deref().unwrap(), secrets.ai_key_id.as_deref(), secrets.ai_keys_retired.as_deref());
        let (sent, skipped) = deliver(&ai_env, fixture[key]["publicKey"].as_str().unwrap(), &fixture[key]["sealed"], &subs).await.unwrap();
        println!("PHASE8 push sent={sent} skipped={skipped}");
        assert_eq!((sent, skipped), (1, 0), "the push did not reach the device (sent {sent}, skipped {skipped})");
    }
}
