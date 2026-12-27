//! Read-only shipped public source pack reader (`app_readSource`, F116 Decision 4a).
//! Never resolves caller-supplied paths against the host filesystem; reads exclusively from the
//! verified `MOSSSPK1` pack file staged alongside `moss-server`.
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const MAGIC: &[u8; 8] = b"MOSSSPK1";
pub const MAX_SOURCE_LINES: usize = 400;
pub const MAX_SOURCE_BYTES: usize = 16_000;

const ALLOWED_EXTENSIONS: &[&str] = &[
    ".rs", ".ts", ".json", ".sql", ".css", ".html", ".js", ".mjs", ".wit",
];
const EXCLUDED_SEGMENTS: &[&str] = &[
    "target",
    "node_modules",
    ".git",
    ".claude",
    ".superpowers",
    "dist",
    "coverage",
    "tests",
    "test",
    "benches",
    "examples",
    "fixtures",
    "fixture",
    "proof",
    "proofs",
    "tools",
    "scratch",
    "secrets",
    "keys",
    "certs",
    "standins",
    "cutover",
    "__pycache__",
];
const EXCLUDED_SUFFIXES: &[&str] = &[
    "_test.rs",
    "_tests.rs",
    ".test.ts",
    ".spec.ts",
    ".pem",
    ".key",
    ".pk8",
    ".p12",
    ".pfx",
    ".crt",
    ".der",
    ".mosspkg",
    ".sig",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourcePackError {
    Unavailable,
    CorruptPack(String),
    ForbiddenPath(String),
    NotFound(String),
    SecretMaterialBlocked(String),
}

impl std::fmt::Display for SourcePackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable => write!(f, "Shipped source pack is not available on this build"),
            Self::CorruptPack(msg) => write!(f, "Invalid source pack: {msg}"),
            Self::ForbiddenPath(p) => write!(f, "Source path is not in the public allowlist: {p}"),
            Self::NotFound(p) => write!(f, "Source file not found in shipped pack: {p}"),
            Self::SecretMaterialBlocked(p) => {
                write!(f, "Refused to return secret-bearing excerpt from: {p}")
            }
        }
    }
}

impl std::error::Error for SourcePackError {}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceExcerpt {
    pub version: String,
    pub path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub total_lines: usize,
    pub truncated: bool,
    pub content: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceMatch {
    pub path: String,
    pub line: usize,
    pub preview: String,
}

/// Each path's offset and length in the pack.
type PackIndex = BTreeMap<String, (u64, u32)>;

enum Backing {
    File(PathBuf),
    #[cfg(test)]
    Memory(Vec<u8>),
}

pub struct SourcePack {
    version: String,
    entries: BTreeMap<String, (u64, u32)>,
    backing: Backing,
}

pub fn validate_requested_path(rel_path: &str) -> Result<&str, SourcePackError> {
    if rel_path.is_empty()
        || rel_path.starts_with('/')
        || rel_path.ends_with('/')
        || rel_path.contains('\\')
        || rel_path.contains("//")
        || rel_path.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return Err(SourcePackError::ForbiddenPath(rel_path.to_owned()));
    }
    let parts: Vec<&str> = rel_path.split('/').collect();
    for part in &parts {
        if part.is_empty()
            || *part == "."
            || *part == ".."
            || part.starts_with('.')
            || EXCLUDED_SEGMENTS.contains(part)
        {
            return Err(SourcePackError::ForbiddenPath(rel_path.to_owned()));
        }
    }
    let name = *parts.last().unwrap_or(&"");
    if EXCLUDED_SUFFIXES.iter().any(|sfx| name.ends_with(sfx)) {
        return Err(SourcePackError::ForbiddenPath(rel_path.to_owned()));
    }
    if !ALLOWED_EXTENSIONS.iter().any(|ext| name.ends_with(ext)) {
        return Err(SourcePackError::ForbiddenPath(rel_path.to_owned()));
    }
    let root_ok = match parts.first().copied() {
        Some("rust-spike") => parts.len() >= 3 && parts[1..parts.len() - 1].contains(&"src"),
        Some("modules") => {
            (parts.len() == 3 && name == "moss.module.json")
                || (parts.len() >= 4 && parts[2..parts.len() - 1].contains(&"src"))
        }
        Some("packages") => {
            rel_path.starts_with("packages/shared/src/app-map") && name.ends_with(".ts")
        }
        _ => false,
    };
    if !root_ok {
        return Err(SourcePackError::ForbiddenPath(rel_path.to_owned()));
    }
    Ok(rel_path)
}

pub fn contains_secret_excerpt(text: &str) -> bool {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    let patterns = PATTERNS.get_or_init(|| {
        vec![
            Regex::new(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----").expect("pem regex"),
            Regex::new(r"\bsk-ant-(?:api|oat)[A-Za-z0-9_-]{20,}").expect("ant regex"),
            Regex::new(r"\bsk-proj-[A-Za-z0-9_-]{20,}").expect("openai regex"),
            Regex::new(r"\bgh[pousr]_[A-Za-z0-9]{30,}").expect("gh regex"),
            Regex::new(r"\bAKIA[0-9A-Z]{16}\b").expect("aws regex"),
            Regex::new(r"://[^/\s:@]+:[^/\s@]+@").expect("url cred regex"),
            Regex::new(r#"(?i)\b(?:api[_-]?key|client[_-]?secret|private[_-]?key|access[_-]?token|password)\s*[:=]\s*["'][A-Za-z0-9/+_=.-]{16,}["']"#).expect("assignment regex"),
        ]
    });
    patterns.iter().any(|re| re.is_match(text))
}

fn parse_header_and_index(
    mut reader: impl Read,
    total_len: u64,
) -> Result<(String, PackIndex), SourcePackError> {
    let mut magic = [0u8; 8];
    reader
        .read_exact(&mut magic)
        .map_err(|_| SourcePackError::CorruptPack("truncated header".into()))?;
    if &magic != MAGIC {
        return Err(SourcePackError::CorruptPack("bad magic".into()));
    }
    let mut u32_buf = [0u8; 4];
    reader
        .read_exact(&mut u32_buf)
        .map_err(|_| SourcePackError::CorruptPack("missing version length".into()))?;
    let ver_len = u32::from_le_bytes(u32_buf) as usize;
    if ver_len > 256 {
        return Err(SourcePackError::CorruptPack("version too long".into()));
    }
    let mut ver_bytes = vec![0u8; ver_len];
    reader
        .read_exact(&mut ver_bytes)
        .map_err(|_| SourcePackError::CorruptPack("truncated version".into()))?;
    let version = String::from_utf8(ver_bytes)
        .map_err(|_| SourcePackError::CorruptPack("invalid UTF-8 version".into()))?;

    reader
        .read_exact(&mut u32_buf)
        .map_err(|_| SourcePackError::CorruptPack("missing entry count".into()))?;
    let entry_count = u32::from_le_bytes(u32_buf) as usize;
    if entry_count > 50_000 {
        return Err(SourcePackError::CorruptPack("too many entries".into()));
    }
    let mut u64_buf = [0u8; 8];
    reader
        .read_exact(&mut u64_buf)
        .map_err(|_| SourcePackError::CorruptPack("missing payload start".into()))?;
    let payload_start = u64::from_le_bytes(u64_buf);

    let mut entries = BTreeMap::new();
    let mut u16_buf = [0u8; 2];
    for _ in 0..entry_count {
        reader
            .read_exact(&mut u16_buf)
            .map_err(|_| SourcePackError::CorruptPack("truncated entry path length".into()))?;
        let path_len = u16::from_le_bytes(u16_buf) as usize;
        let mut path_bytes = vec![0u8; path_len];
        reader
            .read_exact(&mut path_bytes)
            .map_err(|_| SourcePackError::CorruptPack("truncated entry path".into()))?;
        let rel = String::from_utf8(path_bytes)
            .map_err(|_| SourcePackError::CorruptPack("invalid UTF-8 path".into()))?;
        reader
            .read_exact(&mut u64_buf)
            .map_err(|_| SourcePackError::CorruptPack("truncated entry offset".into()))?;
        let rel_offset = u64::from_le_bytes(u64_buf);
        reader
            .read_exact(&mut u32_buf)
            .map_err(|_| SourcePackError::CorruptPack("truncated entry length".into()))?;
        let length = u32::from_le_bytes(u32_buf);
        let abs_offset = payload_start
            .checked_add(rel_offset)
            .ok_or_else(|| SourcePackError::CorruptPack("offset overflow".into()))?;
        let end = abs_offset
            .checked_add(u64::from(length))
            .ok_or_else(|| SourcePackError::CorruptPack("length overflow".into()))?;
        if end > total_len {
            return Err(SourcePackError::CorruptPack(
                "entry exceeds pack size".into(),
            ));
        }
        entries.insert(rel, (abs_offset, length));
    }
    Ok((version, entries))
}

impl SourcePack {
    pub fn open(path: &Path) -> Result<Self, SourcePackError> {
        let mut file = File::open(path).map_err(|_| SourcePackError::Unavailable)?;
        let total_len = file
            .metadata()
            .map_err(|_| SourcePackError::Unavailable)?
            .len();
        let (version, entries) = parse_header_and_index(&mut file, total_len)?;
        Ok(Self {
            version,
            entries,
            backing: Backing::File(path.to_path_buf()),
        })
    }

    pub fn open_default() -> Option<Self> {
        #[cfg(debug_assertions)]
        if let Some(override_path) = std::env::var_os("MOSS_SOURCE_PACK") {
            let p = PathBuf::from(override_path);
            if let Ok(pack) = Self::open(&p) {
                return Some(pack);
            }
        }
        let exe = std::env::current_exe().ok()?;
        let sibling = exe.parent()?.join("source.pack");
        Self::open(&sibling).ok()
    }

    #[cfg(test)]
    pub fn from_raw_entries_for_test(version: &str, raw_entries: &[(&str, &str)]) -> Self {
        let mut entries = BTreeMap::new();
        let mut payload = Vec::new();
        for (path, text) in raw_entries {
            let off = payload.len() as u64;
            let bytes = text.as_bytes();
            payload.extend_from_slice(bytes);
            entries.insert((*path).to_owned(), (off, bytes.len() as u32));
        }
        Self {
            version: version.to_owned(),
            entries,
            backing: Backing::Memory(payload),
        }
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    fn read_raw(&self, offset: u64, length: u32) -> Result<String, SourcePackError> {
        let len = length as usize;
        match &self.backing {
            #[cfg(test)]
            Backing::Memory(buf) => {
                let start = offset as usize;
                let end = start
                    .checked_add(len)
                    .filter(|&e| e <= buf.len())
                    .ok_or_else(|| SourcePackError::CorruptPack("slice out of bounds".into()))?;
                std::str::from_utf8(&buf[start..end])
                    .map(str::to_owned)
                    .map_err(|_| SourcePackError::CorruptPack("invalid UTF-8 file".into()))
            }
            Backing::File(path) => {
                let mut f = File::open(path).map_err(|_| SourcePackError::Unavailable)?;
                f.seek(SeekFrom::Start(offset))
                    .map_err(|_| SourcePackError::Unavailable)?;
                let mut buf = vec![0u8; len];
                f.read_exact(&mut buf)
                    .map_err(|_| SourcePackError::CorruptPack("short read".into()))?;
                String::from_utf8(buf)
                    .map_err(|_| SourcePackError::CorruptPack("invalid UTF-8 file".into()))
            }
        }
    }

    pub fn read_excerpt(
        &self,
        rel_path: &str,
        start_line: usize,
        line_count: usize,
    ) -> Result<SourceExcerpt, SourcePackError> {
        let clean = validate_requested_path(rel_path)?;
        let &(offset, length) = self
            .entries
            .get(clean)
            .ok_or_else(|| SourcePackError::NotFound(clean.to_owned()))?;
        let full = self.read_raw(offset, length)?;
        if contains_secret_excerpt(&full) {
            return Err(SourcePackError::SecretMaterialBlocked(clean.to_owned()));
        }

        let lines: Vec<&str> = full.lines().collect();
        let total_lines = lines.len();
        if total_lines == 0 {
            return Ok(SourceExcerpt {
                version: self.version.clone(),
                path: clean.to_owned(),
                start_line: 1,
                end_line: 0,
                total_lines: 0,
                truncated: false,
                content: String::new(),
            });
        }

        let start = start_line.max(1).min(total_lines);
        let max_lines = line_count.clamp(1, MAX_SOURCE_LINES);
        let mut out = String::new();
        let mut end = start - 1;
        let mut hit_byte_cap = false;
        for (idx, line) in lines.iter().enumerate().skip(start - 1).take(max_lines) {
            let candidate_len = if out.is_empty() {
                line.len()
            } else {
                out.len() + 1 + line.len()
            };
            if candidate_len > MAX_SOURCE_BYTES {
                hit_byte_cap = true;
                break;
            }
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(line);
            end = idx + 1;
        }
        let truncated = hit_byte_cap || end < total_lines;
        if contains_secret_excerpt(&out) {
            return Err(SourcePackError::SecretMaterialBlocked(clean.to_owned()));
        }

        Ok(SourceExcerpt {
            version: self.version.clone(),
            path: clean.to_owned(),
            start_line: start,
            end_line: end,
            total_lines,
            truncated,
            content: out,
        })
    }

    pub fn list_or_search(
        &self,
        prefix: Option<&str>,
        query: Option<&str>,
        limit: usize,
    ) -> Result<Vec<SourceMatch>, SourcePackError> {
        let limit = limit.clamp(1, 40);
        let clean_prefix = match prefix.map(str::trim).filter(|p| !p.is_empty()) {
            Some(p) => {
                if p.starts_with('/')
                    || p.contains('\\')
                    || p.contains("..")
                    || p.split('/')
                        .any(|s| s.starts_with('.') || EXCLUDED_SEGMENTS.contains(&s))
                {
                    return Err(SourcePackError::ForbiddenPath(p.to_owned()));
                }
                Some(p)
            }
            None => None,
        };
        let query_trimmed = query.map(str::trim).filter(|q| !q.is_empty());
        let needle = query_trimmed.map(str::to_ascii_lowercase);

        let mut results = Vec::new();
        for (path, &(offset, length)) in &self.entries {
            if validate_requested_path(path).is_err() {
                continue;
            }
            if let Some(pfx) = clean_prefix {
                if !path.starts_with(pfx) {
                    continue;
                }
            }
            match &needle {
                None => {
                    let preview = self
                        .read_raw(offset, length.min(512))
                        .ok()
                        .and_then(|s| {
                            s.lines().find(|l| !l.trim().is_empty()).map(|l| {
                                truncate_preview(&safety_core::redact::redact_text(l.trim()))
                            })
                        })
                        .unwrap_or_default();
                    results.push(SourceMatch {
                        path: path.clone(),
                        line: 1,
                        preview,
                    });
                    if results.len() >= limit {
                        break;
                    }
                }
                Some(q) => {
                    if path.to_ascii_lowercase().contains(q) {
                        results.push(SourceMatch {
                            path: path.clone(),
                            line: 1,
                            preview: "(path match)".to_owned(),
                        });
                        if results.len() >= limit {
                            break;
                        }
                        continue;
                    }
                    let Ok(full) = self.read_raw(offset, length) else {
                        continue;
                    };
                    if contains_secret_excerpt(&full) {
                        continue;
                    }
                    for (idx, line) in full.lines().enumerate() {
                        if line.to_ascii_lowercase().contains(q) {
                            let clean_line =
                                truncate_preview(&safety_core::redact::redact_text(line.trim()));
                            results.push(SourceMatch {
                                path: path.clone(),
                                line: idx + 1,
                                preview: clean_line,
                            });
                            break;
                        }
                    }
                    if results.len() >= limit {
                        break;
                    }
                }
            }
        }
        Ok(results)
    }
}

fn truncate_preview(s: &str) -> String {
    if s.chars().count() <= 140 {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(140).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_hidden_excluded_and_non_allowlisted_paths() {
        let mut long_file = String::new();
        for i in 1..=600 {
            long_file.push_str(&format!("pub const LINE_{i}: usize = {i};\n"));
        }
        let pack = SourcePack::from_raw_entries_for_test(
            "0.9.0",
            &[
                ("rust-spike/shell/app/src/demo.rs", &long_file),
                // Even if an illicit entry somehow existed in the map, runtime path guard blocks it.
                ("rust-spike/shell/app/tests/secret.rs", "fn bad() {}"),
                (".env", "SECRET=123"),
            ],
        );

        for bad in [
            "",
            "/etc/passwd",
            "../Cargo.toml",
            "rust-spike/shell/app/src/../../secret.rs",
            "rust-spike/shell/app/src\\demo.rs",
            ".env",
            "rust-spike/shell/app/src/.env",
            "rust-spike/shell/app/tests/secret.rs",
            "rust-spike/shell/app/src/demo_tests.rs",
            "rust-spike/shell/app/src/key.pem",
            "apps/web/src/secret.tsx",
        ] {
            let err = pack.read_excerpt(bad, 1, 50).expect_err(bad);
            assert!(
                matches!(err, SourcePackError::ForbiddenPath(_)),
                "expected ForbiddenPath for {bad}, got {err:?}"
            );
        }

        // Valid excerpt enforces 400-line cap and reports total_lines + truncated.
        let excerpt = pack
            .read_excerpt("rust-spike/shell/app/src/demo.rs", 10, 999)
            .expect("valid excerpt");
        assert_eq!(excerpt.version, "0.9.0");
        assert_eq!(excerpt.start_line, 10);
        assert_eq!(excerpt.end_line, 409);
        assert_eq!(excerpt.total_lines, 600);
        assert!(excerpt.truncated);
        assert!(excerpt
            .content
            .starts_with("pub const LINE_10: usize = 10;"));
    }

    #[test]
    fn blocks_secret_bearing_excerpts_at_runtime() {
        let pem = format!("// -----BEGIN {}-----", "PRIVATE KEY");
        let token = format!("const K: &str = \"sk-ant-oat01-{}\";", "A".repeat(32));
        let pack = SourcePack::from_raw_entries_for_test(
            "0.9.0",
            &[
                ("rust-spike/shell/app/src/pem.rs", &pem),
                ("rust-spike/shell/app/src/tok.rs", &token),
            ],
        );
        for path in [
            "rust-spike/shell/app/src/pem.rs",
            "rust-spike/shell/app/src/tok.rs",
        ] {
            let err = pack.read_excerpt(path, 1, 20).expect_err(path);
            assert!(matches!(err, SourcePackError::SecretMaterialBlocked(_)));
        }
    }

    #[test]
    fn reads_real_python_generated_pack_and_searches_plain_words() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let out =
            std::env::temp_dir().join(format!("moss-test-source-{}.pack", std::process::id()));
        let status = std::process::Command::new("python3")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .arg(root.join("rust-spike/shell/tools/build-source-pack.py"))
            .arg("--repo")
            .arg(&root)
            .arg("--out")
            .arg(&out)
            .status()
            .expect("invoke build-source-pack.py");
        assert!(status.success());

        let pack = SourcePack::open(&out).expect("open real source.pack");
        let hits = pack
            .list_or_search(
                Some("rust-spike/shell/app/src"),
                Some("build_startup_catalog"),
                10,
            )
            .expect("search");
        assert!(
            hits.iter()
                .any(|h| h.path == "rust-spike/shell/app/src/route_catalog.rs"),
            "expected route_catalog.rs in {hits:?}"
        );
        let excerpt = pack
            .read_excerpt("rust-spike/shell/app/src/route_catalog.rs", 1, 40)
            .expect("read route_catalog.rs");
        assert!(excerpt.content.contains("RouteOwner"));
        let _ = std::fs::remove_file(&out);
    }

    /// What chat can read through `app_readSource` must give the Rust address of Connections.
    #[test]
    fn chat_reads_the_rust_address_of_connections() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let out = std::env::temp_dir().join(format!("moss-test-conn-{}.pack", std::process::id()));
        let status = std::process::Command::new("python3")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .arg(root.join("rust-spike/shell/tools/build-source-pack.py"))
            .arg("--repo")
            .arg(&root)
            .arg("--out")
            .arg(&out)
            .status()
            .expect("invoke build-source-pack.py");
        assert!(status.success());
        let pack = SourcePack::open(&out).expect("open real source.pack");
        let hits = pack
            .list_or_search(
                Some("modules/connectors"),
                Some("\"label\": \"Connections\""),
                10,
            )
            .expect("search connectors manifest for /settings/connections");
        let setting_hit = hits
            .iter()
            .find(|h| h.path == "modules/connectors/moss.module.json")
            .expect("connectors manifest declares /settings/connections");
        let manifest = pack
            .read_excerpt(
                "modules/connectors/moss.module.json",
                setting_hit.line.saturating_sub(2).max(1),
                6,
            )
            .expect("read connectors manifest")
            .content;
        assert!(
            manifest.contains("\"label\": \"Connections\""),
            "{manifest}"
        );
        assert!(
            manifest.contains("\"path\": \"/settings/connections\""),
            "{manifest}"
        );

        // Across the entire source pack chat can read, the old TypeScript address may appear
        // only in app-map-core.ts, and every occurrence there must point chat to /settings/connections.
        let stale = pack
            .list_or_search(None, Some("settings?section=connections"), 40)
            .expect("search full pack for old Connections address");
        assert!(
            !stale.is_empty(),
            "expected legacy TypeScript entries in packages/shared/src/app-map-core.ts"
        );
        for hit in &stale {
            assert_eq!(
                hit.path, "packages/shared/src/app-map-core.ts",
                "old Connections address leaked into {}",
                hit.path
            );
        }

        // list_or_search stops at the first match per file, so scan every line of app-map-core.ts
        // via read_excerpt to confirm every legacy Connections entry carries the Rust redirect note.
        let mut all_lines = Vec::new();
        let mut next_line = 1;
        loop {
            let excerpt = pack
                .read_excerpt(
                    "packages/shared/src/app-map-core.ts",
                    next_line,
                    MAX_SOURCE_LINES,
                )
                .expect("read app-map-core.ts excerpt");
            all_lines.extend(excerpt.content.lines().map(str::to_owned));
            if excerpt.end_line >= excerpt.total_lines || excerpt.end_line < next_line {
                break;
            }
            next_line = excerpt.end_line + 1;
        }
        let matching_indices: Vec<usize> = all_lines
            .iter()
            .enumerate()
            .filter_map(|(i, line)| line.contains("settings?section=connections").then_some(i))
            .collect();
        assert!(
            !matching_indices.is_empty(),
            "expected legacy Connections entries in app-map-core.ts"
        );
        for idx in matching_indices {
            let start = idx.saturating_sub(4);
            let window = all_lines[start..=idx].join("\n");
            assert!(
                window.contains(
                    "Old TypeScript app only; in the Rust app Connections is at /settings/connections."
                ),
                "legacy entry at app-map-core.ts:{} lacks Rust redirect note:\n{window}",
                idx + 1
            );
        }
        let _ = std::fs::remove_file(&out);
    }
}
