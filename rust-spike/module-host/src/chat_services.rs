//! Host-only chat policy, grant and redaction operations over the existing account store.
use crate::{
    manifest::{CredentialScope, Manifest},
    services::{tool_key, ServicePorts},
};
use access_context::AccessContext;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
/// The host's own folder beside the module folders. No module id can start with `_`.
const OWN_DIR: &str = "_moss";
const ASK_BEFORE: &str = "host/ask-before.json";

/// The two changes a person can have Moss ask about first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskKind {
    Delete,
    Send,
}
impl AskKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Delete => "delete",
            Self::Send => "send",
        }
    }
    /// The switch that covers a module tool of this risk.
    pub(crate) fn of_risk(risk: &str) -> Option<Self> {
        match risk {
            "destructive" => Some(Self::Delete),
            "outbound" => Some(Self::Send),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct AskBefore {
    pub delete: bool,
    pub send: bool,
}
impl Default for AskBefore {
    fn default() -> Self {
        Self {
            delete: true,
            send: true,
        }
    }
}
impl AskBefore {
    pub fn asks(self, kind: AskKind) -> bool {
        match kind {
            AskKind::Delete => self.delete,
            AskKind::Send => self.send,
        }
    }
}

impl ServicePorts {
    fn own_store(&self, access: &AccessContext) -> Result<vault::VaultContext> {
        let dir = self.files.create_subdir(OWN_DIR)?;
        let store = vault::VaultContext::for_module_files(&dir, access)?;
        store.create_dir("host")?;
        Ok(store)
    }
    fn saved_asks(&self, access: &AccessContext) -> Result<Value> {
        match self.own_store(access)?.read(ASK_BEFORE) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(vault::VaultError::NotFound(_)) => Ok(Value::Null),
            Err(error) => Err(error.into()),
        }
    }
    /// A switch is off only when the person saved it off. Missing or unreadable reads as on.
    pub fn ask_before(&self, access: &AccessContext) -> AskBefore {
        let saved = self.saved_asks(access).unwrap_or(Value::Null);
        let on = |kind: AskKind| saved[kind.name()].as_bool().unwrap_or(true);
        AskBefore {
            delete: on(AskKind::Delete),
            send: on(AskKind::Send),
        }
    }
    pub fn set_ask_before(&self, access: &AccessContext, kind: AskKind, ask: bool) -> Result<()> {
        let _guard = self.serial_lock()?;
        let mut next = self.ask_before(access);
        match kind {
            AskKind::Delete => next.delete = ask,
            AskKind::Send => next.send = ask,
        }
        self.own_store(access)?
            .write(ASK_BEFORE, &serde_json::to_vec(&next)?)?;
        Ok(())
    }
    pub(crate) fn chat_policy(
        &self,
        module: &str,
        access: &AccessContext,
        tool: &str,
    ) -> Result<Option<bool>> {
        Ok(self.read(module, access, "action-policy")?[tool].as_bool())
    }
    /// One-time P3 migration (removable once all installs have upgraded past JS-750):
    /// copies saved `save_draft` and `send_reply` choices once from Connectors' store to Email's,
    /// after those two tools moved from Connectors to Email.
    pub(crate) fn migrate_email_ask_first(&self, access: &AccessContext) -> Result<()> {
        if self
            .read("email", access, "ask-first-migrated-connectors")?
            .as_bool()
            == Some(true)
        {
            return Ok(());
        }
        let _guard = self.serial_lock()?;
        self.migrate_email_ask_first_locked(access)
    }
    fn migrate_email_ask_first_locked(&self, access: &AccessContext) -> Result<()> {
        if self
            .read("email", access, "ask-first-migrated-connectors")?
            .as_bool()
            == Some(true)
        {
            return Ok(());
        }
        let legacy = self.read("connectors", access, "ask-first")?;
        let mut current = match self.read("email", access, "ask-first")? {
            Value::Object(map) => map,
            _ => serde_json::Map::new(),
        };
        let mut changed = false;
        for key in ["save_draft", "send_reply"] {
            if !current.contains_key(key) {
                if let Some(ask) = legacy[key].as_bool() {
                    current.insert(key.to_owned(), Value::Bool(ask));
                    changed = true;
                }
            }
        }
        if changed {
            self.write("email", access, "ask-first", &Value::Object(current))?;
        }
        self.write(
            "email",
            access,
            "ask-first-migrated-connectors",
            &Value::Bool(true),
        )?;
        Ok(())
    }
    /// One-time P3 migration (removable once all installs have upgraded past JS-750):
    /// returns whether the legacy `email_drafts` tier has already been folded for this person.
    pub fn has_folded_email_draft_policy(&self, access: &AccessContext) -> Result<bool> {
        Ok(self
            .read("email", access, "ask-first-migrated-draft-policy")?
            .as_bool()
            == Some(true))
    }
    /// One-time P3 migration: folds a stored `trusted_auto` draft tier into `save_draft = false`
    /// behind a done marker so turning "Save a draft" back on is never overwritten.
    pub fn fold_email_draft_policy_once(
        &self,
        access: &AccessContext,
        is_trusted_auto: bool,
    ) -> Result<()> {
        if self.has_folded_email_draft_policy(access)? {
            return Ok(());
        }
        let _guard = self.serial_lock()?;
        if self.has_folded_email_draft_policy(access)? {
            return Ok(());
        }
        self.migrate_email_ask_first_locked(access)?;
        if is_trusted_auto {
            let mut current = match self.read("email", access, "ask-first")? {
                Value::Object(map) => map,
                _ => serde_json::Map::new(),
            };
            if !current.contains_key("save_draft") {
                current.insert("save_draft".to_owned(), Value::Bool(false));
                self.write("email", access, "ask-first", &Value::Object(current))?;
            }
        }
        self.write(
            "email",
            access,
            "ask-first-migrated-draft-policy",
            &Value::Bool(true),
        )?;
        Ok(())
    }
    /// A missing saved choice reads as "ask": every switch starts on, for every person.
    pub(crate) fn ask_first(
        &self,
        module: &str,
        access: &AccessContext,
        key: &str,
    ) -> Result<bool> {
        if module == "email" {
            self.migrate_email_ask_first(access)?;
        }
        Ok(self.read(module, access, "ask-first")?[key]
            .as_bool()
            .unwrap_or(true))
    }
    pub(crate) fn approved_chat_payload(
        &self,
        module: &str,
        access: &AccessContext,
        tool: &str,
        params: &Value,
        pinned: bool,
        version: Option<&str>,
    ) -> Result<Value> {
        ensure!(
            !pinned || version.is_some(),
            "Displayed approval version required"
        );
        ensure!(
            version.is_none_or(|v| !v.is_empty() && v.len() <= 256),
            "Invalid approval version"
        );
        let _guard = self.serial_lock()?;
        let key = tool_key(tool, params)?;
        self.write(
            module,
            access,
            &key,
            &json!({"expires":chrono::Utc::now().timestamp()+300,"version":version}),
        )?;
        let mut payload = json!({"tool":tool,"parameters":params});
        self.consume_tool_approval(module, access, tool, params, pinned, &mut payload)?;
        Ok(payload)
    }
    // The caller holds serial_lock, across both mint (when applicable) and consumption.
    pub(crate) fn consume_tool_approval(
        &self,
        module: &str,
        access: &AccessContext,
        tool: &str,
        params: &Value,
        pinned: bool,
        payload: &mut Value,
    ) -> Result<()> {
        let key = tool_key(tool, params)?;
        let grant = self.read(module, access, &key)?;
        ensure!(
            grant["expires"]
                .as_i64()
                .is_some_and(|t| t > chrono::Utc::now().timestamp()),
            "This tool needs the account's approval"
        );
        if pinned {
            let version = grant["version"]
                .as_str()
                .filter(|v| !v.is_empty() && v.len() <= 256)
                .context("This tool needs the account's approval at its displayed version")?;
            payload["approvalVersion"] = json!(version);
        }
        self.write(module, access, &key, &Value::Null)?;
        Ok(())
    }
    pub(crate) fn sanitize_chat(
        &self,
        manifest: &Manifest,
        access: &AccessContext,
        value: &mut Value,
    ) -> Result<()> {
        let instance = AccessContext::new(uuid::Uuid::nil(), "instance-credential");
        let mut fields = Vec::new();
        for (name, credential) in &manifest.credentials {
            let access = if credential.scope == CredentialScope::Instance {
                &instance
            } else {
                access
            };
            // Absence is normal. A corrupt/unreadable envelope must not silently disable redaction.
            if !self
                .read(&manifest.id, access, &format!("credential-{name}"))?
                .is_null()
            {
                fields.push(
                    self.credential(access, &manifest.id, name)
                        .map_err(|_| anyhow::anyhow!("Chat credential redaction unavailable"))?,
                );
            }
        }
        crate::credentials::sanitize_with(
            value,
            &fields.iter().collect::<Vec<_>>(),
            // Public publisher consent is not an HTTP authorization header. Keep its
            // field/schema, while sanitize_with still redacts credential values inside it.
            &["authorizationAcknowledgement".to_owned()].into(),
        );
        Ok(())
    }
}
