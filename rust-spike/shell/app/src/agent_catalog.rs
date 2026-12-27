//! Server-owned agent metadata. Login adapters follow the legacy login-adapters.ts allowlist.
//! Unsupported adapters remain unavailable rather than putting unencrypted login files on disk.
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub provider_kind: String,
    pub program: String,
    pub address: String,
    pub auth_hosts: Vec<String>,
    pub login_args: Vec<String>,
    /// `paste`: the person pastes a code back. `poll`: the program polls its own backend and
    /// the person only enters a displayed one-time code (legacy `LoginAdapter.mode`).
    #[serde(default = "paste")]
    pub mode: String,
    /// Allowed path prefixes on `auth_hosts` (legacy `authUrlAllowlist.pathPrefix`).
    #[serde(default = "claude_paths")]
    pub auth_paths: Vec<String>,
}
fn paste() -> String {
    "paste".into()
}
fn claude_paths() -> Vec<String> {
    vec!["/oauth/".into(), "/cai/oauth/".into()]
}
impl Agent {
    pub fn polls(&self) -> bool {
        self.mode == "poll"
    }
}

pub fn list(runner: &Path) -> Vec<Agent> {
    #[cfg(feature = "live-proof")]
    if let Ok(raw) = std::fs::read(runner.join("proof-agent.json")) {
        // The isolated rehearsal supplies its own agent executable and network fixture.
        // This branch does not exist in release packages.
        if let Ok(agents) = serde_json::from_slice::<Vec<Agent>>(&raw) {
            return agents;
        }
        if let Ok(agent) = serde_json::from_slice::<Agent>(&raw) {
            return vec![agent];
        }
    }
    let _ = runner;
    vec![
        Agent {
            id: "claude-acp".into(),
            name: "Claude".into(),
            provider_kind: "anthropic".into(),
            program: "claude".into(),
            address: "https://api.anthropic.com".into(),
            auth_hosts: vec![
                "claude.com".into(),
                "claude.ai".into(),
                "console.anthropic.com".into(),
            ],
            login_args: vec!["setup-token".into()],
            mode: paste(),
            auth_paths: claude_paths(),
        },
        // Legacy login-adapters.ts: `codex login --device-auth` prints a device URL and a
        // one-time code, then polls its own backend. Nothing is pasted back.
        Agent {
            id: "codex-acp".into(),
            name: "Codex".into(),
            provider_kind: "openai-compatible".into(),
            program: "codex".into(),
            address: "https://chatgpt.com/backend-api/codex".into(),
            auth_hosts: vec!["auth.openai.com".into()],
            login_args: vec!["login".into(), "--device-auth".into()],
            mode: "poll".into(),
            auth_paths: vec!["/codex/device".into(), "/authorize".into(), "/oauth".into()],
        },
    ]
}

pub fn program(runner: &Path, agent: &Agent) -> Option<PathBuf> {
    let home = crate::runner_config::person_home();
    crate::runner_config::find_program(runner, &agent.program, home.as_deref())
}

pub fn authorization_url(output: &str, agent: &Agent) -> Option<String> {
    let scan = regex::Regex::new(r#"https://[^\s\x00-\x1f\x7f\"'<>\)\]]+"#).ok()?;
    let found = scan
        .find_iter(output)
        .filter_map(|m| {
            let text = m.as_str().trim_end_matches(['.', ',', ';']);
            let url = reqwest::Url::parse(text).ok()?;
            (url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && agent
                    .auth_hosts
                    .iter()
                    .any(|host| Some(host.as_str()) == url.host_str())
                && agent
                    .auth_paths
                    .iter()
                    .any(|p| url.path().starts_with(p.as_str())))
            .then(|| text.to_string())
        })
        .next();
    found
}

/// The same reviewed, integrity-pinned native package used by the old installer catalog.
/// Unknown architectures remain unavailable; no mutable download URL comes from a request.
pub fn recipe(agent: &Agent) -> Option<(String, String, String)> {
    if cfg!(windows) {
        return windows_codex_recipe(agent);
    }
    if !cfg!(target_os = "linux") {
        return None;
    }
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    if agent.id == "opencode" {
        let package: serde_json::Value =
            serde_json::from_str(include_str!("../../../../packages/cli-runner/package.json"))
                .ok()?;
        let version = package["dependencies"]["opencode-ai"].as_str()?;
        let name = format!("opencode-linux-{arch}");
        let lock = include_str!("../../../../pnpm-lock.yaml");
        let prefix = format!("  {name}@{version}:\n    resolution: {{integrity: sha512-");
        let hash = lock.split_once(&prefix)?.1.split_once('}')?.0;
        return Some((
            format!("https://registry.npmjs.org/{name}/-/{name}-{version}.tgz"),
            hash.into(),
            "package/bin/opencode".into(),
        ));
    }
    if agent.id == "codex-acp" {
        let lock: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../packages/cli-runner/recipes/openai-compatible/npm-shrinkwrap.json"
        ))
        .ok()?;
        let entry = &lock["packages"][format!("node_modules/@openai/codex-linux-{arch}")];
        let url = entry["resolved"].as_str()?;
        if !url.starts_with("https://registry.npmjs.org/") {
            return None;
        }
        // The package carries one static native program per target; only it is read out.
        let triple = if arch == "x64" {
            "x86_64-unknown-linux-musl"
        } else {
            "aarch64-unknown-linux-musl"
        };
        return Some((
            url.to_owned(),
            entry["integrity"]
                .as_str()?
                .strip_prefix("sha512-")?
                .to_owned(),
            format!("package/vendor/{triple}/bin/codex"),
        ));
    }
    if agent.id != "claude-acp" {
        return None;
    }
    let lock: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../packages/cli-runner/recipes/anthropic/npm-shrinkwrap.json"
    ))
    .ok()?;
    let entry = &lock["packages"][format!("node_modules/@anthropic-ai/claude-code-linux-{arch}")];
    let url = entry["resolved"].as_str()?;
    if !url.starts_with("https://registry.npmjs.org/") {
        return None;
    }
    Some((
        url.to_owned(),
        entry["integrity"]
            .as_str()?
            .strip_prefix("sha512-")?
            .to_owned(),
        "package/claude".into(),
    ))
}

/// Windows installs only the Codex agent here, from the same pinned shrinkwrap as Linux.
fn windows_codex_recipe(agent: &Agent) -> Option<(String, String, String)> {
    if agent.id != "codex-acp" {
        return None;
    }
    let (arch, triple) = match std::env::consts::ARCH {
        "x86_64" => ("x64", "x86_64-pc-windows-msvc"),
        "aarch64" => ("arm64", "aarch64-pc-windows-msvc"),
        _ => return None,
    };
    let lock: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../packages/cli-runner/recipes/openai-compatible/npm-shrinkwrap.json"
    ))
    .ok()?;
    let entry = &lock["packages"][format!("node_modules/@openai/codex-win32-{arch}")];
    let url = entry["resolved"].as_str()?;
    if !url.starts_with("https://registry.npmjs.org/") {
        return None;
    }
    Some((
        url.to_owned(),
        entry["integrity"]
            .as_str()?
            .strip_prefix("sha512-")?
            .to_owned(),
        format!("package/vendor/{triple}/bin/codex.exe"),
    ))
}

pub async fn install(root: &Path, agent: &Agent) -> anyhow::Result<()> {
    let file = if cfg!(windows) {
        format!("{}.exe", agent.program)
    } else {
        agent.program.clone()
    };
    let target = root.join("programs").join(&file);
    std::fs::create_dir_all(
        target
            .parent()
            .ok_or_else(|| anyhow::anyhow!("Program unavailable"))?,
    )?;
    let source = root.join("available").join(&agent.program);
    let binary = if source.is_file() {
        std::fs::read(source)?
    } else {
        use base64::Engine;
        use sha2::{Digest, Sha512};
        let (url, hash, entry) =
            recipe(agent).ok_or_else(|| anyhow::anyhow!("Agent unavailable"))?;
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(180))
            .build()?;
        let mut response = client.get(url).send().await?;
        anyhow::ensure!(response.status().is_success(), "Download unavailable");
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            anyhow::ensure!(
                bytes.len() + chunk.len() <= 256 * 1024 * 1024,
                "Download too large"
            );
            bytes.extend_from_slice(&chunk);
        }
        anyhow::ensure!(
            base64::engine::general_purpose::STANDARD.encode(Sha512::digest(&bytes)) == hash,
            "Package verification failed"
        );
        tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<u8>> {
            use std::{
                io::Write,
                process::{Command, Stdio},
            };
            // No archive path is extracted. Only the reviewed native program is read to a pipe.
            let mut child = Command::new("tar")
                .args(["-xzOf", "-", &entry])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let mut input = child
                .stdin
                .take()
                .ok_or_else(|| anyhow::anyhow!("Installer unavailable"))?;
            let writer = std::thread::spawn(move || input.write_all(&bytes));
            let output = child.wait_with_output()?;
            writer
                .join()
                .map_err(|_| anyhow::anyhow!("Installer unavailable"))??;
            anyhow::ensure!(
                output.status.success() && !output.stdout.is_empty(),
                "Package unavailable"
            );
            Ok(output.stdout)
        })
        .await??
    };
    let temp = target.with_extension("new");
    // Unique names avoid two installs sharing a partial executable.
    let temp = temp.with_extension(uuid::Uuid::new_v4().to_string());
    let result = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o700);
        }
        let mut out = options.open(&temp)?;
        out.write_all(&binary)?;
        out.sync_all()?;
        std::fs::rename(&temp, &target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result?;
    Ok(())
}

/// Legacy model-discovery.ts uses published tier hints, never a fixed list of model IDs.
pub fn model_tier(id: &str) -> &'static str {
    let id = id.to_ascii_lowercase();
    if ["haiku", "mini", "nano", "small", "flash", "lite", "-luna"]
        .iter()
        .any(|hint| id.contains(hint))
    {
        "economy"
    } else if ["opus", "fable", "reason", "-sol"]
        .iter()
        .any(|hint| id.contains(hint))
    {
        "reasoning"
    } else {
        "interactive"
    }
}

/// Compatible-key chat uses the same pinned OpenCode program as the old runner.
pub async fn install_compatible(root: &Path) -> anyhow::Result<()> {
    let agent = Agent {
        id: "opencode".into(),
        name: "OpenCode".into(),
        provider_kind: "openai-compatible".into(),
        program: "opencode".into(),
        address: String::new(),
        auth_hosts: vec![],
        login_args: vec![],
        mode: paste(),
        auth_paths: vec![],
    };
    install(root, &agent).await
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_hyperlinked_link_loses_its_control_bytes_and_repeat() {
        let agent = super::list(std::path::Path::new("/absent")).remove(0);
        let url = "https://claude.com/cai/oauth/authorize?code=true&state=abc";
        // The CLI prints the link as a terminal hyperlink: the target, a bell, the visible text.
        let output = format!("\x1b]8;;{url}\x07{url}\x1b]8;;\x07\r\n");

        assert_eq!(
            super::authorization_url(&output, &agent).as_deref(),
            Some(url)
        );
    }

    #[test]
    fn only_the_auth_surface_is_returned() {
        let agent = super::list(std::path::Path::new("/absent")).remove(0);
        assert!(
            super::authorization_url("https://evil.example/oauth/authorize secret", &agent)
                .is_none()
        );
        assert!(super::authorization_url("https://claude.com/unrelated", &agent).is_none());
        assert_eq!(
            super::authorization_url(
                "banner https://claude.com/cai/oauth/authorize?state=x",
                &agent
            )
            .as_deref(),
            Some("https://claude.com/cai/oauth/authorize?state=x")
        );
    }

    #[test]
    fn a_codex_sign_in_surfaces_only_its_link_and_code_never_a_token() {
        let agent = super::list(std::path::Path::new("/absent"))
            .into_iter()
            .find(|a| a.id == "codex-acp")
            .unwrap();
        let output = "access_token=eyJsecret.payload.sig\n\x1b[94mhttps://auth.openai.com/codex/device\x1b[0m\nrefresh_token rt_SECRET123\nEnter this one-time code ABCD-12345\nhttps://evil.example/codex/device\n";
        let plain = crate::codex_login::plain(output);
        let url = super::authorization_url(&plain, &agent);
        let code = crate::codex_login::device_code(output);
        assert_eq!(url.as_deref(), Some("https://auth.openai.com/codex/device"));
        assert_eq!(code.as_deref(), Some("ABCD-12345"));
        let shown = format!("{url:?}{code:?}");
        assert!(!shown.contains("secret") && !shown.contains("SECRET"));
        assert!(super::authorization_url("https://auth.openai.com/other", &agent).is_none());
        assert!(super::authorization_url("https://chatgpt.com/codex/device", &agent).is_none());
    }
}
