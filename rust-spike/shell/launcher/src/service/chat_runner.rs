//! The chat runner as a second program the service keeps alive beside the server.
//!
//! Installs that ship the runner start one. On Windows it listens on loopback instead of a
//! Unix socket. A runner that exits is started again after a short wait that doubles up to half a minute, and
//! resets once a start has lasted a minute. The server never depends on the runner staying up:
//! chat reports "not running" until it is back.
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FIRST_WAIT: Duration = Duration::from_secs(2);
const LONGEST_WAIT: Duration = Duration::from_secs(30);
const HEALTHY_AFTER: Duration = Duration::from_secs(60);

pub struct Supervised {
    program: PathBuf,
    folder: PathBuf,
    child: Option<(Child, Instant)>,
    wait: Duration,
    restart_at: Option<Instant>,
}

impl Supervised {
    pub fn new(install: &Path, folder: &Path) -> Self {
        let name = format!("moss-runner{}", std::env::consts::EXE_SUFFIX);
        let supervised = Self {
            program: install.join(name),
            folder: folder.to_path_buf(),
            child: None,
            wait: FIRST_WAIT,
            restart_at: Some(Instant::now()),
        };
        supervised.forget_address();
        supervised
    }

    /// True when this install can run a chat runner.
    pub fn enabled(&self) -> bool {
        self.program.is_file()
    }

    /// Starts the runner, or starts it again after an exit. Cheap to call often.
    pub fn tick(&mut self) {
        if !self.enabled() {
            return;
        }
        if let Some((child, started)) = &mut self.child {
            match child.try_wait() {
                Ok(None) => return,
                _ => {
                    let lasted = started.elapsed();
                    self.wait = if lasted >= HEALTHY_AFTER {
                        FIRST_WAIT
                    } else {
                        (self.wait * 2).min(LONGEST_WAIT)
                    };
                    self.child = None;
                    self.restart_at = Some(Instant::now() + self.wait);
                }
            }
        }
        if self.restart_at.is_some_and(|at| Instant::now() >= at) {
            self.restart_at = Some(Instant::now() + self.wait);
            self.child = self.spawn().map(|c| (c, Instant::now()));
            if self.child.is_some() {
                self.restart_at = None;
            }
        }
    }

    /// Removes the loopback address and secret a dead runner left behind, so the server never
    /// sends its secret to whatever program now owns that port.
    fn forget_address(&self) {
        let root = self.folder.join("runner");
        for name in ["runner.addr", "runner.secret"] {
            let _ = std::fs::remove_file(root.join(name));
        }
    }

    fn spawn(&self) -> Option<Child> {
        self.forget_address();
        let mut options = std::fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let log = options.open(self.folder.join("runner.log")).ok()?;
        let mut command = Command::new(&self.program);
        command
            .arg("--instance")
            .arg(&self.folder)
            .stdin(Stdio::null())
            .stdout(log.try_clone().ok()?)
            .stderr(log);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window for a background program.
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command.spawn().ok()
    }

    /// Ends the runner with the server, so a stopped service leaves nothing running.
    pub fn stop(&mut self) {
        if let Some((mut child, _)) = self.child.take() {
            // Windows ends only the named process, so the agent and tool gateway it started
            // would keep running. `taskkill /T` ends the whole tree.
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = Command::new("taskkill.exe")
                    .args(["/PID", &child.id().to_string(), "/T", "/F"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        self.restart_at = None;
        self.forget_address();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moss runner {}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fake_runner(dir: &Path, body: &str) {
        let path = dir.join("moss-runner");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_missing_program_is_never_started() {
        let dir = scratch();
        let mut run = Supervised::new(&dir, &dir);
        assert!(!run.enabled());
        run.tick();
        assert!(run.child.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_exited_runner_is_started_again_and_stop_ends_it() {
        let (install, folder) = (scratch(), scratch());
        fake_runner(&install, "echo started >> \"$2/starts\"; exit 3");
        let mut run = Supervised::new(&install, &folder);
        run.wait = Duration::from_millis(0);
        let starts = || {
            std::fs::read_to_string(folder.join("starts"))
                .map(|t| t.lines().count())
                .unwrap_or(0)
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        while starts() < 2 && Instant::now() < deadline {
            run.tick();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            starts() >= 2,
            "the runner was not started again after it exited"
        );
        run.stop();
        let seen = starts();
        std::thread::sleep(Duration::from_millis(300));
        run.tick();
        assert_eq!(starts(), seen, "a stopped runner must stay stopped");
        std::fs::remove_dir_all(install).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }
}
