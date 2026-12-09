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
    Home::open(&root, owner, true)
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
    assert!(read(&root, owner).unwrap().issued == 20.);
    assert!(read(&root, member).unwrap().issued == 20.);
    assert!(read(&root, member)
        .unwrap()
        .raw
        .matches(read(&root, owner).unwrap().raw.expose_secret()));
    // A fabricated newer same-account JWT cannot replace the shared source, or the last
    // potentially valid refreshed copy in its own home while key verification is unavailable.
    Home::open(&root, peer, true)
        .unwrap()
        .write(&login("shared-fixture", 30, "unsigned"))
        .unwrap();
    sync_with(&root, owner, peer, |_| async { false })
        .await
        .unwrap();
    assert!(read(&root, owner).unwrap().issued == 20.);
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
    assert!(read(&root, owner).is_none());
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
