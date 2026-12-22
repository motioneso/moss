//! Server-side chat entry points. Turn/record matching belongs to the server, not this crate.
pub use crate::chat_services::{AskBefore, AskKind};
use crate::{
    chat_schema,
    manifest::{ApprovalSwitch, Manifest, Tool},
    services::SwitchState,
    store::Installer,
};
use access_context::AccessContext;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ChatToolRule {
    Run,
    RunUnlessPolicy,
    Card { pinned: bool },
}
pub fn chat_tool_rule(tool: &Tool, explicit_policy: Option<bool>) -> ChatToolRule {
    // A switched tool never runs unasked from here. Only the shell may lift this, by handing
    // `ChatApproval::SwitchOff`, and the host then re-reads the switch itself.
    if tool.approval_switch.is_some() {
        ChatToolRule::Card {
            pinned: tool.approval_version,
        }
    } else if tool.approval_version || matches!(tool.risk.as_str(), "destructive" | "outbound") {
        ChatToolRule::Card {
            pinned: tool.approval_version,
        }
    } else if tool.risk == "read" {
        ChatToolRule::Run
    } else if tool.risk == "write" && explicit_policy != Some(true) {
        ChatToolRule::RunUnlessPolicy
    } else {
        ChatToolRule::Card { pinned: false }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ChatToolDef {
    pub module: String,
    pub tool: String,
    pub wire_name: String,
    pub description: String,
    pub input_schema: Value,
    pub risk: String,
    pub rule: ChatToolRule,
    /// The tool's ask-first switch, when it declares one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approval_switch: Option<ApprovalSwitch>,
    /// The person saved "always ask" for this tool.
    #[serde(default)]
    pub ask_policy: bool,
}
/// How a caller vouches for a chat tool call that skips the plain-run path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatApproval {
    /// The person approved a card. Carries the version they saw, when the tool pins one.
    Card(Option<String>),
    /// The shell found the tool's switch off. The host checks the switch again itself.
    SwitchOff,
    /// The shell found the person's delete or send switch off. The host reads it itself.
    AskOff,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CardField {
    pub label: String,
    pub value: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ApprovalCardRecord {
    #[serde(default)]
    pub batch: bool,
    pub title: String,
    pub target: String,
    pub fields: Vec<CardField>,
    pub version: Option<String>,
    pub content: Option<String>,
    pub danger: bool,
}
// Module adapters build labels in code; only the manifest supplies the fixed target.
fn normalize_card(manifest: &Manifest, tool: &Tool, raw: Value) -> Result<ApprovalCardRecord> {
    let object = raw.as_object().context("Invalid approval card")?;
    let text = |key: &str, max: usize| -> Result<Option<String>> {
        match object.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if !s.is_empty() && s.len() <= max => Ok(Some(s.clone())),
            _ => anyhow::bail!("Invalid approval card field"),
        }
    };
    let mut fields = Vec::new();
    if let Some(item) = text("target", usize::MAX)? {
        fields.push(CardField {
            label: "Item".into(),
            value: item,
        });
    }
    let values = raw["fields"].as_array().context("Card fields required")?;
    for field in values {
        let field: CardField = serde_json::from_value(field.clone())?;
        ensure!(
            !field.label.trim().is_empty() && field.label.len() <= 120,
            "Invalid card field size"
        );
        fields.push(field);
    }
    let version = text("version", 256)?;
    ensure!(
        !tool.approval_version || version.is_some(),
        "Pinned card version required"
    );
    let target = format!("{}: {}", manifest.name, tool.description);
    Ok(ApprovalCardRecord {
        batch: raw
            .get("batch")
            .map(|value| value.as_bool().context("Invalid batch flag"))
            .transpose()?
            .unwrap_or(false),
        title: text("title", 80)?.unwrap_or_else(|| "Action request".into()),
        target,
        fields,
        version,
        content: text("content", usize::MAX)?,
        // Only deleting is red. Sending is a normal, asked-first action.
        danger: tool.risk == "destructive",
    })
}
/// A caller-visible preparation failure. Only these messages may reach the model.
#[derive(Clone, Debug)]
pub struct CardBuildError {
    pub code: String,
    pub message: String,
}
impl CardBuildError {
    fn invalid() -> Self {
        Self {
            code: "invalid_approval_details".into(),
            message: "The module returned invalid approval details. Ask Moss to try again.".into(),
        }
    }
}
impl std::fmt::Display for CardBuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for CardBuildError {}
impl Installer {
    fn card_failure(
        &self,
        manifest: &Manifest,
        access: &AccessContext,
        error: anyhow::Error,
    ) -> anyhow::Error {
        let fallback = || CardBuildError {
            code: "approval_preparation_failed".into(),
            message: "Approval details could not be prepared. Try again later.".into(),
        };
        let Some(public) = error.downcast_ref::<crate::runtime::PublicModuleError>() else {
            return fallback().into();
        };
        let mut value = json!({"code":public.0.code,"message":public.0.message});
        if self
            .chat_services()
            .and_then(|services| services.sanitize_chat(manifest, access, &mut value))
            .is_err()
        {
            return fallback().into();
        }
        match (value["code"].as_str(), value["message"].as_str()) {
            (Some(code), Some(message)) if !code.is_empty() && !message.trim().is_empty() => {
                CardBuildError {
                    code: code.into(),
                    message: message.into(),
                }
                .into()
            }
            _ => fallback().into(),
        }
    }
    pub(crate) fn chat_services(&self) -> Result<std::sync::Arc<crate::services::ServicePorts>> {
        self.chat_services
            .read()
            .map_err(|_| anyhow::anyhow!("Chat services are busy"))?
            .upgrade()
            .context("Chat services are not connected")
    }
    pub fn enabled_module_ids(&self, access: &AccessContext) -> Result<BTreeSet<String>> {
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(false)?;
        let state = self.catalog.load()?;
        let mut enabled = BTreeSet::new();
        for (id, installed) in &state.installed {
            let manifest = &installed.manifest;
            if installed.visible_to(access)
                && !installed.is_blocked()
                && self
                    .lifecycle
                    .account_enabled(id, access, manifest.accounts.default_enabled)?
            {
                enabled.insert(id.clone());
            }
        }
        Ok(enabled)
    }
    pub fn sanitize_module_reply(
        &self,
        access: &AccessContext,
        module_id: &str,
        value: &mut Value,
    ) -> Result<()> {
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(false)?;
        let state = self.catalog.load()?;
        if let Some(installed) = state.installed.get(module_id) {
            self.chat_services()?
                .sanitize_chat(&installed.manifest, access, value)?;
        }
        Ok(())
    }
    pub fn chat_tools(&self, access: &AccessContext) -> Result<Vec<ChatToolDef>> {
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(false)?;
        let services = self.chat_services()?;
        let state = self.catalog.load()?;
        let mut names = BTreeSet::new();
        let mut out = Vec::new();
        for (id, installed) in &state.installed {
            let manifest = &installed.manifest;
            if !installed.visible_to(access)
                || installed.is_blocked()
                || !self
                    .lifecycle
                    .account_enabled(id, access, manifest.accounts.default_enabled)?
            {
                continue;
            }
            for (name, tool) in &manifest.tools {
                let Some(schema) = &tool.input_schema else {
                    continue;
                };
                let policy = services.chat_policy(id, access, name)?;
                let mut value = serde_json::to_value(ChatToolDef {
                    module: id.clone(),
                    tool: name.clone(),
                    wire_name: name.replace('.', "_"),
                    description: tool.description.clone(),
                    input_schema: schema.clone(),
                    risk: tool.risk.clone(),
                    rule: chat_tool_rule(tool, policy),
                    approval_switch: tool.approval_switch.clone(),
                    ask_policy: policy == Some(true),
                })?;
                services.sanitize_chat(manifest, access, &mut value)?;
                let def: ChatToolDef = serde_json::from_value(value)?;
                // Never rename a callable identity as a side effect of redaction.
                if def.module != *id
                    || def.tool != *name
                    || def.wire_name != name.replace('.', "_")
                    || chat_schema::check(&def.input_schema).is_err()
                {
                    continue;
                }
                ensure!(
                    names.insert(def.wire_name.clone()),
                    "Duplicate chat tool name"
                );
                out.push(def);
            }
        }
        Ok(out)
    }
    fn chat_manifest(&self, module: &str, name: &str, params: &Value) -> Result<(Manifest, Tool)> {
        let state = self.catalog.load()?;
        let installed = state
            .installed
            .get(module)
            .context("Chat module unavailable")?;
        ensure!(!installed.is_blocked(), "Chat module disabled");
        // call_unfenced rechecks the account switch immediately before guest dispatch.
        let manifest = installed.manifest.clone();
        let tool = manifest
            .tools
            .get(name)
            .context("Chat tool unavailable")?
            .clone();
        let schema = tool
            .input_schema
            .as_ref()
            .context("Chat tool has no input schema")?;
        chat_schema::validate(schema, params)?;
        Ok((manifest, tool))
    }
    pub fn run_chat_tool(
        &self,
        access: &AccessContext,
        module: &str,
        name: &str,
        params: Value,
    ) -> Result<Value> {
        self.run_chat(access, module, name, params, None)
    }
    /// The shell calls this only after finding the tool's switch off. It still refuses unless
    /// the stored switch is off, and mints any exact-text version from the same prepare step
    /// that builds the card, so the model never supplies it.
    pub fn run_switch_off_chat_tool(
        &self,
        access: &AccessContext,
        module: &str,
        name: &str,
        params: Value,
    ) -> Result<Value> {
        self.run_chat(access, module, name, params, Some(ChatApproval::SwitchOff))
    }
    /// Runs a delete or send with no card, when the person has turned that question off.
    pub fn run_ask_off_chat_tool(
        &self,
        access: &AccessContext,
        module: &str,
        name: &str,
        params: Value,
    ) -> Result<Value> {
        self.run_chat(access, module, name, params, Some(ChatApproval::AskOff))
    }
    /// The person's two "ask before" switches. Both are on if the store cannot be reached.
    pub fn ask_before(&self, access: &AccessContext) -> AskBefore {
        self.chat_services()
            .map(|services| services.ask_before(access))
            .unwrap_or_default()
    }
    pub fn set_ask_before(&self, access: &AccessContext, kind: AskKind, ask: bool) -> Result<()> {
        self.chat_services()?.set_ask_before(access, kind, ask)
    }
    /// Trusted caller must first match an approved server record to the open turn and exact params.
    pub fn run_approved_chat_tool(
        &self,
        access: &AccessContext,
        module: &str,
        name: &str,
        params: Value,
        version: Option<&str>,
    ) -> Result<Value> {
        self.run_chat(
            access,
            module,
            name,
            params,
            Some(ChatApproval::Card(version.map(str::to_owned))),
        )
    }
    fn run_chat(
        &self,
        access: &AccessContext,
        module: &str,
        name: &str,
        params: Value,
        approved: Option<ChatApproval>,
    ) -> Result<Value> {
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(false)?;
        let (manifest, tool) = self.chat_manifest(module, name, &params)?;
        let services = self.chat_services()?;
        let policy = services.chat_policy(module, access, name)?;
        let rule = chat_tool_rule(&tool, policy);
        let payload = match (rule, approved) {
            (ChatToolRule::Card { .. }, None) => {
                anyhow::bail!("This chat tool needs an approval card")
            }
            (_, Some(ChatApproval::Card(version))) => services.approved_chat_payload(
                module,
                access,
                name,
                &params,
                tool.approval_version,
                version.as_deref(),
            )?,
            (_, Some(ChatApproval::SwitchOff)) => {
                let switch = tool
                    .approval_switch
                    .as_ref()
                    .context("This chat tool has no ask-first switch")?;
                ensure!(
                    !services.ask_first(module, access, &switch.key)?,
                    "This chat tool needs an approval card"
                );
                self.unasked_payload(&manifest, &tool, access, module, name, &params)?
            }
            (_, Some(ChatApproval::AskOff)) => {
                // A tool with its own switch or the person's saved "always ask" keeps asking.
                ensure!(
                    tool.approval_switch.is_none() && policy != Some(true),
                    "This chat tool needs an approval card"
                );
                let kind = AskKind::of_risk(&tool.risk)
                    .context("This chat tool is not a delete or a send")?;
                ensure!(
                    !services.ask_before(access).asks(kind),
                    "This chat tool needs an approval card"
                );
                self.unasked_payload(&manifest, &tool, access, module, name, &params)?
            }
            _ => json!({"tool":name,"parameters":params}),
        };
        // Grant lock has been released: guest ports may re-enter ServicePorts.
        let result = self
            .call_chat_unfenced(module, access.clone(), "tool", &payload.to_string())
            .map_err(|error| {
                let temporary = error
                    .downcast_ref::<crate::runtime::PublicModuleError>()
                    .is_some_and(|public| is_dependency_failure(&public.0.code));
                anyhow::anyhow!(if temporary {
                    DEPENDENCY_FAILURE
                } else {
                    "Chat tool failed"
                })
            })?;
        let mut value: Value = serde_json::from_str(&result)
            .map_err(|_| anyhow::anyhow!("Invalid chat tool reply"))?;
        services.sanitize_chat(&manifest, access, &mut value)?;
        Ok(value)
    }
    /// The payload of a call that runs with no card. A version-checked tool gets the version
    /// its card would have shown.
    fn unasked_payload(
        &self,
        manifest: &Manifest,
        tool: &Tool,
        access: &AccessContext,
        module: &str,
        name: &str,
        params: &Value,
    ) -> Result<Value> {
        let version = if tool.approval_version {
            Some(self.prepared_version(manifest, tool, access, module, name, params)?)
        } else {
            None
        };
        self.chat_services()?.approved_chat_payload(
            module,
            access,
            name,
            params,
            tool.approval_version,
            version.as_deref(),
        )
    }
    /// The version the card builder would show for these exact inputs.
    fn prepared_version(
        &self,
        manifest: &Manifest,
        tool: &Tool,
        access: &AccessContext,
        module: &str,
        name: &str,
        params: &Value,
    ) -> Result<String> {
        let api = tool.card.as_ref().context("Card API unavailable")?;
        ensure!(manifest.provides.contains_key(api), "Card API unavailable");
        let payload = json!({"name":api,"parameters":{"tool":name,"parameters":params}});
        let result = self
            .call_chat_unfenced(module, access.clone(), "api", &payload.to_string())
            .map_err(|error| self.card_failure(manifest, access, error))?;
        let raw: Value = serde_json::from_str(&result).map_err(|_| CardBuildError::invalid())?;
        normalize_card(manifest, tool, raw)
            .map_err(|_| CardBuildError::invalid())?
            .version
            .context("Pinned card version required")
    }
    /// The person's switches for a module, one per key.
    pub fn ask_first_switches(
        &self,
        access: &AccessContext,
        module: &str,
    ) -> Result<Vec<SwitchState>> {
        self.chat_services()?.ask_first_switches(access, module)
    }
    pub fn set_ask_first(
        &self,
        access: &AccessContext,
        module: &str,
        key: &str,
        ask: bool,
    ) -> Result<()> {
        self.chat_services()?.set_ask_first(access, module, key, ask)
    }
    /// Whether Moss must ask first for this switch key. A missing choice reads as ask.
    pub fn ask_first(&self, access: &AccessContext, module: &str, key: &str) -> Result<bool> {
        self.chat_services()?.ask_first(module, access, key)
    }
    pub fn has_folded_email_draft_policy(&self, access: &AccessContext) -> Result<bool> {
        self.chat_services()?.has_folded_email_draft_policy(access)
    }
    pub fn fold_email_draft_policy_once(
        &self,
        access: &AccessContext,
        is_trusted_auto: bool,
    ) -> Result<()> {
        self.chat_services()?
            .fold_email_draft_policy_once(access, is_trusted_auto)
    }
    /// The switch key and risk of a switched tool, or none for any other tool.
    pub fn switched_tool(&self, module: &str, tool: &str) -> Option<(String, String)> {
        let manifest = self.module_manifest(module).ok()?;
        let tool = manifest.tools.get(tool)?;
        let switch = tool.approval_switch.as_ref()?;
        Some((switch.key.clone(), tool.risk.clone()))
    }
    pub(crate) fn module_manifest(&self, module: &str) -> Result<Manifest> {
        let state = self.catalog.load()?;
        let installed = state.installed.get(module).context("Module unavailable")?;
        ensure!(!installed.is_blocked(), "Module disabled");
        Ok(installed.manifest.clone())
    }
    pub fn chat_tool_card(
        &self,
        access: &AccessContext,
        module: &str,
        name: &str,
        params: &Value,
    ) -> Result<Option<ApprovalCardRecord>> {
        let _fence = self
            .fence
            .read()
            .map_err(|_| anyhow::anyhow!("Module changes are busy"))?;
        let _disk = self.disk_lock(false)?;
        let (manifest, tool) = self.chat_manifest(module, name, params)?;
        let Some(api) = &tool.card else {
            return Ok(None);
        };
        ensure!(manifest.provides.contains_key(api), "Card API unavailable");
        let payload = json!({"name":api,"parameters":{"tool":name,"parameters":params}});
        let card = (|| -> Result<ApprovalCardRecord> {
            let result = self
                .call_chat_unfenced(module, access.clone(), "api", &payload.to_string())
                .map_err(|error| self.card_failure(&manifest, access, error))?;
            let raw: Value =
                serde_json::from_str(&result).map_err(|_| CardBuildError::invalid())?;
            let card =
                normalize_card(&manifest, &tool, raw).map_err(|_| CardBuildError::invalid())?;
            let mut value = serde_json::to_value(&card)?;
            self.chat_services()?
                .sanitize_chat(&manifest, access, &mut value)?;
            let clean: ApprovalCardRecord = serde_json::from_value(value)?;
            ensure!(
                card.version == clean.version,
                "Card version contains credential data"
            );
            Ok(clean)
        })();
        // Failures remain errors and can never become a runnable fallback.
        card.map(Some)
    }
}

/// Message for a tool that failed because a service it needs could not be reached.
pub const DEPENDENCY_FAILURE: &str = "Chat tool dependency unavailable";

/// The error codes the old gateway treated as a temporary dependency failure (connection refused,
/// unreachable, timeout). An HTTP error status is not one.
pub fn is_dependency_failure(code: &str) -> bool {
    matches!(
        code,
        "ECONNREFUSED"
            | "ECONNRESET"
            | "ENOTFOUND"
            | "EAI_AGAIN"
            | "EPIPE"
            | "EHOSTUNREACH"
            | "ETIMEDOUT"
            | "UND_ERR_CONNECT_TIMEOUT"
            | "UND_ERR_HEADERS_TIMEOUT"
            | "UND_ERR_BODY_TIMEOUT"
            | "AbortError"
    )
}

#[cfg(test)]
mod dependency_tests {
    use super::is_dependency_failure;

    #[test]
    fn only_the_old_connection_and_timeout_codes_are_temporary() {
        for code in [
            "ECONNREFUSED",
            "ECONNRESET",
            "ENOTFOUND",
            "EAI_AGAIN",
            "EPIPE",
            "EHOSTUNREACH",
            "ETIMEDOUT",
            "UND_ERR_CONNECT_TIMEOUT",
            "UND_ERR_HEADERS_TIMEOUT",
            "UND_ERR_BODY_TIMEOUT",
            "AbortError",
        ] {
            assert!(is_dependency_failure(code), "{code}");
        }
        for code in ["upstream_http_error", "HTTP_500", "HostError", ""] {
            assert!(!is_dependency_failure(code), "{code}");
        }
    }
}
