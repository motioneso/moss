//! Runs the real `moss-confine` launcher and tries every way to a local socket from inside it,
//! then again with the socket filter switched off to show each refusal comes from the filter.
//!
//! The test program is its own probe: `probe_child` does nothing unless `MOSS_PROBE` is set.

#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixDatagram, UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use moss_agents::confine::{status, Confinement, SYSTEM_READ, SYSTEM_WRITE};
use moss_agents::local_sockets;

fn outcome(result: std::io::Result<()>) -> String {
    match result {
        Ok(()) => "reached".into(),
        Err(e) => format!("refused {}", e.raw_os_error().unwrap_or(0)),
    }
}

fn last() -> std::io::Result<()> {
    Err(std::io::Error::last_os_error())
}

fn named(path: &Path) -> (libc::sockaddr_un, libc::socklen_t) {
    let mut address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (to, from) in address
        .sun_path
        .iter_mut()
        .zip(path.as_os_str().as_encoded_bytes())
    {
        *to = *from as libc::c_char;
    }
    let size = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
    (address, size)
}

/// Connects an existing descriptor to a named socket.
fn connect_fd(fd: i32, path: &Path) -> std::io::Result<()> {
    let (address, size) = named(path);
    let result = unsafe { libc::connect(fd, (&address as *const libc::sockaddr_un).cast(), size) };
    if result == 0 {
        Ok(())
    } else {
        last()
    }
}

fn pair(kind: i32) -> std::io::Result<[i32; 2]> {
    let mut fds = [0; 2];
    if unsafe { libc::socketpair(libc::AF_UNIX, kind, 0, fds.as_mut_ptr()) } == 0 {
        Ok(fds)
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// A call through the 32-bit table, which has its own call numbers.
#[cfg(target_arch = "x86_64")]
fn int80(number: i32, b: u64, c: u64) -> i32 {
    let result: i32;
    // SAFETY: the two numbers used here create a socket and touch no other memory than `c`.
    unsafe {
        std::arch::asm!(
            "xchg rbx, {b}",
            "int 0x80",
            "xchg rbx, {b}",
            b = inout(reg) b => _,
            inlateout("eax") number => result,
            in("rcx") c,
            in("rdx") 0u64,
            lateout("r8") _, lateout("r9") _, lateout("r10") _, lateout("r11") _,
        );
    }
    result
}

fn fd_result(fd: i64) -> std::io::Result<()> {
    if fd >= 0 {
        Ok(())
    } else {
        last()
    }
}

#[test]
fn probe_child() {
    let Ok(mode) = std::env::var("MOSS_PROBE") else {
        return;
    };
    let folder = PathBuf::from(std::env::var("MOSS_PROBE_DIR").unwrap());
    let row = |name: &str, result: String| println!("row {name}={result}");
    let stream = folder.join("stream.sock");
    let datagram = folder.join("datagram.sock");

    match mode.as_str() {
        "rows" => {
            row("path", outcome(UnixStream::connect(&stream).map(drop)));
            let name = std::env::var("MOSS_PROBE_ABSTRACT").unwrap();
            let address = SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
            row(
                "nopath",
                outcome(UnixStream::connect_addr(&address).map(drop)),
            );
            row(
                "datagram",
                outcome(
                    UnixDatagram::pair().and_then(|(a, _b)| a.send_to(b"x", &datagram).map(drop)),
                ),
            );
            row(
                "stream-pair",
                outcome(UnixStream::pair().and_then(|(mut a, mut b)| {
                    a.write_all(b"x")?;
                    b.read_exact(&mut [0])
                })),
            );
            for (name, kind, target) in [
                ("stream-pair-reconnect", libc::SOCK_STREAM, &stream),
                (
                    "seqpacket-pair-reconnect",
                    libc::SOCK_SEQPACKET,
                    &folder.join("seqpacket.sock"),
                ),
            ] {
                row(
                    name,
                    outcome(pair(kind).and_then(|fds| connect_fd(fds[0], target))),
                );
            }
            let mut params = [0u8; 256];
            row(
                "io_uring",
                outcome(fd_result(unsafe {
                    libc::syscall(libc::SYS_io_uring_setup, 1u32, params.as_mut_ptr())
                })),
            );
            let inherited: i32 = std::env::var("MOSS_PROBE_FD").unwrap().parse().unwrap();
            let sent = unsafe { libc::write(inherited, b"x".as_ptr().cast(), 1) };
            row("inherited", outcome(fd_result(sent as i64)));
            let port = std::env::var("MOSS_PROBE_PORT").unwrap();
            row(
                "loopback",
                outcome(TcpStream::connect(format!("127.0.0.1:{port}")).map(drop)),
            );
            #[cfg(target_arch = "x86_64")]
            row(
                "x32",
                outcome(fd_result(unsafe {
                    libc::syscall(
                        0x4000_0000 | libc::SYS_socket,
                        libc::AF_UNIX,
                        libc::SOCK_STREAM,
                        0,
                    )
                })),
            );
        }
        // 32-bit `socket`.
        #[cfg(target_arch = "x86_64")]
        "int80-socket" => {
            let fd = int80(359, libc::AF_UNIX as u64, libc::SOCK_STREAM as u64);
            row(
                "int80-socket",
                if fd >= 0 { "reached" } else { "refused" }.into(),
            );
        }
        // 32-bit `socketcall(SYS_SOCKET, args)`, whose arguments sit in memory.
        #[cfg(target_arch = "x86_64")]
        "socketcall" => {
            let page = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    4096,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_32BIT,
                    -1,
                    0,
                )
            };
            assert_ne!(page, libc::MAP_FAILED);
            unsafe {
                page.cast::<[u32; 3]>()
                    .write([libc::AF_UNIX as u32, libc::SOCK_STREAM as u32, 0])
            };
            let fd = int80(102, 1, page as u64);
            row(
                "socketcall",
                if fd >= 0 { "reached" } else { "refused" }.into(),
            );
        }
        other => panic!("unknown probe {other}"),
    }
}

struct Outside {
    _folder: tempfile::TempDir,
    path: PathBuf,
    abstract_name: String,
    _stream: UnixListener,
    _abstract: UnixListener,
    _datagram: UnixDatagram,
    tcp: TcpListener,
    _seqpacket: OwnedFd,
}

fn seqpacket_listener(path: &Path) -> OwnedFd {
    let (address, size) = named(path);
    unsafe {
        let fd = libc::socket(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0);
        assert!(fd >= 0);
        let fd = OwnedFd::from_raw_fd(fd);
        let address = (&address as *const libc::sockaddr_un).cast();
        assert_eq!(libc::bind(fd.as_raw_fd(), address, size), 0);
        assert_eq!(libc::listen(fd.as_raw_fd(), 8), 0);
        fd
    }
}

/// Sockets belonging to somebody else, outside every folder the confined program may open.
fn outside() -> Outside {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_path_buf();
    let abstract_name = format!("moss-probe-{}", moss_agents::hello::random_secret());
    let address = SocketAddr::from_abstract_name(abstract_name.as_bytes()).unwrap();
    Outside {
        _stream: UnixListener::bind(path.join("stream.sock")).unwrap(),
        _abstract: UnixListener::bind_addr(&address).unwrap(),
        _datagram: UnixDatagram::bind(path.join("datagram.sock")).unwrap(),
        tcp: TcpListener::bind("127.0.0.1:0").unwrap(),
        _seqpacket: seqpacket_listener(&path.join("seqpacket.sock")),
        abstract_name,
        path,
        _folder: folder,
    }
}

fn confinement(open_local_sockets: bool, write: &[&Path]) -> Confinement {
    let mut read: Vec<PathBuf> = SYSTEM_READ.iter().map(PathBuf::from).collect();
    for program in [
        std::env::current_exe().unwrap(),
        PathBuf::from(env!("CARGO_BIN_EXE_moss-tool-gateway")),
    ] {
        read.extend(moss_agents::confine::program_folder(&program));
    }
    let mut writable: Vec<PathBuf> = SYSTEM_WRITE.iter().map(PathBuf::from).collect();
    writable.extend(write.iter().map(|p| p.to_path_buf()));
    Confinement {
        read,
        write: writable,
        launcher: PathBuf::from(env!("CARGO_BIN_EXE_moss-confine")),
        open_local_sockets,
    }
}

fn probe(mode: &str, open: bool, outside: &Outside) -> Output {
    let (launcher, args) = confinement(open, &[]).wrap(
        &std::env::current_exe().unwrap(),
        &["--exact", "probe_child", "--nocapture", "--test-threads=1"].map(String::from),
    );
    // A connected socket handed down by accident, at a number the program can guess.
    let held = UnixStream::connect(outside.path.join("stream.sock")).unwrap();
    let inherited = unsafe { libc::fcntl(held.as_raw_fd(), libc::F_DUPFD, 100) };
    assert!(inherited >= 100);
    // SAFETY: the duplicate is owned here and closed when the probe is done.
    let _inherited = unsafe { UnixStream::from_raw_fd(inherited) };
    Command::new(launcher)
        .args(args)
        .env_clear()
        .env("MOSS_PROBE", mode)
        .env("MOSS_PROBE_DIR", &outside.path)
        .env("MOSS_PROBE_ABSTRACT", &outside.abstract_name)
        .env("MOSS_PROBE_FD", inherited.to_string())
        .env(
            "MOSS_PROBE_PORT",
            outside.tcp.local_addr().unwrap().port().to_string(),
        )
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn rows(output: &Output) -> BTreeMap<String, String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split_once("row ")?.1.split_once('='))
        .map(|(name, result)| (name.to_string(), result.to_string()))
        .collect()
}

fn usable() -> bool {
    let usable = status().enforced && local_sockets::supported();
    if !usable {
        eprintln!("skipped: this kernel does not take both Landlock and a call filter");
    }
    usable
}

fn refused(code: i32) -> String {
    format!("refused {code}")
}

#[test]
fn no_way_to_a_local_socket_is_left_and_each_refusal_is_the_filters_own() {
    if !usable() {
        return;
    }
    assert!(status().local_sockets_closed);
    let outside = outside();

    let closed = probe("rows", false, &outside);
    let closed_rows = rows(&closed);
    println!("filter on: {closed_rows:#?}");
    let open = probe("rows", true, &outside);
    let open_rows = rows(&open);
    println!("filter off: {open_rows:#?}");

    for name in ["path", "nopath", "datagram"] {
        assert_eq!(
            closed_rows[name],
            refused(libc::EPERM),
            "{name}: {closed:?}"
        );
        assert_eq!(open_rows[name], "reached", "{name}: {open:?}");
    }
    assert_eq!(closed_rows["io_uring"], refused(libc::ENOSYS));
    assert_eq!(open_rows["io_uring"], "reached");
    assert_eq!(closed_rows["inherited"], refused(libc::EBADF));
    assert_eq!(open_rows["inherited"], "reached");
    // Programs still talk to their own children, and the network stays open.
    assert_eq!(closed_rows["stream-pair"], "reached");
    assert_eq!(closed_rows["loopback"], "reached");
    // The kernel itself keeps a connected pair from being pointed elsewhere.
    assert_eq!(closed_rows["stream-pair-reconnect"], refused(libc::EISCONN));
    assert_eq!(
        closed_rows["seqpacket-pair-reconnect"],
        refused(libc::EISCONN)
    );
    #[cfg(target_arch = "x86_64")]
    assert_eq!(closed_rows["x32"], refused(libc::ENOSYS));
}

#[cfg(target_arch = "x86_64")]
#[test]
fn calls_through_the_32_bit_table_end_the_program() {
    use std::os::unix::process::ExitStatusExt;

    if !usable() {
        return;
    }
    let outside = outside();
    for mode in ["int80-socket", "socketcall"] {
        let open = probe(mode, true, &outside);
        if rows(&open).get(mode).map(String::as_str) != Some("reached") {
            eprintln!("skipped: this kernel runs no 32-bit calls ({mode})");
            continue;
        }
        let closed = probe(mode, false, &outside);
        assert_eq!(
            closed.status.signal(),
            Some(libc::SIGSYS),
            "{mode}: {closed:?}"
        );
        println!("{mode}: filter off reached, filter on ended by SIGSYS");
    }
}

/// The agent's tool server still reaches Moss over loopback with the lease, and cannot over the
/// local socket it used before.
#[tokio::test(flavor = "multi_thread")]
async fn the_moss_tool_server_works_over_loopback_inside_the_closure() {
    use moss_agents::approvals::CallFacts;
    use moss_agents::builtins::current_time;
    use moss_agents::driver::Answer;
    use moss_agents::gateway::{CallFactsFn, Confirm, GatewayHost, ToolDef, ToolFuture, ToolHost};
    use std::sync::Arc;

    struct Clock;
    impl ToolHost for Clock {
        fn tools(&self, _: &str) -> Vec<ToolDef> {
            vec![current_time()]
        }
        fn call(&self, _: &str, _: &str, _: serde_json::Value) -> ToolFuture {
            Box::pin(async { Ok(String::new()) })
        }
    }

    if !usable() {
        return;
    }
    for loopback in [true, false] {
        let run = tempfile::tempdir().unwrap();
        let confirm: Confirm = Arc::new(|_, _| Box::pin(async { Ok(Answer::Deny) }));
        let facts: CallFactsFn = Arc::new(CallFacts::default);
        let gateway = GatewayHost::start_on(
            "alice",
            run.path(),
            Arc::new(Clock),
            confirm,
            facts,
            loopback,
        )
        .unwrap();
        let (launcher, args) = confinement(false, &[run.path()])
            .wrap(Path::new(env!("CARGO_BIN_EXE_moss-tool-gateway")), &[]);
        let lease = std::fs::read_to_string(&gateway.lease_file).unwrap();
        assert!(args.iter().all(|a| !a.contains(&lease)));
        let mut command = tokio::process::Command::new(launcher);
        command
            .args(args)
            .env_clear()
            .env("MOSS_TOOL_SOCKET", &gateway.socket)
            .env("MOSS_TOOL_LEASE_FILE", &gateway.lease_file)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        use tokio::io::AsyncWriteExt;
        // The program may already have exited where it cannot reach Moss.
        let _ = stdin
            .write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n")
            .await;
        drop(stdin);
        let out =
            tokio::time::timeout(std::time::Duration::from_secs(20), child.wait_with_output())
                .await
                .unwrap()
                .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if loopback {
            assert!(stdout.contains("\"current_time\""), "{stdout:?} {stderr:?}");
            assert!(!stdout.contains(&lease) && !stderr.contains(&lease));
        } else {
            assert!(stderr.contains("cannot reach Moss"), "{stderr:?}");
        }
    }
}
