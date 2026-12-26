//! Parser and safe vault note writer for `.moss/coordinator-export.jsonl` (spec 5.4).
//!
//! Enforces strict size/line limits, header-first validation, fixed identifier syntax
//! (`^[A-Za-z0-9_-]{1,80}$`), deduplication (first record wins), unknown-type skipping,
//! secret redaction, parent-folder confinement (`Agents/<space>/`), and non-destructive
//! note writes through `VaultContext`.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::path::{Component, Path};

use chrono::{DateTime, Utc};
use safety_core::redact::redact_text;
use serde_json::Value;
use vault::{VaultContext, VaultError};

/// Fixed relative path inside a local space folder.
pub const EXPORT_RELATIVE_PATH: &str = ".moss/coordinator-export.jsonl";
/// Maximum total file size (16 MiB).
pub const MAX_FILE_BYTES: usize = 16 * 1024 * 1024;
/// Maximum total line count.
pub const MAX_LINES: usize = 100_000;
/// Maximum byte length of a single turn's text or a single note's body (256 KiB).
pub const MAX_TEXT_BYTES: usize = 256 * 1024;
/// Maximum identifier length.
pub const MAX_ID_LEN: usize = 80;
/// Maximum title length (bytes) for an exported chat or note.
pub const MAX_TITLE_BYTES: usize = 200;

pub const EXPECTED_FORMAT: &str = "moss-coordinator-export";
pub const EXPECTED_VERSION: u64 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportHeader {
    pub format: String,
    pub version: u64,
    pub space: String,
    pub coordinator: String,
    pub written_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportChat {
    pub id: String,
    pub title: String,
    pub started_at: DateTime<Utc>,
    pub task: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportWho {
    You,
    Agent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportTurn {
    pub chat: String,
    pub id: String,
    pub at: DateTime<Utc>,
    pub who: ExportWho,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportNote {
    pub id: String,
    pub title: String,
    pub written_at: DateTime<Utc>,
    pub body: String,
    pub task: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkipCounts {
    pub unknown_type: u64,
    pub invalid_record: u64,
    pub duplicate_id: u64,
    pub oversize_record: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportFile {
    pub header: ExportHeader,
    pub chats: Vec<ExportChat>,
    pub turns: Vec<ExportTurn>,
    pub notes: Vec<ExportNote>,
    pub skipped: SkipCounts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportError {
    TooLarge,
    TooManyLines,
    InvalidUtf8,
    MissingHeader,
    InvalidHeader(String),
    WrongFormat(String),
    WrongVersion(u64),
    WrongSpace { expected: String, found: String },
    InvalidSpaceName(String),
    InvalidNoteId(String),
    PathEscape(String),
    Io(String),
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExportError::TooLarge => write!(f, "export file exceeds 16 MiB cap"),
            ExportError::TooManyLines => write!(f, "export file exceeds 100,000-line cap"),
            ExportError::InvalidUtf8 => write!(f, "export file is not valid UTF-8"),
            ExportError::MissingHeader => write!(f, "export file is missing its header line"),
            ExportError::InvalidHeader(why) => write!(f, "invalid export header: {why}"),
            ExportError::WrongFormat(found) => write!(f, "unexpected export format: {found}"),
            ExportError::WrongVersion(v) => write!(f, "unsupported export version: {v}"),
            ExportError::WrongSpace { expected, found } => {
                write!(
                    f,
                    "export space mismatch: expected {expected}, found {found}"
                )
            }
            ExportError::InvalidSpaceName(s) => write!(f, "invalid space identifier: {s}"),
            ExportError::InvalidNoteId(id) => write!(f, "invalid note identifier: {id}"),
            ExportError::PathEscape(p) => write!(f, "note path escapes space folder: {p}"),
            ExportError::Io(why) => write!(f, "export file I/O error: {why}"),
        }
    }
}

impl std::error::Error for ExportError {}

/// Checks `^[A-Za-z0-9_-]{1,80}$`.
pub fn is_valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID_LEN
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn parse_rfc3339(value: &Value, field: &str) -> Option<DateTime<Utc>> {
    let raw = value.get(field)?.as_str()?;
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

fn req_str<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field)?.as_str()
}

fn opt_str<'a>(value: &'a Value, field: &str) -> Result<Option<&'a str>, ()> {
    match value.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(()),
    }
}

/// Parses `.moss/coordinator-export.jsonl` bytes for `expected_space`.
pub fn parse_export(bytes: &[u8], expected_space: &str) -> Result<ExportFile, ExportError> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(ExportError::TooLarge);
    }
    if !is_valid_id(expected_space) {
        return Err(ExportError::InvalidSpaceName(expected_space.to_owned()));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ExportError::InvalidUtf8)?;

    let mut lines = text.lines();
    let Some(first_line) = lines.next() else {
        return Err(ExportError::MissingHeader);
    };
    let header_val: Value = serde_json::from_str(first_line)
        .map_err(|_| ExportError::InvalidHeader("line 1 is not valid JSON".into()))?;
    if req_str(&header_val, "type") != Some("header") {
        return Err(ExportError::InvalidHeader(
            "line 1 must have type \"header\"".into(),
        ));
    }
    let format = req_str(&header_val, "format")
        .ok_or_else(|| ExportError::InvalidHeader("missing format".into()))?;
    if format != EXPECTED_FORMAT {
        return Err(ExportError::WrongFormat(format.to_owned()));
    }
    let version = header_val
        .get("version")
        .and_then(Value::as_u64)
        .ok_or_else(|| ExportError::InvalidHeader("missing integer version".into()))?;
    if version != EXPECTED_VERSION {
        return Err(ExportError::WrongVersion(version));
    }
    let space = req_str(&header_val, "space")
        .ok_or_else(|| ExportError::InvalidHeader("missing space".into()))?;
    if !is_valid_id(space) {
        return Err(ExportError::InvalidSpaceName(space.to_owned()));
    }
    if space != expected_space {
        return Err(ExportError::WrongSpace {
            expected: expected_space.to_owned(),
            found: space.to_owned(),
        });
    }
    let coordinator = req_str(&header_val, "coordinator")
        .ok_or_else(|| ExportError::InvalidHeader("missing coordinator".into()))?
        .to_owned();
    let written_at = parse_rfc3339(&header_val, "written_at")
        .ok_or_else(|| ExportError::InvalidHeader("invalid written_at timestamp".into()))?;

    let header = ExportHeader {
        format: format.to_owned(),
        version,
        space: space.to_owned(),
        coordinator,
        written_at,
    };

    let mut chats = Vec::new();
    let mut turns = Vec::new();
    let mut notes = Vec::new();
    let mut skipped = SkipCounts::default();

    let mut seen_chats: HashSet<String> = HashSet::new();
    let mut seen_turns: HashSet<(String, String)> = HashSet::new();
    let mut seen_notes: HashSet<String> = HashSet::new();

    let mut line_count: usize = 1;
    for raw in lines {
        line_count += 1;
        if line_count > MAX_LINES {
            return Err(ExportError::TooManyLines);
        }
        if raw.trim().is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(raw) else {
            skipped.invalid_record += 1;
            continue;
        };
        let Some(kind) = req_str(&val, "type") else {
            skipped.invalid_record += 1;
            continue;
        };
        match kind {
            "header" => {
                skipped.invalid_record += 1;
            }
            "chat" => {
                let (Some(id), Some(title), Some(started_at), Ok(task)) = (
                    req_str(&val, "id"),
                    req_str(&val, "title"),
                    parse_rfc3339(&val, "started_at"),
                    opt_str(&val, "task"),
                ) else {
                    skipped.invalid_record += 1;
                    continue;
                };
                if !is_valid_id(id) || title.len() > MAX_TITLE_BYTES {
                    skipped.invalid_record += 1;
                    continue;
                }
                if let Some(task_ref) = task {
                    if !is_valid_id(task_ref) {
                        skipped.invalid_record += 1;
                        continue;
                    }
                }
                if !seen_chats.insert(id.to_owned()) {
                    skipped.duplicate_id += 1;
                    continue;
                }
                chats.push(ExportChat {
                    id: id.to_owned(),
                    title: title.to_owned(),
                    started_at,
                    task: task.map(str::to_owned),
                });
            }
            "turn" => {
                let (Some(chat), Some(id), Some(at), Some(who_str), Some(text)) = (
                    req_str(&val, "chat"),
                    req_str(&val, "id"),
                    parse_rfc3339(&val, "at"),
                    req_str(&val, "who"),
                    req_str(&val, "text"),
                ) else {
                    skipped.invalid_record += 1;
                    continue;
                };
                let who = match who_str {
                    "you" => ExportWho::You,
                    "agent" => ExportWho::Agent,
                    _ => {
                        skipped.invalid_record += 1;
                        continue;
                    }
                };
                if !is_valid_id(chat) || !is_valid_id(id) || !seen_chats.contains(chat) {
                    skipped.invalid_record += 1;
                    continue;
                }
                if text.len() > MAX_TEXT_BYTES {
                    skipped.oversize_record += 1;
                    continue;
                }
                if !seen_turns.insert((chat.to_owned(), id.to_owned())) {
                    skipped.duplicate_id += 1;
                    continue;
                }
                turns.push(ExportTurn {
                    chat: chat.to_owned(),
                    id: id.to_owned(),
                    at,
                    who,
                    text: text.to_owned(),
                });
            }
            "note" => {
                let (Some(id), Some(title), Some(written_at), Some(body), Ok(task)) = (
                    req_str(&val, "id"),
                    req_str(&val, "title"),
                    parse_rfc3339(&val, "written_at"),
                    req_str(&val, "body"),
                    opt_str(&val, "task"),
                ) else {
                    skipped.invalid_record += 1;
                    continue;
                };
                if !is_valid_id(id) || title.len() > MAX_TITLE_BYTES {
                    skipped.invalid_record += 1;
                    continue;
                }
                if let Some(task_ref) = task {
                    if !is_valid_id(task_ref) {
                        skipped.invalid_record += 1;
                        continue;
                    }
                }
                if body.len() > MAX_TEXT_BYTES {
                    skipped.oversize_record += 1;
                    continue;
                }
                if !seen_notes.insert(id.to_owned()) {
                    skipped.duplicate_id += 1;
                    continue;
                }
                notes.push(ExportNote {
                    id: id.to_owned(),
                    title: title.to_owned(),
                    written_at,
                    body: body.to_owned(),
                    task: task.map(str::to_owned),
                });
            }
            _ => {
                skipped.unknown_type += 1;
            }
        }
    }

    Ok(ExportFile {
        header,
        chats,
        turns,
        notes,
        skipped,
    })
}

#[cfg(unix)]
fn open_export_no_follow_nonblock(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(not(unix))]
fn open_export_no_follow_nonblock(path: &Path) -> io::Result<fs::File> {
    OpenOptions::new().read(true).open(path)
}

/// Reads `<space_folder>/.moss/coordinator-export.jsonl` with a hard 16 MiB cap.
/// Refuses symlinks and non-regular files (such as named pipes) before opening, and opens with
/// `O_NOFOLLOW | O_NONBLOCK` on Unix so a planted FIFO or symlink cannot block or escape.
/// Returns `Ok(None)` when the file or `.moss` directory does not exist.
pub fn read_export_file_capped(space_folder: &Path) -> Result<Option<Vec<u8>>, ExportError> {
    let moss_dir = space_folder.join(".moss");
    match fs::symlink_metadata(&moss_dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(ExportError::PathEscape(
                    ".moss must be a plain directory".into(),
                ));
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ExportError::Io(e.kind().to_string())),
    }

    let path = space_folder.join(EXPORT_RELATIVE_PATH);
    match fs::symlink_metadata(&path) {
        Ok(meta) => {
            if !meta.file_type().is_file() {
                return Err(ExportError::PathEscape(
                    "export path must be a plain regular file".into(),
                ));
            }
            if meta.len() > MAX_FILE_BYTES as u64 {
                return Err(ExportError::TooLarge);
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ExportError::Io(e.kind().to_string())),
    }

    let file = match open_export_no_follow_nonblock(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ExportError::Io(e.kind().to_string())),
    };
    let meta = file
        .metadata()
        .map_err(|e| ExportError::Io(e.kind().to_string()))?;
    if !meta.file_type().is_file() {
        return Err(ExportError::PathEscape(
            "export path must be a plain regular file".into(),
        ));
    }
    if meta.len() > MAX_FILE_BYTES as u64 {
        return Err(ExportError::TooLarge);
    }
    let mut buf = Vec::new();
    let mut limited = file.take((MAX_FILE_BYTES + 1) as u64);
    limited
        .read_to_end(&mut buf)
        .map_err(|e| ExportError::Io(e.kind().to_string()))?;
    if buf.len() > MAX_FILE_BYTES {
        return Err(ExportError::TooLarge);
    }
    Ok(Some(buf))
}

/// Builds and validates `(parent_dir, relative_path)` for an imported note:
/// `("Agents/<space>", "Agents/<space>/<note_id>.md")`.
/// Refuses any invalid space/note id or any path whose parent is not exactly `Agents/<space>`.
pub fn validate_note_vault_path(
    space: &str,
    note_id: &str,
) -> Result<(String, String), ExportError> {
    if !is_valid_id(space) {
        return Err(ExportError::InvalidSpaceName(space.to_owned()));
    }
    if !is_valid_id(note_id) {
        return Err(ExportError::InvalidNoteId(note_id.to_owned()));
    }
    let parent = format!("Agents/{space}");
    let full = format!("{parent}/{note_id}.md");
    let p = Path::new(&full);
    if p.parent() != Some(Path::new(&parent)) {
        return Err(ExportError::PathEscape(full));
    }
    let components: Vec<_> = p.components().collect();
    if components.len() != 3 || !components.iter().all(|c| matches!(c, Component::Normal(_))) {
        return Err(ExportError::PathEscape(full));
    }
    Ok((parent, full))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteWriteOutcome {
    Written(String),
    AlreadyExists(String),
}

#[derive(Debug)]
pub enum NoteWriteError {
    Export(ExportError),
    Vault(VaultError),
}

impl std::fmt::Display for NoteWriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoteWriteError::Export(e) => write!(f, "{e}"),
            NoteWriteError::Vault(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for NoteWriteError {}

fn is_vault_missing(err: &VaultError) -> bool {
    match err {
        VaultError::NotFound(_) => true,
        VaultError::Io(e) => e.kind() == io::ErrorKind::NotFound,
        _ => false,
    }
}

/// Renders and writes one imported note to `Agents/<space>/<note_id>.md` through `VaultContext`.
/// Leaves an existing file untouched so re-imports never overwrite user edits.
pub fn write_imported_note(
    vault: &VaultContext,
    space: &str,
    note: &ExportNote,
) -> Result<NoteWriteOutcome, NoteWriteError> {
    let (parent, rel_path) =
        validate_note_vault_path(space, &note.id).map_err(NoteWriteError::Export)?;
    vault.create_dir("Agents").map_err(NoteWriteError::Vault)?;
    vault.create_dir(&parent).map_err(NoteWriteError::Vault)?;

    match vault.read(&rel_path) {
        Ok(_) => return Ok(NoteWriteOutcome::AlreadyExists(rel_path)),
        Err(ref e) if is_vault_missing(e) => {}
        Err(e) => return Err(NoteWriteError::Vault(e)),
    }

    let safe_title = redact_text(note.title.trim());
    let safe_body = redact_text(&note.body);
    let content = if !safe_title.is_empty() && !safe_body.trim_start().starts_with("# ") {
        format!("# {safe_title}\n\n{safe_body}")
    } else {
        safe_body
    };
    vault
        .write(&rel_path, content.as_bytes())
        .map_err(NoteWriteError::Vault)?;
    Ok(NoteWriteOutcome::Written(rel_path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use access_context::AccessContext;
    use tempfile::TempDir;
    use uuid::Uuid;
    use vault::Vaults;

    fn header_line(space: &str, version: u64, format: &str) -> String {
        serde_json::json!({
            "type": "header",
            "format": format,
            "version": version,
            "space": space,
            "coordinator": "coord-1",
            "written_at": "2026-12-18T10:00:00Z"
        })
        .to_string()
    }

    #[test]
    fn parse_export_reads_valid_chats_turns_notes_and_counts_skips() {
        let lines = [
            header_line("alpha-1", 1, EXPECTED_FORMAT),
            serde_json::json!({
                "type": "chat",
                "id": "c1",
                "title": "Old coordinator session",
                "started_at": "2026-12-10T08:00:00Z"
            })
            .to_string(),
            // Duplicate chat id -> ignored, first wins.
            serde_json::json!({
                "type": "chat",
                "id": "c1",
                "title": "Duplicate chat",
                "started_at": "2026-12-11T08:00:00Z"
            })
            .to_string(),
            serde_json::json!({
                "type": "chat",
                "id": "c2",
                "title": "Task session",
                "started_at": "2026-12-12T08:00:00Z",
                "task": "AL-42"
            })
            .to_string(),
            serde_json::json!({
                "type": "turn",
                "chat": "c1",
                "id": "t1",
                "at": "2026-12-10T08:01:00Z",
                "who": "you",
                "text": "First question"
            })
            .to_string(),
            // Duplicate turn id -> first kept.
            serde_json::json!({
                "type": "turn",
                "chat": "c1",
                "id": "t1",
                "at": "2026-12-10T08:02:00Z",
                "who": "agent",
                "text": "Overwritten attempt"
            })
            .to_string(),
            serde_json::json!({
                "type": "note",
                "id": "n1",
                "title": "Decision",
                "written_at": "2026-12-10T09:00:00Z",
                "body": "Keep it simple."
            })
            .to_string(),
            // Duplicate note id -> first kept.
            serde_json::json!({
                "type": "note",
                "id": "n1",
                "title": "Second",
                "written_at": "2026-12-10T09:05:00Z",
                "body": "Ignored."
            })
            .to_string(),
            // Unknown record type -> counted.
            serde_json::json!({ "type": "future_record", "foo": "bar" }).to_string(),
            // Oversize turn (> 256 KiB) -> counted.
            serde_json::json!({
                "type": "turn",
                "chat": "c1",
                "id": "t_big",
                "at": "2026-12-10T08:03:00Z",
                "who": "agent",
                "text": "x".repeat(MAX_TEXT_BYTES + 1)
            })
            .to_string(),
        ]
        .join("\n");

        let parsed = parse_export(lines.as_bytes(), "alpha-1").unwrap();
        assert_eq!(parsed.header.space, "alpha-1");
        assert_eq!(parsed.chats.len(), 2);
        assert_eq!(parsed.chats[0].title, "Old coordinator session");
        assert_eq!(parsed.chats[1].task.as_deref(), Some("AL-42"));
        assert_eq!(parsed.turns.len(), 1);
        assert_eq!(parsed.turns[0].text, "First question");
        assert_eq!(parsed.notes.len(), 1);
        assert_eq!(parsed.notes[0].title, "Decision");
        assert_eq!(parsed.skipped.duplicate_id, 3);
        assert_eq!(parsed.skipped.unknown_type, 1);
        assert_eq!(parsed.skipped.oversize_record, 1);
        assert_eq!(parsed.skipped.invalid_record, 0);
    }

    #[test]
    fn parse_export_refuses_wrong_version_wrong_space_and_oversize_file() {
        let wrong_ver = header_line("alpha", 2, EXPECTED_FORMAT);
        assert_eq!(
            parse_export(wrong_ver.as_bytes(), "alpha"),
            Err(ExportError::WrongVersion(2))
        );

        let wrong_fmt = header_line("alpha", 1, "other-format");
        assert_eq!(
            parse_export(wrong_fmt.as_bytes(), "alpha"),
            Err(ExportError::WrongFormat("other-format".into()))
        );

        let wrong_space = header_line("beta", 1, EXPECTED_FORMAT);
        assert_eq!(
            parse_export(wrong_space.as_bytes(), "alpha"),
            Err(ExportError::WrongSpace {
                expected: "alpha".into(),
                found: "beta".into(),
            })
        );

        let too_big = vec![b'a'; MAX_FILE_BYTES + 1];
        assert_eq!(parse_export(&too_big, "alpha"), Err(ExportError::TooLarge));
    }

    #[test]
    fn note_id_traversal_and_empty_ids_are_refused_and_nothing_escapes() {
        let tmp = TempDir::new().unwrap();
        let vaults = Vaults::create(tmp.path()).unwrap();
        let owner = Uuid::new_v4();
        let access = AccessContext::new(owner, "p4-note-escape-test");
        let vault = VaultContext::for_access(&vaults, &access).unwrap();

        for bad_id in ["../x", "a/b", "", "..", "note.md", "a\\b", "x/../../y"] {
            let note = ExportNote {
                id: bad_id.into(),
                title: "Escape".into(),
                written_at: Utc::now(),
                body: "should never write".into(),
                task: None,
            };
            let err = write_imported_note(&vault, "alpha", &note).unwrap_err();
            assert!(
                matches!(err, NoteWriteError::Export(ExportError::InvalidNoteId(_))),
                "bad id {bad_id:?} must be refused by id check, got: {err:?}"
            );
        }

        // Also ensure parse_export skips bad note ids.
        let lines = [
            header_line("alpha", 1, EXPECTED_FORMAT),
            serde_json::json!({
                "type": "note",
                "id": "../x",
                "title": "Bad",
                "written_at": "2026-12-10T09:00:00Z",
                "body": "nope"
            })
            .to_string(),
            serde_json::json!({
                "type": "note",
                "id": "a/b",
                "title": "Bad",
                "written_at": "2026-12-10T09:00:00Z",
                "body": "nope"
            })
            .to_string(),
            serde_json::json!({
                "type": "note",
                "id": "",
                "title": "Bad",
                "written_at": "2026-12-10T09:00:00Z",
                "body": "nope"
            })
            .to_string(),
        ]
        .join("\n");
        let parsed = parse_export(lines.as_bytes(), "alpha").unwrap();
        assert!(parsed.notes.is_empty());
        assert_eq!(parsed.skipped.invalid_record, 3);

        // Confirm nothing was written outside Agents/alpha/ in the user's vault.
        let root_entries = vault.list("").unwrap();
        assert!(root_entries.is_empty());
    }

    #[test]
    fn existing_note_file_is_left_alone_and_new_note_is_redacted() {
        let tmp = TempDir::new().unwrap();
        let vaults = Vaults::create(tmp.path()).unwrap();
        let owner = Uuid::new_v4();
        let access = AccessContext::new(owner, "p4-note-existing-test");
        let vault = VaultContext::for_access(&vaults, &access).unwrap();

        vault.create_dir("Agents").unwrap();
        vault.create_dir("Agents/alpha").unwrap();
        vault
            .write("Agents/alpha/keep-me.md", b"User edited content\n")
            .unwrap();

        let existing = ExportNote {
            id: "keep-me".into(),
            title: "Overwrite attempt".into(),
            written_at: Utc::now(),
            body: "Should NOT overwrite".into(),
            task: None,
        };
        assert_eq!(
            write_imported_note(&vault, "alpha", &existing).unwrap(),
            NoteWriteOutcome::AlreadyExists("Agents/alpha/keep-me.md".into())
        );
        assert_eq!(
            vault.read_to_string("Agents/alpha/keep-me.md").unwrap(),
            "User edited content\n"
        );

        let fresh = ExportNote {
            id: "fresh-note".into(),
            title: "Fresh".into(),
            written_at: Utc::now(),
            body: "Used Authorization: Bearer super-secret-tok-123".into(),
            task: None,
        };
        assert_eq!(
            write_imported_note(&vault, "alpha", &fresh).unwrap(),
            NoteWriteOutcome::Written("Agents/alpha/fresh-note.md".into())
        );
        let written = vault.read_to_string("Agents/alpha/fresh-note.md").unwrap();
        assert!(written.contains("# Fresh"));
        assert!(!written.contains("super-secret-tok-123"));
    }

    #[cfg(unix)]
    #[test]
    fn read_export_refuses_symlinks_and_named_pipes_without_blocking() {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;

        // 1. Symlinked export file is refused.
        let space_sym = TempDir::new().unwrap();
        let target_file = space_sym.path().join("outside.txt");
        fs::write(&target_file, b"secret").unwrap();
        fs::create_dir_all(space_sym.path().join(".moss")).unwrap();
        symlink(&target_file, space_sym.path().join(EXPORT_RELATIVE_PATH)).unwrap();
        assert!(matches!(
            read_export_file_capped(space_sym.path()),
            Err(ExportError::PathEscape(_))
        ));

        // 2. Symlinked .moss directory is refused.
        let space_dir_sym = TempDir::new().unwrap();
        let real_dir = space_dir_sym.path().join("other");
        fs::create_dir_all(&real_dir).unwrap();
        symlink(&real_dir, space_dir_sym.path().join(".moss")).unwrap();
        assert!(matches!(
            read_export_file_capped(space_dir_sym.path()),
            Err(ExportError::PathEscape(_))
        ));

        // 3. Named pipe (FIFO) is refused immediately without blocking.
        let space_fifo = TempDir::new().unwrap();
        fs::create_dir_all(space_fifo.path().join(".moss")).unwrap();
        let fifo_path = space_fifo.path().join(EXPORT_RELATIVE_PATH);
        let c_path = CString::new(fifo_path.as_os_str().as_bytes()).unwrap();
        let rc = unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) };
        assert_eq!(rc, 0, "mkfifo failed");
        assert!(matches!(
            read_export_file_capped(space_fifo.path()),
            Err(ExportError::PathEscape(_))
        ));
    }
}
