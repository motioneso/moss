//! The OpenCode permission rule Moss always passes at launch.
//!
//! OpenCode 2 allows shell, edits and web use unless a rule says otherwise. It reads an ordered
//! `permissions` list in which the last matching rule wins, so Moss appends ask rules to
//! `OPENCODE_CONFIG_CONTENT`, globally and for each built-in agent. `default_agent` is pinned to
//! `build` so a user config cannot select an agent of its own. The runner also turns project
//! config off.
//!
//! An "always allow" saved in OpenCode's database beats these rules. It is saved per folder, and
//! Moss only ever answers "allow once".
//!
//! Each ask still goes through Moss's policy. That policy refuses `subagent`, which matters
//! because a user-defined subagent with allow rules would otherwise run without asking.

use serde_json::{json, Map, Value};

const ASK_ACTIONS: &[&str] = &[
    "shell",
    "edit",
    "webfetch",
    "websearch",
    "subagent",
    "external_directory",
];

const BUILT_IN_AGENTS: &[&str] = &[
    "build",
    "plan",
    "general",
    "explore",
    "title",
    "summary",
    "compaction",
];

fn ask_rules() -> Vec<Value> {
    ASK_ACTIONS
        .iter()
        .map(|action| json!({"action": action, "resource": "*", "effect": "ask"}))
        .collect()
}

/// Adds the ask rules at the end of a config object, replacing any earlier copies. Also pins the
/// default agent and gives every built-in agent the same trailing rules.
pub fn protect(config: &mut Value) {
    if !config.is_object() {
        *config = json!({});
    }
    let root = config.as_object_mut().expect("object");
    let rules = ask_rules();
    append_rules(root, "permissions", &rules);
    root.insert("default_agent".into(), json!("build"));
    let agents = root
        .entry("agents")
        .or_insert_with(|| Value::Object(Map::new()));
    if !agents.is_object() {
        *agents = json!({});
    }
    let agents = agents.as_object_mut().expect("object");
    for name in BUILT_IN_AGENTS {
        let agent = agents
            .entry((*name).to_string())
            .or_insert_with(|| json!({}));
        if !agent.is_object() {
            *agent = json!({});
        }
        append_rules(
            agent.as_object_mut().expect("object"),
            "permissions",
            &rules,
        );
    }
}

fn append_rules(object: &mut Map<String, Value>, key: &str, rules: &[Value]) {
    let list = object
        .entry(key.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    if !list.is_array() {
        *list = Value::Array(Vec::new());
    }
    let list = list.as_array_mut().expect("array");
    list.retain(|existing| !rules.contains(existing));
    list.extend(rules.iter().cloned());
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

    #[test]
    fn every_open_code_config_ends_with_ask_rules_for_built_in_agents() {
        let mut env = vec![("OPENCODE_CONFIG_CONTENT".into(), r#"{
            "permissions": [{"action":"shell","resource":"*","effect":"allow"}],
            "agents": {"build": {"permissions": [{"action":"shell","resource":"*","effect":"allow"}]}},
            "default_agent": "custom"
        }"#.into())];
        ensure_permission_ask(&mut env);
        let config: Value = serde_json::from_str(
            &env.iter()
                .find(|(k, _)| k == "OPENCODE_CONFIG_CONTENT")
                .unwrap()
                .1,
        )
        .unwrap();
        assert_eq!(config["default_agent"], "build");
        let rules = config["permissions"].as_array().unwrap();
        for action in ASK_ACTIONS {
            let rule = json!({"action": action, "resource": "*", "effect": "ask"});
            assert_eq!(rules.iter().filter(|r| **r == rule).count(), 1, "{action}");
        }
        // The earlier allow rule remains, but every ask rule follows it.
        let shell: Vec<_> = rules.iter().filter(|r| r["action"] == "shell").collect();
        assert_eq!(shell.len(), 2);
        assert_eq!(shell[0]["effect"], "allow");
        assert_eq!(shell[1]["effect"], "ask");
        let last = rules.last().unwrap();
        assert_eq!(last["effect"], "ask");
        assert_eq!(last["action"], "external_directory");
        for agent in BUILT_IN_AGENTS {
            let rules = config["agents"][agent]["permissions"].as_array().unwrap();
            for action in ASK_ACTIONS {
                let rule = json!({"action": action, "resource": "*", "effect": "ask"});
                assert!(rules.iter().any(|r| *r == rule), "{agent} {action}");
            }
            assert_eq!(rules.last().unwrap()["effect"], "ask");
        }
    }

    #[test]
    fn a_provider_config_keeps_the_ask_rules_and_one_content_entry() {
        let mut env = vec![];
        ensure_permission_ask(&mut env);
        update(&mut env, |config| {
            config["provider"] = json!({"moss": {"name": "Moss"}});
        });
        assert_eq!(
            env.iter()
                .filter(|(k, _)| k == "OPENCODE_CONFIG_CONTENT")
                .count(),
            1
        );
        let config: Value = serde_json::from_str(&env[0].1).unwrap();
        assert_eq!(config["provider"]["moss"]["name"], "Moss");
        assert_eq!(
            config["permissions"].as_array().unwrap().len(),
            ASK_ACTIONS.len()
        );
    }
}
