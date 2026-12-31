use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::json;

fn scratch() -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("moss-codex-shared-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    root
}
fn login(account: &str, issued: u64, signature: &str) -> Secret {
    let claims = URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(
            &json!({"iat":issued,"https://api.openai.com/auth":{"chatgpt_account_id":account}}),
        )
        .unwrap(),
    );
    Secret::new(json!({"tokens":{"access_token":format!("header.{claims}.{signature}"),"account_id":account,"refresh_token":"synthetic-refresh"}}).to_string())
}
#[tokio::test]
async fn seeds_and_promotes_only_a_verified_newer_copy_of_the_same_shared_account() {
    let root = scratch();
    let owner = Uuid::new_v4();
    let member = Uuid::new_v4();
    let peer = Uuid::new_v4();
    let unrelated = Uuid::new_v4();
    Home::canonical(&root, owner, true)
        .unwrap()
        .write(&login("shared-fixture", 10, "signed"))
        .unwrap();
    Home::open(&root, peer, true)
        .unwrap()
        .write(&login("shared-fixture", 20, "signed"))
        .unwrap();
    Home::open(&root, unrelated, true)
        .unwrap()
        .write(&login("other-fixture", 99, "signed"))
        .unwrap();
    sync_with(&root, owner, member, |_| async { true })
        .await
        .unwrap();
    assert!(canonical(&root, owner).unwrap().issued == 20.);
    assert!(read(&root, member).unwrap().issued == 20.);
    assert!(read(&root, member)
        .unwrap()
        .raw
        .matches(canonical(&root, owner).unwrap().raw.expose_secret()));
    // A fabricated newer same-account JWT cannot replace the shared source, or the last
    // potentially valid refreshed copy in its own home while key verification is unavailable.
    Home::open(&root, peer, true)
        .unwrap()
        .write(&login("shared-fixture", 30, "unsigned"))
        .unwrap();
    sync_with(&root, owner, peer, |_| async { false })
        .await
        .unwrap();
    assert!(canonical(&root, owner).unwrap().issued == 20.);
    assert!(read(&root, peer).unwrap().issued == 30.);
    std::fs::remove_dir_all(root).unwrap();
}
#[tokio::test]
async fn missing_shared_login_preserves_personal_copy_but_cannot_establish_a_shared_identity() {
    let root = scratch();
    let owner = Uuid::new_v4();
    let member = Uuid::new_v4();
    Home::open(&root, member, true)
        .unwrap()
        .write(&login("personal-fixture", 10, "signed"))
        .unwrap();
    sync_with(&root, owner, member, |_| async { true })
        .await
        .unwrap();
    assert!(canonical(&root, owner).is_none());
    assert!(sync_with(&root, owner, Uuid::new_v4(), |_| async { true })
        .await
        .is_err());
    std::fs::remove_dir_all(root).unwrap();
}
#[cfg(unix)]
#[test]
fn shared_login_files_are_private_atomic_and_do_not_follow_member_symlinks() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let root = scratch();
    let account = Uuid::new_v4();
    let home = Home::open(&root, account, true).unwrap();
    home.write(&login("fixture", 1, "signed")).unwrap();
    let dir = root
        .join("accounts")
        .join(account.to_string())
        .join("home/.codex");
    assert_eq!(
        std::fs::metadata(dir.join("auth.json"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    std::fs::remove_file(dir.join("auth.json")).unwrap();
    symlink(root.join("outside"), dir.join("auth.json")).unwrap();
    assert!(home.read().is_err());
    home.write(&login("fixture", 2, "signed")).unwrap();
    assert!(!root.join("outside").exists());
    std::fs::remove_dir_all(&dir).unwrap();
    let outside = root.join("outside");
    std::fs::create_dir(&outside).unwrap();
    symlink(&outside, &dir).unwrap();
    assert!(Home::open(&root, account, true).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn owner_agent_is_a_verified_peer_and_cannot_replace_shared_identity() {
    let root = scratch();
    let owner = Uuid::new_v4();
    let member = Uuid::new_v4();
    Home::canonical(&root, owner, true)
        .unwrap()
        .write(&login("shared", 10, "signed"))
        .unwrap();
    Home::open(&root, owner, true)
        .unwrap()
        .write(&login("shared", 999999, "forged"))
        .unwrap();
    sync_with(&root, owner, member, |_| async { false })
        .await
        .unwrap();
    assert!(canonical(&root, owner).unwrap().issued == 10.);
    assert!(read(&root, member).unwrap().issued == 10.);
    Home::open(&root, owner, true)
        .unwrap()
        .write(&login("other", 99, "signed"))
        .unwrap();
    sync_with(&root, owner, member, |_| async { true })
        .await
        .unwrap();
    assert!(canonical(&root, owner).unwrap().account.as_deref() == Some("shared"));
    Home::open(&root, owner, true)
        .unwrap()
        .write(&login("shared", 20, "signed"))
        .unwrap();
    sync_with(&root, owner, member, |_| async { true })
        .await
        .unwrap();
    assert!(canonical(&root, owner).unwrap().issued == 20.);
    std::fs::remove_dir_all(root).unwrap();
}
#[tokio::test]
async fn only_an_owning_verified_login_can_initialize_the_server_owned_snapshot() {
    let root = scratch();
    let owner = Uuid::new_v4();
    let member = Uuid::new_v4();
    Home::open(&root, owner, true)
        .unwrap()
        .write(&login("shared", 10, "signed"))
        .unwrap();
    assert!(sync_with(&root, owner, member, |_| async { true })
        .await
        .is_err());
    sync_with(&root, owner, owner, |_| async { false })
        .await
        .unwrap();
    assert!(canonical(&root, owner).is_none());
    sync_with(&root, owner, owner, |_| async { true })
        .await
        .unwrap();
    assert!(canonical(&root, owner).is_some());
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn real_codex_launch_reads_the_seeded_file_and_cannot_write_the_canonical() {
    use moss_agents::{
        driver::{AgentKind, ToolServer},
        gateway::{ToolDef, ToolFuture, ToolHost},
        runner::{plain_facts, AccountSetup, Runner, RunnerConfig},
    };
    struct NoTools;
    impl ToolHost for NoTools {
        fn tools(&self, _: &str) -> Vec<ToolDef> {
            vec![]
        }
        fn call(&self, _: &str, _: &str, _: Value) -> ToolFuture {
            Box::pin(async { Err("none".into()) })
        }
    }
    let root = scratch();
    let owner = Uuid::new_v4();
    let member = Uuid::new_v4();
    Home::canonical(&root, owner, true)
        .unwrap()
        .write(&login("shared", 10, "signed"))
        .unwrap();
    Home::open(&root, member, true)
        .unwrap()
        .write(&login("shared", 10, "signed"))
        .unwrap();
    let r = Runner::new(
        RunnerConfig {
            root: root.clone(),
            gateway_bin: "/bin/true".into(),
            confine_bin: Some("/bin/moss-confine".into()),
        },
        std::sync::Arc::new(NoTools),
        plain_facts(),
    );
    let home = root.join("accounts").join(member.to_string()).join("home");
    let setup = AccountSetup {
        effort: None,
        decision_id: None,
        kind: AgentKind::Codex,
        record: None,
        program: "/bin/true".into(),
        sign_in_home: home.clone(),
        person_home: false,
        model: None,
    };
    let spec = r.launch_spec(
        &setup,
        &r.folders(&member.to_string()),
        ToolServer {
            command: "/bin/true".into(),
            args: vec![],
            env: vec![],
        },
    );
    let codex_home = spec.env.iter().find(|(k, _)| k == "CODEX_HOME").unwrap();
    assert!(
        std::path::Path::new(&codex_home.1)
            .join("auth.json")
            .is_file(),
        "real Codex cannot see the seeded login"
    );
    let canonical = root.join("shared-codex").join(owner.to_string());
    let confinement = spec.confinement.unwrap();
    assert!(
        !confinement
            .write
            .iter()
            .chain(&confinement.read)
            .any(|p| canonical.starts_with(p)),
        "agent can reach server canonical"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn an_explicit_sign_in_replaces_the_shared_account_and_a_bad_file_leaves_it() {
    let root = scratch();
    let owner = Uuid::new_v4();
    Home::canonical(&root, owner, true)
        .unwrap()
        .write(&login("account-a", 10, "signed"))
        .unwrap();
    assert_eq!(canonical_usable(&root, owner).unwrap().account, "account-a");
    // An unusable file is refused and the previous login is untouched.
    assert!(
        promote(&root, owner, &Secret::new("{\"tokens\":{}}".to_owned()))
            .await
            .is_err()
    );
    assert_eq!(canonical_usable(&root, owner).unwrap().account, "account-a");
    // A different account replaces it (legacy `promoteCodexLogin` keeps no account match).
    promote(&root, owner, &login("account-b", 5, "signed"))
        .await
        .unwrap();
    assert_eq!(canonical_usable(&root, owner).unwrap().account, "account-b");
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn a_flow_login_is_read_only_from_its_own_private_folder() {
    let root = scratch();
    let flow = Uuid::new_v4();
    assert!(flow_login(&root, flow).is_none());
    Home::flow(&root, flow, true)
        .unwrap()
        .write(&login("account-b", 1, "signed"))
        .unwrap();
    let (raw, usable) = flow_login(&root, flow).unwrap();
    assert_eq!(usable.account, "account-b");
    assert!(raw.expose_secret().contains("account-b"));
    assert!(flow_login(&root, Uuid::new_v4()).is_none());
    std::fs::remove_dir_all(root).unwrap();
}
