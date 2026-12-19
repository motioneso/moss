//! Detailed logging for building and testing.
//!
//! The owner switches it on and off in the app. While it is on, each step and failure of the
//! parts that broke for people (sign-ins, module installs, updates, refusals, chat model calls)
//! writes one JSON line through the same redaction as every other log line.
//!
//! A line carries fixed step names, fixed failure reasons and a few short named values such as
//! a module id. It never carries an error's own text, a URL, a query, a header, a reply body
//! or message text, because those can hold a token that no field name gives away.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use chrono::Utc;
use serde_json::{json, Map, Value};

use crate::redact::{redact_json, redact_text};

/// File in the instance folder that remembers the switch. A missing or unreadable file means on.
pub const SETTING_FILE: &str = "logging.json";

/// The desktop app's own log, written next to its data.
pub const APP_LOG_FILE: &str = "moss-app.log";

/// A log file past this size is copied to `<name>.1` and emptied.
pub const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

/// How many rotated copies each log keeps.
pub const KEEP_ROTATED: u32 = 2;

/// Logs in the instance folder that the sweep keeps small.
/// Logs a launcher opens for appending. `database.log` is reopened empty at each start, so a
/// copy-and-empty would leave its writer at a stale offset.
const SWEPT: [&str; 2] = ["server.log", "runner.log"];

/// Longest value a named field may carry.
const FIELD_LIMIT: usize = 120;

static DETAILED: AtomicBool = AtomicBool::new(true);
static FOLDER: OnceLock<PathBuf> = OnceLock::new();
static FILE_SINK: OnceLock<PathBuf> = OnceLock::new();
static FILE_LOCK: Mutex<()> = Mutex::new(());
static FILE_WRITES: AtomicU64 = AtomicU64::new(0);

/// Whether detailed lines are written.
pub fn detailed() -> bool {
    DETAILED.load(Ordering::Relaxed)
}

/// Reads the saved switch for an instance. Absent or unreadable means on.
pub fn saved(folder: &Path) -> bool {
    fs::read(folder.join(SETTING_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| value.get("detailed").and_then(Value::as_bool))
        .unwrap_or(true)
}

/// Remembers the instance folder, loads the saved switch and starts keeping the instance's
/// logs small. Call once at server start.
pub fn init(folder: &Path) {
    if FOLDER.set(folder.to_path_buf()).is_err() {
        return;
    }
    DETAILED.store(saved(folder), Ordering::Relaxed);
    let folder = folder.to_path_buf();
    let _ = std::thread::Builder::new()
        .name("log-rotation".into())
        .spawn(move || loop {
            for name in SWEPT {
                let _ = rotate(&folder.join(name), MAX_LOG_BYTES, KEEP_ROTATED);
            }
            std::thread::sleep(Duration::from_secs(60));
        });
    note(
        "logging",
        "detailed-logging-state",
        &[("on", if detailed() { "yes" } else { "no" })],
    );
}

/// Changes the switch now and saves it. Returns false when the choice could not be saved, in
/// which case it still applies until the server restarts.
pub fn set_detailed(on: bool) -> bool {
    // The change is written down even when detailed lines are off.
    log_always(
        "logging",
        "detailed-logging-changed",
        &[("on", if on { "yes" } else { "no" })],
    );
    // One change at a time, so two saves never share the temporary file.
    let _one = SETTING_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    DETAILED.store(on, Ordering::Relaxed);
    match FOLDER.get() {
        Some(folder) => write_setting(folder, on).is_ok(),
        None => true,
    }
}

static SETTING_LOCK: Mutex<()> = Mutex::new(());

fn write_setting(folder: &Path, on: bool) -> std::io::Result<()> {
    let tmp = folder.join("logging.json.tmp");
    let result = write_temp(&tmp, on).and_then(|()| fs::rename(&tmp, folder.join(SETTING_FILE)));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn write_temp(tmp: &Path, on: bool) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(tmp)?;
    file.write_all(json!({ "detailed": on }).to_string().as_bytes())?;
    file.sync_all()
}

/// One step went by.
pub fn step(component: &'static str, step: &'static str) {
    note(component, step, &[]);
}

/// One step went by, with a few short named values (ids, counts, kinds). Values are masked
/// like any log text and cut short.
pub fn note(component: &'static str, step: &'static str, fields: &[(&'static str, &str)]) {
    if detailed() {
        write_line(line(component, step, None, fields));
    }
}

/// One step failed. `reason` is a fixed phrase naming the cause, never an error's own text.
pub fn fail(component: &'static str, step: &'static str, reason: &'static str) {
    fail_with(component, step, reason, &[]);
}

/// A failure with short named values, such as the module id.
pub fn fail_with(
    component: &'static str,
    step: &'static str,
    reason: &'static str,
    fields: &[(&'static str, &str)],
) {
    if detailed() {
        write_line(line(component, step, Some(reason), fields));
    }
}

/// The kind of an I/O failure as a fixed word, for use as a reason.
pub fn io_reason(error: &std::io::Error) -> &'static str {
    use std::io::ErrorKind::*;
    match error.kind() {
        NotFound => "not found",
        PermissionDenied => "permission denied",
        ConnectionRefused => "connection refused",
        ConnectionReset => "connection reset",
        TimedOut => "timed out",
        AlreadyExists => "already exists",
        UnexpectedEof => "ended early",
        _ => "input or output failed",
    }
}

fn log_always(component: &'static str, step: &'static str, fields: &[(&'static str, &str)]) {
    write_line(line(component, step, None, fields));
}

fn line(
    component: &'static str,
    step: &'static str,
    reason: Option<&'static str>,
    fields: &[(&'static str, &str)],
) -> Value {
    let mut map = Map::new();
    map.insert("level".into(), json!("debug"));
    map.insert("component".into(), json!(component));
    map.insert("step".into(), json!(step));
    if let Some(reason) = reason {
        map.insert("failed".into(), json!(reason));
    }
    for (name, value) in fields {
        let masked: String = redact_text(value).chars().take(FIELD_LIMIT).collect();
        map.insert((*name).into(), Value::String(masked));
    }
    Value::Object(map)
}

/// Sends every line to this file instead of standard error. The desktop app uses it, because
/// it has no log of its own to attach to.
pub fn use_file(path: &Path) {
    let _ = FILE_SINK.set(path.to_path_buf());
}

fn write_line(mut line: Value) {
    let Some(path) = FILE_SINK.get() else {
        crate::http::log(line);
        return;
    };
    if let Value::Object(fields) = &mut line {
        fields.insert("time".into(), Value::from(Utc::now().timestamp_millis()));
    }
    let text = redact_json(&line).to_string();
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if FILE_WRITES.fetch_add(1, Ordering::Relaxed) % 100 == 0 {
        let _ = rotate(path, MAX_LOG_BYTES, KEEP_ROTATED);
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    if let Ok(mut file) = options.open(path) {
        let _ = writeln!(file, "{text}");
    }
}

/// Keeps `path` from growing without limit. Past `max` bytes the file is copied to `<path>.1`
/// (older copies shift up, the oldest past `keep` is deleted) and then emptied in place. It is
/// emptied rather than renamed because the server and the programs it starts hold the file
/// open for appending and keep writing to it.
pub fn rotate(path: &Path, max: u64, keep: u32) -> std::io::Result<bool> {
    let Ok(meta) = fs::metadata(path) else {
        return Ok(false);
    };
    if meta.len() <= max {
        return Ok(false);
    }
    let numbered = |n: u32| {
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".{n}"));
        PathBuf::from(name)
    };
    if keep > 0 {
        // The copy is made first, so a failed copy leaves the older copies in place.
        let pending = numbered(0);
        fs::copy(path, &pending)?;
        let _ = fs::remove_file(numbered(keep));
        for n in (1..keep).rev() {
            let from = numbered(n);
            if from.exists() {
                fs::rename(from, numbered(n + 1))?;
            }
        }
        fs::rename(pending, numbered(1))?;
    }
    OpenOptions::new().write(true).open(path)?.set_len(0)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_broken_setting_means_on() {
        let dir = tempfile::tempdir().unwrap();
        assert!(saved(dir.path()));
        fs::write(dir.path().join(SETTING_FILE), b"not json").unwrap();
        assert!(saved(dir.path()));
        write_setting(dir.path(), false).unwrap();
        assert!(!saved(dir.path()));
        write_setting(dir.path(), true).unwrap();
        assert!(saved(dir.path()));
    }

    #[test]
    fn rotation_keeps_a_fixed_number_of_copies_and_empties_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("server.log");
        for round in 0..5u8 {
            fs::write(&log, vec![b'a' + round; 100]).unwrap();
            assert!(rotate(&log, 50, 2).unwrap());
            assert_eq!(fs::metadata(&log).unwrap().len(), 0);
        }
        assert_eq!(fs::read(dir.path().join("server.log.1")).unwrap()[0], b'e');
        assert_eq!(fs::read(dir.path().join("server.log.2")).unwrap()[0], b'd');
        assert!(!dir.path().join("server.log.3").exists());
        fs::write(&log, b"small").unwrap();
        assert!(!rotate(&log, 50, 2).unwrap());
    }

    #[test]
    fn a_rotated_log_keeps_taking_appended_lines() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("server.log");
        let mut writer = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .unwrap();
        writer.write_all(&[b'x'; 100]).unwrap();
        assert!(rotate(&log, 50, 2).unwrap());
        writer.write_all(b"after\n").unwrap();
        assert_eq!(fs::read(&log).unwrap(), b"after\n");
    }

    #[test]
    fn named_values_are_masked_and_cut_short() {
        let value = line(
            "agent",
            "start",
            Some("no token"),
            &[
                ("url", "https://u:SENTINEL-pw@host/x"),
                ("long", &"z".repeat(500)),
            ],
        );
        let text = redact_json(&value).to_string();
        assert!(!text.contains("SENTINEL-pw"), "{text}");
        assert!(value["long"].as_str().unwrap().len() <= FIELD_LIMIT);
        assert_eq!(value["failed"], "no token");
    }
}
