//! The desktop's persistent server ports, shared by new installs and Restore.
use moss_network::config::Config;
use moss_network::instance::NETWORK_FILE;
use std::{net::TcpListener, path::Path};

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
