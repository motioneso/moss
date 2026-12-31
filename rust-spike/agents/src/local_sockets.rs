//! Takes local (Unix) sockets away from a confined agent.
//!
//! Landlock and a private file view do not cover them. A call filter (seccomp) does, for sockets
//! with a file path and without one, on any kernel built with filter support. The filter cannot
//! read a socket's address, so it refuses every new Unix socket. Moss's tool channel therefore
//! runs over loopback with a per-session password while the filter is on.
//!
//! The filter refuses:
//! - `socket(AF_UNIX)`,
//! - datagram `socketpair(AF_UNIX)`, which could still send to any named socket,
//! - `io_uring`, which opens and connects sockets without those calls,
//! - calls made through another architecture's table (32-bit and `socketcall`), and x32.
//!
//! Stream and sequenced-packet pairs stay, because programs use them to talk to their own
//! child processes and the kernel will not reconnect them elsewhere.

/// True where this build and this kernel can install the filter.
pub fn supported() -> bool {
    imp::supported()
}

/// Filters the calling thread and everything it starts, for good. Also closes every inherited
/// descriptor above standard error, so no socket opened by someone else comes along.
///
/// Returns `Ok(false)` where [`supported`] is false. No filter is installed there, and descriptors
/// are closed only if the kernel can.
pub fn close() -> Result<bool, String> {
    imp::close()
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod imp {
    use libc::{sock_filter, sock_fprog};

    #[cfg(target_arch = "x86_64")]
    const NATIVE_ARCH: u32 = 0xC000_003E;
    #[cfg(target_arch = "aarch64")]
    const NATIVE_ARCH: u32 = 0xC000_00B7;

    #[cfg(target_arch = "x86_64")]
    const X32_BIT: u32 = 0x4000_0000;

    // Offsets into `struct seccomp_data`. Arguments are read from their low word.
    const NR: u32 = 0;
    const ARCH: u32 = 4;
    const ARG0: u32 = 16;
    const ARG1: u32 = 24;

    const SOCK_TYPE_MASK: u32 = 0xf;

    fn load(offset: u32) -> sock_filter {
        stmt(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, offset)
    }

    fn stmt(code: u32, k: u32) -> sock_filter {
        sock_filter {
            code: code as u16,
            jt: 0,
            jf: 0,
            k,
        }
    }

    /// Skips `jt` instructions when the accumulator equals `k`, else `jf`.
    fn jeq(k: u32, jt: u8, jf: u8) -> sock_filter {
        sock_filter {
            code: (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16,
            jt,
            jf,
            k,
        }
    }

    fn ret(action: u32) -> sock_filter {
        stmt(libc::BPF_RET | libc::BPF_K, action)
    }

    fn errno(code: i32) -> sock_filter {
        ret(libc::SECCOMP_RET_ERRNO | code as u32)
    }

    fn program() -> Vec<sock_filter> {
        let allow = ret(libc::SECCOMP_RET_ALLOW);
        let mut p = vec![
            load(ARCH),
            jeq(NATIVE_ARCH, 1, 0),
            ret(libc::SECCOMP_RET_KILL_PROCESS),
            load(NR),
        ];

        #[cfg(target_arch = "x86_64")]
        p.extend([
            sock_filter {
                code: (libc::BPF_JMP | libc::BPF_JGE | libc::BPF_K) as u16,
                jt: 0,
                jf: 1,
                k: X32_BIT,
            },
            errno(libc::ENOSYS),
        ]);

        // ENOSYS makes libraries fall back to ordinary calls.
        for nr in [
            libc::SYS_io_uring_setup,
            libc::SYS_io_uring_enter,
            libc::SYS_io_uring_register,
        ] {
            p.extend([jeq(nr as u32, 0, 1), errno(libc::ENOSYS)]);
        }

        p.extend([
            jeq(libc::SYS_socket as u32, 0, 4),
            load(ARG0),
            jeq(libc::AF_UNIX as u32, 0, 1),
            errno(libc::EPERM),
            allow,
            jeq(libc::SYS_socketpair as u32, 0, 7),
            load(ARG0),
            jeq(libc::AF_UNIX as u32, 0, 5),
            load(ARG1),
            stmt(libc::BPF_ALU | libc::BPF_AND | libc::BPF_K, SOCK_TYPE_MASK),
            jeq(libc::SOCK_STREAM as u32, 2, 0),
            jeq(libc::SOCK_SEQPACKET as u32, 1, 0),
            errno(libc::EPERM),
            allow,
        ]);
        p
    }

    /// The kernel answers a null filter with "bad address" only when it accepts filters.
    pub fn supported() -> bool {
        // SAFETY: the kernel rejects the null pointer without reading or changing anything.
        let result = unsafe {
            libc::syscall(
                libc::SYS_seccomp,
                libc::SECCOMP_SET_MODE_FILTER,
                0,
                std::ptr::null::<sock_fprog>(),
            )
        };
        result == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EFAULT)
    }

    pub fn close() -> Result<bool, String> {
        if !supported() {
            let _ = close_inherited();
            return Ok(false);
        }
        close_inherited()?;
        let mut filter = program();
        let prog = sock_fprog {
            len: filter.len() as u16,
            filter: filter.as_mut_ptr(),
        };
        // SAFETY: `prog` points at `filter`, which outlives both calls.
        unsafe {
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                return Err(last_error("could not give up new privileges"));
            }
            if libc::syscall(
                libc::SYS_seccomp,
                libc::SECCOMP_SET_MODE_FILTER,
                0,
                &prog as *const sock_fprog,
            ) != 0
            {
                return Err(last_error("the kernel refused the socket filter"));
            }
        }
        Ok(true)
    }

    /// Marks every descriptor above standard error to close when the agent program starts.
    fn close_inherited() -> Result<(), String> {
        // SAFETY: only sets the close-on-exec flag.
        let result = unsafe {
            libc::syscall(
                libc::SYS_close_range,
                3u32,
                u32::MAX,
                libc::CLOSE_RANGE_CLOEXEC,
            )
        };
        if result != 0 {
            return Err(last_error("could not close inherited descriptors"));
        }
        Ok(())
    }

    fn last_error(what: &str) -> String {
        format!("{what}: {}", std::io::Error::last_os_error())
    }
}

#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
mod imp {
    pub fn supported() -> bool {
        false
    }

    pub fn close() -> Result<bool, String> {
        Ok(false)
    }
}
