//! The OpenCode permission rule Moss always passes at launch.
//!
//! OpenCode allows shell, edits and web use unless a rule says otherwise. Moss downloads
//! OpenCode 1 for API-key chats and runs whatever version a person signed in with, so the rule
//! is written in the OpenCode 1 `permission` form. OpenCode 2 translates that form, while
//! OpenCode 1 rejects OpenCode 2's `permissions` and `agents` keys and never starts.
//!
//! The rule is set globally and for each built-in agent, and `default_agent` is pinned to
//! `build`. OpenCode 1 applies its older `mode` key on top of `agent`, so `build` and `plan`
//! carry the rule there too. The runner also turns project config off. Helper agents are turned
//! off, because a user-defined one with allow rules would run without asking.
//!
//! Settings can still get round this. OpenCode 1 lets a `build` rule written with wildcards or
//! in another key order win, under `agent` or `mode`, from the sign-in folder's `.opencode` or
//! from Moss's own config folder. An allowed command or edit can write such a file, and so can
//! the person when `person_home` makes their home the sign-in folder. OpenCode 2 honours an
//! "always allow" saved for the project, though Moss only ever answers "allow once". Tool servers, plugins and custom tools a person added to
//! OpenCode, and settings pushed by a machine or organisation, are not covered or tested.

use serde_json::{json, Map, Value};

const ASK_ACTIONS: &[&str] = &[
    "bash",
    "edit",
    "webfetch",
    "websearch",
    "external_directory",
];

/// OpenCode's name for starting a helper agent.
const HELPER_ACTION: &str = "task";

const BUILT_IN_AGENTS: &[&str] = &[
    "build",
    "plan",
    "general",
    "explore",
    "title",
    "summary",
    "compaction",
];

fn permission_rules() -> Value {
    let mut rules: Map<String, Value> = ASK_ACTIONS
        .iter()
        .map(|action| (action.to_string(), json!("ask")))
        .collect();
    rules.insert(HELPER_ACTION.into(), json!("deny"));
    Value::Object(rules)
}

fn object(value: &mut Value) -> &mut Map<String, Value> {
    if !value.is_object() {
        *value = json!({});
    }
    value.as_object_mut().expect("object")
}

/// The agents OpenCode 1 also reads from `mode`. A helper named there becomes a main agent.
const MODES: &[&str] = &["build", "plan"];

/// Sets the permission rule and the default agent on a config object.
pub fn protect(config: &mut Value) {
    let root = object(config);
    let rules = permission_rules();
    root.insert("permission".into(), rules.clone());
    root.insert("default_agent".into(), json!("build"));
    for (key, names) in [("agent", BUILT_IN_AGENTS), ("mode", MODES)] {
        let agents = object(root.entry(key).or_insert_with(|| json!({})));
        for name in names {
            let agent = agents.entry(*name).or_insert_with(|| json!({}));
            object(agent).insert("permission".into(), rules.clone());
        }
    }
}

fn existing(env: &mut Vec<(String, String)>) -> Value {
    let last = env
        .iter()
        .rev()
        .find(|(name, _)| name == "OPENCODE_CONFIG_CONTENT")
        .map(|(_, value)| value.clone());
    env.retain(|(name, _)| name != "OPENCODE_CONFIG_CONTENT");
    last.and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}))
}

fn store(env: &mut Vec<(String, String)>, config: &Value) {
    env.retain(|(name, _)| name != "OPENCODE_CONFIG_CONTENT");
    env.push(("OPENCODE_CONFIG_CONTENT".into(), config.to_string()));
}

/// Edits the one OpenCode inline config in an environment and guarantees the ask protection.
pub fn update(env: &mut Vec<(String, String)>, edit: impl FnOnce(&mut Value)) {
    let mut config = existing(env);
    edit(&mut config);
    protect(&mut config);
    store(env, &config);
}

/// Makes sure an OpenCode launch carries the ask rules, even when no sign-in config is added.
pub fn ensure_permission_ask(env: &mut Vec<(String, String)>) {
    update(env, |_| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(env: &[(String, String)]) -> Value {
        let entries: Vec<_> = env
            .iter()
            .filter(|(k, _)| k == "OPENCODE_CONFIG_CONTENT")
            .collect();
        assert_eq!(entries.len(), 1);
        serde_json::from_str(&entries[0].1).unwrap()
    }

    #[test]
    fn every_built_in_agent_asks_and_cannot_start_helpers() {
        let mut env = vec![(
            "OPENCODE_CONFIG_CONTENT".into(),
            r#"{"permission": "allow", "default_agent": "custom",
                "agent": {"build": {"permission": {"bash": "allow"}}}}"#
                .into(),
        )];
        ensure_permission_ask(&mut env);
        let config = content(&env);
        assert_eq!(config["default_agent"], "build");
        let agents = BUILT_IN_AGENTS
            .iter()
            .map(|a| &config["agent"][a]["permission"]);
        let modes = MODES.iter().map(|m| &config["mode"][m]["permission"]);
        for rules in agents.chain(modes).chain([&config["permission"]]) {
            for action in ASK_ACTIONS {
                assert_eq!(rules[action], "ask", "{action}");
            }
            assert_eq!(rules[HELPER_ACTION], "deny");
        }
        // OpenCode 1 refuses to start when it sees either OpenCode 2 key.
        assert!(config.get("permissions").is_none() && config.get("agents").is_none());
    }

    #[test]
    fn a_provider_config_keeps_the_rules_and_one_content_entry() {
        let mut env = vec![];
        ensure_permission_ask(&mut env);
        update(&mut env, |config| {
            config["provider"] = json!({"moss": {"name": "Moss"}});
        });
        let config = content(&env);
        assert_eq!(config["provider"]["moss"]["name"], "Moss");
        assert_eq!(config["permission"]["bash"], "ask");
    }
}
