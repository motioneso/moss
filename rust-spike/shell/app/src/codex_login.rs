//! Codex device sign-in support: what the login program prints, and the real vendor check.
//!
//! Legacy: `cli-runner/login-adapters.ts` (codex adapter, device-code pattern),
//! `model-list-adapters.ts` (`codexAdapter`, `verifyProviderCredential`) and
//! `login-service.ts` (`start` short circuit, `deriveStatus` smoke check).
use crate::codex_shared::Usable;
use serde_json::Value;
use std::{path::Path, time::Duration};
use tokio::sync::Mutex;

const MODELS_URL: &str = "https://chatgpt.com/backend-api/codex/models";
static VERSION: Mutex<Option<String>> = Mutex::const_new(None);

/// The vendor's answer to a real request made with a saved sign-in.
pub enum Verdict {
    /// The vendor listed models for this sign-in. Legacy `verifyProviderCredential`: accepted.
    Accepted(Vec<String>),
    /// HTTP 401. Legacy `not_logged_in` / refused.
    Refused,
    /// Unreachable, other status, or an unreadable answer.
    Unknown,
}

/// Legacy `CODEX_DEVICE_CODE_PATTERN`: `^[A-Z0-9]{4}-[A-Z0-9]{5}$`, e.g. `4DUN-GY7Y3`.
pub fn is_device_code(word: &str) -> bool {
    let bytes = word.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// Remove terminal escape sequences so a code or link is never split by styling.
pub fn plain(output: &str) -> String {
    let escapes = regex::Regex::new(r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)")
        .expect("fixed escape pattern");
    escapes.replace_all(output, "").replace('\r', "")
}

/// The one-time code a device sign-in displays. Nothing else in the output is surfaced.
pub fn device_code(output: &str) -> Option<String> {
    plain(output)
        .split_whitespace()
        .find(|word| is_device_code(word))
        .map(str::to_owned)
}

fn models_url(root: &Path) -> String {
    #[cfg(feature = "live-proof")]
    if let Ok(raw) = std::fs::read(root.join("proof-codex-models.json")) {
        // The isolated rehearsal points the vendor check at its own fixture. Not in release.
        if let Some(url) = serde_json::from_slice::<Value>(&raw)
            .ok()
            .and_then(|v| v["url"].as_str().map(str::to_owned))
        {
            return url;
        }
    }
    let _ = root;
    MODELS_URL.to_owned()
}

/// Legacy `parseCodexVersion`: the first dotted version in `codex --version`.
pub fn parse_version(stdout: &str) -> Option<String> {
    regex::Regex::new(r"(\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?)")
        .ok()?
        .captures(stdout)
        .map(|m| m[1].to_owned())
}

async fn version(program: &Path) -> Option<String> {
    let mut cached = VERSION.lock().await;
    if let Some(v) = cached.as_ref() {
        return Some(v.clone());
    }
    let mut command = tokio::process::Command::new(program);
    command.arg("--version").env_clear();
    #[cfg(windows)]
    {
        let home = program
            .parent()
            .unwrap_or(program)
            .to_string_lossy()
            .into_owned();
        for (k, v) in moss_agents::runner::windows_environment(
            &home,
            program.parent().unwrap_or(program),
            program,
        ) {
            command.env(k, v);
        }
    }
    #[cfg(not(windows))]
    command.env("PATH", "/usr/local/bin:/usr/bin:/bin");
    let output = tokio::time::timeout(
        Duration::from_secs(5),
        command
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    let found = parse_version(&String::from_utf8_lossy(&output.stdout))?;
    // A failed read is not remembered, so a later install is picked up.
    *cached = Some(found.clone());
    Some(found)
}

/// Legacy `filterCodexModelIds`: listable models only, named by `slug`.
pub fn listable(json: &Value) -> Vec<String> {
    let mut ids: Vec<String> = json["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["visibility"] == "list")
        .filter_map(|m| m["slug"].as_str())
        .filter(|s| !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        .map(str::to_owned)
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The real check. The access token goes only in a sensitive header to a fixed vendor URL.
/// No redirect is followed and no response body or header is ever returned or logged.
pub async fn check(root: &Path, program: &Path, login: &Usable) -> Verdict {
    let Some(version) = version(program).await else {
        safety_core::diag::fail(
            "agent-signin",
            "login-check",
            "the agent program would not report its version",
        );
        return Verdict::Unknown;
    };
    let verdict = check_at(&models_url(root), &version, login).await;
    match &verdict {
        Verdict::Accepted(models) => safety_core::diag::note(
            "agent-signin",
            "login-check",
            &[
                ("result", "accepted"),
                ("models", &models.len().to_string()),
            ],
        ),
        Verdict::Refused => safety_core::diag::fail(
            "agent-signin",
            "login-check",
            "the vendor refused the saved login",
        ),
        Verdict::Unknown => safety_core::diag::fail(
            "agent-signin",
            "login-check",
            "the vendor could not be reached or sent an unreadable answer",
        ),
    }
    verdict
}

pub(crate) async fn check_at(url: &str, version: &str, login: &Usable) -> Verdict {
    let Ok(client) = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
    else {
        return Verdict::Unknown;
    };
    let (Ok(mut bearer), Ok(mut account)) = (
        reqwest::header::HeaderValue::from_str(&format!("Bearer {}", login.access.expose_secret())),
        reqwest::header::HeaderValue::from_str(&login.account),
    ) else {
        return Verdict::Unknown;
    };
    bearer.set_sensitive(true);
    account.set_sensitive(true);
    let Ok(mut response) = client
        .get(url)
        .query(&[("client_version", version)])
        .header(reqwest::header::AUTHORIZATION, bearer)
        .header("ChatGPT-Account-Id", account)
        .send()
        .await
    else {
        return Verdict::Unknown;
    };
    if response.status().as_u16() == 401 {
        return Verdict::Refused;
    }
    if !response.status().is_success() {
        return Verdict::Unknown;
    }
    let mut bytes = Vec::new();
    while let Ok(Some(chunk)) = response.chunk().await {
        if bytes.len() + chunk.len() > 1024 * 1024 {
            return Verdict::Unknown;
        }
        bytes.extend_from_slice(&chunk);
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(json) => Verdict::Accepted(listable(&json)),
        Err(_) => Verdict::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use safety_core::secret::Secret;

    #[test]
    fn only_the_exact_device_code_shape_is_surfaced() {
        assert!(is_device_code("4DUN-GY7Y3"));
        for bad in [
            "Starting",
            "4dun-gy7y3",
            "4DUNGY7Y3A",
            "4DUN-GY7Y",
            "4DUN-GY7Y33",
        ] {
            assert!(!is_device_code(bad), "{bad}");
        }
        let out = "\x1b[1mEnter\x1b[0m code \x1b[94m4DUN-GY7Y3\x1b[0m\r\nthen Starting";
        assert_eq!(device_code(out).as_deref(), Some("4DUN-GY7Y3"));
        assert_eq!(device_code("no code here Starting"), None);
    }
    #[test]
    fn listable_models_use_the_published_visibility_hint() {
        let json: Value = serde_json::json!({"models":[
            {"slug":"gpt-b","visibility":"list"},
            {"slug":"hidden","visibility":"hide"},
            {"slug":"gpt-a","visibility":"list"},{"visibility":"list"}]});
        assert_eq!(listable(&json), vec!["gpt-a", "gpt-b"]);
        assert_eq!(
            parse_version("codex-cli 0.157.1\n").as_deref(),
            Some("0.157.1")
        );
    }

    async fn serve(
        status: &'static str,
        body: &'static str,
    ) -> (String, tokio::task::JoinHandle<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/models", listener.local_addr().unwrap());
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = vec![0u8; 8192];
            let n = socket.read(&mut buffer).await.unwrap();
            let request = String::from_utf8_lossy(&buffer[..n]).to_string();
            let reply = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(reply.as_bytes()).await.unwrap();
            request
        });
        (url, handle)
    }
    fn login() -> Usable {
        Usable {
            access: Secret::new("disposable-access-token"),
            account: "account-a".into(),
        }
    }

    #[tokio::test]
    async fn a_real_listing_accepts_a_401_refuses_and_anything_else_is_unknown() {
        let (url, request) = serve(
            "200 OK",
            r#"{"models":[{"slug":"gpt-x","visibility":"list"}]}"#,
        )
        .await;
        match check_at(&url, "0.157.1", &login()).await {
            Verdict::Accepted(models) => assert_eq!(models, vec!["gpt-x"]),
            _ => panic!("expected accepted"),
        }
        let request = request.await.unwrap().to_ascii_lowercase();
        assert!(request.contains("client_version=0.157.1"));
        assert!(request.contains("authorization: bearer disposable-access-token"));
        assert!(request.contains("chatgpt-account-id: account-a"));
        let (url, _) = serve("401 Unauthorized", r#"{"error":"disposable-access-token"}"#).await;
        assert!(matches!(
            check_at(&url, "1.0.0", &login()).await,
            Verdict::Refused
        ));
        let (url, _) = serve("503 Service Unavailable", "{}").await;
        assert!(matches!(
            check_at(&url, "1.0.0", &login()).await,
            Verdict::Unknown
        ));
        let (url, _) = serve("200 OK", "not json").await;
        assert!(matches!(
            check_at(&url, "1.0.0", &login()).await,
            Verdict::Unknown
        ));
        assert!(matches!(
            check_at("http://127.0.0.1:9/none", "1.0.0", &login()).await,
            Verdict::Unknown
        ));
    }
}
