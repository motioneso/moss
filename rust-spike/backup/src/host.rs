//! Host-side readers shared by the phase 8 inventory and the one-writer guard.
//!
//! They look for anything on the Docker host, outside Docker, that could write to the source:
//! systemd units and cron entries that start the Compose project or a vault writer, and host
//! processes holding files open under a source root. Output carries names and counts only.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// A search term and why it matters. Path terms match without the word `docker` in the body,
/// because a unit can start a vault writer directly.
pub type Terms = Vec<(String, &'static str)>;

pub const BIND_ROOT: &str = "bind-root";

pub fn reason(name: &str) -> &'static str {
    [
        "project-name",
        "compose-file",
        "compose-folder",
        "container-name",
        BIND_ROOT,
    ]
    .into_iter()
    .find(|r| *r == name)
    .unwrap_or("project-name")
}

pub fn terms(containers: &[Value], project: &str, bind_roots: &[String]) -> Terms {
    let mut terms: Terms = vec![(project.to_owned(), "project-name")];
    for c in containers {
        let labels = &c["Config"]["Labels"];
        for (key, why) in [
            ("com.docker.compose.project.config_files", "compose-file"),
            ("com.docker.compose.project.working_dir", "compose-folder"),
        ] {
            if let Some(v) = labels[key].as_str().filter(|v| !v.is_empty()) {
                for part in v.split(',') {
                    terms.push((part.to_owned(), why));
                }
            }
        }
        if let Some(name) = c["Name"].as_str().map(|n| n.trim_start_matches('/')) {
            if name.len() >= 6 {
                terms.push((name.to_owned(), "container-name"));
            }
        }
    }
    for root in bind_roots {
        terms.push((root.clone(), BIND_ROOT));
    }
    terms
}

fn match_terms(body: &str, terms: &[(String, &'static str)]) -> Vec<&'static str> {
    let docker = body.contains("docker");
    let mut why: BTreeSet<&'static str> = BTreeSet::new();
    for (term, reason) in terms {
        if (docker || *reason == BIND_ROOT) && !term.is_empty() && body.contains(term.as_str()) {
            why.insert(reason);
        }
    }
    why.into_iter().collect()
}

fn read_bounded(path: &Path) -> Result<String, ()> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(65536).read_to_end(&mut buf))
        .map_err(|_| ())?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

struct Scan<'a> {
    terms: &'a [(String, &'static str)],
    found: Vec<Value>,
    not_covered: Vec<Value>,
}

impl Scan<'_> {
    /// `cron` entries cannot be switched off by a symlink, so any match counts as live.
    fn dir(&mut self, label: &str, dir: &Path, source: &str, suffixes: &[&str], cron: bool) {
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => {
                self.not_covered
                    .push(json!({"what":source,"where":label,"reason":"cannot read; not checked"}));
                return;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !path.is_file()
                || !(suffixes.is_empty() || suffixes.iter().any(|s| name.ends_with(s)))
            {
                continue;
            }
            let Ok(body) = read_bounded(&path) else {
                self.not_covered.push(json!({"what":source,"where":label,"reason":"a file cannot be read; not checked"}));
                continue;
            };
            let why = match_terms(&body, self.terms);
            if why.is_empty() {
                continue;
            }
            // Enabled means a `*.wants` folder beside the unit links to it.
            let enabled = cron
                || [dir, Path::new("/etc/systemd/system")]
                    .iter()
                    .any(|d| linked(d, &name));
            self.found.push(
                json!({"source":source,"name":name,"where":label,"matched":why,"enabled":enabled}),
            );
        }
    }
}

/// True when a `*.wants` folder in `dir` links the unit, its timer, or (for a template) an instance.
fn linked(dir: &Path, name: &str) -> bool {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let template = name
        .split_once("@.")
        .map(|(p, ext)| (format!("{p}@"), format!(".{ext}")));
    let timer = format!("{stem}.timer");
    std::fs::read_dir(dir).is_ok_and(|d| {
        d.flatten()
            .filter(|w| w.file_name().to_string_lossy().ends_with(".wants"))
            .any(|w| {
                w.path().join(name).exists()
                    || (name.ends_with(".service") && w.path().join(&timer).exists())
                    || template.as_ref().is_some_and(|(pre, ext)| {
                        std::fs::read_dir(w.path()).is_ok_and(|e| {
                            e.flatten().any(|l| {
                                let n = l.file_name().to_string_lossy().into_owned();
                                n.starts_with(pre) && n.ends_with(ext.as_str())
                            })
                        })
                    })
            })
    })
}

fn paths(list: Option<&Vec<String>>, defaults: &[&str]) -> Vec<(String, PathBuf)> {
    match list {
        Some(list) => list
            .iter()
            .map(|p| ("operator folder".to_owned(), PathBuf::from(p)))
            .collect(),
        None => defaults
            .iter()
            .map(|p| (p.to_string(), PathBuf::from(p)))
            .collect(),
    }
}

/// Systemd units and cron entries that match a term. `unit_dirs` and `cron_paths` replace the
/// standard folders when given. Returns `(found, not_covered)`.
pub fn supervisors(
    terms: &[(String, &'static str)],
    unit_dirs: Option<&Vec<String>>,
    cron_paths: Option<&Vec<String>>,
) -> (Vec<Value>, Vec<Value>) {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut units = paths(
        unit_dirs,
        &[
            "/etc/systemd/system",
            "/run/systemd/system",
            "/etc/systemd/user",
            "/usr/lib/systemd/system",
            "/lib/systemd/system",
        ],
    );
    if unit_dirs.is_none() && !home.is_empty() {
        units.push((
            "user systemd folder".to_owned(),
            Path::new(&home).join(".config/systemd/user"),
        ));
    }
    let mut scan = Scan {
        terms,
        found: vec![],
        not_covered: vec![],
    };
    for (label, dir) in &units {
        scan.dir(label, dir, "systemd unit", &[".service", ".timer"], false);
    }
    let cron = paths(
        cron_paths,
        &[
            "/etc/cron.d",
            "/etc/cron.hourly",
            "/etc/cron.daily",
            "/etc/cron.weekly",
            "/etc/cron.monthly",
            "/var/spool/cron",
            "/var/spool/cron/crontabs",
        ],
    );
    for (label, dir) in &cron {
        scan.dir(label, dir, "cron entry", &[], true);
    }
    if cron_paths.is_none() {
        match read_bounded(Path::new("/etc/crontab")) {
            Ok(body) => {
                let why = match_terms(&body, terms);
                if !why.is_empty() {
                    scan.found.push(json!({"source":"cron entry","name":"crontab","where":"/etc/crontab","matched":why,"enabled":true}));
                }
            }
            Err(()) => scan.not_covered.push(json!({"what":"cron entry","where":"/etc/crontab","reason":"cannot read; not checked"})),
        }
        scan.not_covered.push(json!({"what":"cron entry","where":"other users' crontabs","reason":"readable only as root; confirm by hand"}));
    }
    (scan.found, scan.not_covered)
}

/// Host processes with a file open under any of `roots`, read from `/proc`. Container
/// processes show container paths there, so only host processes can match a host path.
/// Returns `(process label -> open files, processes that could not be read)`.
pub fn open_writers(
    proc_root: &str,
    roots: &[String],
    self_pid: u32,
) -> (BTreeMap<String, u64>, u64) {
    let mut writers: BTreeMap<String, u64> = BTreeMap::new();
    let mut unreadable = 0u64;
    if roots.is_empty() {
        return (writers, unreadable);
    }
    for entry in std::fs::read_dir(proc_root).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(pid) = name.parse::<u32>() else {
            continue;
        };
        if pid == self_pid {
            continue;
        }
        let fds = match std::fs::read_dir(entry.path().join("fd")) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                unreadable += 1;
                continue;
            }
        };
        let hits = fds
            .flatten()
            .filter_map(|f| std::fs::read_link(f.path()).ok())
            .filter(|t| roots.iter().any(|r| t.starts_with(r)))
            .count() as u64;
        if hits > 0 {
            let comm = std::fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
            *writers
                .entry(format!("{} (pid {pid})", comm.trim()))
                .or_default() += hits;
        }
    }
    (writers, unreadable)
}

#[cfg(test)]
mod link_tests {
    use super::linked;

    #[test]
    fn timer_and_template_links_count_as_enabled() {
        let dir = std::env::temp_dir().join(format!("moss-linked-{}", std::process::id()));
        let wants = dir.join("timers.target.wants");
        std::fs::create_dir_all(&wants).unwrap();
        std::fs::write(dir.join("job.timer"), "").unwrap();
        std::fs::write(wants.join("job.timer"), "").unwrap();
        std::fs::write(wants.join("w@a.service"), "").unwrap();
        assert!(linked(&dir, "job.service"));
        assert!(linked(&dir, "w@.service"));
        assert!(!linked(&dir, "other.service"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
