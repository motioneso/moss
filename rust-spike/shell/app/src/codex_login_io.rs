//! Bounded, no-follow Codex login I/O. Pin every directory before accessing a member-writable
//! home: checking a pathname then following it would let an agent race a symlink replacement.
use safety_core::secret::Secret;
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

#[cfg(unix)]
pub struct Home(File);
#[cfg(unix)]
impl Home {
    pub fn open(root: &Path, account: uuid::Uuid, create: bool) -> std::io::Result<Self> {
        Self::directories(
            root,
            &[
                "accounts".into(),
                account.to_string(),
                "home".into(),
                ".codex".into(),
            ],
            create,
        )
    }
    pub fn canonical(root: &Path, owner: uuid::Uuid, create: bool) -> std::io::Result<Self> {
        Self::directories(root, &["shared-codex".into(), owner.to_string()], create)
    }
    /// The private home of one in-progress sign-in. Only the login program writes here.
    pub fn flow(root: &Path, flow: uuid::Uuid, create: bool) -> std::io::Result<Self> {
        Self::directories(
            root,
            &["codex-login".into(), flow.to_string(), ".codex".into()],
            create,
        )
    }
    fn directories(root: &Path, names: &[String], create: bool) -> std::io::Result<Self> {
        use std::os::{
            fd::{AsRawFd, FromRawFd},
            unix::fs::OpenOptionsExt,
        };
        let mut directory = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(root)?;
        for name in names {
            let name = std::ffi::CString::new(name.as_str()).unwrap();
            if create {
                let result = unsafe { libc::mkdirat(directory.as_raw_fd(), name.as_ptr(), 0o700) };
                if result != 0
                    && std::io::Error::last_os_error().kind() != std::io::ErrorKind::AlreadyExists
                {
                    return Err(std::io::Error::last_os_error());
                }
            }
            let fd = unsafe {
                libc::openat(
                    directory.as_raw_fd(),
                    name.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                )
            };
            if fd < 0 {
                return Err(std::io::Error::last_os_error());
            }
            directory = unsafe { File::from_raw_fd(fd) };
        }
        Ok(Self(directory))
    }
    pub fn read(&self) -> std::io::Result<Option<Secret>> {
        use std::os::fd::{AsRawFd, FromRawFd};
        use std::os::unix::fs::MetadataExt;
        let fd = unsafe {
            libc::openat(
                self.0.as_raw_fd(),
                c"auth.json".as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            let error = std::io::Error::last_os_error();
            return if error.kind() == std::io::ErrorKind::NotFound {
                Ok(None)
            } else {
                Err(error)
            };
        }
        let file = unsafe { File::from_raw_fd(fd) };
        let metadata = file.metadata()?;
        if !metadata.is_file()
            || metadata.nlink() != 1
            || metadata.mode() & 0o077 != 0
            || metadata.len() > 1024 * 1024
        {
            return Err(std::io::Error::other("Invalid Codex login file"));
        }
        let mut raw = String::new();
        file.take(1024 * 1024 + 1).read_to_string(&mut raw)?;
        if raw.len() > 1024 * 1024 {
            return Err(std::io::Error::other("Codex login file too large"));
        }
        Ok(Some(Secret::new(raw)))
    }
    pub fn write(&self, raw: &Secret) -> std::io::Result<()> {
        use std::os::fd::{AsRawFd, FromRawFd};
        let temporary =
            std::ffi::CString::new(format!(".auth.{}.tmp", uuid::Uuid::new_v4())).unwrap();
        let fd = unsafe {
            libc::openat(
                self.0.as_raw_fd(),
                temporary.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o600,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut file = unsafe { File::from_raw_fd(fd) };
        let result = (|| {
            file.write_all(raw.expose_secret().as_bytes())?;
            file.sync_all()?;
            if unsafe {
                libc::renameat(
                    self.0.as_raw_fd(),
                    temporary.as_ptr(),
                    self.0.as_raw_fd(),
                    c"auth.json".as_ptr(),
                )
            } != 0
            {
                return Err(std::io::Error::last_os_error());
            }
            self.0.sync_all()
        })();
        if result.is_err() {
            unsafe {
                libc::unlinkat(self.0.as_raw_fd(), temporary.as_ptr(), 0);
            }
        }
        result
    }
}
#[cfg(windows)]
pub struct Home(portability::windows_private::directory::PrivateDirectory);
#[cfg(windows)]
impl Home {
    pub fn open(root: &Path, account: uuid::Uuid, create: bool) -> std::io::Result<Self> {
        Self::directories(
            root,
            &[
                "accounts".into(),
                account.to_string(),
                "home".into(),
                ".codex".into(),
            ],
            create,
        )
    }
    pub fn canonical(root: &Path, owner: uuid::Uuid, create: bool) -> std::io::Result<Self> {
        Self::directories(root, &["shared-codex".into(), owner.to_string()], create)
    }
    /// The private home of one in-progress sign-in. Only the login program writes here.
    pub fn flow(root: &Path, flow: uuid::Uuid, create: bool) -> std::io::Result<Self> {
        Self::directories(
            root,
            &["codex-login".into(), flow.to_string(), ".codex".into()],
            create,
        )
    }
    /// Every directory is pinned without following links. The final one holds the login. A new
    /// one is created private. An existing one must be this user's and has its ACL reset to
    /// the private one (this user and SYSTEM) if it differs.
    fn directories(root: &Path, names: &[String], create: bool) -> std::io::Result<Self> {
        let names: Vec<&std::ffi::OsStr> = names.iter().map(std::ffi::OsStr::new).collect();
        portability::windows_private::directory::PrivateDirectory::open_below(root, &names, create)
            .map(Self)
    }
    pub fn read(&self) -> std::io::Result<Option<Secret>> {
        let Some(bytes) = self
            .0
            .read_bounded(std::ffi::OsStr::new("auth.json"), 1024 * 1024)?
        else {
            return Ok(None);
        };
        String::from_utf8(bytes)
            .map(|raw| Some(Secret::new(raw)))
            .map_err(|_| std::io::Error::other("Invalid Codex login file"))
    }
    pub fn write(&self, raw: &Secret) -> std::io::Result<()> {
        self.0.replace_file_any(
            std::ffi::OsStr::new("auth.json"),
            raw.expose_secret().as_bytes(),
        )
    }
}
#[cfg(not(any(unix, windows)))]
pub struct Home;
#[cfg(not(any(unix, windows)))]
impl Home {
    pub fn open(_: &Path, _: uuid::Uuid, _: bool) -> std::io::Result<Self> {
        Err(std::io::Error::other(
            "Shared Codex file access unavailable",
        ))
    }
    pub fn canonical(_: &Path, _: uuid::Uuid, _: bool) -> std::io::Result<Self> {
        Err(std::io::Error::other(
            "Shared Codex file access unavailable",
        ))
    }
    pub fn flow(_: &Path, _: uuid::Uuid, _: bool) -> std::io::Result<Self> {
        Err(std::io::Error::other(
            "Shared Codex file access unavailable",
        ))
    }
    pub fn read(&self) -> std::io::Result<Option<Secret>> {
        Err(std::io::Error::other(
            "Shared Codex file access unavailable",
        ))
    }
    pub fn write(&self, _: &Secret) -> std::io::Result<()> {
        Err(std::io::Error::other(
            "Shared Codex file access unavailable",
        ))
    }
}
