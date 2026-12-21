//! Single-use, short-lived server-only act-as passes for `app_callAction` (F116 §3.2, §3.4).
//!
//! Passes are minted in server memory immediately before an in-process front-door call, never
//! placed in prompts, tool outputs, response headers, or logs, and consumed atomically once in
//! `moss_network::web::guarded` only when `InternalFrontDoorMark` is present on the request.
use axum::http::Method;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use uuid::Uuid;

pub const ACT_AS_HEADER: &str = "x-moss-act-as-grant";
pub const DEFAULT_GRANT_TTL: Duration = Duration::from_secs(10);

/// Request extension inserted exclusively by the server's in-process front-door caller.
/// External TLS socket connections never carry this extension, so any externally presented
/// `x-moss-act-as-grant` header is rejected before token lookup.
#[derive(Clone, Copy, Debug)]
pub struct InternalFrontDoorMark;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantClaim {
    pub actor_user_id: Uuid,
    pub thread_id: Uuid,
    pub turn_id: String,
    pub method: Method,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActAsError {
    MissingOrMalformed,
    UnknownOrReplayed,
    Expired,
    TargetMismatch,
}

struct StoredGrant {
    claim: GrantClaim,
    expires_at: Instant,
}

pub struct ActAsGrants {
    entries: Mutex<HashMap<[u8; 32], StoredGrant>>,
}

impl Default for ActAsGrants {
    fn default() -> Self {
        Self::new()
    }
}

fn digest_token(raw: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hasher.finalize().into()
}

impl ActAsGrants {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub fn issue(&self, claim: GrantClaim, ttl: Duration) -> String {
        self.issue_at(claim, ttl, Instant::now())
    }

    pub fn issue_at(&self, claim: GrantClaim, ttl: Duration, now: Instant) -> String {
        let mut raw = [0u8; 32];
        OsRng.fill_bytes(&mut raw);
        let token = URL_SAFE_NO_PAD.encode(raw);
        let key = digest_token(&token);
        let expires_at = now + ttl;
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, v| v.expires_at > now);
        map.insert(key, StoredGrant { claim, expires_at });
        token
    }

    pub fn consume(
        &self,
        raw_token: &str,
        method: &Method,
        path: &str,
    ) -> Result<GrantClaim, ActAsError> {
        self.consume_at(raw_token, method, path, Instant::now())
    }

    pub fn consume_at(
        &self,
        raw_token: &str,
        method: &Method,
        path: &str,
        now: Instant,
    ) -> Result<GrantClaim, ActAsError> {
        let trimmed = raw_token.trim();
        if trimmed.len() != 43
            || !trimmed
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(ActAsError::MissingOrMalformed);
        }
        let key = digest_token(trimmed);
        let removed = {
            let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            let entry = map.remove(&key);
            map.retain(|_, v| v.expires_at > now);
            entry
        };
        let Some(stored) = removed else {
            return Err(ActAsError::UnknownOrReplayed);
        };
        if now > stored.expires_at {
            return Err(ActAsError::Expired);
        }
        if stored.claim.method != *method || stored.claim.path != path {
            return Err(ActAsError::TargetMismatch);
        }
        Ok(stored.claim)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_claim() -> GrantClaim {
        GrantClaim {
            actor_user_id: Uuid::new_v4(),
            thread_id: Uuid::new_v4(),
            turn_id: "turn-1".to_owned(),
            method: Method::PUT,
            path: "/api/me/weather-unit".to_owned(),
        }
    }

    #[test]
    fn grant_is_single_use_and_rejects_replay() {
        let grants = ActAsGrants::new();
        let claim = sample_claim();
        let token = grants.issue(claim.clone(), DEFAULT_GRANT_TTL);
        let consumed = grants
            .consume(&token, &Method::PUT, "/api/me/weather-unit")
            .expect("first consumption succeeds");
        assert_eq!(consumed, claim);

        let replay = grants.consume(&token, &Method::PUT, "/api/me/weather-unit");
        assert_eq!(replay, Err(ActAsError::UnknownOrReplayed));
    }

    #[test]
    fn grant_expires_after_seconds_ttl() {
        let grants = ActAsGrants::new();
        let t0 = Instant::now();
        let token = grants.issue_at(sample_claim(), Duration::from_secs(5), t0);
        let late = grants.consume_at(
            &token,
            &Method::PUT,
            "/api/me/weather-unit",
            t0 + Duration::from_secs(6),
        );
        assert_eq!(late, Err(ActAsError::Expired));
    }

    #[test]
    fn grant_binds_to_exact_method_and_path_and_burns_on_mismatch() {
        let grants = ActAsGrants::new();
        let token = grants.issue(sample_claim(), DEFAULT_GRANT_TTL);
        let wrong_path = grants.consume(&token, &Method::PUT, "/api/network");
        assert_eq!(wrong_path, Err(ActAsError::TargetMismatch));

        // Even with the original path afterward, the mismatched attempt already burned the pass.
        let retry = grants.consume(&token, &Method::PUT, "/api/me/weather-unit");
        assert_eq!(retry, Err(ActAsError::UnknownOrReplayed));
    }
}
