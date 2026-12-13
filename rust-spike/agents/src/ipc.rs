//! Local connections between Moss programs: the server to the runner, and the runner to the
//! tool gateway an agent starts.
//!
//! Unix builds use a Unix socket inside an owner-only folder. Windows has no Unix sockets in
//! the standard library, so it uses a TCP listener on 127.0.0.1 with an operating-system chosen
//! port. A loopback port is reachable by every local user, so a connection is trusted only
//! after it sends the secret, which is kept in an owner-only file the other side reads.
//!
//! An address is a string. A path means a Unix socket. `tcp://127.0.0.1:<port>` means loopback.
//! Both kinds are compiled on every system so the loopback path is tested on Linux.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

pub const TCP_PREFIX: &str = "tcp://";

/// File the runner writes when it listens on loopback. Its text is the address.
pub const RUNNER_ADDRESS_FILE: &str = "runner.addr";
/// Unix socket the runner listens on.
pub const RUNNER_SOCKET_FILE: &str = "runner.sock";

static FORCE_LOOPBACK: AtomicBool = AtomicBool::new(false);

/// Makes new listeners use loopback even where Unix sockets exist (`moss-runner --loopback`).
pub fn force_loopback() {
    FORCE_LOOPBACK.store(true, Ordering::SeqCst);
}

/// True when new listeners use loopback TCP.
pub fn loopback() -> bool {
    cfg!(not(unix)) || FORCE_LOOPBACK.load(Ordering::SeqCst)
}

/// Finds the address the runner under `root` listens on. A loopback address file wins, so a
/// stale socket left by an older run never hides it.
pub fn runner_address(root: &Path) -> Option<String> {
    if let Ok(text) = std::fs::read_to_string(root.join(RUNNER_ADDRESS_FILE)) {
        let text = text.trim();
        if text.starts_with(TCP_PREFIX) {
            return Some(text.to_owned());
        }
    }
    #[cfg(unix)]
    {
        let socket = root.join(RUNNER_SOCKET_FILE);
        if socket.exists() {
            return Some(socket.to_string_lossy().into_owned());
        }
    }
    None
}

fn loopback_target(address: &str) -> io::Result<SocketAddr> {
    let target = address
        .strip_prefix(TCP_PREFIX)
        .and_then(|rest| rest.parse::<SocketAddrV4>().ok())
        .filter(|a| a.ip() == &Ipv4Addr::LOCALHOST)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a loopback address"))?;
    Ok(SocketAddr::V4(target))
}

pub enum Listener {
    #[cfg(unix)]
    Unix(tokio::net::UnixListener),
    Tcp(tokio::net::TcpListener),
}

impl Listener {
    /// Listens for one program. On Unix sockets, `stem` names the socket file in `dir` and the
    /// returned address is its path. On loopback, `dir` is unused and the port is chosen by the
    /// system. Must run inside the async runtime. Returns the listener and the address to give the other side.
    pub fn bind(dir: &Path, stem: &str, use_loopback: bool) -> io::Result<(Self, String)> {
        if !use_loopback {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let socket = dir.join(format!("{stem}.sock"));
                let _ = std::fs::remove_file(&socket);
                let listener = std::os::unix::net::UnixListener::bind(&socket)?;
                listener.set_nonblocking(true)?;
                let listener = tokio::net::UnixListener::from_std(listener)?;
                std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
                return Ok((Self::Unix(listener), socket.to_string_lossy().into_owned()));
            }
        }
        let _ = (dir, stem);
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let listener = tokio::net::TcpListener::from_std(listener)?;
        let port = listener.local_addr()?.port();
        Ok((Self::Tcp(listener), format!("{TCP_PREFIX}127.0.0.1:{port}")))
    }

    pub async fn accept(&self) -> io::Result<Stream> {
        match self {
            #[cfg(unix)]
            Self::Unix(l) => l.accept().await.map(|(s, _)| Stream::Unix(s)),
            Self::Tcp(l) => {
                let (stream, peer) = l.accept().await?;
                // Only this computer may connect, even if the OS were to bind more widely.
                if !peer.ip().is_loopback() {
                    return Err(io::Error::new(io::ErrorKind::PermissionDenied, "not local"));
                }
                let _ = stream.set_nodelay(true);
                Ok(Stream::Tcp(stream))
            }
        }
    }
}

/// An async connection of either kind.
pub enum Stream {
    #[cfg(unix)]
    Unix(tokio::net::UnixStream),
    Tcp(tokio::net::TcpStream),
}

impl Stream {
    pub async fn connect(address: &str) -> io::Result<Self> {
        if address.starts_with(TCP_PREFIX) {
            let stream = tokio::net::TcpStream::connect(loopback_target(address)?).await?;
            let _ = stream.set_nodelay(true);
            return Ok(Self::Tcp(stream));
        }
        #[cfg(unix)]
        {
            return Ok(Self::Unix(tokio::net::UnixStream::connect(address).await?));
        }
        #[cfg(not(unix))]
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Unix sockets are not available here",
        ))
    }
}

macro_rules! delegate {
    ($self:ident, $s:ident => $call:expr) => {
        match $self.get_mut() {
            #[cfg(unix)]
            Stream::Unix($s) => $call,
            Stream::Tcp($s) => $call,
        }
    };
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        delegate!(self, s => Pin::new(s).poll_read(cx, buf))
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        delegate!(self, s => Pin::new(s).poll_write(cx, buf))
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        delegate!(self, s => Pin::new(s).poll_flush(cx))
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        delegate!(self, s => Pin::new(s).poll_shutdown(cx))
    }
}

/// A blocking connection of either kind, for the server's chat thread and the gateway program.
pub enum StdStream {
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
    Tcp(std::net::TcpStream),
}

impl StdStream {
    pub fn connect(address: &str) -> io::Result<Self> {
        if address.starts_with(TCP_PREFIX) {
            let stream = std::net::TcpStream::connect(loopback_target(address)?)?;
            let _ = stream.set_nodelay(true);
            return Ok(Self::Tcp(stream));
        }
        #[cfg(unix)]
        {
            return Ok(Self::Unix(std::os::unix::net::UnixStream::connect(
                address,
            )?));
        }
        #[cfg(not(unix))]
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Unix sockets are not available here",
        ))
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.try_clone().map(Self::Unix),
            Self::Tcp(s) => s.try_clone().map(Self::Tcp),
        }
    }

    pub fn set_read_timeout(&self, limit: Option<std::time::Duration>) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.set_read_timeout(limit),
            Self::Tcp(s) => s.set_read_timeout(limit),
        }
    }

    pub fn shutdown(&self) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.shutdown(std::net::Shutdown::Both),
            Self::Tcp(s) => s.shutdown(std::net::Shutdown::Both),
        }
    }
}

impl Read for StdStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.read(buf),
            Self::Tcp(s) => s.read(buf),
        }
    }
}

impl Write for StdStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.write(buf),
            Self::Tcp(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.flush(),
            Self::Tcp(s) => s.flush(),
        }
    }
}

/// Writes a file only its owner can read. Unix sets mode 0600 at creation. Windows files made
/// under the person's profile folder inherit an access list limited to that person, the
/// system and administrators, so the same call suffices there.
pub fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let _ = std::fs::remove_file(path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(text.as_bytes())
}

/// The path as a plain string, with the Windows `\\?\` prefix removed so it can be compared.
pub fn plain_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            if !rest.starts_with("UNC\\") {
                return PathBuf::from(rest);
            }
        }
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    // The client blocks its thread, so the server task needs its own worker thread.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn loopback_listener_round_trips_a_line() {
        tokio::time::timeout(std::time::Duration::from_secs(20), round_trip())
            .await
            .expect("loopback round trip timed out");
    }

    async fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let (listener, address) = Listener::bind(dir.path(), "t", true).unwrap();
        assert!(address.starts_with("tcp://127.0.0.1:"), "{address}");
        let server = tokio::spawn(async move {
            let stream = listener.accept().await.unwrap();
            let (r, mut w) = tokio::io::split(stream);
            let line = BufReader::new(r)
                .lines()
                .next_line()
                .await
                .unwrap()
                .unwrap();
            w.write_all(format!("{line}!\n").as_bytes()).await.unwrap();
        });
        let reply = tokio::task::spawn_blocking(move || {
            let mut std_client = StdStream::connect(&address).unwrap();
            writeln!(std_client, "hi").unwrap();
            let mut reply = String::new();
            std::io::BufRead::read_line(&mut std::io::BufReader::new(std_client), &mut reply)
                .unwrap();
            reply
        })
        .await
        .unwrap();
        assert_eq!(reply, "hi!\n");
        server.await.unwrap();
    }

    #[test]
    fn only_loopback_addresses_are_dialled() {
        for bad in [
            "tcp://10.0.0.5:80",
            "tcp://0.0.0.0:80",
            "tcp://localhost:80",
            "tcp://127.0.0.1",
        ] {
            assert!(StdStream::connect(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_stale_socket_never_hides_the_loopback_address() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(RUNNER_SOCKET_FILE), "").unwrap();
        std::fs::write(
            dir.path().join(RUNNER_ADDRESS_FILE),
            "tcp://127.0.0.1:4000\n",
        )
        .unwrap();
        assert_eq!(
            runner_address(dir.path()).as_deref(),
            Some("tcp://127.0.0.1:4000")
        );
        std::fs::write(dir.path().join(RUNNER_ADDRESS_FILE), "garbage").unwrap();
        assert_ne!(runner_address(dir.path()).as_deref(), Some("garbage"));
    }
}
