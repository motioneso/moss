//! Audit every v1 envelope in restored rows, including JSON held in text columns and family
//! key stores. Only counts leave this module. Original keyrings remain in the custody payload.
use portability::secrets::{
    family_keyring_from_setting, resolve_keyring, resolve_moss_env, Env, JsonSecretCipher,
};
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
use std::fmt;
use std::io::{BufReader, Read};

use super::Error;

pub(super) fn environments(bundle: &Value) -> Result<Vec<Env>, Error> {
    let mut all = Vec::new();
    for container in bundle["containers"].as_array().ok_or(Error::Credentials)? {
        let mut env = Env::new();
        for item in container["environment"]
            .as_array()
            .ok_or(Error::Credentials)?
        {
            let (key, value) = item
                .as_str()
                .and_then(|s| s.split_once('='))
                .ok_or(Error::Credentials)?;
            if env.insert(key.to_owned(), value.to_owned()).is_some() {
                return Err(Error::Credentials);
            }
        }
        all.push(env);
    }
    if all.is_empty() {
        return Err(Error::Credentials);
    }
    Ok(all)
}

pub(super) fn native_payload(bundle: &Value) -> Result<Value, Error> {
    let all = environments(bundle)?;
    let value = |key: &str| -> Result<Option<String>, Error> {
        let mut found = None;
        for env in &all {
            if let Some(next) = resolve_moss_env(env, key) {
                if found.as_ref().is_some_and(|old| old != next) {
                    return Err(Error::Credentials);
                }
                found = Some(next.to_owned());
            }
        }
        Ok(found.filter(|value: &String| !value.is_empty()))
    };
    let connector = value("JARVIS_CONNECTOR_SECRET_KEY")?.ok_or(Error::Credentials)?;
    let ai = value("JARVIS_AI_SECRET_KEY")?.ok_or(Error::Credentials)?;
    let auth = match value("JARVIS_AUTH_SECRET")? {
        Some(auth) => auth,
        None => value("BETTER_AUTH_SECRET")?.ok_or(Error::Credentials)?,
    };
    let mut payload = json!({"docker_originals":bundle,"connector_key":connector,"ai_key":ai,
        "module_connector_key":connector,"module_ai_key":ai,"auth_secret":auth,"database_secrets":{},
        "migrations_url":"", "worker_url":"", "module_producer_url":"", "module_migrations_url":"", "module_worker_url":""});
    // Rows sealed before a key rotation open only with the id of the key that sealed them, so
    // each family's current id and every retired key travel with it. A retired list the old app
    // itself would refuse stops the import instead of being dropped.
    for (family, key, prefix) in [
        ("JARVIS_AI_SECRET", &ai, "module_ai"),
        ("JARVIS_CONNECTOR_SECRET", &connector, "module_connector"),
    ] {
        let (name, id_name, list_name) = (
            format!("{family}_KEY"),
            format!("{family}_KEY_ID"),
            format!("{family}_KEYS"),
        );
        let id = value(&id_name)?;
        let retired = value(&list_name)?;
        let mut check = Env::new();
        check.insert(name.clone(), key.clone());
        if let Some(id) = &id {
            check.insert(id_name, id.clone());
        }
        if let Some(retired) = &retired {
            check.insert(list_name.clone(), retired.clone());
        }
        resolve_keyring(&name, &format!("{family}_KEY_ID"), &list_name, "", &check)
            .map_err(|_| Error::Credentials)?;
        if let Some(id) = id {
            payload[format!("{prefix}_key_id")] = json!(id);
        }
        if let Some(retired) = retired {
            payload[format!("{prefix}_keys_retired")] = json!(retired);
        }
    }
    Ok(payload)
}

pub(super) struct Audit {
    ciphers: Vec<JsonSecretCipher>,
    pending: Vec<Value>,
    pub count: usize,
}

impl Audit {
    pub fn new(bundle: &Value) -> Result<Self, Error> {
        let mut ciphers = Vec::new();
        for env in environments(bundle)? {
            for family in [
                "AI",
                "CONNECTOR",
                "INTEGRATIONS",
                "MODULE_CREDENTIAL",
                "NEWS_CREDENTIAL",
            ] {
                let key = format!("JARVIS_{family}_SECRET_KEY");
                if resolve_moss_env(&env, &key).is_none() {
                    continue;
                }
                let ring = resolve_keyring(
                    &key,
                    &format!("{key}_ID"),
                    &format!("JARVIS_{family}_SECRET_KEYS"),
                    "",
                    &env,
                )
                .map_err(|_| Error::Credentials)?;
                ciphers.push(JsonSecretCipher::new(ring, "import credential"));
            }
        }
        Ok(Self {
            ciphers,
            pending: Vec::new(),
            count: 0,
        })
    }

    pub fn collect(&mut self, value: &Value) -> Result<(), Error> {
        let base = self.count;
        walk(value, 0, &mut self.pending, base)
    }

    /// Audits a JSON document of any size from a reader. Memory stays bounded by the largest
    /// single string plus the envelopes found, never the whole document. A string that looks
    /// like JSON is parsed whole, as in the whole-document audit. A document that does
    /// not parse is skipped, as `collect` callers skip one they cannot parse.
    pub fn collect_reader(&mut self, reader: impl Read) -> Result<(), Error> {
        let state = RefCell::new(Stream {
            found: Vec::new(),
            base: self.count + self.pending.len(),
            tripped: false,
        });
        let mut de = serde_json::Deserializer::from_reader(BufReader::new(reader));
        let parsed = Walk {
            depth: 0,
            state: &state,
        }
        .deserialize(&mut de)
        .and_then(|_| de.end());
        if let Err(e) = parsed {
            return if e.is_io() {
                Err(Error::Database("restore files"))
            } else {
                Ok(())
            };
        }
        let state = state.into_inner();
        if state.tripped {
            return Err(Error::Credentials);
        }
        self.pending.extend(state.found);
        Ok(())
    }

    pub fn finish(&mut self) -> Result<(), Error> {
        while !self.pending.is_empty() {
            let old_count = self.count;
            let pending = std::mem::take(&mut self.pending);
            for value in pending {
                let opened = self.ciphers.iter().enumerate().find_map(|(i, cipher)| {
                    cipher
                        .parse_envelope(&value)
                        .and_then(|e| cipher.decrypt_json(&e))
                        .ok()
                        .map(|v| (i, v))
                });
                let Some((index, opened)) = opened else {
                    self.pending.push(value);
                    continue;
                };
                let setting = json!({"value":value});
                if let Some(ring) = family_keyring_from_setting(&setting, &self.ciphers[index]) {
                    if ring.keys.iter().any(|(_, key)| key.len() != 32) {
                        return Err(Error::Credentials);
                    }
                    self.ciphers
                        .push(JsonSecretCipher::new(ring, "import family credential"));
                }
                self.count += 1;
                let base = self.count;
                walk(&Value::Object(opened.value), 0, &mut self.pending, base)?;
            }
            if self.count == old_count {
                return Err(Error::Credentials);
            }
        }
        Ok(())
    }
}

const MAX_ENVELOPES: usize = 1_000_000;
const MAX_DEPTH: usize = 64;

/// Fields `parse_envelope` and the family key reader look at. Streaming keeps only these.
const ENVELOPE_FIELDS: [&str; 6] = ["version", "algorithm", "keyId", "iv", "tag", "ciphertext"];

fn is_envelope(map: &Map<String, Value>) -> bool {
    map.get("algorithm").and_then(Value::as_str) == Some("aes-256-gcm")
        || (map.contains_key("ciphertext") && map.contains_key("iv") && map.contains_key("tag"))
}

/// Collects every envelope under `value` into `found`. `base` counts envelopes already held.
fn walk(value: &Value, depth: usize, found: &mut Vec<Value>, base: usize) -> Result<(), Error> {
    if depth > MAX_DEPTH {
        return Err(Error::Credentials);
    }
    match value {
        Value::Object(map) if is_envelope(map) => {
            if found.len() + base >= MAX_ENVELOPES {
                return Err(Error::Credentials);
            }
            found.push(value.clone());
        }
        Value::Object(map) => {
            for value in map.values() {
                walk(value, depth + 1, found, base)?;
            }
        }
        Value::Array(list) => {
            for value in list {
                walk(value, depth + 1, found, base)?;
            }
        }
        Value::String(text) if text.trim_start().starts_with(['{', '[']) => {
            if let Ok(value) = serde_json::from_str::<Value>(text) {
                walk(&value, depth + 1, found, base)?;
            }
        }
        _ => (),
    }
    Ok(())
}

struct Stream {
    found: Vec<Value>,
    base: usize,
    /// Set where `walk` would return an error. The parse carries on so a document that turns
    /// out not to parse is skipped exactly as `collect` callers skip it.
    tripped: bool,
}

/// Streaming twin of `walk`. It yields scalars as values and containers as null, and keeps
/// only the envelope fields of each object.
#[derive(Clone, Copy)]
struct Walk<'a> {
    depth: usize,
    state: &'a RefCell<Stream>,
}

impl<'de> DeserializeSeed<'de> for Walk<'_> {
    type Value = Value;

    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        if self.depth > MAX_DEPTH {
            self.state.borrow_mut().tripped = true;
        }
        // Even once tripped the parse goes on through the same reader, so its own depth limit
        // and syntax errors decide whether the document counts as JSON.
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Walk<'_> {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any JSON value")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }

    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }

    fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
        Ok(Value::from(v))
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_str<E>(self, text: &str) -> Result<Value, E> {
        if text.trim_start().starts_with(['{', '[']) && !self.state.borrow().tripped {
            if let Ok(inner) = serde_json::from_str::<Value>(text) {
                let mut state = self.state.borrow_mut();
                let state = &mut *state;
                if walk(&inner, self.depth + 1, &mut state.found, state.base).is_err() {
                    state.tripped = true;
                }
            }
        }
        Ok(Value::String(text.to_owned()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let child = Walk {
            depth: self.depth + 1,
            state: self.state,
        };
        while seq.next_element_seed(child)?.is_some() {}
        Ok(Value::Null)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let start = self.state.borrow().found.len();
        let mut kept = Map::new();
        let child = Walk {
            depth: self.depth + 1,
            state: self.state,
        };
        while let Some(key) = map.next_key::<String>()? {
            let value = map.next_value_seed(child)?;
            if ENVELOPE_FIELDS.contains(&key.as_str()) {
                kept.insert(key, value);
            }
        }
        let mut state = self.state.borrow_mut();
        if !state.tripped && is_envelope(&kept) {
            // An envelope is recorded whole and its contents are not walked.
            state.found.truncate(start);
            if state.found.len() + state.base >= MAX_ENVELOPES {
                state.tripped = true;
            } else {
                state.found.push(Value::Object(kept));
            }
        }
        Ok(Value::Null)
    }
}
