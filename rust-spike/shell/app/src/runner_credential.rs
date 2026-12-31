//! Opens the selected provider under its requesting actor and configures only that runner
//! account. No credential is written to the runner configuration file.
use safety_core::diag;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
    secret::SecretCipher,
};
use serde_json::{json, Value};
use std::path::Path;

pub async fn sync(
    db: &Database,
    root: &Path,
    access: &AccessContext,
    choice: &crate::runner_config::Choice,
) -> anyhow::Result<()> {
    let Some(provider) = choice.provider else {
        return Ok(());
    };
    let cx = DataContext::open(db, access)
        .await
        .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    let row=cx.db().query_opt("SELECT encrypted_credential,base_url,auth_method,owner_user_id FROM app.ai_provider_configs WHERE id=$1 AND status='active'",&[&provider]).await?.ok_or_else(||anyhow::anyhow!("Provider unavailable"))?;
    let stored: Value = row.get(0);
    let address: Option<String> = row.get(1);
    let auth: String = row.get(2);
    cx.commit()
        .await
        .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    let owner: uuid::Uuid = row.get(3);
    let cipher = cipher(root).ok();
    let private_bound = choice.privacy_class != moss_platform_routing::router::PrivacyClass::Cloud;
    if choice.kind == "codex" {
        anyhow::ensure!(
            !private_bound,
            "This agent connects directly to its vendor and cannot run under a local-only or enclave privacy bound"
        );
        // Explicit shared-login exception: members can read their copy (Ben, 2026-12-09).
        // Refresh promotion checks signed identity/issue time; no raw login enters this socket.
        crate::codex_shared::sync(root, owner, access.actor_user_id()).await?;
        send(root, &access.actor_user_id().to_string(), Value::Null).await?;
        noted(choice, "shared-login", false);
        return Ok(());
    }
    if owner != access.actor_user_id() || private_bound {
        // Shared members and every LocalOnly/Enclave compatible spawn go through the loopback
        // relay. The server opens the key and enforces loopback transport on each request.
        anyhow::ensure!(
            !needs_sign_in(&auth, &stored, cipher.as_ref()),
            "Shared imported sign-in must be reconnected by its owner"
        );
        let credential = crate::runner_relay::credential(db, root, access, choice).await?;
        let token = !credential.is_null();
        send(root, &access.actor_user_id().to_string(), credential).await?;
        noted(
            choice,
            if owner == access.actor_user_id() {
                "private-relay"
            } else {
                "relay"
            },
            token,
        );
        return Ok(());
    }
    let credential = open_credential(
        owner,
        access.actor_user_id(),
        choice,
        stored,
        address,
        &auth,
        cipher.as_ref(),
    )?;
    let token = !credential.is_null();
    send(root, &access.actor_user_id().to_string(), credential).await?;
    noted(choice, "owner", token);
    Ok(())
}

/// Logs how the chat agent was set up, never the credential itself.
fn noted(choice: &crate::runner_config::Choice, path: &str, token: bool) {
    diag::note(
        "chat-agent",
        "credential-sent",
        &[
            ("agent", choice.kind),
            ("path", path),
            ("token", if token { "present" } else { "absent" }),
        ],
    );
}

pub(crate) fn cipher(root: &Path) -> anyhow::Result<SecretCipher> {
    let key = crate::modules::ai_secret()
        .or_else(|| {
            root.parent()
                .and_then(|p| crate::modules::read_settings(&p.join("modules.json")).ok())
                .and_then(|s| s.ai_key)
        })
        .ok_or_else(|| anyhow::anyhow!("Cipher unavailable"))?;
    SecretCipher::ai(&crate::modules::ai_keyring_env(&key))
        .map_err(|_| anyhow::anyhow!("Cipher unavailable"))
}

/// Subscription rows are connected only when the current cipher opens a nonempty key.
/// Old TypeScript rows seal a boolean {cli:true} marker, which SecretFields cannot open.
pub(crate) fn needs_sign_in(auth: &str, stored: &Value, cipher: Option<&SecretCipher>) -> bool {
    auth == "cli"
        && !cipher
            .and_then(|cipher| cipher.open(stored).ok())
            .and_then(|fields| {
                fields
                    .get("apiKey")
                    .map(|key| !key.expose_secret().is_empty())
            })
            .unwrap_or(false)
}

fn open_credential(
    owner: uuid::Uuid,
    actor: uuid::Uuid,
    choice: &crate::runner_config::Choice,
    stored: Value,
    address: Option<String>,
    auth: &str,
    cipher: Option<&SecretCipher>,
) -> anyhow::Result<Value> {
    anyhow::ensure!(owner == actor, "Provider belongs to another account");
    let credential = if needs_sign_in(auth, &stored, cipher) {
        // Imported subscription markers (including sealed {cli:true}) contain no token.
        // Preserve only the owner's own CLI-home fallback; status offers a fresh sign-in.
        Value::Null
    } else {
        let cipher = cipher.ok_or_else(|| anyhow::anyhow!("Cipher unavailable"))?;
        let fields = cipher
            .open(&stored)
            .map_err(|_| anyhow::anyhow!("Credential unavailable"))?;
        let key = fields
            .get("apiKey")
            .ok_or_else(|| anyhow::anyhow!("Credential unavailable"))?;
        match choice.kind {
            "claude" if auth == "cli" => json!({"type":"subscription","token":key.expose_secret()}),
            "opencode" => {
                json!({"type":"compatible","key":key.expose_secret(),"address":address.ok_or_else(||anyhow::anyhow!("Endpoint unavailable"))?})
            }
            _ => return Err(anyhow::anyhow!("Agent credential unavailable")),
        }
    };
    Ok(credential)
}

async fn send(root: &Path, account: &str, credential: Value) -> anyhow::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let secret = tokio::fs::read_to_string(root.join("runner.secret")).await?;
    let address = moss_agents::ipc::runner_address(root)
        .ok_or_else(|| anyhow::anyhow!("Runner unavailable"))?;
    let mut socket = moss_agents::ipc::Stream::connect(&address).await?;
    // This is the authenticated process socket, not an HTTP response or queued job payload.
    let text = format!(
        "{}\n{}\n",
        json!({"op":"hello","secret":secret.trim()}),
        json!({"op":"configure","account":account,"credential":credential})
    );
    socket.write_all(text.as_bytes()).await?;
    let mut reader = BufReader::new(socket).lines();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        for _ in 0..3 {
            let line = reader
                .next_line()
                .await?
                .ok_or_else(|| anyhow::anyhow!("Runner unavailable"))?;
            anyhow::ensure!(line.len() < 4096, "Runner response too large");
            let value: Value = serde_json::from_str(&line)?;
            if value["event"] == "configured" {
                anyhow::ensure!(value["ok"] == true, "Runner refused configuration");
                return Ok(());
            }
        }
        Err(anyhow::anyhow!("Runner refused configuration"))
    })
    .await??;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use safety_core::secret::{Secret, SecretFields};

    #[test]
    fn runner_credentials_stay_with_the_provider_owner() {
        let owner = uuid::Uuid::new_v4();
        let member = uuid::Uuid::new_v4();
        let cipher = SecretCipher::ai(&crate::modules::ai_keyring_env(&"42".repeat(32))).unwrap();
        let sealed = cipher
            .seal(&SecretFields::new().with("apiKey", Secret::new("synthetic-runner-credential")));
        for (kind, auth) in [("claude", "cli"), ("opencode", "api_key")] {
            let choice = crate::runner_config::Choice {
                kind,
                program_name: kind,
                model: Some("test-model".into()),
                provider: Some(uuid::Uuid::new_v4()),
                shared: false,
                ready: true,
                effort: None,
                decision_id: None,
                privacy_class: moss_platform_routing::router::PrivacyClass::Cloud,
            };
            let open = |actor| {
                open_credential(
                    owner,
                    actor,
                    &choice,
                    sealed.clone(),
                    Some("https://model.example".into()),
                    auth,
                    Some(&cipher),
                )
            };
            let own = open(owner).expect("owner credential");
            assert_eq!(
                own[if kind == "claude" { "token" } else { "key" }],
                "synthetic-runner-credential"
            );
            assert!(
                open(member).is_err(),
                "another account received a provider credential"
            );
            assert!(
                open_credential(owner, member, &choice, json!({}), None, "cli", None).is_err(),
                "another account received an imported login home"
            );
        }
    }
    #[test]
    fn real_legacy_subscription_marker_requires_sign_in_and_keeps_only_own_home() {
        let env = crate::modules::ai_keyring_env(&"42".repeat(32));
        let cipher = SecretCipher::ai(&env).unwrap();
        let keys = portability::secrets::resolve_keyring(
            "JARVIS_AI_SECRET_KEY",
            "JARVIS_AI_SECRET_KEY_ID",
            "JARVIS_AI_SECRET_KEYS",
            "jarv1s-development-ai-secret",
            &env,
        )
        .unwrap();
        let legacy = portability::secrets::JsonSecretCipher::new(keys, "AI credential")
            .encrypt_json(json!({"cli":true}).as_object().unwrap());
        assert!(cipher.open(&legacy).is_err());
        for stored in [
            legacy,
            json!({}),
            json!({"broken":"envelope"}),
            cipher.seal(&SecretFields::new().with("other", Secret::new("not-a-key"))),
            cipher.seal(&SecretFields::new().with("apiKey", Secret::new(""))),
        ] {
            assert!(
                needs_sign_in("cli", &stored, Some(&cipher)),
                "legacy row hid the sign-in action"
            );
            let owner = uuid::Uuid::new_v4();
            let choice = crate::runner_config::Choice {
                kind: "claude",
                program_name: "claude",
                model: None,
                provider: None,
                shared: false,
                ready: false,
                effort: None,
                decision_id: None,
                privacy_class: moss_platform_routing::router::PrivacyClass::Cloud,
            };
            assert!(open_credential(
                owner,
                owner,
                &choice,
                stored.clone(),
                None,
                "cli",
                Some(&cipher)
            )
            .unwrap()
            .is_null());
            assert!(open_credential(
                owner,
                uuid::Uuid::new_v4(),
                &choice,
                stored,
                None,
                "cli",
                Some(&cipher)
            )
            .is_err());
        }
        let connected = cipher
            .seal(&SecretFields::new().with("apiKey", Secret::new("synthetic-reconnected-key")));
        assert!(!needs_sign_in("cli", &connected, Some(&cipher)));
        assert!(needs_sign_in("cli", &connected, None));
        assert!(!needs_sign_in("api_key", &json!({}), None));
    }
}
