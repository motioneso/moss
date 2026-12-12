//! Build the current account's offered list for each chat op.
use moss_agents::gateway::PreparationError;
use moss_agents::{
    approvals::{FamilyFacts, Risk, Tier, ToolFacts},
    gateway::ToolDef,
};
use moss_module_host::chat_tools::{CardBuildError, ChatToolRule};
use safety_core::access::AccessContext;
use std::sync::Arc;

fn preparation_error(message: &str) -> PreparationError {
    PreparationError {
        code: "approval_preparation_failed".into(),
        message: message.into(),
    }
}
pub trait ChatTools: Send + Sync {
    fn list(&self) -> Result<Vec<ToolDef>, String>;
    fn card(
        &self,
        _: &str,
        _: &str,
        _: &serde_json::Value,
    ) -> Result<moss_module_host::chat_tools::ApprovalCardRecord, PreparationError> {
        Err(preparation_error("Approval details are unavailable"))
    }
    fn run_approved(
        &self,
        _: &str,
        _: &str,
        _: serde_json::Value,
        _: Option<&str>,
    ) -> Result<String, String> {
        Err("Approved tools are unavailable".into())
    }
    fn run(&self, module: &str, tool: &str, arguments: serde_json::Value)
        -> Result<String, String>;
}
pub type Source = Arc<dyn ChatTools>;
struct InstalledTools {
    modules: crate::modules::Slot,
    access: AccessContext,
    database: safety_core::db::Database,
    runtime: tokio::runtime::Handle,
    attachments: Option<moss_chat_attachments::Reader>,
}

/// Call from inside the server's runtime.
pub fn source(
    modules: crate::modules::Slot,
    access: AccessContext,
    database: safety_core::db::Database,
    attachments: Option<Arc<moss_chat_attachments::Store>>,
) -> Source {
    let attachments = attachments.map(|store| moss_chat_attachments::source(store, access.clone()));
    Arc::new(InstalledTools {
        modules,
        access,
        database,
        attachments,
        runtime: tokio::runtime::Handle::current(),
    })
}
impl ChatTools for InstalledTools {
    fn list(&self) -> Result<Vec<ToolDef>, String> {
        // An opt-in debug fixture for the live runner kill gate, never a release input.
        #[cfg(all(debug_assertions, feature = "live-proof"))]
        if let Some(path) = std::env::var_os("MOSS_CHAT_TEST_TOOLS_FILE") {
            return serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string());
        }
        let mut tools = vec![
            moss_agents::builtins::current_time(),
            crate::chat_mute::def(),
        ];
        if self.attachments.is_some() {
            tools.push(moss_chat_attachments::tool());
        }
        let application = self
            .modules
            .lock()
            .map_err(|_| "Module host is busy")?
            .as_ref()
            .map(|m| m.application.clone());
        if let Some(application) = application {
            for def in application
                .installer
                .chat_tools(&self.access)
                .map_err(|_| "Cannot list chat tools")?
            {
                // The app's own tool owns this name. A module tool with the same wire name would
                // make the turn's tool list invalid, so it is left out.
                if def.wire_name == crate::chat_mute::WIRE_NAME
                    || def.wire_name == moss_chat_attachments::WIRE_NAME
                {
                    continue;
                }
                let risk = match def.risk.as_str() {
                    "read" => Risk::Read,
                    "write" => Risk::Write,
                    "destructive" => Risk::Destructive,
                    "outbound" => Risk::Outbound,
                    _ => return Err("Unexpected chat tool risk".into()),
                };
                tools.push(ToolDef {
                    name: def.wire_name,
                    module: Some(def.module),
                    description: def.description,
                    input_schema: def.input_schema,
                    facts: ToolFacts {
                        risk,
                        is_external: false,
                        execution_auto: !matches!(def.rule, ChatToolRule::Card { .. }),
                        confirm_under_yolo: false,
                        family: Some(Some(FamilyFacts {
                            default_tier: Tier::TrustedAuto,
                            allowed_tiers: vec![Tier::TrustedAuto, Tier::AlwaysConfirm],
                            stored_tier: matches!(def.rule, ChatToolRule::Card { pinned: false })
                                .then_some(Tier::AlwaysConfirm),
                        })),
                    },
                });
            }
        }
        Ok(tools)
    }
    fn card(
        &self,
        module: &str,
        tool: &str,
        arguments: &serde_json::Value,
    ) -> Result<moss_module_host::chat_tools::ApprovalCardRecord, PreparationError> {
        let app = self
            .modules
            .lock()
            .map_err(|_| preparation_error("Module host is busy"))?
            .as_ref()
            .map(|m| m.application.clone())
            .ok_or_else(|| preparation_error("Module host unavailable"))?;
        app.installer
            .chat_tool_card(&self.access, module, tool, arguments)
            .map_err(|error| {
                error
                    .downcast_ref::<CardBuildError>()
                    .map(|error| PreparationError {
                        code: error.code.clone(),
                        message: error.message.clone(),
                    })
                    .unwrap_or_else(|| {
                        preparation_error(
                            "Approval details could not be prepared. Try again later.",
                        )
                    })
            })?
            .ok_or_else(|| preparation_error("This tool has no approval details builder."))
    }
    fn run_approved(
        &self,
        module: &str,
        tool: &str,
        arguments: serde_json::Value,
        version: Option<&str>,
    ) -> Result<String, String> {
        let app = self
            .modules
            .lock()
            .map_err(|_| "Module host is busy")?
            .as_ref()
            .map(|m| m.application.clone())
            .ok_or("Module host unavailable")?;
        app.installer
            .run_approved_chat_tool(&self.access, module, tool, arguments, version)
            .map(|v| v.to_string())
            .map_err(|_| "The approved action could not run. Ask Moss again.".into())
    }
    fn run(
        &self,
        module: &str,
        tool: &str,
        arguments: serde_json::Value,
    ) -> Result<String, String> {
        if module == crate::chat_mute::HOST
            && tool.replace('.', "_") == moss_chat_attachments::WIRE_NAME
        {
            return self
                .attachments
                .as_ref()
                .ok_or("Attachments are unavailable")?
                .run(&arguments);
        }
        if module == crate::chat_mute::HOST && tool.replace('.', "_") == crate::chat_mute::WIRE_NAME
        {
            let work = crate::chat_mute::run(&self.database, &self.access, &arguments);
            return if tokio::runtime::Handle::try_current().is_ok() {
                tokio::task::block_in_place(|| self.runtime.block_on(work))
            } else {
                self.runtime.block_on(work)
            };
        }
        let application = self
            .modules
            .lock()
            .map_err(|_| "Module host is busy")?
            .as_ref()
            .map(|m| m.application.clone())
            .ok_or("Module host unavailable")?;
        // The host validates parameters and current module/policy state, then sanitizes the reply.
        application
            .installer
            .run_chat_tool(&self.access, module, tool, arguments)
            .map(|value| value.to_string())
            .map_err(|_| "The module tool could not run".into())
    }
}
