//! One-writer guard: checks live host state, not only the container IDs saved in the receipt.
//!
//! A source counts as fenced only when nothing can write to it: no running or restartable
//! container in the source Compose project beyond the receipt's, no container mounting a source
//! volume or bind-mounted root, no host process holding a file open under a source root, and no
//! enabled systemd unit or cron entry that would start the project or a vault writer again.
//! Activation calls it through `docker::check_fence`. Output names things and never shows content.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::docker::{id, stopped, Docker};
use crate::host;

/// The facts the exporter records in the receipt, so a later check needs no plan file.
pub fn record(project: &str, plan: &Value, containers: &[Value]) -> Value {
    let (mut volumes, mut binds, mut roots) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for c in containers {
        for m in c["Mounts"].as_array().into_iter().flatten() {
            let source = m["Source"]
                .as_str()
                .filter(|s| !s.is_empty() && (m["Type"] == "volume" || holds_data(s)));
            match m["Type"].as_str() {
                Some("volume") => {
                    if let Some(name) = m["Name"].as_str() {
                        volumes.insert(name.to_owned());
                    }
                }
                Some("bind") => {
                    binds.extend(source.map(str::to_owned));
                }
                _ => continue,
            }
            roots.extend(source.map(str::to_owned));
        }
    }
    let binds: Vec<String> = binds.into_iter().collect();
    let terms: Vec<Value> = host::terms(containers, project, &binds)
        .into_iter()
        .map(|(term, why)| json!({"term":term,"why":why}))
        .collect();
    json!({"project":project,"volumes":volumes,"roots":roots,"terms":terms,
        "unitDirs":plan["hostUnitDirs"],"cronPaths":plan["hostCronPaths"]})
}

/// System paths, sockets and the filesystem root are shared by many containers and do not
/// hold the source's data, so they are not treated as source folders.
fn holds_data(path: &str) -> bool {
    const SYSTEM: [&str; 7] = ["/etc", "/run", "/var/run", "/dev", "/proc", "/sys", "/usr"];
    let p = std::path::Path::new(path);
    // External drives mount under /run/media and /run/mnt, and they can hold a vault.
    let removable = p.starts_with("/run/media") || p.starts_with("/run/mnt");
    path != "/"
        && !path.ends_with(".sock")
        && (removable || !SYSTEM.iter().any(|s| p.starts_with(s)))
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn mounts_source(info: &Value, volumes: &BTreeSet<String>, roots: &[String]) -> bool {
    // A read-only mount cannot write the source, so monitoring agents that mount `/` read-only
    // do not block a move.
    info["Mounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["RW"] != false)
        .any(|m| {
            m["Name"].as_str().is_some_and(|n| volumes.contains(n))
                || m["Source"].as_str().is_some_and(|s| {
                    roots.iter().any(|r| {
                        std::path::Path::new(s).starts_with(r)
                            || std::path::Path::new(r).starts_with(s)
                    })
                })
        })
}

/// `{"ok", "refusals", "notCovered"}`. `Err` means the check itself could not run.
pub fn report(receipt: &Value) -> Result<Value, String> {
    if !cfg!(target_os = "linux") {
        return Err("The one-writer check runs on the Linux Docker host".into());
    }
    let guard = &receipt["guard"];
    let project = guard["project"].as_str().filter(|p| !p.is_empty());
    let (Some(project), Some(volumes), Some(roots), Some(terms)) = (
        project,
        guard["volumes"].as_array(),
        guard["roots"].as_array(),
        guard["terms"].as_array().filter(|t| !t.is_empty()),
    ) else {
        return Err("This fence receipt has no one-writer record. Export the source again.".into());
    };
    let volumes: BTreeSet<String> = volumes
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    let roots: Vec<String> = roots
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    let terms: host::Terms = terms
        .iter()
        .filter_map(|t| {
            Some((
                t["term"].as_str()?.to_owned(),
                host::reason(t["why"].as_str()?),
            ))
        })
        .collect();
    let known: BTreeSet<&str> = receipt["containers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["id"].as_str())
        .collect();
    let mut refusals = Vec::new();

    // Every container on the host, so a replacement or a sidecar cannot hide.
    let listed = Docker.output(&["ps", "-aq", "--no-trunc"], "list host containers")?;
    for name in String::from_utf8_lossy(&listed).lines() {
        let info = Docker.inspect(name)?;
        if known.contains(id(&info)) || stopped(&info) {
            continue;
        }
        let short: String = id(&info).chars().take(12).collect();
        if info["Config"]["Labels"]["com.docker.compose.project"] == project {
            refusals.push(json!({"kind":"replacementContainer","name":short}));
        } else if mounts_source(&info, &volumes, &roots) {
            refusals.push(json!({"kind":"containerMountsSource","name":short}));
        }
    }

    let (writers, unreadable) = host::open_writers("/proc", &roots, std::process::id());
    for (process, files) in writers {
        refusals
            .push(json!({"kind":"hostProcessHoldsSourceFile","name":process,"openFiles":files}));
    }

    let (units, mut not_covered) = host::supervisors(
        &terms,
        guard["unitDirs"]
            .is_array()
            .then(|| strings(&guard["unitDirs"]))
            .as_ref(),
        guard["cronPaths"]
            .is_array()
            .then(|| strings(&guard["cronPaths"]))
            .as_ref(),
    );
    for unit in units.iter().filter(|u| u["enabled"] == true) {
        refusals
            .push(json!({"kind":"externalSupervisor","name":unit["name"],"source":unit["source"]}));
    }
    if unreadable > 0 {
        not_covered.push(json!({"what":"host processes with open files","where":format!("{unreadable} processes"),"reason":"owned by another user; run as root to cover them"}));
    }
    Ok(json!({"ok":refusals.is_empty(),"refusals":refusals,"notCovered":not_covered}))
}

pub fn check(receipt: &Value) -> Result<(), String> {
    let report = report(receipt)?;
    let Some(first) = report["refusals"].as_array().and_then(|r| r.first()) else {
        return Ok(());
    };
    Err(match first["kind"].as_str() {
        Some("replacementContainer") => "The old source is not fenced: a new container is running or restartable in its Compose project.",
        Some("containerMountsSource") => "The old source is not fenced: a container is running or restartable with a source volume or folder mounted.",
        Some("hostProcessHoldsSourceFile") => "The old source is not fenced: a program on this computer has a file open in a source folder.",
        _ => "The old source is not fenced: a systemd unit or cron entry would start the source again. Disable it first.",
    }
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receipt_without_the_record_is_refused() {
        if cfg!(target_os = "linux") {
            assert!(check(&json!({"kind":"moss-docker-fence","containers":[]})).is_err());
        }
    }

    #[test]
    fn a_container_is_matched_by_volume_name_or_folder_in_either_direction() {
        let volumes: BTreeSet<String> = ["vault".to_owned()].into();
        let roots = vec!["/srv/moss/notes".to_owned()];
        let mount = |m: Value| json!({"Mounts":[m]});
        assert!(mounts_source(
            &mount(json!({"Name":"vault","Source":"/x"})),
            &volumes,
            &roots
        ));
        assert!(mounts_source(
            &mount(json!({"Source":"/srv/moss/notes/deeper"})),
            &volumes,
            &roots
        ));
        assert!(mounts_source(
            &mount(json!({"Source":"/srv"})),
            &volumes,
            &roots
        ));
        assert!(!mounts_source(
            &mount(json!({"Source":"/","RW":false})),
            &volumes,
            &roots
        ));
        assert!(holds_data("/run/media/ben/vault"));
        assert!(!holds_data("/run/docker.sock"));
        assert!(!holds_data("/run/user/1000"));
        assert!(!mounts_source(
            &mount(json!({"Name":"other","Source":"/var/other"})),
            &volumes,
            &roots
        ));
    }
}
