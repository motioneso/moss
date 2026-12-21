//! Keys an administrator saves for a module, such as the Plaid client id and secret.
//! Values go in through `save_instance_key` and are sealed straight away. Reads only say
//! whether each field is saved. No value, ciphertext or length leaves this file.
use crate::{
    manifest::{Attachment, Credential, CredentialScope},
    store::Installer,
};
use access_context::AccessContext;
use anyhow::{ensure, Context, Result};
use safety_core::secret::{Secret, SecretFields};
use serde::Serialize;

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KeySlot {
    pub credential: String,
    pub field: String,
    pub label: String,
    pub saved: bool,
}

const MAX_VALUE: usize = 4096;

/// The stored field names an administrator fills for one credential, with a plain label each.
fn fields_of(name: &str, credential: &Credential) -> Vec<(String, String)> {
    let words = |text: &str| {
        let spaced = text.replace(['_', '-'], " ");
        let mut chars = spaced.chars();
        chars
            .next()
            .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
            .unwrap_or_default()
    };
    match &credential.attachment {
        Attachment::Fields(map) => map
            .iter()
            .filter(|(_, stored)| stored.as_str() != "accessToken")
            .map(|(wire, stored)| (stored.clone(), words(wire)))
            .collect(),
        Attachment::Basic => vec![
            ("username".into(), "Username".into()),
            ("password".into(), "Password".into()),
        ],
        Attachment::Header(_) | Attachment::Body(_) => vec![("value".into(), words(name))],
    }
}

fn instance_access() -> AccessContext {
    // The same host-owned account the credentials broker reads instance credentials from.
    AccessContext::new(uuid::Uuid::nil(), "instance-credential")
}

/// A declared key group with its (name, value) pairs.
type DeclaredKeys = (String, Vec<(String, String)>);

impl Installer {
    fn declared_keys(&self, id: &str) -> Result<Vec<DeclaredKeys>> {
        let state = self.catalog.load()?;
        let module = state.installed.get(id).context("Module is not installed")?;
        Ok(module
            .manifest
            .credentials
            .iter()
            .filter(|(_, c)| c.scope == CredentialScope::Instance)
            .map(|(name, c)| (name.clone(), fields_of(name, c)))
            .collect())
    }

    /// Each key field an administrator can fill for this module and whether it is saved.
    pub fn instance_keys(&self, access: &AccessContext, id: &str) -> Result<Vec<KeySlot>> {
        self.admin(access)?;
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(false)?;
        let services = self.chat_services()?;
        let instance = instance_access();
        let mut slots = Vec::new();
        for (credential, fields) in self.declared_keys(id)? {
            let stored = services.credential(&instance, id, &credential).ok();
            for (field, label) in fields {
                let saved = stored.as_ref().is_some_and(|s| {
                    s.get(&field)
                        .is_some_and(|v| !v.expose_secret().trim().is_empty())
                });
                slots.push(KeySlot {
                    credential: credential.clone(),
                    field,
                    label,
                    saved,
                });
            }
        }
        Ok(slots)
    }

    /// Saves one key field, keeping the module's other saved fields.
    pub fn save_instance_key(
        &self,
        access: &AccessContext,
        id: &str,
        credential: &str,
        field: &str,
        value: Secret,
    ) -> Result<()> {
        self.admin(access)?;
        let text = value.expose_secret();
        ensure!(
            !text.trim().is_empty()
                && text.len() <= MAX_VALUE
                && !text.chars().any(char::is_control),
            "That key value is not accepted"
        );
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(false)?;
        let declared = self.declared_keys(id)?;
        ensure!(
            declared
                .iter()
                .any(|(c, fields)| c == credential && fields.iter().any(|(f, _)| f == field)),
            "That key is not one this module asks for"
        );
        let services = self.chat_services()?;
        let instance = instance_access();
        let _lock = services.credential_lock(id, instance.actor_user_id(), credential)?;
        // A first save starts from nothing. Any other failure to open the saved keys stops here,
        // so a read error can never overwrite the keys already saved.
        let existing = match services.credential(&instance, id, credential) {
            Ok(fields) => fields,
            Err(error) => {
                ensure!(
                    services.read(id, &instance, &format!("credential-{credential}"))?
                        == serde_json::Value::Null,
                    error
                );
                SecretFields::new()
            }
        };
        let mut next = SecretFields::new();
        for name in existing.names().filter(|n| *n != field) {
            next = next.with(
                name,
                Secret::new(existing.get(name).expect("field").expose_secret()),
            );
        }
        next = next.with(field, Secret::new(text.trim()));
        services.store_credential(&instance, id, credential, &next)
    }
}
