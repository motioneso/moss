//! Opens the selected provider under its requesting actor and configures only that runner
//! account. No credential is written to the runner configuration file.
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
    let row=cx.db().query_opt("SELECT encrypted_credential,base_url,auth_method FROM app.ai_provider_configs WHERE id=$1 AND status='active'",&[&provider]).await?.ok_or_else(||anyhow::anyhow!("Provider unavailable"))?;
    let stored: Value = row.get(0);
    let address: Option<String> = row.get(1);
    let auth: String = row.get(2);
    cx.commit()
        .await
        .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    let credential = if stored == json!({}) && auth == "cli" {
        // Existing imported agent sign-in homes remain usable. A newly connected agent always
        // has a sealed row, and its credential takes precedence over the agent's home.
        Value::Null
    } else {
        let key = crate::modules::ai_secret()
            .or_else(|| {
                root.parent()
                    .and_then(|p| crate::modules::read_settings(&p.join("modules.json")).ok())
                    .and_then(|s| s.ai_key)
            })
            .ok_or_else(|| anyhow::anyhow!("Cipher unavailable"))?;
        let cipher = SecretCipher::ai(&crate::modules::ai_keyring_env(&key))
            .map_err(|_| anyhow::anyhow!("Cipher unavailable"))?;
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
    send(root, &access.actor_user_id().to_string(), credential).await
}

#[cfg(unix)]
async fn send(root: &Path, account: &str, credential: Value) -> anyhow::Result<()> {
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::UnixStream,
    };
    let secret = tokio::fs::read_to_string(root.join("runner.secret")).await?;
    let mut socket = UnixStream::connect(root.join("runner.sock")).await?;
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
#[cfg(not(unix))]
async fn send(_: &Path, _: &str, _: Value) -> anyhow::Result<()> {
    Err(anyhow::anyhow!("Chat is unavailable on this computer"))
}
