//! Approval is bound to the exact owner-visible report. A synced start intent is consumed
//! before calling the existing single-instance supervisor. An uncertain start is never retried.
use std::fs::{self, File};
use std::path::Path;

use serde_json::{json, Value};

use super::{digest, write_json, Error, REPORT, STATE};

fn read(path: &Path) -> Result<Value, Error> {
    serde_json::from_slice(&super::archive::metadata(
        File::open(path).map_err(|_| Error::Reconciliation)?,
    )?)
    .map_err(|_| Error::Reconciliation)
}

fn replace_state(destination: &Path, value: &Value) -> Result<(), Error> {
    let tmp = destination.join(format!(
        ".import-state-{}",
        hex::encode(rand::random::<[u8; 8]>())
    ));
    write_json(&tmp, value)?;
    // The running native database pins its Windows layout ancestors. Reuse
    // custody's sibling replacement so state transitions work while pinned.
    keystore::replace_private_file(&tmp, &destination.join(STATE))
        .map_err(|_| Error::Activation)?;
    #[cfg(unix)]
    File::open(destination)
        .and_then(|f| f.sync_all())
        .map_err(|_| Error::Activation)?;
    Ok(())
}

/// Only the authenticated local owner flow may expose this private report. Account exports
/// and ordinary module routes must never gain access to an installation-wide import report.
pub fn reconciliation(destination: &Path) -> Result<Value, Error> {
    let report = read(&destination.join(REPORT))?;
    let state = read(&destination.join(STATE))?;
    if report["kind"] != "moss-docker-import-reconciliation"
        || report["version"] != 1
        || state["reportDigest"] != digest(&report)
    {
        return Err(Error::Reconciliation);
    }
    let mut out =
        json!({"reconciliation":report,"approvalDigest":digest(&report),"state":state["state"]});
    // Written only by freeze-instance, outside the approved report, so the digest is unchanged.
    if let Some(branch) = crate::branch::record(destination) {
        out["rollbackBranch"] = branch;
    }
    Ok(out)
}

fn check_files(destination: &Path, report: &Value) -> Result<(), Error> {
    let hashes = report["verified"]["fileHashes"]
        .as_object()
        .ok_or(Error::Reconciliation)?;
    for (original, expected) in hashes {
        let target = report["preflight"]["placements"][original]
            .as_str()
            .ok_or(Error::Reconciliation)?;
        let path = crate::safe_join(destination, target).map_err(|_| Error::Reconciliation)?;
        if !fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
            return Err(Error::Reconciliation);
        }
        let mut file = File::open(&path).map_err(|_| Error::Reconciliation)?;
        let (size, hash) = crate::archive::copy_hashed(&mut file, &mut std::io::sink())
            .map_err(|_| Error::Reconciliation)?;
        if expected != &json!({"size":size,"sha256":hash}) {
            return Err(Error::Reconciliation);
        }
    }
    Ok(())
}

/// `verify_source` must check the authenticated fence's full container identities against
/// live Docker state on the source host (use `docker::check_fence` on that host), including
/// stopped/no-restart; `check_fence` also runs the live one-writer checks. A saved
/// receipt alone is not evidence. Remote transport is owned by the local installation flow.
/// `start` calls the existing single-instance supervisor and waits for its ready acknowledgement;
/// it must not spawn independent worker cohorts. This function calls it at most once, across
/// retries and concurrent processes. A failed/uncertain start stays fenced for reconciliation.
pub fn activate(
    destination: &Path,
    approval_digest: &str,
    acknowledge_inactive_and_shared_notice: bool,
    verify_source: impl FnOnce(&Value) -> Result<(), String>,
    start: impl FnOnce(&str) -> Result<(), String>,
) -> Result<Value, Error> {
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(destination.join("import-activation.lock"))
        .map_err(|_| Error::Approval)?;
    portability::file_lock::exclusive(&lock).map_err(|_| Error::Approval)?;
    let current = reconciliation(destination)?;
    if current["approvalDigest"].as_str() != Some(approval_digest)
        || !acknowledge_inactive_and_shared_notice
    {
        return Err(Error::Approval);
    }
    if current["state"] == "active" {
        return Ok(json!({"state":"active","started":false}));
    }
    if current["state"] != "awaiting-approval" {
        return Err(Error::Activation);
    }
    if !destination.join(portability::update_fence::FILE).is_file() {
        return Err(Error::Reconciliation);
    }
    let report = &current["reconciliation"];
    check_files(destination, report)?;
    verify_source(&report["sourceFence"]).map_err(|_| Error::SourceFence)?;
    let generation = report["generation"].as_str().ok_or(Error::Reconciliation)?;
    let state = json!({"state":"starting","reportDigest":approval_digest,"generation":generation,"ownerApproved":true});
    replace_state(destination, &state)?;
    fs::remove_file(destination.join(portability::update_fence::FILE))
        .map_err(|_| Error::Activation)?;
    if start(generation).is_err() {
        let marker = destination.join(portability::update_fence::FILE);
        // A concurrent consumer may still be shutting down. Retain the intent and prevent
        // new starts; the owning supervisor must reconcile/stop its uncertain child.
        if !marker.exists() {
            let mut file = crate::create_private_file(&marker).map_err(|_| Error::Activation)?;
            use std::io::Write;
            file.write_all(b"Import activation needs reconciliation")
                .and_then(|_| file.sync_all())
                .map_err(|_| Error::Activation)?;
        }
        #[cfg(unix)]
        File::open(destination)
            .and_then(|f| f.sync_all())
            .map_err(|_| Error::Activation)?;
        return Err(Error::Activation);
    }
    let mut active = state;
    active["state"] = json!("active");
    replace_state(destination, &active)?;
    Ok(json!({"state":"active","started":true,"generation":generation}))
}
