//! Database lifecycle recovery proofs for the launcher service.
//! Stand-in `moss-db` and `moss-server` scripts replace the real programs.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use moss_launcher::{database, service};

const DATABASE: &str = r#"#!/bin/sh
root="$3"
case "$1" in
  status) if [ -f "$root/pid" ]; then echo "{\"supervisor_pid\":$(cat "$root/pid"),\"ready\":true}"; else echo '{}'; fi ;;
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
    fn new(database_script: &str) -> Self {
        let root = std::env::temp_dir().join(format!("moss-db-recovery-{}", uuid::Uuid::new_v4()));
        let install = root.join("programs");
        let instance = root.join("instance");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::create_dir_all(instance.join("database")).unwrap();
        for (name, body) in [("moss-db", database_script), ("moss-server", SERVER)] {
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
        let _ = database::stop_database(&self.install, &self.instance);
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

#[test]
fn a_database_that_exits_under_a_running_server_is_started_again() {
    let fixture = Fixture::new(DATABASE);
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

#[test]
fn ensure_database_waits_until_a_starting_supervisor_is_ready() {
    // Every second status fails, which must not look like a stopped database.
    const STARTING_DB: &str = r#"#!/bin/sh
root="$3"
case "$1" in
  status)
    if [ -f "$root/ready" ]; then
      echo '{"supervisor_pid":424242,"ready":true}'
    elif [ -f "$root/answered" ]; then
      rm "$root/answered"; exit 1
    elif [ -f "$root/starting" ]; then
      echo 1 > "$root/answered"; echo '{"supervisor_pid":424242,"ready":false}'
    else
      echo '{}'
    fi
    ;;
  up) echo up >> "$root/ups"; echo '{"event":"ready"}'; exec sleep 60 ;;
  stop) rm -f "$root/starting" "$root/ready" ;;
esac
"#;
    let fixture = Fixture::new(STARTING_DB);
    let db_dir = fixture.instance.join("database");
    std::fs::write(db_dir.join("starting"), "1").unwrap();

    let marker = db_dir.clone();
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        std::fs::write(marker.join("ready"), "1").unwrap();
    });

    database::ensure_database(&fixture.install, &fixture.instance, false).unwrap();
    assert!(
        db_dir.join("ready").exists(),
        "ensure_database returned before the starting supervisor became ready"
    );
    assert_eq!(
        starts(&fixture.instance),
        0,
        "ensure_database should wait on the existing supervisor instead of spawning a second one"
    );
    releaser.join().unwrap();
}

#[test]
fn ensure_database_restarts_after_a_stopping_supervisor_exits() {
    const STOPPING_DB: &str = r#"#!/bin/sh
root="$3"
case "$1" in
  status)
    if [ -f "$root/pid" ]; then
      echo "{\"supervisor_pid\":$(cat "$root/pid"),\"ready\":true}"
    elif [ -f "$root/stopping" ]; then
      echo '{"supervisor_pid":424242,"ready":false}'
    else
      echo '{}'
    fi
    ;;
  up)
    if [ -f "$root/stopping" ]; then echo 1 > "$root/overlapped"; fi
    echo $$ > "$root/pid"; echo up >> "$root/ups"; echo '{"event":"ready"}'; exec sleep 60 ;;
  stop)
    if [ -f "$root/pid" ]; then kill "$(cat "$root/pid")"; rm -f "$root/pid"; fi
    rm -f "$root/stopping"
    ;;
esac
"#;
    let fixture = Fixture::new(STOPPING_DB);
    let db_dir = fixture.instance.join("database");
    std::fs::write(db_dir.join("stopping"), "1").unwrap();

    let marker = db_dir.clone();
    let finisher = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        let _ = std::fs::remove_file(marker.join("stopping"));
    });

    database::ensure_database(&fixture.install, &fixture.instance, false).unwrap();
    finisher.join().unwrap();
    assert!(
        !db_dir.join("overlapped").exists(),
        "a second supervisor was started while the old one was still stopping"
    );
    assert_eq!(
        starts(&fixture.instance),
        1,
        "ensure_database must start a fresh supervisor after the stopping one exits"
    );
    assert!(
        db_dir.join("pid").exists(),
        "a live ready supervisor must be running after ensure_database returns"
    );
}

#[test]
fn a_status_that_fails_or_hangs_neither_starts_a_second_database_nor_blocks_the_service() {
    // Fails first, then hangs. The supervisor may be fine, so nothing may be started.
    const SILENT_DB: &str = r#"#!/bin/sh
root="$3"
case "$1" in
  status) echo asked >> "$root/asked"; if [ -f "$root/failed" ]; then exec sleep 60; fi; echo 1 > "$root/failed"; exit 1 ;;
  up) echo up >> "$root/ups"; exec sleep 60 ;;
esac
"#;
    let fixture = Fixture::new(SILENT_DB);
    let asked = fixture.instance.join("database/asked");
    let mut watch = database::DatabaseWatch::new(&fixture.install, &fixture.instance);
    let until = Instant::now() + Duration::from_secs(30);
    let mut longest = Duration::ZERO;
    let mut last_hang: Option<Instant> = None;
    let mut shortest_gap = Duration::MAX;
    while Instant::now() < until
        && std::fs::read_to_string(&asked).map_or(0, |t| t.lines().count()) < 3
    {
        let clock = Instant::now();
        watch.tick();
        longest = longest.max(clock.elapsed());
        if clock.elapsed() > Duration::from_secs(4) {
            if let Some(ended) = last_hang {
                shortest_gap = shortest_gap.min(clock - ended);
            }
            last_hang = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        longest > Duration::from_secs(4) && longest < Duration::from_secs(15),
        "a hung status held the service loop for {longest:?}"
    );
    assert!(
        shortest_gap >= Duration::from_millis(500) && shortest_gap < Duration::MAX,
        "the service loop got only {shortest_gap:?} between two hung answers"
    );
    assert_eq!(starts(&fixture.instance), 0);
}

#[test]
fn a_restart_cut_off_by_stop_leaves_no_database_behind() {
    // The supervisor takes half a second before `status` and `stop` can see it.
    const SLOW_DB: &str = r#"#!/bin/sh
root="$3"
case "$1" in
  status) if [ -f "$root/pid" ]; then echo "{\"supervisor_pid\":$(cat "$root/pid"),\"ready\":true}"; else echo '{}'; fi ;;
  up) echo $$ > "$root/spawned"; sleep 0.5; echo $$ > "$root/pid"; exec sleep 60 ;;
  stop) if [ -f "$root/pid" ]; then kill "$(cat "$root/pid")"; rm -f "$root/pid"; fi ;;
esac
"#;
    let fixture = Fixture::new(SLOW_DB);
    let spawned = fixture.instance.join("database/spawned");
    let mut watch = database::DatabaseWatch::new(&fixture.install, &fixture.instance);
    let until = Instant::now() + Duration::from_secs(10);
    while !spawned.exists() && Instant::now() < until {
        watch.tick();
        std::thread::sleep(Duration::from_millis(20));
    }
    let pid = std::fs::read_to_string(&spawned).expect("the watcher starts the database");
    drop(watch);

    std::thread::sleep(Duration::from_millis(800));
    let alive = std::process::Command::new("kill")
        .args(["-0", pid.trim()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(!alive, "the database outlived the service");
}
