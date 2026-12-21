//! The chat tool for "stop telling me about X". Port of `chatHeartbeatMuteTool` in
//! `packages/chat/src/heartbeat/mute-command.ts`. The server runs it itself, as the signed-in
//! person, because it belongs to the app and not to any installed module.
use moss_agents::{
    approvals::{FamilyFacts, Risk, Tier, ToolFacts},
    gateway::ToolDef,
};
use moss_module_host::heartbeat_settings::resolve_mute;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
};
use serde_json::{json, Value};

/// The owner of this tool. A module id can never start with an underscore, so no installed
/// module can claim the name or be mistaken for it.
pub const HOST: &str = "_moss";

/// The model-facing name. The old tool is `chat.heartbeatMute`.
pub const WIRE_NAME: &str = "chat_heartbeatMute";

/// Same input schema and description as the old tool.
pub fn def() -> ToolDef {
    ToolDef {
        name: WIRE_NAME.into(),
        module: Some(HOST.into()),
        description: "Stop Moss's periodic check-ins from mentioning an item or topic. Call it when the user says to stop telling them about something from a check-in. Pass findingId for an item in a check-in message, or phrase for a topic the user named. Returns the saved mute, or up to three candidates to ask about when several items match.".into(),
        input_schema: json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "findingId": {
                    "type": "string",
                    "description": "The finding ID of one item in a check-in message the user is replying to or pointing at. Use it when the user says 'that' or 'this'."
                },
                "phrase": {
                    "type": "string",
                    "description": "The topic the user named, such as 'timecards' or a team name. Use it only when the user named the topic in their own words."
                }
            }
        }),
        // Saving a mute is the owner's own preference, so it runs without a prompt
        // (`executionPolicy: "auto"`). Only the trusted tier is allowed, so it never asks.
        facts: ToolFacts {
            risk: Risk::Write,
            is_external: false,
            execution_auto: true,
            confirm_under_yolo: false,
            switch: None,
            family: Some(Some(FamilyFacts {
                default_tier: Tier::TrustedAuto,
                allowed_tiers: vec![Tier::TrustedAuto],
                stored_tier: None,
            })),
        },
    }
}

/// Logs the real cause and returns the short message the person sees.
fn failed(step: &str, error: &dyn std::fmt::Debug) -> &'static str {
    eprintln!("moss-server: chat mute failed at {step}: {error:?}");
    "Could not save that mute"
}

/// Runs the tool in the person's own data context and returns the result as JSON text.
pub async fn run(
    database: &Database,
    access: &AccessContext,
    arguments: &Value,
) -> Result<String, String> {
    let text = |key: &str| arguments.get(key).and_then(Value::as_str);
    let opened = DataContext::open(database, access)
        .await
        .map_err(|e| failed("open", &e))?;
    let result = resolve_mute(&opened, text("findingId"), text("phrase"))
        .await
        .map_err(|e| failed("resolve", &e))?;
    opened.commit().await.map_err(|e| failed("commit", &e))?;
    Ok(result.to_string())
}
