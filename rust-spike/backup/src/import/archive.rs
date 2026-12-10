//! A complete authenticated pass precedes any destination writes. No archive entry is extracted
//! until names, entry order, quotas and the encrypted manifest have all been reconciled.
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use keystore::custody::{self, MasterKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::{Error, Plan};
use crate::archive::{self, ArchiveReader, DataKey, Header};

pub(super) const METADATA_LIMIT: u64 = 16 * 1024 * 1024;

pub(super) struct Opened {
    pub input: BufReader<File>,
    pub header: Header,
    pub master: MasterKey,
    pub key: DataKey,
    pub credentials: Value,
}

pub(super) fn open(path: &Path, words: &[String]) -> Result<Opened, Error> {
    let mut input = BufReader::new(File::open(path).map_err(|_| Error::Damaged)?);
    let header = archive::read_header(&mut input).map_err(|_| Error::Damaged)?;
    let recovery = keystore::recovery::parse_words(words).map_err(|_| Error::WrongKey)?;
    let envelope: Value = serde_json::from_str(
        header.key_bundle()["header"]
            .as_str()
            .ok_or(Error::Damaged)?,
    )
    .map_err(|_| Error::Damaged)?;
    if envelope["recoveryKeyId"] != recovery.id() {
        return Err(Error::WrongKey);
    }
    let master = custody::master_from_recovery(header.key_bundle(), &recovery)
        .map_err(|_| Error::Damaged)?;
    let bytes =
        custody::unwrap_with_master(header.key_bundle(), &master).map_err(|_| Error::Damaged)?;
    let credentials: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Damaged)?;
    if credentials["kind"] != "moss-docker-credentials" || credentials["version"] != 1 {
        return Err(Error::Unsupported);
    }
    let key = archive::open_data_key(&header, &master).map_err(|_| Error::Damaged)?;
    Ok(Opened {
        input,
        header,
        master,
        key,
        credentials,
    })
}

pub(super) fn metadata(input: impl Read) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    input
        .take(METADATA_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Damaged)?;
    if bytes.len() as u64 > METADATA_LIMIT {
        return Err(Error::Damaged);
    }
    Ok(bytes)
}

pub(super) struct Scan {
    pub manifest: Value,
    pub bytes: u64,
    pub mapped: BTreeMap<String, String>,
    pub collisions: Vec<Value>,
    pub incompatible_names: Vec<Value>,
}

fn relative_name(name: &str) -> bool {
    !name.split('/').any(|part| {
        part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':', '\0'])
    })
}

/// Longest single name the target file system stores: bytes on Unix, UTF-16 units on Windows.
const COMPONENT_LIMIT: usize = 255;

/// Why one path component cannot be created on this computer, or `None` when it can.
fn component_problem(name: &str) -> Option<&'static str> {
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let length = if cfg!(windows) {
        name.encode_utf16().count()
    } else {
        name.len()
    };
    if length > COMPONENT_LIMIT {
        return Some("the name is longer than this computer allows");
    }
    if cfg!(windows) {
        if name.ends_with(['.', ' ']) {
            return Some("Windows does not allow a name ending in a dot or space");
        }
        if name
            .chars()
            .any(|c| c.is_control() || "<>\"|?*".contains(c))
        {
            return Some("the name has a character Windows does not allow");
        }
        if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && matches!(stem.as_bytes()[3], b'1'..=b'9'))
        {
            return Some("Windows reserves this name");
        }
    } else if name.chars().any(char::is_control) {
        return Some("the name has a control character");
    }
    None
}

/// The key two names share when a file system would treat them as the same file: Unicode
/// composed form (so NFC and NFD spellings match) and case folded (so `A` and `a`, or `É` and
/// `é`, match). Applied on every target because a later move to a Mac or Windows
/// computer must not silently merge two notes.
pub(super) fn collision_key(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    name.nfc()
        .flat_map(char::to_lowercase)
        .map(|c| if c == '\u{3c2}' { '\u{3c3}' } else { c })
        .collect::<String>()
        .replace('\u{df}', "ss")
        .nfc()
        .collect()
}

/// Folder components participate too: `A/one` and `a/two` must not silently merge.
/// Returns the collisions and, for each name the target cannot hold, why.
fn names(mapped: &BTreeMap<String, String>) -> (Vec<Value>, Vec<Value>) {
    let mut folded = BTreeMap::new();
    let mut collisions = Vec::new();
    let mut incompatible = Vec::new();
    for (original, name) in mapped {
        if let Some(reason) = name.split('/').find_map(component_problem) {
            incompatible.push(json!({"name":original,"reason":reason}));
        }
        let mut prefix = String::new();
        let parts: Vec<_> = name.split('/').collect();
        for (i, part) in parts.iter().enumerate() {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            let key = collision_key(&prefix);
            let file = i == parts.len() - 1;
            if let Some((previous, previous_file)) = folded.get(&key) {
                if previous != &prefix || file || *previous_file {
                    collisions.push(json!({"first":previous,"second":prefix,"source":original}));
                }
            } else {
                folded.insert(key, (prefix.clone(), file));
            }
        }
    }
    (collisions, incompatible)
}

impl Scan {
    pub fn read(opened: &mut Opened, plan: &Plan) -> Result<Self, Error> {
        let mut reader = ArchiveReader::new(&mut opened.input, &opened.header, &opened.key);
        let mut files = BTreeMap::new();
        let mut database = BTreeMap::new();
        let mut bytes = 0u64;
        let mut index = 0;
        let manifest = loop {
            let (kind, name) = reader.next_entry().map_err(|_| Error::Damaged)?;
            if (index == 0 && kind != archive::ENTRY_ROLES)
                || (index == 1 && kind != archive::ENTRY_DUMP)
            {
                return Err(Error::Damaged);
            }
            index += 1;
            if kind == archive::ENTRY_MANIFEST {
                if index < 3 {
                    return Err(Error::Damaged);
                }
                let value = serde_json::from_slice::<Value>(&metadata(reader.content())?)
                    .map_err(|_| Error::Damaged)?;
                if reader.next_entry().map_err(|_| Error::Damaged)?.0 != archive::ENTRY_END {
                    return Err(Error::Damaged);
                }
                // Read to EOF to authenticate the final chunk and reject trailing plaintext.
                let mut end = [0u8; 1];
                if reader.read(&mut end).map_err(|_| Error::Damaged)? != 0 {
                    return Err(Error::Damaged);
                }
                break value;
            }
            if !matches!(
                kind,
                archive::ENTRY_ROLES | archive::ENTRY_DUMP | archive::ENTRY_FILE
            ) || (index > 2 && kind != archive::ENTRY_FILE)
            {
                return Err(Error::Damaged);
            }
            if kind == archive::ENTRY_FILE {
                // This is a source name, never an extraction path. Keep trailing dots/spaces
                // readable on Windows so preflight can report them and accept a deliberate rename.
                if !relative_name(&name) {
                    return Err(Error::Damaged);
                }
            }
            let remaining = plan.capacity_bytes.saturating_sub(bytes);
            let limit = if kind == archive::ENTRY_ROLES {
                remaining.min(METADATA_LIMIT)
            } else {
                remaining
            };
            let (size, hash) = archive::copy_hashed(
                &mut reader.content().take(limit.saturating_add(1)),
                &mut std::io::sink(),
            )
            .map_err(|_| Error::Damaged)?;
            if size > limit {
                return Err(Error::Capacity);
            }
            bytes = bytes.checked_add(size).ok_or(Error::Capacity)?;
            let record = json!({"size":size,"sha256":hash});
            if kind == archive::ENTRY_FILE {
                if files.len() >= 1_000_000 || files.insert(name, record).is_some() {
                    return Err(Error::Damaged);
                }
            } else {
                database.insert(kind, record);
            }
        };
        if manifest["kind"] != "moss-docker-move" || manifest["version"] != 1 {
            return Err(Error::Unsupported);
        }
        if manifest["backupId"] != opened.header.backup_id
            || manifest["database"]["roles"] != database[&archive::ENTRY_ROLES]
            || manifest["database"]["dump"] != database[&archive::ENTRY_DUMP]
        {
            return Err(Error::Damaged);
        }
        let expected = manifest["files"].as_array().ok_or(Error::Damaged)?;
        let mut declared = BTreeMap::new();
        for f in expected {
            let path = f["path"].as_str().ok_or(Error::Damaged)?.to_owned();
            if declared
                .insert(path, json!({"size":f["size"],"sha256":f["sha256"]}))
                .is_some()
            {
                return Err(Error::Damaged);
            }
        }
        if declared != files {
            return Err(Error::Damaged);
        }
        if bytes
            .checked_mul(4)
            .is_none_or(|needed| needed > plan.capacity_bytes)
        {
            return Err(Error::Capacity);
        }
        if manifest["schemaVersion"]
            .as_i64()
            .or_else(|| manifest["schemaVersion"].as_str()?.parse::<i64>().ok())
            .is_none_or(|v| v > plan.max_schema_version || v < 0)
        {
            return Err(Error::Unsupported);
        }
        if !manifest["catalog"]["rowDigests"].is_object()
            || manifest["catalog"]["databaseBytes"].as_u64().is_none()
        {
            return Err(Error::Unsupported);
        }
        let required = bytes
            .checked_mul(2)
            .and_then(|n| {
                manifest["catalog"]["databaseBytes"]
                    .as_u64()?
                    .checked_mul(3)?
                    .checked_add(n)
            })
            .ok_or(Error::Capacity)?;
        if required > plan.capacity_bytes {
            return Err(Error::Capacity);
        }
        let mut mapped = BTreeMap::new();
        for original in files.keys() {
            let target = plan.place(original, &manifest)?;
            if !relative_name(&target) {
                return Err(Error::Placement);
            }
            // Never let captured mounts supply executable/config/key/database state directly.
            if !target.starts_with("vault/") && !target.starts_with("preserved/") {
                return Err(Error::Placement);
            }
            mapped.insert(original.clone(), target);
        }
        let (collisions, incompatible_names) = names(&mapped);
        Ok(Self {
            manifest,
            bytes,
            mapped,
            collisions,
            incompatible_names,
        })
    }

    pub fn digest(&self) -> String {
        hex::encode(Sha256::digest(self.manifest.to_string().as_bytes()))
    }
}
