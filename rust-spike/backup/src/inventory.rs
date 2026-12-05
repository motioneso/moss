//! Read-only inventory of a Docker install (phase 8, part 1).
//!
//! Never fences, stops or writes. Docker access goes through `ReadOnlyDocker`, which allows only
//! `inspect`, `ps` and two fixed `exec` shapes (a read-only psql session and a `find` listing).
//! Output carries counts and names. It never carries row values, file names, container
//! environment, command lines or unit text.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Map, Value};

const CLASSIFICATION: &str = include_str!("../data/phase8-classification.json");

const PSQL: &str = "export PGPASSWORD=\"$POSTGRES_PASSWORD\"; exec psql --host=/var/run/postgresql -XqAt --set ON_ERROR_STOP=1 --username=\"${POSTGRES_USER:-postgres}\" --dbname=\"$1\"";

// One REPEATABLE READ snapshot answers every database question, so counts agree with each other.
const SNAPSHOT_SQL: &str = "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SELECT json_build_object(
 'databaseBytes', pg_database_size(current_database()),
 'accountsCount', (SELECT count(*) FROM app.users),
 'schemaVersion', (SELECT max(version) FROM app.schema_migrations),
 'coreLedger', (SELECT json_build_object('rows', count(*), 'max', max(version)) FROM app.schema_migrations),
 'moduleLedger', (SELECT coalesce(json_agg(json_build_object('module', module_id, 'rows', n, 'max', m) ORDER BY module_id), '[]') FROM (SELECT module_id, count(*) n, max(version) m FROM app.module_schema_migrations GROUP BY module_id) t),
 'modules', (SELECT coalesce(json_agg(json_build_object('module', module_id, 'status', status, 'prefix', table_prefix, 'runtimeRole', runtime_role, 'installRole', install_role) ORDER BY module_id), '[]') FROM app.module_installs),
 'tables', (SELECT coalesce(json_agg(json_build_object('schema', n.nspname, 'table', c.relname, 'rows', (xpath('/row/c/text()', query_to_xml(format('select count(*) as c from %I.%I', n.nspname, c.relname), false, true, '')))[1]::text::bigint) ORDER BY n.nspname, c.relname), '[]') FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE c.relkind IN ('r','p') AND n.nspname NOT IN ('pg_catalog','information_schema') AND n.nspname NOT LIKE 'pg_toast%'),
 'extensions', (SELECT coalesce(json_agg(json_build_object('name', extname, 'version', extversion) ORDER BY extname), '[]') FROM pg_extension),
 'roles', (SELECT coalesce(json_agg(json_build_object('name', rolname, 'login', rolcanlogin, 'superuser', rolsuper, 'bypassRls', rolbypassrls) ORDER BY rolname), '[]') FROM pg_roles WHERE rolname !~ '^pg_'),
 'queues', (SELECT coalesce(json_agg(json_build_object('name', name, 'policy', policy) ORDER BY name), '[]') FROM pgboss.queue),
 'jobs', (SELECT coalesce(json_agg(json_build_object('name', name, 'state', state::text, 'count', n) ORDER BY name, state::text), '[]') FROM (SELECT name, state, count(*) n FROM pgboss.job GROUP BY name, state) t),
 'schedules', (SELECT coalesce(json_agg(json_build_object('name', name, 'key', key, 'cron', cron) ORDER BY name, key), '[]') FROM pgboss.schedule));
COMMIT;
";

/// The only way this module reaches Docker. Every verb used is recorded in the report.
struct ReadOnlyDocker {
    verbs: BTreeSet<&'static str>,
}

impl ReadOnlyDocker {
    fn command(args: &[&str]) -> Command {
        let mut cmd = Command::new("docker");
        cmd.args(args).stdin(Stdio::null()).stderr(Stdio::null());
        cmd
    }

    fn run(&mut self, args: &[&str]) -> Result<Vec<u8>, String> {
        let verb = match args.first() {
            Some(&"inspect") => "inspect",
            Some(&"ps") => "ps",
            _ => return Err("The inventory is read-only and refuses this Docker command".into()),
        };
        self.verbs.insert(verb);
        let out = Self::command(args)
            .output()
            .map_err(|_| "Docker is unavailable")?;
        if !out.status.success() {
            return Err("Docker could not answer an inventory request".into());
        }
        Ok(out.stdout)
    }

    fn inspect(&mut self, id: &str) -> Result<Value, String> {
        let bytes = self.run(&["inspect", "--type", "container", id])?;
        let list: Value = serde_json::from_slice(&bytes)
            .map_err(|_| "Docker returned an unreadable inventory")?;
        list.get(0)
            .cloned()
            .ok_or_else(|| "Docker returned no container".into())
    }

    fn snapshot(&mut self, db_container: &str, db: &str) -> Result<Value, String> {
        self.verbs.insert("exec");
        let mut child = Self::command(&[
            "exec",
            "-i",
            "--env",
            "PGOPTIONS=-c default_transaction_read_only=on",
            db_container,
            "sh",
            "-c",
            PSQL,
            "moss-docker-inventory",
            db,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "Docker is unavailable")?;
        let sent = child
            .stdin
            .take()
            .unwrap()
            .write_all(SNAPSHOT_SQL.as_bytes());
        if sent.is_err() {
            let _ = child.kill();
        }
        let out = child
            .wait_with_output()
            .map_err(|_| "Could not read the source database")?;
        if sent.is_err() || !out.status.success() {
            return Err("Could not read the source database. The database container must be running with an app schema and the pg-boss schema.".into());
        }
        serde_json::from_slice(&out.stdout)
            .map_err(|_| "The source database returned an unreadable inventory".into())
    }

    /// Counts entries under `target` without reading any file content or printing names.
    fn tally(&mut self, container: &str, target: &str) -> Result<Value, String> {
        self.verbs.insert("exec");
        let mut child = Self::command(&["exec", container, "find", target, "-printf", "%y %s\\n"])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| "Docker is unavailable")?;
        let (mut files, mut bytes, mut links, mut special) = (0u64, 0u64, 0u64, 0u64);
        for line in BufReader::new(child.stdout.take().unwrap()).lines() {
            let line = line.map_err(|_| "Cannot read a mount listing")?;
            let (kind, size) = line.split_once(' ').unwrap_or((&line, "0"));
            match kind {
                "f" => {
                    files += 1;
                    bytes += size.parse::<u64>().unwrap_or(0);
                }
                "d" => {}
                "l" => links += 1,
                _ => special += 1,
            }
        }
        if !child.wait().map(|s| s.success()).unwrap_or(false) {
            return Err("A mount could not be listed".into());
        }
        Ok(json!({"files":files,"bytes":bytes,"links":links,"special":special}))
    }
}

fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("The plan needs {key}"))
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

/// Longest `table_prefix` wins, so `meals_` cannot swallow a longer module prefix.
fn module_for_table<'a>(table: &str, prefixes: &'a [(String, String)]) -> Option<&'a str> {
    prefixes
        .iter()
        .filter(|(prefix, _)| !prefix.is_empty() && table.starts_with(prefix.as_str()))
        .max_by_key(|(prefix, _)| prefix.len())
        .map(|(_, module)| module.as_str())
}

struct Classifier {
    data: Value,
    plan: Value,
    unclassified: Vec<Value>,
}

impl Classifier {
    fn module_disposition(&self, module: &str) -> Option<String> {
        if strings(&self.data["modules"]["ported"])
            .iter()
            .any(|m| m == module)
        {
            return Some("ported".into());
        }
        if strings(&self.data["modules"]["preservedInactive"])
            .iter()
            .any(|m| m == module)
        {
            return Some("not-ported-preserved-inactive".into());
        }
        self.plan_rule("moduleDispositions", "module", module)
    }

    /// Operator rules in the plan: `{key: name, disposition, reason}`, a reason is required.
    fn plan_rule(&self, list: &str, key: &str, name: &str) -> Option<String> {
        self.plan[list].as_array()?.iter().find_map(|rule| {
            (rule[key] == name
                && rule["disposition"].as_str().is_some_and(|d| !d.is_empty())
                && rule["reason"].as_str().is_some_and(|r| !r.is_empty()))
            .then(|| format!("operator:{}", rule["disposition"].as_str().unwrap()))
        })
    }

    fn flag(&mut self, kind: &str, name: &str) {
        self.unclassified.push(json!({"kind":kind,"name":name}));
    }
}

fn host_terms(containers: &[Value], project: &str) -> Vec<(String, &'static str)> {
    let mut terms = vec![(project.to_owned(), "project-name")];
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
    terms
}

fn match_terms(body: &str, terms: &[(String, &'static str)]) -> Vec<&'static str> {
    if !body.contains("docker") {
        return vec![];
    }
    let mut why: BTreeSet<&'static str> = BTreeSet::new();
    for (term, reason) in terms {
        if body.contains(term.as_str()) {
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
    fn dir(&mut self, label: &str, dir: &Path, source: &str, suffixes: &[&str]) {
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
            let enabled = std::fs::read_dir(dir)
                .map(|d| {
                    d.flatten().any(|w| {
                        w.file_name().to_string_lossy().ends_with(".wants")
                            && w.path().join(&name).exists()
                    })
                })
                .unwrap_or(false);
            self.found.push(
                json!({"source":source,"name":name,"where":label,"matched":why,"enabled":enabled}),
            );
        }
    }
}

fn host_report(
    plan: &Value,
    containers: &[Value],
    project: &str,
    bind_roots: &[String],
    self_pid: u32,
) -> Value {
    let terms = host_terms(containers, project);
    let home = std::env::var("HOME").unwrap_or_default();
    let mut units: Vec<(String, PathBuf)> = match plan["hostUnitDirs"].as_array() {
        Some(list) => strings(&json!(list))
            .into_iter()
            .map(|p| ("operator folder".to_owned(), PathBuf::from(p)))
            .collect(),
        None => {
            let mut v = vec![
                (
                    "/etc/systemd/system".to_owned(),
                    PathBuf::from("/etc/systemd/system"),
                ),
                (
                    "/run/systemd/system".to_owned(),
                    PathBuf::from("/run/systemd/system"),
                ),
                (
                    "/etc/systemd/user".to_owned(),
                    PathBuf::from("/etc/systemd/user"),
                ),
            ];
            if !home.is_empty() {
                v.push((
                    "user systemd folder".to_owned(),
                    Path::new(&home).join(".config/systemd/user"),
                ));
            }
            v
        }
    };
    units.dedup();
    let mut scan = Scan {
        terms: &terms,
        found: vec![],
        not_covered: vec![],
    };
    for (label, dir) in &units {
        scan.dir(label, dir, "systemd unit", &[".service", ".timer"]);
    }
    let cron: Vec<(String, PathBuf)> = match plan["hostCronPaths"].as_array() {
        Some(list) => strings(&json!(list))
            .into_iter()
            .map(|p| ("operator folder".to_owned(), PathBuf::from(p)))
            .collect(),
        None => [
            "/etc/cron.d",
            "/etc/cron.hourly",
            "/etc/cron.daily",
            "/etc/cron.weekly",
            "/etc/cron.monthly",
            "/var/spool/cron",
            "/var/spool/cron/crontabs",
        ]
        .iter()
        .map(|p| (p.to_string(), PathBuf::from(p)))
        .collect(),
    };
    for (label, dir) in &cron {
        scan.dir(label, dir, "cron entry", &[]);
    }
    if plan["hostCronPaths"].is_null() {
        match read_bounded(Path::new("/etc/crontab")) {
            Ok(body) => {
                let why = match_terms(&body, &terms);
                if !why.is_empty() {
                    scan.found.push(json!({"source":"cron entry","name":"crontab","where":"/etc/crontab","matched":why,"enabled":true}));
                }
            }
            Err(()) => scan.not_covered.push(json!({"what":"cron entry","where":"/etc/crontab","reason":"cannot read; not checked"})),
        }
        scan.not_covered.push(json!({"what":"cron entry","where":"other users' crontabs","reason":"readable only as root; confirm by hand"}));
    }
    // Open files under bind-mounted roots, read from /proc. Container processes show container
    // paths there, so only host processes can match a host path.
    let proc_root = plan["procRoot"].as_str().unwrap_or("/proc");
    let mut writers: BTreeMap<String, u64> = BTreeMap::new();
    let mut unreadable = 0u64;
    if !bind_roots.is_empty() {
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
                .filter(|t| bind_roots.iter().any(|r| t.starts_with(r)))
                .count() as u64;
            if hits > 0 {
                let comm = std::fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
                *writers
                    .entry(format!("{} (pid {pid})", comm.trim()))
                    .or_default() += hits;
            }
        }
    }
    let mut not_covered = scan.not_covered.clone();
    if unreadable > 0 {
        not_covered.push(json!({"what":"host processes with open files","where":format!("{unreadable} processes"),"reason":"owned by another user; run as root to cover them"}));
    }
    json!({"units":scan.found.iter().filter(|f| f["source"] == "systemd unit").collect::<Vec<_>>(),
        "cron":scan.found.iter().filter(|f| f["source"] == "cron entry").collect::<Vec<_>>(),
        "openFileProcesses":writers.iter().map(|(p, n)| json!({"process":p,"openFiles":n})).collect::<Vec<_>>(),
        "notCovered":not_covered})
}

pub fn inventory(plan: &Value) -> Result<Value, String> {
    if !cfg!(target_os = "linux") {
        return Err("The Docker inventory runs on a Linux Docker host".into());
    }
    let data: Value = serde_json::from_str(CLASSIFICATION)
        .map_err(|_| "The shipped classification is damaged")?;
    let project = text(plan, "project")?;
    let database = text(plan, "database")?;
    let postgres = text(plan, "postgres")?;
    let mut docker = ReadOnlyDocker {
        verbs: BTreeSet::new(),
    };
    let mut cl = Classifier {
        data,
        plan: plan.clone(),
        unclassified: vec![],
    };

    // Containers: everything in the project, plus anything the plan names.
    let listed = docker.run(&[
        "ps",
        "-aq",
        "--no-trunc",
        "--filter",
        &format!("label=com.docker.compose.project={project}"),
    ])?;
    let mut infos: Vec<Value> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut planned: Vec<String> = strings(&plan["writers"]);
    planned.push(postgres.to_owned());
    for name in planned
        .iter()
        .map(String::as_str)
        .chain(String::from_utf8_lossy(&listed).lines())
    {
        let info = docker.inspect(name)?;
        if info["Config"]["Labels"]["com.docker.compose.project"] != project {
            return Err("A named container does not belong to the Compose project".into());
        }
        if seen.insert(info["Id"].as_str().unwrap_or("").to_owned()) {
            infos.push(info);
        }
    }
    let db_id = docker.inspect(postgres)?["Id"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    let is_listed = |info: &Value| {
        let id = info["Id"].as_str().unwrap_or("");
        let name = info["Name"].as_str().unwrap_or("").trim_start_matches('/');
        planned.iter().any(|p| p == id || p == name) || id == db_id
    };

    // Mounts: every persistent mount needs one plan entry, exactly as the exporter requires.
    let plan_mounts = plan["mounts"].as_array().cloned().unwrap_or_default();
    let mut used = BTreeSet::new();
    let (mut containers_out, mut mounts_out, mut roots_out, mut bind_roots) =
        (vec![], vec![], vec![], vec![]);
    for info in &infos {
        let name = info["Name"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches('/')
            .to_owned();
        let service = info["Config"]["Labels"]["com.docker.compose.service"]
            .as_str()
            .unwrap_or(&name)
            .to_owned();
        let running = info["State"]["Running"] == true;
        if !is_listed(info) {
            cl.flag("container", &service);
        }
        containers_out.push(json!({"service":service,"image":info["Config"]["Image"],"imageId":info["Image"],
            "running":running,"restartPolicy":info["HostConfig"]["RestartPolicy"]["Name"],
            "networks":info["NetworkSettings"]["Networks"].as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default(),
            "listedInPlan":is_listed(info),"isDatabase":info["Id"].as_str() == Some(db_id.as_str())}));
        for mount in info["Mounts"].as_array().cloned().unwrap_or_default() {
            let target = mount["Destination"].as_str().unwrap_or("").to_owned();
            let kind = mount["Type"].as_str().unwrap_or("").to_owned();
            if kind == "bind" {
                if let Some(src) = mount["Source"].as_str() {
                    bind_roots.push(src.to_owned());
                }
            }
            let label = format!("{service}:{target}");
            if info["Id"].as_str() == Some(db_id.as_str()) {
                if target == "/var/lib/postgresql/data" {
                    mounts_out.push(json!({"container":service,"target":target,"type":kind,"disposition":"database-dump"}));
                } else {
                    cl.flag("mount", &label);
                    mounts_out.push(
                        json!({"container":service,"target":target,"type":kind,"disposition":null}),
                    );
                }
                continue;
            }
            let found: Vec<_> = plan_mounts
                .iter()
                .enumerate()
                .filter(|(_, m)| {
                    m["target"] == target.as_str()
                        && (m["container"] == name.as_str()
                            || m["container"] == info["Id"]
                            || m["container"] == service.as_str())
                })
                .collect();
            if found.len() != 1 {
                cl.flag("mount", &label);
                mounts_out.push(
                    json!({"container":service,"target":target,"type":kind,"disposition":null}),
                );
                continue;
            }
            let (index, m) = found[0];
            used.insert(index);
            let disposition = m["disposition"].as_str().unwrap_or("");
            if !["transferred", "preserved-inactive", "reconstructed"].contains(&disposition)
                || m["reason"].as_str().is_none() && disposition != "transferred"
            {
                cl.flag("mount", &label);
            }
            mounts_out.push(
                json!({"container":service,"target":target,"type":kind,"disposition":disposition}),
            );
            if disposition == "transferred" || disposition == "preserved-inactive" {
                let tally = if running {
                    docker.tally(info["Id"].as_str().unwrap_or(""), &target)
                } else {
                    Err("container stopped".to_owned())
                };
                let mut root = json!({"archive":m["archive"],"container":service,"target":target,"disposition":disposition});
                match tally {
                    Ok(t) => {
                        root["measured"] = json!(true);
                        for (k, v) in t.as_object().unwrap() {
                            root[k] = v.clone();
                        }
                        if t["links"] != 0 || t["special"] != 0 {
                            cl.flag("capturedRootHoldsLinksOrSpecialFiles", &label);
                        }
                    }
                    Err(reason) => {
                        root["measured"] = json!(false);
                        cl.flag("capturedRootNotMeasured", &label);
                        root["reason"] = json!(reason);
                    }
                }
                roots_out.push(root);
            }
        }
    }
    for (i, m) in plan_mounts.iter().enumerate() {
        if !used.contains(&i) {
            cl.flag(
                "planMountNotOnSource",
                &format!(
                    "{}:{}",
                    m["container"].as_str().unwrap_or("?"),
                    m["target"].as_str().unwrap_or("?")
                ),
            );
        }
    }

    // Database: one snapshot.
    let snap = docker.snapshot(&db_id, database)?;
    let modules = snap["modules"].as_array().cloned().unwrap_or_default();
    let mut prefixes: Vec<(String, String)> = vec![];
    let mut module_ids = BTreeSet::new();
    let mut allowed_roles: BTreeSet<String> = strings(&cl.data["roles"]).into_iter().collect();
    let mut modules_out = vec![];
    for m in &modules {
        let id = m["module"].as_str().unwrap_or("").to_owned();
        if let Some(p) = m["prefix"].as_str() {
            prefixes.push((p.to_owned(), id.clone()));
        }
        for role in ["runtimeRole", "installRole"] {
            if let Some(r) = m[role].as_str() {
                allowed_roles.insert(r.to_owned());
            }
        }
        module_ids.insert(id.clone());
        let disposition = cl.module_disposition(&id);
        if disposition.is_none() {
            cl.flag("module", &id);
        }
        modules_out.push(json!({"module":id,"status":m["status"],"disposition":disposition}));
    }
    let mut by_disposition: BTreeMap<String, u64> = BTreeMap::new();
    let mut tables_out = vec![];
    for t in snap["tables"].as_array().cloned().unwrap_or_default() {
        let schema = t["schema"].as_str().unwrap_or("");
        let table = t["table"].as_str().unwrap_or("");
        let disposition: Option<String> = match schema {
            "pgboss" => Some("queue-ledger-preserved-with-import-records".into()),
            "app" => match module_for_table(table, &prefixes) {
                Some(module) => Some(match cl.module_disposition(module).as_deref() {
                    Some(d) if d.contains("preserved-inactive") => {
                        "module-not-ported-preserved-inactive".to_owned()
                    }
                    Some(_) => "module-transferred".to_owned(),
                    None => "module-unknown".to_owned(),
                }),
                None => {
                    if strings(&cl.data["coreTables"]).iter().any(|c| c == table) {
                        Some("core-transferred".into())
                    } else {
                        cl.plan_rule("tableDispositions", "table", &format!("app.{table}"))
                    }
                }
            },
            other => cl.plan_rule("tableDispositions", "schema", other),
        };
        match &disposition {
            Some(d) if d != "module-unknown" => {}
            _ => cl.flag("table", &format!("{schema}.{table}")),
        }
        *by_disposition
            .entry(disposition.clone().unwrap_or_else(|| "UNCLASSIFIED".into()))
            .or_default() += 1;
        tables_out.push(
            json!({"table":format!("{schema}.{table}"),"rows":t["rows"],"disposition":disposition}),
        );
    }
    let roles_out: Vec<Value> = snap["roles"].as_array().cloned().unwrap_or_default().into_iter().map(|r| {
        let name = r["name"].as_str().unwrap_or("").to_owned();
        let known = allowed_roles.contains(&name) || cl.plan_rule("roleDispositions", "role", &name).is_some();
        if !known {
            cl.flag("role", &name);
        }
        json!({"role":name,"login":r["login"],"superuser":r["superuser"],"bypassRls":r["bypassRls"],"disposition":if known {json!("known")} else {Value::Null}})
    }).collect();

    // Job kinds: queues, queued jobs and schedules, all classified by name.
    let mut names: BTreeSet<String> = BTreeSet::new();
    for key in ["queues", "jobs", "schedules"] {
        for row in snap[key].as_array().into_iter().flatten() {
            if let Some(n) = row["name"].as_str() {
                names.insert(n.to_owned());
            }
        }
    }
    let manifest_kinds = cl.data["manifestKinds"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let internal = strings(&cl.data["internalQueuePrefixes"]);
    let mut kinds_out = vec![];
    for name in &names {
        let mut states = Map::new();
        for job in snap["jobs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|j| j["name"] == name.as_str())
        {
            states.insert(
                job["state"].as_str().unwrap_or("").to_owned(),
                job["count"].clone(),
            );
        }
        let schedules = snap["schedules"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["name"] == name.as_str())
            .count();
        let entry = cl.data["queues"].get(name.as_str()).cloned();
        let row = if let Some(e) = entry {
            json!({"queue":name,"disposition":"known","rust":e["rust"],"outside":e["outside"],"fixture":e["fixture"]})
        } else if internal.iter().any(|p| name.starts_with(p)) {
            json!({"queue":name,"disposition":"internal","rust":[],"outside":"none","fixture":"none-needed"})
        } else if let Some((module, rest)) = name
            .split_once('.')
            .filter(|(m, _)| module_ids.contains(*m))
        {
            let key = format!("{module}:{rest}");
            let target = manifest_kinds.get(&key);
            if target.is_none() && cl.plan_rule("queueDispositions", "queue", name).is_none() {
                cl.flag("jobKind", name);
            }
            json!({"queue":name,"disposition":"module-queue","rust":if target.is_some() {json!([key])} else {json!([])},
                "outside":target.map(|t| t["outside"].clone()).unwrap_or(Value::Null),
                "fixture":target.map(|t| t["fixture"].clone()).unwrap_or(Value::Null),
                "noManifestJob":target.is_none()})
        } else if cl.plan_rule("queueDispositions", "queue", name).is_some() {
            json!({"queue":name,"disposition":"operator","rust":[],"outside":null,"fixture":null})
        } else {
            cl.flag("jobKind", name);
            json!({"queue":name,"disposition":null,"rust":[],"outside":null,"fixture":null})
        };
        let mut row = row;
        row["jobsByState"] = Value::Object(states);
        row["schedules"] = json!(schedules);
        kinds_out.push(row);
    }

    // Parity checklist source: every manifest kind and every host kind, from the shared data.
    let present: BTreeSet<String> = kinds_out.iter().flat_map(|k| strings(&k["rust"])).collect();
    let checklist_kinds: Vec<Value> = manifest_kinds.iter().map(|(k, v)| {
        let (module, key) = k.split_once(':').unwrap_or((k, ""));
        json!({"kind":k,"module":module,"key":key,"outside":v["outside"],"fixture":v["fixture"],"seenOnSource":present.contains(k)})
    }).collect();
    let host_kinds: Vec<Value> = cl.data["queues"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, v)| v["rust"].as_array().is_some_and(|a| a.is_empty()))
        .map(|(n, v)| json!({"queue":n,"outside":v["outside"],"fixture":v["fixture"]}))
        .collect();
    let uncovered: Vec<Value> = checklist_kinds
        .iter()
        .chain(host_kinds.iter())
        .filter(|k| k["fixture"] == "uncovered")
        .cloned()
        .collect();
    let installed_ported: Vec<&str> = modules
        .iter()
        .filter_map(|m| m["module"].as_str())
        .collect();
    let ported = strings(&cl.data["modules"]["ported"]);

    let host = host_report(plan, &infos, project, &bind_roots, std::process::id());
    let unclassified = cl.unclassified.clone();
    Ok(json!({"kind":"moss-docker-inventory","version":1,
        "readOnly":{"dockerVerbs":docker.verbs.iter().collect::<Vec<_>>(),"fenced":false},
        "project":project,"containers":containers_out,"mounts":mounts_out,"capturedRoots":roots_out,
        "database":{"bytes":snap["databaseBytes"],"accounts":snap["accountsCount"],"schemaVersion":snap["schemaVersion"],"extensions":snap["extensions"]},
        "ledgers":{"core":snap["coreLedger"],"modules":snap["moduleLedger"]},
        "modules":modules_out,"roles":roles_out,
        "tables":{"total":tables_out.len(),"byDisposition":by_disposition,"list":tables_out},
        "jobKinds":kinds_out,"schedules":snap["schedules"].as_array().map(|a| a.len()).unwrap_or(0),
        "host":host,
        "parityChecklist":{"manifestKinds":checklist_kinds,"hostKinds":host_kinds,"needOutsideServiceNoFixture":uncovered,
            "modules":ported.iter().map(|m| json!({"module":m,"installedOnSource":installed_ported.contains(&m.as_str())})).collect::<Vec<_>>()},
        "unclassified":unclassified}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_inventory_refuses_every_mutating_docker_verb() {
        let mut d = ReadOnlyDocker {
            verbs: BTreeSet::new(),
        };
        for verb in [
            "stop", "update", "start", "kill", "rm", "network", "cp", "run", "exec", "restart",
        ] {
            assert!(d.run(&[verb, "x"]).is_err(), "{verb}");
        }
        assert!(d.verbs.is_empty());
    }

    #[test]
    fn the_longest_table_prefix_wins() {
        let p = vec![
            ("a_".to_owned(), "short".to_owned()),
            ("a_b_".to_owned(), "long".to_owned()),
        ];
        assert_eq!(module_for_table("a_b_t", &p), Some("long"));
        assert_eq!(module_for_table("zzz", &p), None);
    }

    // The shipped data must match the manifests it was written from.
    #[test]
    fn classification_covers_every_manifest_job_and_module() {
        let data: Value = serde_json::from_str(CLASSIFICATION).unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules");
        let (mut kinds, mut ids) = (BTreeSet::new(), BTreeSet::new());
        for dir in std::fs::read_dir(root).unwrap().flatten() {
            let Ok(body) = std::fs::read(dir.path().join("moss.module.json")) else {
                continue;
            };
            let m: Value = serde_json::from_slice(&body).unwrap();
            let id = m["id"].as_str().unwrap().to_owned();
            for job in m["jobs"].as_object().into_iter().flatten() {
                kinds.insert(format!("{id}:{}", job.0));
            }
            ids.insert(id);
        }
        let shipped: BTreeSet<String> = data["manifestKinds"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(kinds, shipped);
        assert_eq!(
            ids,
            strings(&data["modules"]["ported"]).into_iter().collect()
        );
        for (queue, entry) in data["queues"].as_object().unwrap() {
            for target in strings(&entry["rust"]) {
                assert!(shipped.contains(&target), "{queue} -> {target}");
            }
        }
    }
}
