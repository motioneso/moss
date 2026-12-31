//! A chat with OpenCode must not stall behind the package install OpenCode runs at startup.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use moss_agents::builtins::BuiltinTools;
use moss_agents::driver::{AgentKind, Answer, EventSink};
use moss_agents::runner::{
    plain_facts, AccountSetup, AskPerson, Runner, RunnerConfig, TurnOptions,
};

/// Stand-in for OpenCode 1.18.29. It visits the same config folders, applies the same rule for
/// skipping the install, and withholds the end of the second turn when an install would run.
const FAKE_OPENCODE: &str = r#"#!/usr/bin/env python3
import json, os, sys

PLUGIN = "@opencode-ai/plugin"

def folders():
    yield os.path.join(os.environ["XDG_CONFIG_HOME"], "opencode")
    if not os.environ.get("OPENCODE_DISABLE_PROJECT_CONFIG"):
        at = os.getcwd()
        while True:
            yield os.path.join(at, ".opencode")
            if at == os.path.dirname(at):
                break
            at = os.path.dirname(at)
    yield os.path.join(os.environ["HOME"], ".opencode")

def read(folder, name):
    try:
        return json.load(open(os.path.join(folder, name)))
    except OSError:
        return {}

def installs(folder):
    if not os.access(folder, os.W_OK):
        return False
    if not os.path.exists(os.path.join(folder, "node_modules")):
        return True
    package, lock = read(folder, "package.json"), read(folder, "package-lock.json")
    groups = ("dependencies", "devDependencies", "peerDependencies", "optionalDependencies")
    wanted = {PLUGIN}.union(*(package.get(g, {}) for g in groups))
    return not wanted <= set(lock.get("packages", {}).get("", {}).get("dependencies", {}))

os.makedirs(os.path.join(os.environ["XDG_CONFIG_HOME"], "opencode"), exist_ok=True)
installing = [f for f in folders() if installs(f)]
turns = 0

def send(msg):
    print(json.dumps({"jsonrpc": "2.0", **msg}), flush=True)

for line in sys.stdin:
    msg = json.loads(line)
    method, req_id = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"id": req_id, "result": {}})
    elif method == "session/new":
        send({"id": req_id, "result": {"sessionId": "s-1", "models": {"currentModelId": "m"}}})
    elif method == "session/prompt":
        turns += 1
        send({"method": "session/update", "params": {"update": {
            "sessionUpdate": "agent_message_chunk", "content": {"text": f"reply {turns}"}}}})
        if turns > 1 and installing:
            print("installing into", installing, file=sys.stderr, flush=True)
            continue
        send({"id": req_id, "result": {"stopReason": "end_turn"}})
"#;

/// Runs two turns for one account. `arrange` receives the runner root, account folder and sign-in home.
async fn second_turn_ends(arrange: impl FnOnce(&Path, &Path, &Path)) {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    let root = dir.path().join("runner");
    let account = root.join("accounts").join("alice");
    let home = account.join("signin");
    std::fs::create_dir_all(&home).unwrap();
    let program = dir.path().join("fake-opencode");
    std::fs::write(&program, FAKE_OPENCODE).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    arrange(&root, &account, &home);

    let runner = Runner::new(
        RunnerConfig {
            root,
            gateway_bin: PathBuf::from("/bin/true"),
            confine_bin: None,
        },
        Arc::new(BuiltinTools),
        plain_facts(),
    );
    let setup = AccountSetup {
        kind: AgentKind::Acp,
        record: moss_agents::launch::built_in("opencode"),
        program,
        sign_in_home: home,
        person_home: false,
        model: None,
        effort: None,
        decision_id: None,
    };
    let events: EventSink = Arc::new(|_| {});
    for turn in 1..=2 {
        let ask: AskPerson = Arc::new(|_| Box::pin(async { Ok(Answer::Deny) }));
        let out = tokio::time::timeout(
            Duration::from_secs(10),
            runner.chat_with_bridge("alice", &setup, "hi", &events, ask, TurnOptions::default()),
        )
        .await
        .unwrap_or_else(|_| panic!("turn {turn} never ended"))
        .expect("turn succeeded");
        assert_eq!(out.text, format!("reply {turn}"));
    }
    runner.stop("alice").await;
}

#[tokio::test]
async fn a_new_account_is_not_stalled_by_the_install() {
    second_turn_ends(|_, _, _| {}).await;
}

#[tokio::test]
async fn an_account_with_a_half_finished_install_is_not_stalled() {
    second_turn_ends(|_, account, _| {
        std::fs::create_dir_all(account.join("agent-home/opencode/node_modules/effect")).unwrap();
    })
    .await;
}

#[tokio::test]
async fn an_account_that_names_other_packages_is_not_stalled() {
    second_turn_ends(|_, account, _| {
        let folder = account.join("agent-home/opencode");
        std::fs::create_dir_all(&folder).unwrap();
        let package = r#"{"dependencies":{"left-pad":"1.0.0"},"devDependencies":{"zod":"4"}}"#;
        std::fs::write(folder.join("package.json"), package).unwrap();
    })
    .await;
}

#[tokio::test]
async fn an_opencode_folder_above_the_work_folder_is_not_installed_into() {
    second_turn_ends(|root, _, _| std::fs::create_dir_all(root.join(".opencode")).unwrap()).await;
}

#[tokio::test]
async fn an_opencode_folder_in_the_sign_in_home_is_not_installed_into() {
    second_turn_ends(|_, _, home| std::fs::create_dir_all(home.join(".opencode")).unwrap()).await;
}
