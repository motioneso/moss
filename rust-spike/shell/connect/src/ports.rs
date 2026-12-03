//! The desktop's persistent server ports, shared by new installs and Restore.
use moss_network::config::Config;
use moss_network::instance::NETWORK_FILE;
use std::{net::TcpListener, path::Path};

/// New Windows identities name this computer's assigned IPv4 addresses as well as loopback.
/// The same exact origins feed both the certificate and the request policy. Sharing still
/// starts off; discovering an address never opens a listener or approves a firewall rule.
pub fn origins(port: u16) -> Vec<String> {
    #[cfg(windows)]
    let addresses = assigned_ipv4();
    #[cfg(not(windows))]
    let addresses = Vec::new();
    origins_with_addresses(port, addresses)
}

fn origins_with_addresses(port: u16, mut addresses: Vec<std::net::Ipv4Addr>) -> Vec<String> {
    let mut origins = vec![
        format!("https://localhost:{port}"),
        format!("https://127.0.0.1:{port}"),
    ];
    addresses.sort_unstable();
    addresses.dedup();
    origins.extend(
        addresses
            .into_iter()
            .filter(|ip| {
                !ip.is_loopback()
                    && !ip.is_unspecified()
                    && !ip.is_multicast()
                    && !ip.is_link_local()
                    && !ip.is_broadcast()
            })
            .take(30)
            .map(|ip| format!("https://{ip}:{port}")),
    );
    origins
}

#[cfg(windows)]
fn assigned_ipv4() -> Vec<std::net::Ipv4Addr> {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    // Get-NetIPAddress is part of Windows. Read OS-assigned addresses without DNS or a
    // network request, including a private adapter alongside the default internet adapter.
    let Ok(mut child) = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", "Get-NetIPAddress -AddressFamily IPv4 -AddressState Preferred -ErrorAction Stop | Select-Object -First 30 -ExpandProperty IPAddress | ConvertTo-Json -Compress"])
        .creation_flags(0x08000000)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
    else { return Vec::new() };
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Vec::new(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
    child
        .wait_with_output()
        .ok()
        .map(|out| parse_addresses(&out.stdout))
        .unwrap_or_default()
}

#[cfg(any(windows, test))]
fn parse_addresses(bytes: &[u8]) -> Vec<std::net::Ipv4Addr> {
    if bytes.len() > 65536 {
        return Vec::new();
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Vec::new();
    };
    let values = match value {
        serde_json::Value::String(_) => vec![value],
        serde_json::Value::Array(values) => values,
        _ => Vec::new(),
    };
    values
        .iter()
        .filter_map(|v| v.as_str()?.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_identity_trusts_its_assigned_network_address() {
        let origins = origins_with_addresses(7420, vec!["192.0.2.15".parse().unwrap()]);
        let trusted: Vec<_> = origins.iter().map(String::as_str).collect();
        let policy = moss_network::policy::Policy::new(&trusted, true).unwrap();
        let headers = [("host".parse().unwrap(), "192.0.2.15:7420".parse().unwrap())]
            .into_iter()
            .collect();
        assert_eq!(
            policy.check(
                &headers,
                &axum::http::Method::GET,
                "192.0.2.16".parse().unwrap()
            ),
            Ok(())
        );
        policy.set_sharing(false);
        assert_eq!(
            policy.check(
                &headers,
                &axum::http::Method::GET,
                "192.0.2.16".parse().unwrap()
            ),
            Err(403)
        );
    }

    #[test]
    fn assigned_addresses_are_exact_bounded_and_deduplicated() {
        let addresses = parse_addresses(br#"["192.0.2.15","192.0.2.15","198.51.100.2","127.0.0.1","0.0.0.0","169.254.1.2","224.0.0.1","255.255.255.255","bad",null]"#);
        assert_eq!(
            origins_with_addresses(7420, addresses),
            [
                "https://localhost:7420",
                "https://127.0.0.1:7420",
                "https://192.0.2.15:7420",
                "https://198.51.100.2:7420",
            ]
        );
        assert_eq!(
            parse_addresses(br#""192.0.2.15""#),
            vec!["192.0.2.15".parse::<std::net::Ipv4Addr>().unwrap()]
        );
        assert!(parse_addresses(b"invalid").is_empty());
        assert_eq!(
            origins_with_addresses(
                7420,
                (1..100)
                    .map(|n| std::net::Ipv4Addr::new(192, 0, 2, n))
                    .collect()
            )
            .len(),
            32
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_identity_includes_the_real_assigned_network() {
        let addresses = assigned_ipv4();
        let nonlocal = addresses
            .iter()
            .filter(|ip| !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified())
            .collect::<Vec<_>>();
        assert!(
            !nonlocal.is_empty(),
            "the Windows gate needs a network adapter"
        );
        let actual = origins_with_addresses(7420, addresses.clone());
        for address in nonlocal {
            assert!(actual.contains(&format!("https://{address}:7420")));
        }
    }
}

/// Reserve a non-ephemeral port until the caller commits its network configuration.
pub fn reserve(servers: &Path) -> Option<(u16, TcpListener)> {
    let taken: Vec<u16> = std::fs::read_dir(servers)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Config::read(&e.path().join(NETWORK_FILE)).ok())
        .map(|c| c.listen.port())
        .collect();
    (7420..7820)
        .filter(|port| !taken.contains(port))
        .find_map(|port| {
            TcpListener::bind(("0.0.0.0", port))
                .ok()
                .map(|listener| (port, listener))
        })
}
