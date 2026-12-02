//! The rows the Servers screen shows, with the facts read from each local server's folder.
use crate::store::Target;
use serde_json::{json, Value};

pub fn row(target: &Target, state: &str) -> Value {
    let detail = match target {
        Target::Local { instance, .. } => instance.clone(),
        Target::Remote(remote) => remote.origin.trim_start_matches("https://").to_owned(),
    };
    let (version, backup, sharing) = match target {
        Target::Local { folder, .. } => (
            moss_network::instance::Running::read(folder)
                .ok()
                .map(|r| r.version),
            moss_backup::ledger::list(folder).ok().and_then(|entries| {
                entries
                    .into_iter()
                    .max_by_key(|e| e.created_at)
                    .map(|e| json!({"at": e.created_at, "verified": e.verified}))
            }),
            moss_network::config::Config::read(&folder.join(moss_network::instance::NETWORK_FILE))
                .ok()
                .map(|c| c.sharing),
        ),
        Target::Remote(_) => (None, None, None),
    };
    json!({
        "id": target.id(),
        "name": target.name(),
        "detail": detail,
        "state": state,
        "version": version,
        "backup": backup,
        "sharing": sharing,
        "removable": matches!(target, Target::Remote(_)),
        "local": matches!(target, Target::Local { .. }),
        "stoppable": matches!(target, Target::Local { .. }) && state == "Running",
    })
}
