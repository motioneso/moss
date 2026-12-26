//! The Windows stop request: a file in the install's private run folder that names the
//! supervisor's process id. Windows has no termination signal for a background program.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const NAME: &str = "stop-request";

/// How long to retry while another program has the request open.
const IN_USE_WAIT: Duration = Duration::from_secs(1);

/// Asks supervisor `pid` to stop. The file is written whole, then renamed into place, so the
/// supervisor never reads it half made. Each caller writes its own pending file, because
/// several programs may ask at once.
pub fn write(run: &Path, pid: i32) -> io::Result<()> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let turn = NEXT.fetch_add(1, Ordering::Relaxed);
    let pending = run.join(format!("{NAME}.{}.{turn}.tmp", std::process::id()));
    let sent = std::fs::write(&pending, pid.to_string()).and_then(|_| replace(&pending, run));
    if sent.is_err() {
        let _ = std::fs::remove_file(&pending);
    }
    sent
}

fn replace(pending: &Path, run: &Path) -> io::Result<()> {
    while_in_use(|| std::fs::rename(pending, run.join(NAME)))
}

/// Removes a request left for an earlier supervisor.
pub fn clear(run: &Path) -> io::Result<()> {
    match while_in_use(|| std::fs::remove_file(run.join(NAME))) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

fn while_in_use(mut act: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let clock = Instant::now();
    loop {
        match act() {
            Err(e) if in_use(&e) && clock.elapsed() < IN_USE_WAIT => {
                std::thread::sleep(Duration::from_millis(10));
            }
            done => return done,
        }
    }
}

/// Windows answers "access denied" (5) or "sharing violation" (32) for a file that is open or
/// being replaced.
fn in_use(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The login service and the updater can both ask the same supervisor to stop.
    #[test]
    fn requests_made_at_the_same_moment_all_succeed() {
        let run = tempfile::tempdir().unwrap();
        let failures: Vec<io::Error> = std::thread::scope(|scope| {
            let askers: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        (0..100)
                            .filter_map(|_| write(run.path(), 4242).err())
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            askers.into_iter().flat_map(|a| a.join().unwrap()).collect()
        });
        assert!(
            failures.is_empty(),
            "{} of 400 stop requests failed, first: {}",
            failures.len(),
            failures[0]
        );
        assert_eq!(
            std::fs::read_to_string(run.path().join(NAME)).unwrap(),
            "4242"
        );
        assert_eq!(std::fs::read_dir(run.path()).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn a_request_another_program_has_open_is_still_removed() {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ_AND_WRITE: u32 = 0x3;

        let run = tempfile::tempdir().unwrap();
        let request = run.path().join(NAME);
        std::fs::write(&request, "4242").unwrap();
        let open = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ_AND_WRITE)
            .open(&request)
            .unwrap();
        assert!(in_use(&std::fs::remove_file(&request).unwrap_err()));
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(open);
        });
        clear(run.path()).unwrap();
        reader.join().unwrap();
        assert!(!request.exists());
    }
}
