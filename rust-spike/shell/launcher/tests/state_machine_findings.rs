//! Proofs for the state machine audit. Each ignored test fails while its finding is open.
//! Findings are described in docs/architecture/state-machines.md.
//! Stand-in `moss-db` and `moss-server` scripts replace the real programs.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use moss_launcher::service;

const DATABASE: &str = r#"#!/bin/sh
root="$3"
case "$1" in
  status) if [ -f "$root/pid" ]; then echo "{\"supervisor_pid\":$(cat "$root/pid")}"; else echo '{}'; fi ;;
  up) echo $$ > "$root/pid"; echo up >> "$root/ups"; echo '{"event":"ready"}'; exec sleep 60 ;;
  stop) if [ -f "$root/pid" ]; then kill "$(cat "$root/pid")"; rm -f "$root/pid"; fi ;;
esac
"#;

/// Runs until the owner's Stop marker appears, for at most 30 seconds.
const SERVER: &str = r#"#!/bin/sh
echo started > "$2/server-started"
n=0
while [ ! -f "$2/service-stopped" ] && [ $n -lt 300 ]; do sleep 0.1; n=$((n+1)); done
"#;

struct Fixture {
    root: PathBuf,
    install: PathBuf,
    instance: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("moss-findings-{}", uuid::Uuid::new_v4()));
        let install = root.join("programs");
        let instance = root.join("instance");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::create_dir_all(instance.join("database")).unwrap();
        for (name, body) in [("moss-db", DATABASE), ("moss-server", SERVER)] {
            std::fs::write(install.join(name), body).unwrap();
            std::fs::set_permissions(install.join(name), std::fs::Permissions::from_mode(0o755))
                .unwrap();
        }
        Self {
            root,
            install,
            instance,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn wait_for(limit: Duration, ready: impl Fn() -> bool) -> bool {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        if ready() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    ready()
}

fn starts(instance: &Path) -> usize {
    std::fs::read_to_string(instance.join("database/ups")).map_or(0, |t| t.lines().count())
}

/// F-08-2: the service watches the server only, so a database that exits stays down.
#[test]
#[ignore = "state machine audit finding F-08-2"]
fn a_database_that_exits_under_a_running_server_is_started_again() {
    let fixture = Fixture::new();
    let (install, instance) = (fixture.install.clone(), fixture.instance.clone());
    let run = std::thread::spawn(move || service::run(&install, &instance));
    let instance = &fixture.instance;
    assert!(
        wait_for(Duration::from_secs(20), || instance
            .join("server-started")
            .exists()),
        "the server must start"
    );
    assert_eq!(starts(instance), 1);

    let pid = std::fs::read_to_string(instance.join("database/pid")).unwrap();
    std::fs::remove_file(instance.join("database/pid")).unwrap();
    let killed = std::process::Command::new("kill")
        .arg(pid.trim())
        .status()
        .unwrap();
    assert!(killed.success());

    let restarted = wait_for(Duration::from_secs(10), || starts(instance) > 1);
    let still_running = !run.is_finished();
    std::fs::write(instance.join(service::STOPPED), b"Stopped by the owner\n").unwrap();
    run.join().unwrap().unwrap();
    assert!(still_running, "the service must outlive the database");
    assert!(
        restarted,
        "the database stayed down for 10 seconds under a running server"
    );
}

/// F-07-1: a restore killed after it fenced the server leaves these files and no worker.
/// The files are written by hand at that boundary; the killed worker cannot undo them.
#[test]
#[ignore = "state machine audit finding F-07-1"]
fn a_server_starts_again_after_its_restore_was_killed() {
    let fixture = Fixture::new();
    let (install, instance) = (&fixture.install, &fixture.instance);
    std::fs::write(
        instance.join("backup-restore.json"),
        br#"{"step":"switching"}"#,
    )
    .unwrap();
    for name in [portability::update_fence::FILE, service::STOPPED] {
        std::fs::write(instance.join(name), b"Restore in progress\n").unwrap();
    }

    let (programs, folder) = (install.clone(), instance.clone());
    let run = std::thread::spawn(move || service::run(&programs, &folder));
    let started = wait_for(Duration::from_secs(10), || {
        instance.join("server-started").exists()
    });
    std::fs::write(instance.join(service::STOPPED), b"Stopped by the owner\n").unwrap();
    let result = run.join().unwrap();
    assert!(
        started,
        "the server never started and the service reported {result:?}"
    );
}
