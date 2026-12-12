//! Verify a refreshed shared Codex access token before publishing it to other accounts.
//! Parity: packages/cli-runner/src/codex-token-verify.ts. Never send a token to the key endpoint.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::Value;
use std::{
    collections::HashMap,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Mutex, OnceCell};

const ISSUER: &str = "https://auth.openai.com";
struct Keys {
    values: HashMap<String, (Vec<u8>, Vec<u8>)>,
    fetched: Option<Instant>,
}
static KEYS: OnceCell<Mutex<Keys>> = OnceCell::const_new();

pub fn part(raw: &str) -> Option<Value> {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(raw).ok()?).ok()
}
pub async fn verify(root: &std::path::Path, token: &str) -> bool {
    let parts: Vec<_> = token.split('.').collect();
    if parts.len() != 3
        || parts.iter().any(|v| {
            v.is_empty()
                || !v
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        })
    {
        return false;
    }
    let (Some(header), Some(claims)) = (part(parts[0]), part(parts[1])) else {
        return false;
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    if header["alg"] != "RS256"
        || claims["iss"] != ISSUER
        || !claims["iat"]
            .as_f64()
            .is_some_and(|iat| iat.is_finite() && iat <= now + 300.)
    {
        return false;
    }
    let Some(kid) = header["kid"].as_str() else {
        return false;
    };
    #[cfg(feature = "live-proof")]
    if let Ok(raw) = std::fs::read(root.join("proof-codex-jwks.json")) {
        // Public fixture keys, in the server-owned proof folder only. Absent from normal builds.
        return serde_json::from_slice::<Value>(&raw)
            .ok()
            .and_then(|v| keys_from(&v).remove(kid))
            .is_some_and(|(n, e)| verified_signature(token, &n, &e));
    }
    let _ = root;
    let cache = KEYS
        .get_or_init(|| async {
            Mutex::new(Keys {
                values: HashMap::new(),
                fetched: None,
            })
        })
        .await;
    let mut keys = cache.lock().await;
    let age = keys.fetched.map(|t| t.elapsed());
    if age.is_none_or(|age| age > Duration::from_secs(3600))
        || (!keys.values.contains_key(kid) && age.is_some_and(|age| age > Duration::from_secs(300)))
    {
        // A failed fetch waits out the floor; a network outage cannot stall every launch.
        if let Ok(values) = fetch_keys().await {
            keys.values = values;
        }
        keys.fetched = Some(Instant::now());
    }
    let Some((n, e)) = keys.values.get(kid) else {
        return false;
    };
    verified_signature(token, n, e)
}
fn verified_signature(token: &str, n: &[u8], e: &[u8]) -> bool {
    let Some((message, signature)) = token.rsplit_once('.') else {
        return false;
    };
    let Ok(signature) = URL_SAFE_NO_PAD.decode(signature) else {
        return false;
    };
    ring::signature::RsaPublicKeyComponents { n, e }
        .verify(
            &ring::signature::RSA_PKCS1_2048_8192_SHA256,
            message.as_bytes(),
            &signature,
        )
        .is_ok()
}
async fn fetch_keys() -> anyhow::Result<HashMap<String, (Vec<u8>, Vec<u8>)>> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()?;
    let mut response = client
        .get(format!("{ISSUER}/.well-known/jwks.json"))
        .send()
        .await?
        .error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        anyhow::ensure!(
            bytes.len() + chunk.len() <= 256 * 1024,
            "Signing key response too large"
        );
        bytes.extend_from_slice(&chunk);
    }
    let value: Value = serde_json::from_slice(&bytes)?;
    anyhow::ensure!(value["keys"].is_array(), "Signing keys unavailable");
    Ok(keys_from(&value))
}
fn keys_from(value: &Value) -> HashMap<String, (Vec<u8>, Vec<u8>)> {
    let mut keys = HashMap::new();
    for key in value["keys"].as_array().into_iter().flatten() {
        if key["kty"] != "RSA" {
            continue;
        }
        if let (Some(kid), Some(n), Some(e)) = (
            key["kid"].as_str(),
            key["n"]
                .as_str()
                .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok()),
            key["e"]
                .as_str()
                .and_then(|s| URL_SAFE_NO_PAD.decode(s).ok()),
        ) {
            keys.insert(kid.to_string(), (n, e));
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_rsa_signature_is_required_and_tampering_is_refused() {
        let fixture: Value =
            serde_json::from_str(include_str!("codex_signature_fixture.json")).unwrap();
        let token = fixture["signedSyntheticToken"].as_str().unwrap();
        let n = URL_SAFE_NO_PAD
            .decode(fixture["publicJwk"]["n"].as_str().unwrap())
            .unwrap();
        let e = URL_SAFE_NO_PAD
            .decode(fixture["publicJwk"]["e"].as_str().unwrap())
            .unwrap();
        assert!(verified_signature(token, &n, &e));
        let mut tampered = token.to_string();
        tampered.replace_range(0..1, "A");
        assert!(!verified_signature(&tampered, &n, &e));
    }
    #[tokio::test]
    async fn unsigned_or_malformed_claims_never_fetch_or_verify() {
        for token in ["", "a.b.c", "eyJhbGciOiJub25lIn0.e30.c2ln", "a=.b.c"] {
            assert!(!verify(std::path::Path::new("/must-not-open"), token).await);
        }
        assert!(!verified_signature(
            "a.b.c",
            b"invalid-modulus",
            b"invalid-exponent"
        ));
    }
}
