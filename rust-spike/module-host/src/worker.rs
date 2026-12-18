//! One owned blocking worker per server. Queue leases coordinate multiple servers.
use crate::{runtime::PublicModuleError, store::Installer};
use anyhow::Result;
use safety_core::secret::Secret;
use serde_json::{json, Value};
use std::{fmt, sync::mpsc, sync::Arc, thread, time::Duration};

/// Closed set of safe worker-pass failure categories. Every string emitted to logs comes from
/// these static variants rather than dynamic error text, preventing private data leakage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassErrorKind {
    HostBusy,
    RecoveryPending,
    CatalogLoad,
    RuntimeInit,
    QueueConnect,
    QueueTick,
    QueueClaim,
    InvalidJobEnvelope,
    ModuleInactive,
    VersionChanged,
    UnknownQueue,
    UnauthorizedJob,
    ModuleDisabled,
    PackageIntegrity,
    FuelExhausted,
    DeadlineExceeded,
    WasmTrap,
    ModuleError,
    MessageTooLarge,
    DatabaseTransaction,
    HostCallFailed,
    QueueFinish,
    Unknown,
}

impl PassErrorKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HostBusy => "host_busy",
            Self::RecoveryPending => "recovery_pending",
            Self::CatalogLoad => "catalog_load",
            Self::RuntimeInit => "runtime_init",
            Self::QueueConnect => "queue_connect",
            Self::QueueTick => "queue_tick",
            Self::QueueClaim => "queue_claim",
            Self::InvalidJobEnvelope => "invalid_job_envelope",
            Self::ModuleInactive => "module_inactive",
            Self::VersionChanged => "version_changed",
            Self::UnknownQueue => "unknown_queue",
            Self::UnauthorizedJob => "unauthorized_job",
            Self::ModuleDisabled => "module_disabled",
            Self::PackageIntegrity => "package_integrity",
            Self::FuelExhausted => "fuel_exhausted",
            Self::DeadlineExceeded => "deadline_exceeded",
            Self::WasmTrap => "wasm_trap",
            Self::ModuleError => "module_error",
            Self::MessageTooLarge => "message_too_large",
            Self::DatabaseTransaction => "database_transaction",
            Self::HostCallFailed => "host_call_failed",
            Self::QueueFinish => "queue_finish",
            Self::Unknown => "unknown",
        }
    }

    pub const fn reason(self) -> &'static str {
        match self {
            Self::HostBusy => "Module changes or locks are busy",
            Self::RecoveryPending => "Module recovery is pending",
            Self::CatalogLoad => "The module catalog could not be loaded",
            Self::RuntimeInit => "The worker async runtime could not start",
            Self::QueueConnect => "The worker could not connect to the job queue",
            Self::QueueTick => "The worker could not advance due schedules",
            Self::QueueClaim => "The worker could not claim the next job",
            Self::InvalidJobEnvelope => "The queued job metadata is invalid",
            Self::ModuleInactive => "The queued job belongs to a module that is not installed",
            Self::VersionChanged => "The queued job targets a different module version",
            Self::UnknownQueue => "The queued job targets an unknown module queue",
            Self::UnauthorizedJob => {
                "The queued job parameters were rejected by the module manifest"
            }
            Self::ModuleDisabled => "The module is disabled or unavailable for this account",
            Self::PackageIntegrity => "The installed module package could not be verified",
            Self::FuelExhausted => "The module exceeded its WebAssembly fuel budget",
            Self::DeadlineExceeded => "The module exceeded its call time limit",
            Self::WasmTrap => "The module trapped inside WebAssembly",
            Self::ModuleError => "The module returned an error",
            Self::MessageTooLarge => "A module or port message exceeded the size limit",
            Self::DatabaseTransaction => "The module database transaction failed",
            Self::HostCallFailed => "The host could not complete the module call",
            Self::QueueFinish => "The worker could not record job completion",
            Self::Unknown => "The worker pass failed",
        }
    }
}

/// Safe metadata attached to a failed worker pass. `module` and `job` come only from verified
/// installed-manifest identifiers, never from raw queue payloads or guest strings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassFailure {
    pub module: Option<String>,
    pub job: Option<String>,
    pub kind: PassErrorKind,
}

impl PassFailure {
    pub fn host(kind: PassErrorKind) -> Self {
        Self {
            module: None,
            job: None,
            kind,
        }
    }

    pub fn for_module(module: &str, job: Option<&str>, kind: PassErrorKind) -> Self {
        Self {
            module: Some(module.to_owned()),
            job: job.map(str::to_owned),
            kind,
        }
    }
}

impl fmt::Display for PassFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.module, &self.job) {
            (Some(module), Some(job)) => write!(f, "{} ({module}:{job})", self.kind.reason()),
            (Some(module), None) => write!(f, "{} ({module})", self.kind.reason()),
            (None, _) => f.write_str(self.kind.reason()),
        }
    }
}

/// Classifies an error returned by `Installer::call_unfenced` / `Host::call` into a closed
/// `PassErrorKind` without copying any dynamic error text.
pub(crate) fn classify_call_error(error: &anyhow::Error) -> PassErrorKind {
    if let Some(trap) = error.downcast_ref::<wasmtime::Trap>() {
        return match *trap {
            wasmtime::Trap::OutOfFuel => PassErrorKind::FuelExhausted,
            wasmtime::Trap::Interrupt => PassErrorKind::DeadlineExceeded,
            _ => PassErrorKind::WasmTrap,
        };
    }
    if error.downcast_ref::<PublicModuleError>().is_some() {
        return PassErrorKind::ModuleError;
    }
    for cause in error.chain() {
        if let Some(trap) = cause.downcast_ref::<wasmtime::Trap>() {
            return match *trap {
                wasmtime::Trap::OutOfFuel => PassErrorKind::FuelExhausted,
                wasmtime::Trap::Interrupt => PassErrorKind::DeadlineExceeded,
                _ => PassErrorKind::WasmTrap,
            };
        }
        match cause.to_string().as_str() {
            "Module recovery must finish before calls resume" => {
                return PassErrorKind::RecoveryPending;
            }
            "This module is not installed" => return PassErrorKind::ModuleInactive,
            "Module is unavailable for this account"
            | "This module is disabled"
            | "This module is switched off for this account" => {
                return PassErrorKind::ModuleDisabled;
            }
            "The installed module changed on disk and is disabled"
            | "The cached package has changed"
            | "This module has no code handler" => {
                return PassErrorKind::PackageIntegrity;
            }
            "The module could not finish this request" => return PassErrorKind::ModuleError,
            "The module call timed out"
            | "Module database deadline exceeded"
            | "Module rollback deadline exceeded" => {
                return PassErrorKind::DeadlineExceeded;
            }
            "The module request is too large"
            | "The module response is too large"
            | "The port request is too large"
            | "The port response is too large" => {
                return PassErrorKind::MessageTooLarge;
            }
            "Could not open the module data context"
            | "Could not commit the module data context"
            | "The module caught a failed database operation; its changes were rolled back"
            | "Database sessions busy"
            | "Database invocation busy"
            | "Database invocation is still busy"
            | "Database invocation poisoned" => {
                return PassErrorKind::DatabaseTransaction;
            }
            _ => {}
        }
    }
    PassErrorKind::HostCallFailed
}

/// Builds the structured log entry for a failed worker pass using only static error metadata
/// and validated manifest identifiers.
pub fn pass_failed_line(error: &anyhow::Error) -> Value {
    let (module, job, kind) = match error.downcast_ref::<PassFailure>() {
        Some(failure) => (
            failure.module.as_deref(),
            failure.job.as_deref(),
            failure.kind,
        ),
        None => (None, None, PassErrorKind::Unknown),
    };
    json!({
        "event": "module_worker_pass_failed",
        "module": module,
        "job": job,
        "errorKind": kind.as_str(),
        "reason": kind.reason(),
    })
}

pub struct Worker {
    stop: mpsc::Sender<()>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Worker {
    /// Does not create a Tokio runtime on a request thread. A pass uses the existing
    /// installer fences, active declarations, scheduler and queue completion semantics.
    pub fn start(installer: Arc<Installer>, credential: Secret) -> Result<Self> {
        // Fail startup for an unusable worker role instead of serving with a loop
        // which can only report connection errors. Queue owns role validation.
        let runtime = tokio::runtime::Runtime::new()?;
        runtime.block_on(moss_platform_jobs::Queue::connect(
            credential.expose_secret(),
            moss_platform_jobs::Role::Worker,
            vec![],
        ))?;
        drop(runtime);
        installer.hold_jobs_until_warm();
        let compiler = installer.clone();
        thread::Builder::new()
            .name("moss-module-warmup".into())
            .spawn(move || {
                let began = std::time::Instant::now();
                let failed = compiler.warm_up().is_err();
                safety_core::http::log(serde_json::json!({
                    "event":"module_warm_up_done","failed":failed,
                    "elapsedMs":began.elapsed().as_millis() as u64,
                }));
            })?;
        Self::spawn(
            move || installer.run_job(&credential),
            |error| {
                safety_core::http::log(pass_failed_line(error));
            },
        )
    }

    fn spawn(
        mut pass: impl FnMut() -> Result<bool> + Send + 'static,
        mut failed: impl FnMut(&anyhow::Error) + Send + 'static,
    ) -> Result<Self> {
        let (stop, receive) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("moss-module-worker".into())
            .spawn(move || loop {
                match receive.try_recv() {
                    Ok(()) | Err(mpsc::TryRecvError::Disconnected) => break,
                    Err(mpsc::TryRecvError::Empty) => {}
                }
                let delay = match pass() {
                    Ok(true) => continue,
                    Ok(false) => Duration::from_secs(1),
                    Err(error) => {
                        failed(&error);
                        Duration::from_secs(1)
                    }
                };
                match receive.recv_timeout(delay) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn dropping_worker_waits_for_current_pass_and_prevents_another() {
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let (started, wait_started) = mpsc::channel();
        let (release, wait_release) = mpsc::channel();
        let worker = Worker::spawn(
            move || {
                count.fetch_add(1, Ordering::SeqCst);
                started.send(()).unwrap();
                wait_release.recv().unwrap();
                Ok(false)
            },
            |_| {},
        )
        .unwrap();
        wait_started.recv_timeout(Duration::from_secs(5)).unwrap();
        // Signal shutdown before releasing the in-flight invocation.
        worker.stop.send(()).unwrap();
        release.send(()).unwrap();
        drop(worker);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn failed_pass_is_reported_with_safe_reason_and_does_not_kill_the_worker() {
        let (reported, receive) = mpsc::channel();
        let worker = Worker::spawn(
            || {
                Err(
                    anyhow::anyhow!("private diagnostic user@example.com subject=Secret").context(
                        PassFailure::for_module(
                            "briefings",
                            Some("briefings-run"),
                            PassErrorKind::FuelExhausted,
                        ),
                    ),
                )
            },
            move |error| {
                reported.send(pass_failed_line(error)).unwrap();
            },
        )
        .unwrap();
        let first = receive.recv_timeout(Duration::from_secs(5)).unwrap();
        let second = receive.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(worker);
        assert_eq!(
            first,
            json!({
                "event": "module_worker_pass_failed",
                "module": "briefings",
                "job": "briefings-run",
                "errorKind": "fuel_exhausted",
                "reason": "The module exceeded its WebAssembly fuel budget",
            })
        );
        assert_eq!(second, first);
        let serialized = first.to_string();
        assert!(!serialized.contains("private diagnostic"));
        assert!(!serialized.contains("example.com"));
        assert!(!serialized.contains("Secret"));
    }

    #[test]
    fn untagged_or_pre_module_errors_never_leak_dynamic_messages() {
        let untagged = anyhow::anyhow!("MOSS-SENTINEL-private-email-body-9912");
        let line = pass_failed_line(&untagged);
        assert_eq!(
            line,
            json!({
                "event": "module_worker_pass_failed",
                "module": null,
                "job": null,
                "errorKind": "unknown",
                "reason": "The worker pass failed",
            })
        );
        assert!(!line.to_string().contains("MOSS-SENTINEL"));

        let queue_err = anyhow::anyhow!("postgres://secret-password@localhost/moss")
            .context(PassFailure::host(PassErrorKind::QueueConnect));
        let queue_line = pass_failed_line(&queue_err);
        assert_eq!(
            queue_line,
            json!({
                "event": "module_worker_pass_failed",
                "module": null,
                "job": null,
                "errorKind": "queue_connect",
                "reason": "The worker could not connect to the job queue",
            })
        );
        assert!(!queue_line.to_string().contains("secret-password"));
    }

    #[test]
    fn classify_call_error_maps_traps_and_preserves_public_error_downcast() {
        let fuel_err = anyhow::Error::from(wasmtime::Trap::OutOfFuel);
        assert_eq!(classify_call_error(&fuel_err), PassErrorKind::FuelExhausted);

        let interrupt_err = anyhow::Error::from(wasmtime::Trap::Interrupt);
        assert_eq!(
            classify_call_error(&interrupt_err),
            PassErrorKind::DeadlineExceeded
        );

        let trap_err = anyhow::Error::from(wasmtime::Trap::UnreachableCodeReached);
        assert_eq!(classify_call_error(&trap_err), PassErrorKind::WasmTrap);

        let public = anyhow::Error::new(PublicModuleError(moss_module_sdk::PublicError {
            code: "custom_code".into(),
            message: "private user text".into(),
        }));
        assert_eq!(classify_call_error(&public), PassErrorKind::ModuleError);
        let tagged = public.context(PassFailure::for_module(
            "briefings",
            Some("briefings-run"),
            PassErrorKind::ModuleError,
        ));
        assert!(tagged.downcast_ref::<PublicModuleError>().is_some());
        let logged = pass_failed_line(&tagged).to_string();
        assert!(!logged.contains("private user text"));
        assert!(!logged.contains("custom_code"));
    }

    #[test]
    fn classify_call_error_tracks_live_host_boundary_messages() {
        use crate::manifest::Manifest;
        use crate::runtime::{DenyPorts, Host, Limits};
        use access_context::AccessContext;

        let manifest = Arc::new(
            serde_json::from_value::<Manifest>(json!({
                "schemaVersion": 2,
                "id": "sample.counter",
                "name": "Sample counter",
                "description": "Exercises the real module host",
                "publisher": "Sample publisher",
                "version": "1.0.0",
                "requiresMoss": ">=0.1.0, <1.0.0",
                "abi": "moss:module@1",
                "capabilities": [{"port": "kv", "operations": ["get", "set"], "resources": ["counter"]}],
                "icons": ["icons/counter.svg"],
                "accounts": {"supportsUserDisable": true, "defaultEnabled": true},
                "features": [{
                    "remediations": [{"id": "check-permissions", "description": "Check the module permissions and registry trust", "path": "/settings/modules"}],
                    "id": "sample.counter",
                    "description": "Saves a value for the signed-in account through the host's key-value port",
                    "errors": [{"code": "module-refused", "class": "permission", "description": "The host refused this module request", "remediationRef": "check-permissions"}]
                }]
            }))
            .unwrap(),
        );
        let size_host = Host::new(Limits {
            message_bytes: 2,
            ..Limits::default()
        })
        .unwrap();
        let too_large = size_host
            .call(
                b"",
                manifest.clone(),
                AccessContext::new(uuid::Uuid::new_v4(), "size-check"),
                Arc::new(DenyPorts),
                "job",
                "{\"queue\":\"q\"}",
            )
            .unwrap_err();
        assert_eq!(
            classify_call_error(&too_large),
            PassErrorKind::MessageTooLarge
        );

        let fuel_host = Host::new(Limits {
            fuel: 1,
            ..Limits::default()
        })
        .unwrap();
        let wasm = wat::parse_str(include_str!("../sample/module.wat")).unwrap();
        let out_of_fuel = fuel_host
            .call(
                &wasm,
                manifest,
                AccessContext::new(uuid::Uuid::new_v4(), "fuel-check"),
                Arc::new(DenyPorts),
                "health",
                "{}",
            )
            .unwrap_err();
        assert_eq!(
            classify_call_error(&out_of_fuel),
            PassErrorKind::FuelExhausted
        );
    }
}
