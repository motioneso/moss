use axum::http::{HeaderMap, Method};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use url::Url;

/// Exact HTTPS authorities only. Neither proxy headers nor DNS lookups confer trust.
pub struct Policy {
    /// Canonical origin, authority, loopback host, front (an owner-configured proxy origin).
    origins: Vec<(String, String, bool, bool)>,
    sharing: AtomicBool,
}

pub fn loopback(ip: IpAddr) -> bool {
    ip.is_loopback()
        || matches!(ip, IpAddr::V6(v) if v.to_ipv4_mapped().is_some_and(|v| v.is_loopback()))
}

impl Policy {
    /// No origin is a front, so only loopback origins work with Sharing off.
    pub fn new(origins: &[&str], sharing: bool) -> Result<Self, &'static str> {
        Self::with_listener_port(origins, sharing, None)
    }

    /// With a listener port, a non-loopback origin on another port is a front: a proxy on
    /// this computer that forwards to the listener. With Sharing off, a front's Host is
    /// accepted only from a loopback peer.
    pub fn with_listener_port(
        origins: &[&str],
        sharing: bool,
        listener_port: Option<u16>,
    ) -> Result<Self, &'static str> {
        if origins.is_empty() || origins.len() > 32 {
            return Err("Configure between one and thirty-two HTTPS origins");
        }
        let mut parsed = Vec::new();
        for origin in origins {
            let url = Url::parse(origin).map_err(|_| "Invalid HTTPS origin")?;
            if url.scheme() != "https"
                || !url.username().is_empty()
                || url.password().is_some()
                || url.path() != "/"
                || url.query().is_some()
                || url.fragment().is_some()
                || url.host_str().is_none()
                || url.host_str().is_some_and(|h| h.ends_with('.'))
                || origin.contains(['*', '?', '#'])
            {
                return Err("Trust an exact HTTPS origin without a path or credentials");
            }
            let canonical = url.origin().ascii_serialization();
            if canonical != origin.trim_end_matches('/') {
                return Err("Use the canonical HTTPS origin");
            }
            let authority = canonical.trim_start_matches("https://").to_owned();
            let host = url.host_str().unwrap_or_default().trim_matches(['[', ']']);
            let local = host == "localhost" || host.parse::<IpAddr>().is_ok_and(loopback);
            let front =
                !local && listener_port.is_some_and(|p| url.port_or_known_default() != Some(p));
            parsed.push((canonical, authority, local, front));
        }
        Ok(Self {
            origins: parsed,
            sharing: AtomicBool::new(sharing),
        })
    }

    pub fn sharing(&self) -> bool {
        self.sharing.load(Ordering::Acquire)
    }
    pub fn set_sharing(&self, sharing: bool) {
        self.sharing.store(sharing, Ordering::Release);
    }

    pub fn local_authority(&self, headers: &HeaderMap) -> bool {
        single(headers, "host").is_some_and(|h| {
            self.origins
                .iter()
                .any(|(_, a, local, _)| *local && a == &h.to_ascii_lowercase())
        })
    }

    /// Path-blind check. A cross-site request is always refused here.
    pub fn check(&self, headers: &HeaderMap, method: &Method, peer: IpAddr) -> Result<(), u16> {
        self.check_for(headers, method, peer, "/api/")
    }

    /// Full check. A cross-site top-level page visit to a non-API path is allowed.
    pub fn check_for(
        &self,
        headers: &HeaderMap,
        method: &Method,
        peer: IpAddr,
        path: &str,
    ) -> Result<(), u16> {
        self.check_why(headers, method, peer, path)
            .map_err(|(status, _)| status)
    }

    /// The full check, with a fixed phrase naming the rule that refused the request.
    pub fn check_why(
        &self,
        headers: &HeaderMap,
        method: &Method,
        peer: IpAddr,
        path: &str,
    ) -> Result<(), (u16, &'static str)> {
        let authority = single(headers, "host")
            .ok_or((421u16, "no single Host header"))?
            .to_ascii_lowercase();
        let (origin, _, local, front) = self
            .origins
            .iter()
            .find(|(_, a, _, _)| a == &authority)
            .ok_or((421u16, "Host is not a configured address"))?;
        if !self.sharing() && (!loopback(peer) || !(*local || *front)) {
            return Err((
                403,
                "sharing is off and the request is not from this computer",
            ));
        }
        if headers.contains_key("origin") {
            if single(headers, "origin") != Some(origin.as_str()) {
                return Err((403, "Origin does not match the Host address"));
            }
        } else if !matches!(*method, Method::GET | Method::HEAD) {
            return Err((403, "a change request carried no Origin"));
        }
        if headers
            .get("sec-fetch-site")
            .is_some_and(|v| v == "cross-site")
            && !(page_visit(headers, method) && !api_path(path))
        {
            return Err((403, "cross-site request"));
        }
        Ok(())
    }
}

/// A top-level page load: safe method, navigate mode, document destination, no `Origin`.
fn page_visit(headers: &HeaderMap, method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD)
        && !headers.contains_key("origin")
        && headers
            .get("sec-fetch-mode")
            .is_some_and(|v| v == "navigate")
        && headers
            .get("sec-fetch-dest")
            .is_none_or(|v| v == "document")
}

/// True for `/api` paths and for any path whose spelling could hide one from the router
/// (encoded characters, backslashes, repeated slashes, dot segments, other letter case).
fn api_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower == "/api"
        || lower.starts_with("/api/")
        || lower.contains(['%', '\\'])
        || lower.contains("//")
        || lower.split('/').any(|s| s == "." || s == "..")
}

fn single<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    (values.next().is_none() && !value.is_empty()).then_some(value)
}
