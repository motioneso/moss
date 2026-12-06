//! Audit every v1 envelope in restored rows, including JSON held in text columns and family
//! key stores. Only counts leave this module. Original keyrings remain in the custody payload.
use portability::secrets::{
    family_keyring_from_setting, resolve_keyring, resolve_moss_env, Env, JsonSecretCipher,
};
use serde_json::{json, Value};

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
        self.walk(value, 0)
    }

    fn walk(&mut self, value: &Value, depth: usize) -> Result<(), Error> {
        if depth > 64 {
            return Err(Error::Credentials);
        }
        match value {
            Value::Object(map)
                if map.get("algorithm").and_then(Value::as_str) == Some("aes-256-gcm")
                    || (map.contains_key("ciphertext")
                        && map.contains_key("iv")
                        && map.contains_key("tag")) =>
            {
                if self.pending.len() + self.count >= 1_000_000 {
                    return Err(Error::Credentials);
                }
                self.pending.push(value.clone());
            }
            Value::Object(map) => {
                for value in map.values() {
                    self.walk(value, depth + 1)?;
                }
            }
            Value::Array(list) => {
                for value in list {
                    self.walk(value, depth + 1)?;
                }
            }
            Value::String(text) if text.trim_start().starts_with(['{', '[']) => {
                if let Ok(value) = serde_json::from_str::<Value>(text) {
                    self.walk(&value, depth + 1)?;
                }
            }
            _ => (),
        }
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
                self.walk(&Value::Object(opened.value), 0)?;
            }
            if self.count == old_count {
                return Err(Error::Credentials);
            }
        }
        Ok(())
    }
}
