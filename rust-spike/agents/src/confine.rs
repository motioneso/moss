//! Keeps one account's agent out of every other account's files when all accounts share one
//! OS user.
//!
//! Linux: `moss-confine` applies a Landlock rule set to itself and then becomes the agent, so
//! the agent and everything it starts can only reach the folders listed here. The rule set is
//! an allow list, so anything not named (other accounts, the database folder, the key store)
//! is refused by the kernel. It also takes local sockets away (see `local_sockets`), which
//! Landlock does not cover. The network stays open.
//!
//! macOS and Windows: no confinement yet. `status()` says so, and the shared-install notice
//! must not claim more (Phase 3 kill gate).
//!
//! On Windows every account's agent runs as the person who installed Moss. Nothing stops it
//! reading another account's folders, the runner's secret file or the server's data. The
//! runner's hello secret and each gateway's lease only keep other Windows users and other
//! programs from using those connections; the same-user agent can read both files.

use std::path::PathBuf;

use serde::Serialize;

#[derive(Debug, Clone, Default)]
pub struct Confinement {
    /// Read and run only.
    pub read: Vec<PathBuf>,
    /// Read, write, create and delete.
    pub write: Vec<PathBuf>,
    /// The `moss-confine` program.
    pub launcher: PathBuf,
    /// Leaves local sockets reachable. Closed unless a launch asks otherwise.
    pub open_local_sockets: bool,
}

/// System folders every agent needs to start: libraries, certificates, time zones, devices.
/// Home folders, the Moss data root and other accounts are deliberately absent.
pub const SYSTEM_READ: &[&str] = &[
    "/usr", "/lib", "/lib64", "/lib32", "/bin", "/sbin", "/etc", "/opt", "/proc", "/sys", "/snap",
    "/nix",
];
/// The shared temporary folder is left out on purpose: every account's agent could read what
/// another left there. Each agent gets a private one through TMPDIR instead.
/// Only the device nodes agents need. All of `/dev` would include `/dev/shm`, which every
/// account could share files through. The terminal devices are left out because `/dev/pts` opens
/// every terminal of the same OS user. So a confined agent cannot make new pseudo-terminals. One
/// started in a pseudo-terminal keeps its own through the inherited descriptor, which Landlock
/// does not recheck.
pub const SYSTEM_WRITE: &[&str] = &[
    "/dev/null",
    "/dev/zero",
    "/dev/full",
    "/dev/random",
    "/dev/urandom",
];

/// The folder an agent's program must be readable from.
///
/// Landlock checks the file a link points to, and installers often place a link in a `bin`
/// folder that points into a versions folder. So this is the real file's folder.
pub fn program_folder(program: &std::path::Path) -> Option<PathBuf> {
    std::fs::canonicalize(program)
        .ok()?
        .parent()
        .map(std::path::Path::to_path_buf)
}

impl Confinement {
    /// Rewrites a launch so the launcher confines itself first, then runs the agent.
    pub fn wrap(&self, program: &std::path::Path, args: &[String]) -> (PathBuf, Vec<String>) {
        let mut out = Vec::new();
        for p in &self.read {
            out.push("--read".into());
            out.push(p.to_string_lossy().into_owned());
        }
        for p in &self.write {
            out.push("--write".into());
            out.push(p.to_string_lossy().into_owned());
        }
        if self.open_local_sockets {
            out.push("--open-local-sockets".into());
        }
        out.push("--".into());
        out.push(program.to_string_lossy().into_owned());
        out.extend(args.iter().cloned());
        (self.launcher.clone(), out)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ConfinementStatus {
    pub os: &'static str,
    /// True only where this build can confine an agent and the kernel accepted it.
    pub enforced: bool,
    /// True where a confined agent also cannot reach the service manager, keyrings, Docker or
    /// any other local socket.
    pub local_sockets_closed: bool,
    pub detail: String,
}

/// What this OS gives. On Linux it asks the kernel, so an old kernel reports false.
const SOCKETS_FILE: &str = "runner.sockets";

/// Records in the runner folder whether the agents it starts have local sockets closed.
pub fn record_local_sockets(root: &std::path::Path, closed: bool) -> std::io::Result<()> {
    std::fs::write(
        root.join(SOCKETS_FILE),
        if closed { "closed" } else { "open" },
    )
}

/// Whether agents have local sockets closed. The runner's record decides where there is a runner,
/// and a missing record counts as open.
pub fn local_sockets_closed(runner_root: Option<&std::path::Path>) -> bool {
    match runner_root {
        Some(root) => std::fs::read_to_string(root.join(SOCKETS_FILE)).is_ok_and(|s| s == "closed"),
        None => status().local_sockets_closed,
    }
}

const BOUNDARY_FILE: &str = "runner.boundary";

/// Agents are boxed in only when all three hold.
pub fn boxed(enforced: bool, sockets_closed: bool, person_home: bool) -> bool {
    enforced && sockets_closed && !person_home
}

/// Records in the runner folder whether the agents it starts are boxed in.
pub fn record_boundary(root: &std::path::Path, boxed: bool) -> std::io::Result<()> {
    std::fs::write(
        root.join(BOUNDARY_FILE),
        if boxed { "boxed" } else { "open" },
    )
}

/// Whether the runner said its agents are boxed in. Anything it did not say counts as not.
pub fn boundary_recorded(runner_root: &std::path::Path) -> bool {
    std::fs::read_to_string(runner_root.join(BOUNDARY_FILE)).is_ok_and(|s| s == "boxed")
}

pub fn status() -> ConfinementStatus {
    #[cfg(target_os = "linux")]
    {
        match linux::probe() {
            Ok(abi) => {
                let closed = crate::local_sockets::supported();
                let sockets = if closed {
                    "local sockets closed"
                } else {
                    "local sockets open, this kernel takes no call filter"
                };
                ConfinementStatus {
                    os: "linux",
                    enforced: true,
                    local_sockets_closed: closed,
                    detail: format!(
                        "Landlock ABI {abi}: file access limited to each account's own folders; {sockets}"
                    ),
                }
            }
            Err(e) => ConfinementStatus {
                os: "linux",
                enforced: false,
                local_sockets_closed: false,
                detail: format!("Landlock unavailable: {e}"),
            },
        }
    }
    #[cfg(target_os = "macos")]
    {
        ConfinementStatus {
            os: "macos",
            enforced: false,
            local_sockets_closed: false,
            detail: "not built yet; the planned route is the system sandbox profile".into(),
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        ConfinementStatus {
            os: std::env::consts::OS,
            enforced: false,
            local_sockets_closed: false,
            detail: "not built yet; every account's agent can read this person's files, including other accounts' folders and the server's data. The planned route is an AppContainer, which also needs a named-pipe transport".into(),
        }
    }
}

#[cfg(target_os = "linux")]
pub mod linux {
    use std::path::Path;

    use landlock::{
        Access, AccessFs, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr,
        RulesetStatus, ABI,
    };

    const ABI_TARGET: ABI = ABI::V3;

    /// Asks the kernel which Landlock version it runs, without restricting anything.
    pub fn probe() -> Result<i32, String> {
        // landlock_create_ruleset(NULL, 0, LANDLOCK_CREATE_RULESET_VERSION)
        let v = unsafe { libc_syscall_version() };
        if v < 1 {
            return Err("kernel has no Landlock, or it is switched off".into());
        }
        Ok(v)
    }

    unsafe fn libc_syscall_version() -> i32 {
        extern "C" {
            fn syscall(num: i64, ...) -> i64;
        }
        const SYS_LANDLOCK_CREATE_RULESET: i64 = 444;
        const VERSION_FLAG: u32 = 1;
        syscall(
            SYS_LANDLOCK_CREATE_RULESET,
            std::ptr::null::<u8>(),
            0usize,
            VERSION_FLAG,
        ) as i32
    }

    /// Confines the calling process for good. Missing folders are skipped, not fatal.
    pub fn restrict_self(read: &[&Path], write: &[&Path]) -> Result<(), String> {
        let all = AccessFs::from_all(ABI_TARGET);
        let read_access = AccessFs::from_read(ABI_TARGET);
        let mut ruleset = Ruleset::default()
            .handle_access(all)
            .map_err(|e| e.to_string())?
            .create()
            .map_err(|e| e.to_string())?;
        for p in read {
            let access = if p.is_dir() {
                read_access
            } else {
                read_access & AccessFs::from_file(ABI_TARGET)
            };
            if let Ok(fd) = PathFd::new(p) {
                ruleset = ruleset
                    .add_rule(PathBeneath::new(fd, access))
                    .map_err(|e| e.to_string())?;
            }
        }
        for p in write {
            // A rule on a file or device may carry only file rights.
            let access = if p.is_dir() {
                all
            } else {
                all & AccessFs::from_file(ABI_TARGET)
            };
            if let Ok(fd) = PathFd::new(p) {
                ruleset = ruleset
                    .add_rule(PathBeneath::new(fd, access))
                    .map_err(|e| e.to_string())?;
            }
        }
        let status = ruleset.restrict_self().map_err(|e| e.to_string())?;
        match status.ruleset {
            RulesetStatus::FullyEnforced | RulesetStatus::PartiallyEnforced => Ok(()),
            RulesetStatus::NotEnforced => Err("the kernel did not enforce the rules".into()),
        }
    }
}

#[cfg(test)]
mod socket_record_tests {
    use super::*;

    #[test]
    fn only_a_runner_that_recorded_closed_counts_as_closed() {
        let dir = tempfile::tempdir().unwrap();
        let root = Some(dir.path());
        assert!(!local_sockets_closed(root), "no record");
        record_local_sockets(dir.path(), true).unwrap();
        assert!(local_sockets_closed(root));
        record_local_sockets(dir.path(), false).unwrap();
        assert!(
            !local_sockets_closed(root),
            "the runner started without a launcher"
        );
    }
}

#[cfg(test)]
mod boundary_tests {
    #[test]
    fn any_one_gap_means_agents_are_not_boxed_in() {
        assert!(super::boxed(true, true, false));
        assert!(!super::boxed(false, true, false));
        assert!(!super::boxed(true, false, false));
        assert!(!super::boxed(true, true, true));
    }
}
