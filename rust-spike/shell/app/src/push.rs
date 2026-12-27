//! Sends a web push to the signed-in owner's saved devices. The signing key and each device
//! subscription were sealed by the old app and carry over unchanged. They open under the
//! old app's current key or any retired key the import carried, so a device subscribed before
//! a key rotation keeps receiving pushes.

use std::{collections::HashMap, sync::Arc};

use axum::{extract::State, Extension, Json};
use safety_core::{access::AccessContext, error::ApiError};
use serde_json::{json, Value};

use crate::Accounts;

pub async fn send_test(
    State(data): State<Arc<Accounts>>,
    Extension(access): Extension<AccessContext>,
) -> Result<Json<Value>, ApiError> {
    let secret = crate::modules::ai_secret()
        .ok_or_else(|| ApiError::http(503, "Push is not set up on this install"))?;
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
    let (sent, skipped) = deliver(
        &crate::modules::ai_keyring_env(&secret),
        &key_row.get::<_, String>(0),
        &key_row.get::<_, Value>(1),
        &subs,
    )
    .await?;
    Ok(Json(json!({"sent": sent, "skipped": skipped})))
}

/// Opens the sealed signing key and each sealed subscription, then posts one push to each device.
/// Returns how many were sent and how many were skipped (could not be opened or refused).
pub(crate) async fn deliver(
    ai_env: &HashMap<String, String>,
    public_key: &str,
    sealed_key: &Value,
    sealed_subs: &[Value],
) -> Result<(u32, u32), ApiError> {
    use moss_host_jobs::sender::{send, Outcome, SendError};
    let message = json!({"title": "Moss", "body": "Test notification", "url": "/"}).to_string();
    let outcomes = send(
        ai_env,
        public_key,
        sealed_key,
        sealed_subs,
        message.as_bytes(),
    )
    .await
    .map_err(|e| match e {
        SendError::NotSetUp => ApiError::http(503, "Push is not set up on this install"),
        SendError::KeyUnreadable => ApiError::http(503, "The push signing key could not be opened"),
        SendError::Internal => ApiError::Internal("push client".into()),
    })?;
    let sent = outcomes
        .iter()
        .filter(|o| **o == Outcome::Delivered)
        .count() as u32;
    Ok((sent, outcomes.len() as u32 - sent))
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
        let fixture: Value = serde_json::from_slice(
            &std::fs::read(std::env::var("PHASE8_PUSH_FIXTURE").unwrap()).unwrap(),
        )
        .unwrap();
        let subs = [fixture["subscription"].clone()];
        let control = std::env::var("PHASE8_PUSH_CONTROL").ok();
        // One control swaps in a signing key the device never subscribed under. The other
        // exports without the retired key.
        let key = if control.as_deref() == Some("key") {
            "otherKey"
        } else {
            "key"
        };
        let bundle = if control.as_deref() == Some("retired") {
            "bundleWithoutRetired"
        } else {
            "bundle"
        };
        let mut payload = moss_backup::import::native_credentials(&fixture[bundle]).unwrap();
        payload["app_url"] = json!("unused");
        let secrets =
            moss_network::config::module_secrets_from_plain(&serde_json::to_vec(&payload).unwrap())
                .unwrap();
        let ai_env = crate::modules::ai_keyring_env_from(
            secrets.ai_key.as_deref().unwrap(),
            secrets.ai_key_id.as_deref(),
            secrets.ai_keys_retired.as_deref(),
        );
        let (sent, skipped) = deliver(
            &ai_env,
            fixture[key]["publicKey"].as_str().unwrap(),
            &fixture[key]["sealed"],
            &subs,
        )
        .await
        .unwrap();
        println!("PHASE8 push sent={sent} skipped={skipped}");
        assert_eq!(
            (sent, skipped),
            (1, 0),
            "the push did not reach the device (sent {sent}, skipped {skipped})"
        );
    }
}
