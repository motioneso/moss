//! The address a Docker install was reached at, and the https address Rust takes over.
//!
//! The exporter records the published host ports and the browser origins the old app trusts
//! (public settings only, no secrets) in the fence receipt. After activation checks the fence,
//! the moved server listens on the same port and answers the same hosts over https; a browser
//! that still follows an old http link is redirected there.

use std::collections::BTreeSet;

use serde_json::{json, Value};

/// Environment names that carry browser origins. Values are addresses, not credentials.
const ORIGIN_SETTINGS: [&str; 4] = [
    "MOSS_AUTH_TRUSTED_ORIGINS",
    "JARVIS_AUTH_TRUSTED_ORIGINS",
    "MOSS_AUTH_BASE_URL",
    "JARVIS_AUTH_BASE_URL",
];

/// What the exporter keeps in the receipt: published host ports and trusted origins.
pub fn record(containers: &[Value]) -> Value {
    let (mut ports, mut origins, mut shared) = (BTreeSet::new(), BTreeSet::new(), false);
    for c in containers {
        for bindings in c["HostConfig"]["PortBindings"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.values())
        {
            for b in bindings.as_array().into_iter().flatten() {
                let host = b["HostIp"].as_str().unwrap_or_default();
                shared |= !matches!(host, "127.0.0.1" | "::1");
                if let Some(port) = b["HostPort"].as_str().and_then(|p| p.parse::<u16>().ok()) {
                    ports.insert(port);
                }
            }
        }
        for entry in c["Config"]["Env"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let Some((name, value)) = entry.split_once('=') else {
                continue;
            };
            if ORIGIN_SETTINGS.contains(&name) {
                origins.extend(
                    value
                        .split(',')
                        .map(|o| o.trim().trim_end_matches('/').to_owned())
                        .filter(|o| !o.is_empty()),
                );
            }
        }
    }
    json!({"ports": ports, "origins": origins, "shared": shared})
}

/// The moved server's listening port, https origins and the origins that were plain http.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub port: u16,
    pub origins: Vec<String>,
    /// Old origins that were plain http. Their clients are redirected and start fresh.
    pub plain: Vec<String>,
    /// Old origins that were already https, normally an owner's front that now points here.
    pub fronted: Vec<String>,
    /// True when the old port was open to other devices. Sharing stays off after the move
    /// until the owner switches it on, so other devices reconnect only after that.
    pub was_shared: bool,
}

fn split(origin: &str) -> Option<(&str, &str, Option<u16>)> {
    let (scheme, rest) = origin.split_once("://")?;
    if rest.contains('/') || rest.contains('@') || rest.is_empty() {
        return None;
    }
    let (host, port) = match rest.rfind(':') {
        Some(i) if !rest.ends_with(']') => (&rest[..i], Some(rest[i + 1..].parse::<u16>().ok()?)),
        _ => (rest, None),
    };
    Some((scheme, host, port))
}

pub fn plan(receipt: &Value) -> Result<Plan, String> {
    let address = &receipt["address"];
    let ports: Vec<u16> = address["ports"]
        .as_array()
        .ok_or(
            "The source receipt does not record the old address; export again with this exporter",
        )?
        .iter()
        .filter_map(|p| p.as_u64().and_then(|p| u16::try_from(p).ok()))
        .collect();
    let port = match ports.as_slice() {
        [one] => *one,
        [] => {
            return Err("The old install published no port, so there is no address to keep".into())
        }
        _ => {
            return Err("The old install published several ports; choose the one phones use".into())
        }
    };
    let (mut origins, mut plain, mut fronted) = (BTreeSet::new(), Vec::new(), Vec::new());
    for origin in address["origins"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let Some((scheme, host, explicit)) = split(origin) else {
            continue;
        };
        match scheme {
            "http" => {
                // An http origin without a port is reached on the published port.
                origins.insert(format!("https://{host}:{}", explicit.unwrap_or(port)));
                plain.push(origin.to_owned());
            }
            "https" => {
                // The trusted list holds canonical origins, so a default port is dropped.
                let canonical = url::Url::parse(origin)
                    .map(|u| u.origin().ascii_serialization())
                    .unwrap_or_else(|_| origin.to_owned());
                origins.insert(canonical.clone());
                // Only an address on another port is reached through a front.
                if url::Url::parse(&canonical)
                    .ok()
                    .and_then(|u| u.port_or_known_default())
                    != Some(port)
                {
                    fronted.push(canonical);
                }
            }
            _ => {}
        }
    }
    // Loopback always works for the person at the computer.
    for host in ["localhost", "127.0.0.1"] {
        origins.insert(format!("https://{host}:{port}"));
    }
    // The first origin becomes the sign-in base address, so a loopback one leads.
    let mut origins: Vec<String> = origins.into_iter().collect();
    origins.sort_by_key(|o| !o.contains("127.0.0.1"));
    Ok(Plan {
        port,
        origins,
        plain,
        fronted,
        was_shared: address["shared"].as_bool().unwrap_or(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> Value {
        json!({"HostConfig":{"PortBindings":{"3000/tcp":[{"HostIp":"","HostPort":"1533"}]}},
            "Config":{"Env":["PATH=/bin","MOSS_AUTH_TRUSTED_ORIGINS=http://moss.lan:1533, https://moss.example.org/","MOSS_SECRET=never-recorded"]}})
    }

    #[test]
    fn records_ports_and_origins_but_no_other_settings() {
        let found = record(&[
            app(),
            json!({"HostConfig":{"PortBindings":{}},"Config":{"Env":["POSTGRES_PASSWORD=x"]}}),
        ]);
        assert_eq!(
            found,
            json!({"ports":[1533],"origins":["http://moss.lan:1533","https://moss.example.org"],"shared":true})
        );
        assert!(!found.to_string().contains("never-recorded"));
    }

    #[test]
    fn http_origins_become_https_on_the_same_port_and_https_fronts_stay() {
        let plan = plan(&json!({"address": record(&[app()])})).unwrap();
        assert_eq!(plan.port, 1533);
        assert_eq!(plan.plain, ["http://moss.lan:1533"]);
        assert_eq!(plan.fronted, ["https://moss.example.org"]);
        assert_eq!(
            plan.origins,
            [
                "https://127.0.0.1:1533",
                "https://localhost:1533",
                "https://moss.example.org",
                "https://moss.lan:1533"
            ]
        );
    }

    #[test]
    fn an_https_front_with_its_default_port_is_kept_in_canonical_form() {
        let receipt = json!({"address":{"ports":[1533],"origins":["https://moss.example.org:443"],"shared":false}});
        assert_eq!(
            plan(&receipt).unwrap().fronted,
            ["https://moss.example.org"]
        );
    }

    #[test]
    fn a_receipt_without_an_address_or_with_two_ports_is_refused() {
        assert!(plan(&json!({})).is_err());
        assert!(plan(&json!({"address":{"ports":[1533,8080],"origins":[]}})).is_err());
        assert!(plan(&json!({"address":{"ports":[],"origins":[]}})).is_err());
    }
}
