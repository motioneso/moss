//! The launch record: how one ACP agent is started, kept as data rather than code.
//!
//! The program path travels beside it as the account's `program`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const OPENCODE: &str = "opencode";

/// Where the record came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Registry,
    OwnCommand,
    BuiltIn,
}

/// What Moss knows about the program's published checksum.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checksum {
    /// Moss did not install the program, so it checked nothing.
    #[default]
    NotChecked,
    Matched,
    /// The maker publishes none.
    Unpublished,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchRecord {
    /// Also the name of the agent's own folder, so only plain characters pass.
    pub id: String,
    pub name: String,
    /// The start words, for example `acp` or `--acp`.
    pub args: Vec<String>,
    #[serde(default)]
    pub env: Vec<(String, String)>,
    /// Folders the program needs to read besides its own.
    #[serde(default)]
    pub readable: Vec<PathBuf>,
    #[serde(default)]
    pub version: Option<String>,
    pub source: Source,
    #[serde(default)]
    pub checksum: Checksum,
}

impl LaunchRecord {
    /// OpenCode keeps its own tool table, sign-in folder and provider relay. An own command
    /// cannot take those over by borrowing the id.
    pub fn is_opencode(&self) -> bool {
        self.id == OPENCODE && self.source != Source::OwnCommand
    }
}

pub fn valid_agent_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Agents Moss can find on a server without installing them.
struct BuiltIn {
    id: &'static str,
    name: &'static str,
    program: &'static str,
    args: &'static [&'static str],
    env: &'static [(&'static str, &'static str)],
}

/// Start words and settings follow each agent's entry in the public ACP registry.
const BUILT_IN: &[BuiltIn] = &[
    BuiltIn {
        id: OPENCODE,
        name: "OpenCode",
        program: "opencode",
        args: &["acp"],
        env: &[],
    },
    BuiltIn {
        id: "goose",
        name: "goose",
        program: "goose",
        args: &["acp"],
        env: &[],
    },
    BuiltIn {
        id: "muse-code",
        name: "Muse Code",
        program: "muse",
        args: &["acp"],
        env: &[("MUSE_EXPERIMENTAL_ACP", "on")],
    },
    BuiltIn {
        id: "gemini",
        name: "Gemini CLI",
        program: "gemini",
        args: &["--acp"],
        env: &[],
    },
];

pub fn built_in_ids() -> impl Iterator<Item = &'static str> {
    BUILT_IN.iter().map(|b| b.id)
}

/// The command a person types for a built-in agent.
pub fn built_in_program(id: &str) -> Option<&'static str> {
    BUILT_IN.iter().find(|b| b.id == id).map(|b| b.program)
}

pub fn built_in(id: &str) -> Option<LaunchRecord> {
    let b = BUILT_IN.iter().find(|b| b.id == id)?;
    Some(LaunchRecord {
        id: b.id.into(),
        name: b.name.into(),
        args: b.args.iter().map(|a| a.to_string()).collect(),
        env: b
            .env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        readable: Vec::new(),
        version: None,
        source: Source::BuiltIn,
        checksum: Checksum::NotChecked,
    })
}

/// The record for a built-in agent found at `program`, with its package folder readable.
pub fn found(id: &str, program: &Path) -> Option<LaunchRecord> {
    let mut record = built_in(id)?;
    record.readable.extend(package_folder(program));
    Some(record)
}

/// The whole package of an npm-style program. Its start file sits inside the package and loads
/// its dependencies from the package root, so the start file's folder alone is not enough.
pub fn package_folder(program: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(program).ok()?;
    let parts: Vec<_> = real.components().collect();
    let modules = parts.iter().position(|c| c.as_os_str() == "node_modules")?;
    let scoped = parts
        .get(modules + 1)?
        .as_os_str()
        .to_string_lossy()
        .starts_with('@');
    let end = modules + if scoped { 3 } else { 2 };
    // A file directly in `node_modules` is not a package.
    (parts.len() > end).then(|| parts[..end].iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_built_in_carries_its_own_start_words() {
        assert_eq!(built_in("goose").unwrap().args, ["acp"]);
        assert_eq!(built_in("gemini").unwrap().args, ["--acp"]);
        assert_eq!(
            built_in("muse-code").unwrap().env,
            [("MUSE_EXPERIMENTAL_ACP".to_string(), "on".to_string())]
        );
        assert!(built_in("no-such-agent").is_none());
        assert!(built_in_ids().all(valid_agent_id));
    }

    #[test]
    fn an_own_command_cannot_pose_as_opencode() {
        let mut record = built_in(OPENCODE).unwrap();
        assert!(record.is_opencode());
        record.source = Source::OwnCommand;
        assert!(!record.is_opencode());
    }

    #[test]
    fn agent_ids_cannot_leave_their_folder() {
        for bad in ["", "..", "a/b", "A", "x".repeat(65).as_str()] {
            assert!(!valid_agent_id(bad), "{bad:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_npm_program_opens_its_whole_package() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let package = root.join("lib/node_modules/@maker/agent");
        std::fs::create_dir_all(package.join("bundle")).unwrap();
        std::fs::write(package.join("bundle/start.js"), "").unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let link = root.join("bin/agent");
        std::os::unix::fs::symlink(package.join("bundle/start.js"), &link).unwrap();
        assert_eq!(package_folder(&link), Some(package));
        std::fs::write(root.join("bin/native"), "").unwrap();
        assert_eq!(package_folder(&root.join("bin/native")), None);
    }
}
