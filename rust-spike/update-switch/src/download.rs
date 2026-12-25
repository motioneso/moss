use anyhow::{ensure, Context, Result};
use moss_app_update::{Artifact, Client, MAX_INDEX};
use reqwest::blocking::Client as Http;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    time::Duration,
};

pub fn http(ca: Option<&Path>) -> Result<Http> {
    let mut builder = Http::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(600));
    if let Some(path) = ca {
        builder = builder.add_root_certificate(reqwest::Certificate::from_pem(&fs::read(path)?)?);
    }
    Ok(builder.build()?)
}
fn bytes(http: &Http, url: &str, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let response = http.get(url).send()?;
    let status = response.status().as_u16();
    // Rate limits and server errors are the feed's trouble, not a failure of this install.
    ensure!(
        !(status == 403 || status == 429 || status >= 500),
        "feed_soft_skip:{status}"
    );
    response
        .error_for_status()?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= limit, "Update response too large");
    Ok(bytes)
}
/// Reads the signed index and returns the offered release without downloading it. The
/// anti-rollback record is saved before the caller can show the release.
pub fn latest(http: &Http, feed: &str, client: &Client, state: &Path) -> Result<Artifact> {
    let feed = feed.trim_end_matches('/');
    let index = bytes(http, &format!("{feed}/index.json"), MAX_INDEX)?;
    let signature = String::from_utf8(bytes(http, &format!("{feed}/index.json.sig"), 1024)?)?;
    let (artifact, next) = client.latest(
        &index,
        &signature,
        &moss_app_update::load_seen(state)?,
        chrono::Utc::now(),
    )?;
    moss_app_update::save_seen(state, &next)?;
    Ok(artifact)
}
pub fn fetch(
    http: &Http,
    feed: &str,
    client: &Client,
    state: &Path,
    out: &Path,
    journal: &mut crate::journal::Journal,
) -> Result<Artifact> {
    let feed = feed.trim_end_matches('/');
    journal.record("feed-request-intent", serde_json::json!({}))?;
    let index = bytes(http, &format!("{feed}/index.json"), MAX_INDEX)?;
    let signature = String::from_utf8(bytes(http, &format!("{feed}/index.json.sig"), 1024)?)?;
    journal.record("feed-received", serde_json::json!({}))?;
    let (artifact, next) = client.check(
        &index,
        &signature,
        &moss_app_update::load_seen(state)?,
        chrono::Utc::now(),
    )?;
    ensure!(
        artifact.size <= 4 * 1024 * 1024 * 1024,
        "Update artifact exceeds the package limit"
    );
    journal.record("download-intent", serde_json::json!({"artifact":artifact}))?;
    // Save anti-rollback state before any shutdown or execution of downloaded code.
    moss_app_update::save_seen(state, &next)?;
    let mut response = http
        .get(&artifact.url)
        .send()?
        .error_for_status()?
        .take(artifact.size + 1);
    let mut file = moss_backup::create_private_file(out)?;
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 65536];
    loop {
        let count = response.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        total += count as u64;
        ensure!(total <= artifact.size, "Update artifact size mismatch");
        hash.update(&buffer[..count]);
        file.write_all(&buffer[..count])?;
    }
    ensure!(
        total == artifact.size && format!("{:x}", hash.finalize()) == artifact.digest,
        "Update artifact hash mismatch"
    );
    file.sync_all()?;
    journal.record("downloaded", serde_json::json!({}))?;
    Ok(artifact)
}
pub fn unpack(path: &Path, out: &Path, artifact: &Artifact) -> Result<()> {
    ensure!(!out.exists(), "Update version already exists");
    moss_backup::create_private_dir(out)?;
    let mut total = 0u64;
    for entry in tar::Archive::new(fs::File::open(path)?).entries()? {
        let mut entry = entry?;
        let name = entry
            .path()?
            .to_str()
            .context("Invalid package path")?
            .to_owned();
        let destination =
            moss_backup::safe_join(out, name.trim_end_matches('/')).map_err(anyhow::Error::msg)?;
        let kind = entry.header().entry_type();
        ensure!(
            kind.is_file() || kind.is_dir(),
            "Update package contains a link or special file"
        );
        total = total
            .checked_add(entry.size())
            .context("Package too large")?;
        ensure!(
            total <= 8 * 1024 * 1024 * 1024,
            "Expanded update exceeds the package limit"
        );
        if kind.is_dir() {
            moss_backup::create_private_dir(&destination)?;
        } else {
            moss_backup::create_private_dir(destination.parent().unwrap())?;
            let mut file = moss_backup::create_private_file(&destination)?;
            std::io::copy(&mut entry, &mut file)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(entry.header().mode()? & 0o777))?;
            }
            file.sync_all()?;
        }
    }
    let build: serde_json::Value = serde_json::from_slice(&fs::read(out.join("build.json"))?)?;
    ensure!(
        build["version"] == artifact.version
            && build["os"] == artifact.os
            && build["arch"] == artifact.arch,
        "Package target differs from signed metadata"
    );
    for name in ["moss-db", "moss-server"] {
        ensure!(
            out.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
                .is_file(),
            "Missing program in update"
        );
    }
    Ok(())
}

/// Proofs for the state machine audit. Each ignored test fails while its finding is open.
#[cfg(test)]
mod state_machine_findings {
    use super::*;

    fn package(path: &Path) {
        let build = serde_json::json!({"version": "2.0.0", "os": "linux", "arch": "x86_64"});
        let mut tar = tar::Builder::new(fs::File::create(path).unwrap());
        for (name, body) in [
            ("build.json".to_owned(), build.to_string()),
            (
                format!("moss-db{}", std::env::consts::EXE_SUFFIX),
                "database program".repeat(100),
            ),
            (
                format!("moss-server{}", std::env::consts::EXE_SUFFIX),
                "server program".repeat(100),
            ),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(body.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            tar.append_data(&mut header, name, body.as_bytes()).unwrap();
        }
        tar.finish().unwrap();
    }

    /// F-06-2: an unpack that stops part way leaves the version folder behind.
    #[test]
    #[ignore = "state machine audit finding F-06-2"]
    fn a_release_can_be_unpacked_again_after_a_failed_try() {
        let dir = tempfile::tempdir().unwrap();
        let artifact = Artifact {
            os: "linux".into(),
            arch: "x86_64".into(),
            version: "2.0.0".into(),
            url: String::new(),
            digest: String::new(),
            size: 0,
            schema_min: 0,
            schema_max: 0,
            notes: String::new(),
        };
        let good = dir.path().join("good.tar");
        package(&good);
        let control = unpack(&good, &dir.path().join("control"), &artifact);
        assert!(control.is_ok(), "the package itself is good: {control:?}");

        let cut = dir.path().join("cut.tar");
        let bytes = fs::read(&good).unwrap();
        fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
        let out = dir.path().join("versions");
        assert!(unpack(&cut, &out, &artifact).is_err());

        let retry = unpack(&good, &out, &artifact);
        assert!(retry.is_ok(), "the release must be installable: {retry:?}");
    }
}
