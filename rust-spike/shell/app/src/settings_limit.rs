//! Per-session rate limit for saving proactive settings (20 saves a minute by default).
//!
//! A session is keyed by its bearer token or session cookie, hashed. A request with neither
//! falls back to the signed-in person.
use axum::http::{HeaderMap, HeaderValue};
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

const WINDOW: Duration = Duration::from_secs(60);
const SWEEP_ABOVE: usize = 1024;
const DEFAULT_MAX: u32 = 20;

type Buckets = HashMap<String, (Instant, u32)>;

/// What one hit decided, and what the response headers must say.
pub struct Verdict {
    pub allowed: bool,
    pub max: u32,
    pub remaining: u32,
    pub reset_secs: u64,
}

impl Verdict {
    pub fn headers(&self, headers: &mut HeaderMap) {
        let mut put = |name: &'static str, value: String| {
            if let Ok(v) = HeaderValue::from_str(&value) {
                headers.insert(name, v);
            }
        };
        put("x-ratelimit-limit", self.max.to_string());
        put("x-ratelimit-remaining", self.remaining.to_string());
        put("x-ratelimit-reset", self.reset_secs.to_string());
        if !self.allowed {
            put("retry-after", self.reset_secs.to_string());
        }
    }

    /// The old message, for example "Rate limit exceeded, retry in 42 seconds".
    pub fn message(&self) -> String {
        let (n, unit) = if self.reset_secs < 60 {
            (self.reset_secs, "second")
        } else {
            ((self.reset_secs + 30) / 60, "minute")
        };
        format!(
            "Rate limit exceeded, retry in {n} {unit}{}",
            if n == 1 { "" } else { "s" }
        )
    }
}

/// Counts one hit in the key's fixed window.
fn hit(map: &mut Buckets, now: Instant, key: &str, max: u32) -> Verdict {
    if map.len() > SWEEP_ABOVE {
        map.retain(|_, (start, _)| now.duration_since(*start) < WINDOW);
    }
    let entry = map.entry(key.to_string()).or_insert((now, 0));
    if now.duration_since(entry.0) >= WINDOW {
        *entry = (now, 0);
    }
    entry.1 = entry.1.saturating_add(1);
    let left = WINDOW.saturating_sub(now.duration_since(entry.0));
    Verdict {
        allowed: entry.1 <= max,
        max,
        remaining: max.saturating_sub(entry.1),
        reset_secs: left.as_millis().div_ceil(1000) as u64,
    }
}

fn max_per_window() -> u32 {
    static MAX: OnceLock<u32> = OnceLock::new();
    *MAX.get_or_init(|| {
        [
            "MOSS_RL_PROACTIVE_SETTINGS_MAX",
            "JARVIS_RL_PROACTIVE_SETTINGS_MAX",
        ]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.trim().is_empty()))
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_MAX)
    })
}

fn credential(headers: &HeaderMap) -> Option<String> {
    if let Some(token) = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
    {
        return Some(format!(
            "bearer:{}",
            digest(&token.trim().to_ascii_lowercase())
        ));
    }
    let cookies = headers.get("cookie")?.to_str().ok()?;
    cookies.split(';').map(str::trim).find_map(|part| {
        [
            "better-auth.session_token=",
            "__Secure-better-auth.session_token=",
        ]
        .iter()
        .find_map(|name| part.strip_prefix(name))
        .filter(|v| !v.is_empty())
        .map(|v| format!("cookie:{}", digest(v)))
    })
}

fn digest(value: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Counts one save for this request's session.
pub fn check(headers: &HeaderMap, actor: impl std::fmt::Display) -> Verdict {
    static BUCKETS: OnceLock<Mutex<Buckets>> = OnceLock::new();
    let key = credential(headers).unwrap_or_else(|| format!("actor:{actor}"));
    let mut map = BUCKETS
        .get_or_init(Default::default)
        .lock()
        .expect("settings rate buckets");
    hit(&mut map, Instant::now(), &key, max_per_window())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_past_the_max_and_reopens_after_the_window() {
        let mut map = Buckets::new();
        let t0 = Instant::now();
        assert!(hit(&mut map, t0, "a", 2).allowed);
        assert!(hit(&mut map, t0, "a", 2).allowed);
        let third = hit(&mut map, t0, "a", 2);
        assert!(!third.allowed && third.remaining == 0 && third.reset_secs == 60);
        assert_eq!(third.message(), "Rate limit exceeded, retry in 1 minute");
        assert!(hit(&mut map, t0, "b", 2).allowed);
        assert!(hit(&mut map, t0 + WINDOW, "a", 2).allowed);
    }

    #[test]
    fn says_seconds_under_a_minute() {
        let mut map = Buckets::new();
        let t0 = Instant::now();
        hit(&mut map, t0, "a", 1);
        let v = hit(&mut map, t0 + Duration::from_secs(18), "a", 1);
        assert!(!v.allowed);
        assert_eq!(v.message(), "Rate limit exceeded, retry in 42 seconds");
    }

    #[test]
    fn keys_by_session_credential() {
        let mut h = HeaderMap::new();
        h.insert(
            "cookie",
            HeaderValue::from_static("x=1; better-auth.session_token=abc.def"),
        );
        let k = credential(&h).unwrap();
        assert!(k.starts_with("cookie:"));
        h.insert("authorization", HeaderValue::from_static("Bearer tok"));
        assert!(credential(&h).unwrap().starts_with("bearer:"));
        let lower = credential(&h);
        h.insert("authorization", HeaderValue::from_static("Bearer TOK"));
        assert_eq!(credential(&h), lower);
        assert!(credential(&HeaderMap::new()).is_none());
    }
}
