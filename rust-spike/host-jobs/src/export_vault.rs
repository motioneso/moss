//! The private note files in the data export: every regular `.md` file in the owner's own
//! vault, read through the vault layer, with a manifest saying what was left out and why.
//! The shape, wording and ordering match the old archive.

use sha2::{Digest, Sha256};
use vault::{EntryKind, VaultContext};

use base64::{engine::general_purpose::STANDARD, Engine};

/// Storage folders owned by other producers. They are never note originals, even for `.md`.
const NON_NOTE_STORAGE_ROOTS: [&str; 4] =
    ["exports/", "attachments/", "workflows/", "sports/photos/"];

const LIMITATIONS: [&str; 6] = [
    "Only regular .md files in this owner's private vault are eligible; other extensions are not included.",
    "External linked folders and other owners' vaults are not read or included.",
    "Symbolic links are not followed or included.",
    "Export artifacts, attachments, workflow artifacts and Sports photo storage are not note originals.",
    "Downloaded-module data is not included in the supported account-record export.",
    "This is a portable export; there is no supported or tested restore flow.",
];
const UNAVAILABLE_LIMITATION: &str =
    "Owned Markdown note files couldn't be read; none are included.";
const SIZE_POLICY: &str = "Eligible files are read in full, without a silent byte or file-count cap. The archive is built in memory; very large exports may exceed worker memory.";

/// One included file: path, encoding, content, byteLength, sha256, in that key order.
pub struct ExportedFile {
    pub path: String,
    pub content_base64: String,
    pub byte_length: usize,
    pub sha256: String,
}

pub struct Excluded {
    pub path: String,
    pub reason: &'static str,
}

pub struct OwnedNotes {
    pub files: Vec<ExportedFile>,
    pub status: &'static str,
    pub complete: bool,
    pub eligible: Option<usize>,
    pub excluded: Vec<Excluded>,
}

impl OwnedNotes {
    /// What the archive holds when no vault is read (a build with no vault at all).
    pub fn unavailable() -> OwnedNotes {
        OwnedNotes {
            files: vec![],
            status: "unavailable",
            complete: false,
            eligible: None,
            excluded: vec![],
        }
    }
}

/// Every regular file under `dir`, as slash paths. Links and special files are skipped.
fn walk(vault: &VaultContext, dir: &str, out: &mut Vec<String>) -> Result<(), vault::VaultError> {
    for entry in vault.list(dir)? {
        let path = if dir.is_empty() {
            entry.name.clone()
        } else {
            format!("{dir}/{}", entry.name)
        };
        match entry.kind {
            EntryKind::Dir => walk(vault, &path, out)?,
            EntryKind::File => out.push(path),
            EntryKind::Link | EntryKind::Other => {}
        }
    }
    Ok(())
}

/// Reads the owner's markdown notes. A vault that cannot be listed gives the "unavailable"
/// result, which still lets the rest of the archive build.
pub fn collect_owned_markdown(vault: &VaultContext) -> OwnedNotes {
    let mut paths = Vec::new();
    if walk(vault, "", &mut paths).is_err() {
        return OwnedNotes::unavailable();
    }
    // The old archive sorted by UTF-16 code units.
    paths.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let mut files = Vec::new();
    let mut excluded = Vec::new();
    let mut eligible = 0;
    let mut complete = true;
    for path in paths {
        if NON_NOTE_STORAGE_ROOTS.iter().any(|p| path.starts_with(p)) {
            excluded.push(Excluded {
                path,
                reason: "non-note-storage",
            });
            continue;
        }
        if !path.ends_with(".md") {
            excluded.push(Excluded {
                path,
                reason: "not-markdown",
            });
            continue;
        }
        eligible += 1;
        match vault.read(&path) {
            Ok(bytes) => files.push(ExportedFile {
                content_base64: STANDARD.encode(&bytes),
                byte_length: bytes.len(),
                sha256: format!("{:x}", Sha256::digest(&bytes)),
                path,
            }),
            Err(_) => {
                complete = false;
                excluded.push(Excluded {
                    path,
                    reason: "read-failed",
                });
            }
        }
    }
    OwnedNotes {
        files,
        status: if complete { "complete" } else { "partial" },
        complete,
        eligible: Some(eligible),
        excluded,
    }
}

impl OwnedNotes {
    /// The limitation lines, in the old archive's order.
    pub fn limitations(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.status == "unavailable" {
            out.push(UNAVAILABLE_LIMITATION);
        }
        out.extend(LIMITATIONS);
        out
    }

    pub fn size_policy() -> &'static str {
        SIZE_POLICY
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use access_context::AccessContext;
    use std::fs;
    use uuid::Uuid;
    use vault::Vaults;

    fn put(base: &std::path::Path, who: Uuid, path: &str, body: &[u8]) {
        let full = base.join(who.to_string()).join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, body).unwrap();
    }

    fn open(base: &std::path::Path, who: Uuid) -> VaultContext {
        VaultContext::for_access(
            &Vaults::create(base).unwrap(),
            &AccessContext::new(who, Uuid::new_v4()),
        )
        .unwrap()
    }

    #[test]
    fn owner_notes_are_read_sorted_and_the_rest_is_listed_as_left_out() {
        let base = std::env::temp_dir().join(format!("js508-{}", Uuid::new_v4()));
        let (me, other) = (Uuid::new_v4(), Uuid::new_v4());
        put(&base, me, "b/two.md", b"two");
        put(&base, me, "a.md", b"one");
        put(&base, me, "attachments/x.md", b"x");
        put(&base, me, "sports/photos/y.md", b"y");
        put(&base, me, "workflows/z.md", b"z");
        put(&base, me, "notes.txt", b"t");
        put(&base, me, "UPPER.MD", b"u");
        put(&base, me, ".obsidian/app.json", b"{}");
        put(&base, me, ".hidden.md", b"h");
        put(&base, me, "caf\u{e9} notes/r\u{e9}sum\u{e9} one.md", b"r");
        put(&base, other, "theirs.md", b"theirs");
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            base.join(other.to_string()).join("theirs.md"),
            base.join(me.to_string()).join("link.md"),
        )
        .unwrap();

        let notes = collect_owned_markdown(&open(&base, me));
        let paths: Vec<&str> = notes.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                ".hidden.md",
                "a.md",
                "b/two.md",
                "caf\u{e9} notes/r\u{e9}sum\u{e9} one.md"
            ]
        );
        assert_eq!(notes.files[1].content_base64, "b25l");
        assert_eq!(
            notes.files[1].sha256,
            "7692c3ad3540bb803c020b3aee66cd8887123234ea0c6e7143c0add73ff431ed"
        );
        assert_eq!(
            (notes.status, notes.complete, notes.eligible),
            ("complete", true, Some(4))
        );
        let left: Vec<(&str, &str)> = notes
            .excluded
            .iter()
            .map(|e| (e.path.as_str(), e.reason))
            .collect();
        assert_eq!(
            left,
            [
                (".obsidian/app.json", "not-markdown"),
                ("UPPER.MD", "not-markdown"),
                ("attachments/x.md", "non-note-storage"),
                ("notes.txt", "not-markdown"),
                ("sports/photos/y.md", "non-note-storage"),
                ("workflows/z.md", "non-note-storage"),
            ]
        );
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn an_empty_vault_is_complete_with_nothing() {
        let base = std::env::temp_dir().join(format!("js508-{}", Uuid::new_v4()));
        let notes = collect_owned_markdown(&open(&base, Uuid::new_v4()));
        assert_eq!(
            (notes.status, notes.files.len(), notes.eligible),
            ("complete", 0, Some(0))
        );
        fs::remove_dir_all(&base).unwrap();
    }
}
