//! Shared Codex login parity (codex-shared-login.ts).
//! Ben's 2026-12-09 ruling explicitly permits each member to read this copied login. This is
//! NOT the Claude/compatible relay's credential isolation. Only verified newer same-account
//! access tokens may replace the owner's shared source; editable file fields cannot vouch for it.
use crate::codex_login_io::Home;
use safety_core::secret::Secret;
use serde_json::Value;
use std::path::Path;
use uuid::Uuid;

static SYNC: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
struct Login {
    raw: Secret,
    access: Secret,
    account: Option<String>,
    issued: f64,
}
fn parse(raw: Secret) -> Option<Login> {
    let value: Value = serde_json::from_str(raw.expose_secret()).ok()?;
    let access = value["tokens"]["access_token"]
        .as_str()
        .filter(|s| !s.is_empty())?;
    let account = value["tokens"]["account_id"]
        .as_str()
        .filter(|s| !s.is_empty())?;
    let claims = access.split('.').nth(1).and_then(crate::codex_verify::part);
    let identified = claims.as_ref().is_some_and(|v| {
        v["https://api.openai.com/auth"]["chatgpt_account_id"].as_str() == Some(account)
            && v["iat"].as_f64().is_some_and(f64::is_finite)
    });
    Some(Login {
        access: Secret::new(access),
        account: identified.then(|| account.to_string()),
        issued: if identified {
            claims.as_ref()?["iat"].as_f64()?
        } else {
            f64::NEG_INFINITY
        },
        raw,
    })
}
fn newer(candidate: &Login, current: &Login) -> bool {
    candidate.account.is_some()
        && candidate.account == current.account
        && candidate.issued > current.issued
}
fn read(root: &Path, account: Uuid) -> Option<Login> {
    Home::open(root, account, false)
        .ok()?
        .read()
        .ok()
        .flatten()
        .and_then(parse)
}
fn canonical(root: &Path, owner: Uuid) -> Option<Login> {
    Home::canonical(root, owner, false)
        .ok()?
        .read()
        .ok()
        .flatten()
        .and_then(parse)
}
pub async fn sync(root: &Path, owner: Uuid, actor: Uuid) -> anyhow::Result<()> {
    sync_with(root, owner, actor, |token| async move {
        crate::codex_verify::verify(root, &token).await
    })
    .await
}
async fn sync_with<F, Fut>(root: &Path, owner: Uuid, actor: Uuid, verify: F) -> anyhow::Result<()>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let _guard = SYNC.lock().await;
    let mut shared = canonical(root, owner);
    let current = read(root, actor);
    // One-time adoption of an existing native owner login. Only an owning request can
    // establish this identity, and even this initial snapshot must pass signature checks.
    // The canonical then lives outside all agents' writable grants; owner is a peer too.
    if shared.is_none() && actor == owner {
        if let Some(candidate) = current.as_ref().filter(|login| login.account.is_some()) {
            if verify(candidate.access.expose_secret().to_string()).await {
                Home::canonical(root, owner, true)?.write(&candidate.raw)?;
                shared = canonical(root, owner);
            }
        }
    }
    let Some(source) = shared.as_ref() else {
        // Like the old app: preserve an existing usable personal copy, but never let it choose
        // a new shared identity. Only a verified owning request can initialize the native canonical snapshot.
        anyhow::ensure!(
            current.is_some(),
            "Ask an administrator to reconnect the chat agent"
        );
        return Ok(());
    };
    let mut candidates = Vec::new();
    if source.account.is_some() {
        for entry in std::fs::read_dir(root.join("accounts"))? {
            let Ok(entry) = entry else {
                continue;
            };
            let Some(account) = entry
                .file_name()
                .to_str()
                .and_then(|s| Uuid::parse_str(s).ok())
            else {
                continue;
            };
            if let Some(candidate) =
                read(root, account).filter(|candidate| newer(candidate, source))
            {
                candidates.push(candidate);
            }
        }
    }
    candidates.sort_by(|a, b| b.issued.total_cmp(&a.issued));
    for candidate in candidates {
        if verify(candidate.access.expose_secret().to_string()).await {
            // A durable atomic source replacement precedes seeding any other home.
            Home::canonical(root, owner, true)?.write(&candidate.raw)?;
            shared = Some(candidate);
            break;
        }
    }
    let shared = shared.as_ref().unwrap();
    // Do not overwrite the only newer refresh while its signature cannot be checked (outage).
    // It remains private to that member until verification permits shared promotion.
    if current.as_ref().is_some_and(|current| {
        current.raw.matches(shared.raw.expose_secret()) || newer(current, shared)
    }) {
        return Ok(());
    }
    Home::open(root, actor, true)?.write(&shared.raw)?;
    Ok(())
}

/// What a vendor check needs from a login file. The raw file never leaves this module.
pub struct Usable {
    pub access: Secret,
    pub account: String,
}
fn usable_of(login: Login) -> Option<Usable> {
    let account = serde_json::from_str::<Value>(login.raw.expose_secret()).ok()?["tokens"]
        ["account_id"]
        .as_str()?
        .to_owned();
    Some(Usable {
        access: login.access,
        account,
    })
}
/// The instance's shared login (server-owned copy), if it holds a usable token pair.
pub fn canonical_usable(root: &Path, owner: Uuid) -> Option<Usable> {
    canonical(root, owner).and_then(usable_of)
}
/// A finished sign-in's login file, read from its private flow home.
pub fn flow_login(root: &Path, flow: Uuid) -> Option<(Secret, Usable)> {
    let raw = Home::flow(root, flow, false).ok()?.read().ok().flatten()?;
    let copy = Secret::new(raw.expose_secret().to_owned());
    Some((copy, usable_of(parse(raw)?)?))
}
/// Legacy `promoteCodexLogin`: an explicit, checked administrator sign-in replaces the shared
/// login whatever its account. The write is atomic and serialized with refresh promotion.
pub async fn promote(root: &Path, owner: Uuid, raw: &Secret) -> anyhow::Result<()> {
    anyhow::ensure!(
        parse(Secret::new(raw.expose_secret().to_owned())).is_some(),
        "The Codex sign-in left no usable login file"
    );
    let _guard = SYNC.lock().await;
    Home::canonical(root, owner, true)?.write(raw)?;
    Ok(())
}

#[cfg(all(test, unix))]
#[path = "codex_shared_tests.rs"]
mod tests;
