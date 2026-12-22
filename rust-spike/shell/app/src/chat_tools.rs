//! Build the current account's offered list for each chat op.
use moss_agents::gateway::PreparationError;
use moss_agents::{
    approvals::{FamilyFacts, Risk, SwitchFacts, Tier, ToolFacts},
    gateway::ToolDef,
};
use moss_module_host::{
    chat_tools::{AskBefore, CardBuildError, ChatToolRule},
    manifest::ApprovalSwitch,
};
use safety_core::{access::AccessContext, db::DataContext};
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
    fn card_with_taint(
        &self,
        module: &str,
        tool: &str,
        arguments: &serde_json::Value,
        _tainted: bool,
    ) -> Result<moss_module_host::chat_tools::ApprovalCardRecord, PreparationError> {
        self.card(module, tool, arguments)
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
    /// Whether the person's own switch for this key says to ask first. Anything unknown asks.
    fn ask_first(&self, _module: &str, _key: &str) -> bool {
        true
    }
    /// Runs a switched tool the shell found switched off. The module host re-reads the switch
    /// itself and refuses unless it is off.
    fn run_switch_off(
        &self,
        _: &str,
        _: &str,
        _: serde_json::Value,
    ) -> Result<String, String> {
        Err("Switched tools are unavailable".into())
    }
    /// The person's delete and send switches. Anything unknown asks.
    fn ask_before(&self) -> AskBefore {
        AskBefore::default()
    }
    /// Runs a module delete or send the shell found lifted by those switches. The module host
    /// re-reads them itself and refuses unless the matching one is off.
    fn run_ask_off(&self, _: &str, _: &str, _: serde_json::Value) -> Result<String, String> {
        Err("Deletes and sends are unavailable".into())
    }
    /// Leaves one owner-only action-log row for a switched tool: `auto` when the switch was
    /// off, `confirmed` or `rejected` after a card. Never holds message text.
    fn record_switched(&self, _module: &str, _tool: &str, _mode: &str, _outcome: &str) {}
}
pub type Source = Arc<dyn ChatTools>;
pub type ModelCell = &'static std::sync::OnceLock<Arc<dyn moss_host_jobs::model_jobs::ModelPort>>;

struct InstalledTools {
    modules: crate::modules::Slot,
    access: AccessContext,
    database: safety_core::db::Database,
    runtime: tokio::runtime::Handle,
    attachments: Option<moss_chat_attachments::Reader>,
    app_actions: Option<crate::app_actions::AppActionCaller>,
    model: Option<ModelCell>,
}

/// Call from inside the server's runtime.
#[allow(dead_code)]
pub fn source(
    modules: crate::modules::Slot,
    access: AccessContext,
    database: safety_core::db::Database,
    attachments: Option<Arc<moss_chat_attachments::Store>>,
) -> Source {
    source_with_app_actions(modules, access, database, attachments, None)
}

pub fn source_with_app_actions(
    modules: crate::modules::Slot,
    access: AccessContext,
    database: safety_core::db::Database,
    attachments: Option<Arc<moss_chat_attachments::Store>>,
    app_actions: Option<crate::app_actions::AppActionCaller>,
) -> Source {
    source_with_app_actions_and_model(modules, access, database, attachments, app_actions, None)
}

pub fn source_with_app_actions_and_model(
    modules: crate::modules::Slot,
    access: AccessContext,
    database: safety_core::db::Database,
    attachments: Option<Arc<moss_chat_attachments::Store>>,
    app_actions: Option<crate::app_actions::AppActionCaller>,
    model: Option<ModelCell>,
) -> Source {
    let attachments = attachments.map(|store| moss_chat_attachments::source(store, access.clone()));
    Arc::new(InstalledTools {
        modules,
        access,
        database,
        attachments,
        app_actions,
        model,
        runtime: tokio::runtime::Handle::current(),
    })
}
/// The approval facts of one module chat tool. `ask_policy` is the person's own saved
/// "always ask" for this tool.
pub(crate) fn module_tool_facts(
    risk: Risk,
    rule: &ChatToolRule,
    approval_switch: Option<ApprovalSwitch>,
    ask_policy: bool,
) -> ToolFacts {
    // A delete or send asks because of its class, which the person's switch decides. Its card
    // rule must not also read as a reason of its own.
    let class_asks =
        approval_switch.is_none() && matches!(risk, Risk::Destructive | Risk::Outbound);
    let pinned_to_ask = if class_asks {
        ask_policy
    } else {
        matches!(rule, ChatToolRule::Card { pinned: false })
    };
    ToolFacts {
        risk,
        is_external: false,
        execution_auto: class_asks || !matches!(rule, ChatToolRule::Card { .. }),
        confirm_under_yolo: false,
        switch: approval_switch.map(|s| SwitchFacts {
            key: s.key,
            open_recipients: s.open_recipients,
            open_recipients_field: s.open_recipients_field,
        }),
        family: Some(Some(FamilyFacts {
            default_tier: Tier::TrustedAuto,
            allowed_tiers: vec![Tier::TrustedAuto, Tier::AlwaysConfirm],
            stored_tier: pinned_to_ask.then_some(Tier::AlwaysConfirm),
        })),
    }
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
        if self.app_actions.is_some() {
            tools.extend(crate::app_actions::tool_defs());
        }
        tools.extend(crate::chat_diagnostics::tool_defs());
        tools.push(crate::agent_chat_search::tool_def());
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
                    || def.wire_name == crate::app_actions::FIND_ACTION_WIRE
                    || def.wire_name == crate::app_actions::READ_SOURCE_WIRE
                    || def.wire_name == crate::app_actions::CALL_ACTION_WIRE
                    || def.wire_name == crate::chat_diagnostics::READ_JOB_HISTORY_WIRE
                    || def.wire_name == crate::chat_diagnostics::READ_RECENT_ERRORS_WIRE
                    || def.wire_name == crate::chat_diagnostics::READ_CONNECTION_HEALTH_WIRE
                    || def.wire_name == crate::agent_chat_search::SEARCH_AGENT_CHATS_WIRE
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
                let facts = module_tool_facts(risk, &def.rule, def.approval_switch, def.ask_policy);
                tools.push(ToolDef {
                    name: def.wire_name,
                    module: Some(def.module),
                    description: def.description,
                    input_schema: def.input_schema,
                    facts,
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
        self.card_with_taint(module, tool, arguments, false)
    }
    fn card_with_taint(
        &self,
        module: &str,
        tool: &str,
        arguments: &serde_json::Value,
        tainted: bool,
    ) -> Result<moss_module_host::chat_tools::ApprovalCardRecord, PreparationError> {
        if module == crate::app_actions::APP_MODULE_ID
            && tool.replace('.', "_") == crate::app_actions::CALL_ACTION_WIRE
        {
            let caller = self
                .app_actions
                .as_ref()
                .ok_or_else(|| preparation_error("App actions are unavailable"))?;
            let parsed =
                crate::app_actions::parse_call_input(arguments).map_err(|v| PreparationError {
                    code: v["error"].as_str().unwrap_or("invalid_input").into(),
                    message: v["message"]
                        .as_str()
                        .unwrap_or("Invalid app action request.")
                        .into(),
                })?;
            let work = crate::app_actions::preflight_call(caller, &self.access, &parsed, true);
            let entry = self.block_on(work).map_err(|v| PreparationError {
                code: v["error"]
                    .as_str()
                    .unwrap_or("approval_preparation_failed")
                    .into(),
                message: v["message"]
                    .as_str()
                    .unwrap_or("This action cannot run from chat.")
                    .into(),
            })?;
            return Ok(crate::app_actions::build_approval_card(
                &entry, &parsed, tainted,
            ));
        }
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
        if module == crate::app_actions::APP_MODULE_ID
            && tool.replace('.', "_") == crate::app_actions::CALL_ACTION_WIRE
        {
            return self.run_app_call_action(&arguments);
        }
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
    fn ask_first(&self, module: &str, key: &str) -> bool {
        let Some(app) = self
            .modules
            .lock()
            .ok()
            .and_then(|m| m.as_ref().map(|m| m.application.clone()))
        else {
            return true;
        };
        if module == "email" {
            self.block_on(crate::ask_first_routes::ensure_email_draft_policy_folded(
                &self.database,
                &app.installer,
                &self.access,
            ));
        }
        app.installer
            .ask_first(&self.access, module, key)
            .unwrap_or(true)
    }
    fn run_switch_off(
        &self,
        module: &str,
        tool: &str,
        arguments: serde_json::Value,
    ) -> Result<String, String> {
        let app = self
            .modules
            .lock()
            .map_err(|_| "Module host is busy")?
            .as_ref()
            .map(|m| m.application.clone())
            .ok_or("Module host unavailable")?;
        app.installer
            .run_switch_off_chat_tool(&self.access, module, tool, arguments)
            .map(|v| v.to_string())
            .map_err(|error| {
                error
                    .downcast_ref::<CardBuildError>()
                    .map(|error| error.message.clone())
                    .unwrap_or_else(|| "The action could not run. Ask Moss again.".into())
            })
    }
    fn ask_before(&self) -> AskBefore {
        self.modules
            .lock()
            .ok()
            .and_then(|m| m.as_ref().map(|m| m.application.clone()))
            .map(|app| app.installer.ask_before(&self.access))
            .unwrap_or_default()
    }
    fn run_ask_off(
        &self,
        module: &str,
        tool: &str,
        arguments: serde_json::Value,
    ) -> Result<String, String> {
        let app = self
            .modules
            .lock()
            .map_err(|_| "Module host is busy")?
            .as_ref()
            .map(|m| m.application.clone())
            .ok_or("Module host unavailable")?;
        app.installer
            .run_ask_off_chat_tool(&self.access, module, tool, arguments)
            .map(|v| v.to_string())
            .map_err(|error| {
                error
                    .downcast_ref::<CardBuildError>()
                    .map(|error| error.message.clone())
                    .unwrap_or_else(|| "The action could not run. Ask Moss again.".into())
            })
    }
    fn record_switched(&self, module: &str, tool: &str, mode: &str, outcome: &str) {
        let Some(app) = self
            .modules
            .lock()
            .ok()
            .and_then(|m| m.as_ref().map(|m| m.application.clone()))
        else {
            return;
        };
        let Some((key, risk)) = app.installer.switched_tool(module, tool) else {
            return;
        };
        let (database, access) = (self.database.clone(), self.access.clone());
        let (module, tool, mode, outcome) = (
            module.to_owned(),
            tool.to_owned(),
            mode.to_owned(),
            outcome.to_owned(),
        );
        let written = self.block_on(async move {
            let cx = DataContext::open(&database, &access).await.map_err(|_| ())?;
            cx.db()
                .execute(
                    "INSERT INTO app.moss_action_audit_log \
                       (id, owner_user_id, tool_module_id, tool_name, action_family_id, \
                        action_kind, approval_mode, outcome, source_surface) \
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'chat')",
                    &[
                        &uuid::Uuid::new_v4(),
                        &access.actor_user_id(),
                        &module,
                        &tool,
                        &key,
                        &risk,
                        &mode,
                        &outcome,
                    ],
                )
                .await
                .map_err(|_| ())?;
            cx.commit().await.map_err(|_| ())
        });
        if written.is_err() {
            eprintln!("moss-server: could not write a switched action to the action log");
        }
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
            return self.block_on(crate::chat_mute::run(
                &self.database,
                &self.access,
                &arguments,
            ));
        }
        if module == crate::app_actions::APP_MODULE_ID {
            let wire = tool.replace('.', "_");
            if wire == crate::app_actions::FIND_ACTION_WIRE {
                let caller = self
                    .app_actions
                    .as_ref()
                    .ok_or("App actions are unavailable")?;
                return Ok(self.block_on(crate::app_actions::execute_find_action(
                    caller,
                    &self.access,
                    &arguments,
                )));
            }
            if wire == crate::app_actions::READ_SOURCE_WIRE {
                let caller = self
                    .app_actions
                    .as_ref()
                    .ok_or("App actions are unavailable")?;
                return Ok(crate::app_actions::execute_read_source(caller, &arguments));
            }
            if wire == crate::app_actions::CALL_ACTION_WIRE {
                return self.run_app_call_action(&arguments);
            }
            if wire == crate::chat_diagnostics::READ_JOB_HISTORY_WIRE {
                return self.block_on(crate::chat_diagnostics::read_job_history(
                    &self.database,
                    &self.access,
                    &arguments,
                ));
            }
            if wire == crate::chat_diagnostics::READ_RECENT_ERRORS_WIRE {
                return self.block_on(crate::chat_diagnostics::read_recent_errors(
                    &self.database,
                    &self.access,
                    &arguments,
                ));
            }
            if wire == crate::chat_diagnostics::READ_CONNECTION_HEALTH_WIRE {
                return self.block_on(crate::chat_diagnostics::read_connection_health(
                    &self.database,
                    &self.access,
                    &arguments,
                ));
            }
            if wire == crate::agent_chat_search::SEARCH_AGENT_CHATS_WIRE {
                let model = self.model.and_then(|cell| cell.get().cloned());
                return self.block_on(crate::agent_chat_search::search_agent_chats(
                    &self.database,
                    model,
                    &self.access,
                    &arguments,
                ));
            }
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

impl InstalledTools {
    fn block_on<F: std::future::Future>(&self, work: F) -> F::Output {
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::task::block_in_place(|| self.runtime.block_on(work))
        } else {
            self.runtime.block_on(work)
        }
    }

    fn run_app_call_action(&self, arguments: &serde_json::Value) -> Result<String, String> {
        let caller = self
            .app_actions
            .as_ref()
            .ok_or("App actions are unavailable")?;
        let outcome = self.block_on(crate::app_actions::execute_call_action(
            caller,
            &self.access,
            uuid::Uuid::nil(),
            "chat",
            arguments,
            true,
        ));
        match outcome {
            Ok(done) => Ok(crate::app_actions::cap_serialized_result(done.cleaned_json)),
            Err(refusal) => Ok(crate::app_actions::cap_serialized_result(refusal)),
        }
    }
}
