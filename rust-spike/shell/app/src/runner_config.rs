//! Writes the chat runner's per-account configuration from the person's saved AI choice.
//!
//! The choice is the account's saved model, or its first active CLI-subscription model in the
//! AI tables, read as that account so row rules apply. The runner reads
//! `<runner folder>/accounts.json` and picks up a rewrite on its next chat op.
//!
//! The file holds program/model metadata and a per-account home, with no credential. The server
//! opens the selected provider row under the requesting account, then configures that runner
//! account over its authenticated local socket. An owner receives its own credential; a shared
//! provider gives the member only a scoped local relay bearer. The provider secret stays in the
//! server for that path. Legacy parity: acp-launch-credential.ts and acp-host.ts.
use moss_agents::launch;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
    secret::SecretCipher,
};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One read-modify-write at a time, so two accounts saving together keep both entries.
static WRITE: Mutex<()> = Mutex::new(());

pub const FILE: &str = "accounts.json";

/// The agent behind a saved provider: runner kind, program name.
fn agent(acp_agent_id: &str) -> Option<(&'static str, &'static str)> {
    match acp_agent_id {
        "claude-acp" => Some(("claude", "claude")),
        "codex-acp" => Some(("codex", "codex")),
        "opencode" => Some(("opencode", "opencode")),
        id => Some(("acp", launch::built_in_program(id)?)),
    }
}

/// Names of the installed agents Moss starts over ACP and has no sign-in for.
pub fn new_agents(runner: &Path, home: Option<&Path>) -> Vec<String> {
    launch::built_in_ids()
        .filter(|id| *id != launch::OPENCODE)
        .filter_map(launch::built_in)
        .filter(|record| {
            launch::built_in_program(&record.id)
                .is_some_and(|name| find_program(runner, name, home).is_some())
        })
        .map(|record| record.name)
        .collect()
}

/// The launch record the runner needs for an agent it has no driver of its own for.
fn launch_record(choice: &Choice, program: &Path) -> Option<launch::LaunchRecord> {
    let id = launch::built_in_ids()
        .find(|id| launch::built_in_program(id) == Some(choice.program_name))?;
    launch::found(id, program)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Choice {
    pub kind: &'static str,
    pub program_name: &'static str,
    pub model: Option<String>,
    pub provider: Option<uuid::Uuid>,
    pub shared: bool,
    /// Chat can run this entry now. False for an entry that only names its agent.
    pub ready: bool,
}

/// One saved chat entry, as the chat runner and the model picker see it.
pub(crate) struct Entry<'a> {
    pub agent: Option<&'a str>,
    pub kind: &'a str,
    pub auth: &'a str,
    pub stored: &'a Value,
    pub owner: uuid::Uuid,
}

/// Whether chat can run this entry now. An agent sign-in counts only with a real token, because
/// imported rows carry a marker with none. Codex keeps its login in the shared file.
pub(crate) fn ready(entry: &Entry, runner: Option<&Path>, cipher: Option<&SecretCipher>) -> bool {
    let compatible = entry.kind == "openai-compatible";
    let id = entry.agent.or(compatible.then_some("opencode"));
    if !(entry.auth == "cli" || compatible) || id.and_then(agent).is_none() {
        return false;
    }
    if id == Some("codex-acp") {
        return runner.is_some_and(|root| {
            crate::codex_shared::canonical_usable(root, entry.owner).is_some()
        });
    }
    !crate::runner_credential::needs_sign_in(entry.auth, entry.stored, cipher)
}

/// Ready entries first, each group in saved order. An unready entry stays in the list, so a lone
/// one still names the agent and its failure can ask for a fresh sign-in.
fn prefer_ready<T>(rows: impl IntoIterator<Item = T>, ready: impl Fn(&T) -> bool) -> Vec<T> {
    let (mut first, rest): (Vec<T>, Vec<T>) = rows.into_iter().partition(|row| ready(row));
    first.extend(rest);
    first
}

/// The account's chat agent, including administrator-shared providers visible under RLS.
/// A shared choice uses the server relay; it never grants the member its owner's credential.
/// An entry chat can run now wins over one that only names an agent.
pub async fn read_choice(
    db: &Database,
    access: &AccessContext,
    runner: Option<&Path>,
) -> Option<Choice> {
    let cx = DataContext::open(db, access).await.ok()?;
    let rows = cx
        .db()
        .query(
            "SELECT COALESCE(p.acp_agent_id, CASE WHEN p.provider_kind='openai-compatible' THEN 'opencode' END), \
                    (SELECT m.provider_model_id FROM app.ai_configured_models m \
                      WHERE m.provider_config_id = p.id AND m.status = 'active' AND 'chat'=ANY(m.capabilities) \
                        AND (pin.model IS NULL OR m.id::text = pin.model) \
                      ORDER BY m.created_at, m.id LIMIT 1), p.id, p.owner_user_id <> app.current_actor_user_id(), \
                    p.provider_kind::text, p.auth_method, p.encrypted_credential, p.owner_user_id \
             FROM app.ai_provider_configs p \
             CROSS JOIN (SELECT COALESCE( \
                  (SELECT value_json #>> '{}' FROM app.preferences WHERE owner_user_id = app.current_actor_user_id() AND key = 'ai.admin_pinned_model_id'), \
                  CASE WHEN (SELECT value_json #>> '{}' FROM app.preferences WHERE owner_user_id = app.current_actor_user_id() AND key = 'ai.admin_pinned_provider_id') IS NULL \
                    AND EXISTS (SELECT 1 FROM app.instance_settings WHERE key=$2 AND value->'value'='true'::jsonb) \
                    THEN (SELECT selected.id::text FROM app.ai_configured_models selected \
                      JOIN app.ai_provider_configs source ON source.id=selected.provider_config_id \
                      WHERE selected.id::text=(SELECT value_json #>> '{}' FROM app.preferences WHERE owner_user_id=app.current_actor_user_id() AND key=$1) \
                        AND selected.status='active' AND source.status='active' AND source.purpose='assistant' \
                        AND selected.allow_user_override AND 'chat'=ANY(selected.capabilities)) END) AS model) pin \
             WHERE (p.auth_method = 'cli' OR p.provider_kind='openai-compatible') AND p.status = 'active' AND p.purpose = 'assistant' \
               AND p.id::text = COALESCE((SELECT value_json #>> '{}' FROM app.preferences \
                   WHERE owner_user_id = app.current_actor_user_id() AND key = 'ai.admin_pinned_provider_id'), p.id::text) \
               AND (pin.model IS NULL OR EXISTS (SELECT 1 FROM app.ai_configured_models m \
                    WHERE m.provider_config_id = p.id AND m.status = 'active' AND 'chat'=ANY(m.capabilities) \
                      AND m.id::text = pin.model AND 'chat' = ANY(m.capabilities))) \
             ORDER BY (p.owner_user_id = app.current_actor_user_id()) DESC, p.is_instance_default DESC, (p.auth_method='cli') DESC, p.updated_at DESC, p.id",
            &[&crate::ai_settings::MODEL_KEY, &crate::ai_settings::OVERRIDE_KEY],
        )
        .await
        .ok()?;
    let cipher = runner.and_then(|root| crate::runner_credential::cipher(root).ok());
    let rows = rows.iter().map(|row| {
        let stored: Value = row.get(6);
        let entry = Entry {
            agent: row.get(0),
            kind: row.get(4),
            auth: row.get(5),
            stored: &stored,
            owner: row.get(7),
        };
        (ready(&entry, runner, cipher.as_ref()), row)
    });
    prefer_ready(rows, |(ready, _)| *ready)
        .into_iter()
        .find_map(|(ready, row)| {
            let (kind, program_name) = agent(&row.get::<_, Option<String>>(0)?)?;
            let model = row.get::<_, Option<String>>(1)?;
            Some(Choice {
                kind,
                program_name,
                model: Some(model),
                provider: Some(row.get(2)),
                shared: row.get(3),
                ready,
            })
        })
}

/// File names an agent program can have. Windows cannot start a bare name, so its installs are
/// `.exe` or `.cmd` (an npm shim).
fn program_names(name: &str, windows: bool) -> Vec<String> {
    let mut names = vec![name.to_string()];
    if windows {
        names.extend([format!("{name}.exe"), format!("{name}.cmd")]);
    }
    names
}

/// Where an agent program is found. The instance's own folder comes first, then the usual
/// places a person installs a command-line agent.
/// The person's own home folder, where they may have installed an agent themselves.
pub fn person_home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

pub fn find_program(runner: &Path, name: &str, home: Option<&Path>) -> Option<PathBuf> {
    find_program_on(runner, name, home, cfg!(windows))
}

fn find_program_on(
    runner: &Path,
    name: &str,
    home: Option<&Path>,
    windows: bool,
) -> Option<PathBuf> {
    let mut places = vec![runner.join("programs")];
    places.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    if let Some(home) = home {
        places.extend([
            home.join(".local/bin"),
            home.join(".npm-global/bin"),
            home.join(".opencode/bin"),
        ]);
        if windows {
            places.push(home.join("AppData/Roaming/npm"));
        }
    }
    let names = program_names(name, windows);
    places
        .into_iter()
        .flat_map(|p| names.iter().map(move |n| p.join(n)))
        .find(|p| p.is_file())
}

/// Sets or removes one account's entry. Returns true when the file changed.
pub fn apply(
    runner: &Path,
    account: &str,
    choice: Option<(&Choice, &Path)>,
) -> std::io::Result<bool> {
    let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let path = runner.join(FILE);
    let mut accounts: Map<String, Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("accounts").and_then(|a| a.as_object().cloned()))
        .unwrap_or_default();
    let before = accounts.get(account).cloned();
    match choice {
        Some((choice, program)) => {
            let home = runner.join("accounts").join(account).join("home");
            make_private_dir(&home)?;
            let mut entry = json!({
                "kind": choice.kind,
                "program": program,
                "sign_in_home": home,
                "person_home": false,
                "model": choice.model,
            });
            if choice.kind == "acp" {
                entry["record"] = json!(launch_record(choice, program));
            }
            accounts.insert(account.to_string(), entry);
        }
        None => {
            accounts.remove(account);
        }
    }
    if accounts.get(account) == before.as_ref() && path.exists() {
        return Ok(false);
    }
    let text = serde_json::to_vec_pretty(&json!({ "accounts": accounts }))?;
    write_private(&path, &text)?;
    Ok(true)
}

/// Brings one account's runner entry in line with its saved choice. Nothing is written when
/// there is no runner folder or the choice has not changed.
pub async fn sync(db: &Database, runner: &Path, access: &AccessContext) -> bool {
    let account = access.actor_user_id().to_string();
    let choice = read_choice(db, access, Some(runner)).await;
    let home = person_home();
    if choice.as_ref().is_some_and(|c| {
        c.kind == "opencode" && find_program(runner, c.program_name, home.as_deref()).is_none()
    }) {
        let can_install = match DataContext::open(db, access).await {
            Ok(cx) => cx
                .db()
                .query_one("SELECT app.current_actor_is_admin()", &[])
                .await
                .is_ok_and(|row| row.get::<_, bool>(0)),
            Err(_) => false,
        };
        if !can_install
            || crate::agent_catalog::install_compatible(runner)
                .await
                .is_err()
        {
            let _ = apply(runner, &account, None);
            return false;
        }
    }
    let found = choice
        .as_ref()
        .and_then(|c| find_program(runner, c.program_name, home.as_deref()).map(|p| (c, p)));
    let result = match &found {
        Some((choice, program)) => apply(runner, &account, Some((choice, program))),
        None => apply(runner, &account, None),
    };
    if result.is_err() {
        eprintln!("moss-server: could not write the chat runner's configuration");
        return false;
    }
    if let Some(choice) = choice.as_ref() {
        if crate::runner_credential::sync(db, runner, access, choice)
            .await
            .is_err()
        {
            eprintln!("moss-server: could not configure the agent credential");
            let _ = apply(runner, &account, None);
            return false;
        }
    }
    true
}

pub async fn failure_message(db: &Database, root: &Path, access: &AccessContext) -> &'static str {
    if let Some(choice) = read_choice(db, access, Some(root)).await {
        if choice.kind == "codex" {
            return if choice.shared {
                "Ask an administrator to reconnect Codex in AI settings, then try again."
            } else {
                "Sign in to Codex again in AI settings, then try again."
            };
        }
        if let (Some(provider), Ok(cx)) = (choice.provider, DataContext::open(db, access).await) {
            let imported = cx.db().query_opt("SELECT encrypted_credential,auth_method FROM app.ai_provider_configs WHERE id=$1", &[&provider]).await.ok().flatten().is_some_and(|row| {
                crate::runner_credential::needs_sign_in(&row.get::<_,String>(1), &row.get(0), crate::runner_credential::cipher(root).ok().as_ref())
            });
            if imported {
                return if choice.shared {
                    "Ask an administrator to reconnect this chat agent in AI settings, then try again."
                } else {
                    "Sign in to this chat agent again in AI settings, then try again."
                };
            }
        }
    }
    "The agent could not be connected. Check AI settings and try again."
}

/// Creates `<runner>/accounts/<id>/home` and makes it and the two folders above it owner-only.
pub(crate) fn make_private_dir(home: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(home)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let accounts = home.parent().and_then(Path::parent);
        for dir in [Some(home), home.parent(), accounts].into_iter().flatten() {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let temporary = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&temporary);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("moss runner config {}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn choice(model: &str) -> Choice {
        Choice {
            kind: "claude",
            program_name: "claude",
            model: Some(model.into()),
            provider: None,
            shared: false,
            ready: true,
        }
    }

    #[test]
    fn known_agents_map_and_unknown_ones_do_not() {
        assert_eq!(agent("claude-acp"), Some(("claude", "claude")));
        assert_eq!(agent("codex-acp"), Some(("codex", "codex")));
        assert_eq!(agent("opencode"), Some(("opencode", "opencode")));
        assert_eq!(agent("goose"), Some(("acp", "goose")));
        assert_eq!(agent("muse-code"), Some(("acp", "muse")));
        assert_eq!(agent("gemini"), Some(("acp", "gemini")));
        assert_eq!(agent("antigravity-acp"), None);
    }

    #[test]
    fn an_entry_is_written_changed_and_removed_per_account() {
        let dir = scratch();
        let program = dir.join("claude");
        assert!(apply(&dir, "alice", Some((&choice("m1"), &program))).unwrap());
        assert!(
            !apply(&dir, "alice", Some((&choice("m1"), &program))).unwrap(),
            "same choice writes nothing"
        );
        assert!(apply(&dir, "bob", Some((&choice("m2"), &program))).unwrap());
        assert!(apply(&dir, "alice", Some((&choice("m3"), &program))).unwrap());
        let file: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(FILE)).unwrap()).unwrap();
        assert_eq!(file["accounts"]["alice"]["model"], "m3");
        assert_eq!(
            file["accounts"]["bob"]["model"], "m2",
            "one account's save keeps the other's entry"
        );
        assert_ne!(
            file["accounts"]["alice"]["sign_in_home"],
            file["accounts"]["bob"]["sign_in_home"]
        );
        assert!(apply(&dir, "alice", None).unwrap());
        let file: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(FILE)).unwrap()).unwrap();
        assert!(file["accounts"].get("alice").is_none() && file["accounts"].get("bob").is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_file_and_the_sign_in_folders_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch();
        apply(&dir, "alice", Some((&choice("m"), &dir.join("claude")))).unwrap();
        let mode = |p: PathBuf| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(dir.join(FILE)), 0o600);
        assert_eq!(mode(dir.join("accounts")), 0o700);
        assert_eq!(mode(dir.join("accounts/alice")), 0o700);
        assert_eq!(mode(dir.join("accounts/alice/home")), 0o700);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_acp_entry_carries_its_launch_record() {
        let root = scratch();
        let choice = Choice {
            kind: "acp",
            program_name: "muse",
            model: None,
            provider: None,
            shared: false,
            ready: true,
        };
        apply(&root, "a", Some((&choice, Path::new("/opt/muse")))).unwrap();
        let text = std::fs::read_to_string(root.join(FILE)).unwrap();
        let entry = &serde_json::from_str::<Value>(&text).unwrap()["accounts"]["a"];
        assert_eq!(entry["record"]["id"], "muse-code");
        assert_eq!(entry["record"]["args"], json!(["acp"]));
        assert_eq!(entry["record"]["source"], "built_in");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_new_agent_list_names_what_is_installed() {
        let root = scratch();
        let programs = root.join("programs");
        std::fs::create_dir(&programs).unwrap();
        for name in ["goose", "muse", "opencode"] {
            std::fs::write(programs.join(name), "").unwrap();
        }
        let names = new_agents(&root, None);
        assert!(names.contains(&"goose".into()) && names.contains(&"Muse Code".into()));
        assert!(!names.contains(&"OpenCode".into()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_entry_holds_only_the_five_known_fields() {
        let dir = scratch();
        apply(&dir, "alice", Some((&choice("m"), &dir.join("claude")))).unwrap();
        let file: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(FILE)).unwrap()).unwrap();
        let mut keys: Vec<_> = file["accounts"]["alice"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            ["kind", "model", "person_home", "program", "sign_in_home"]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_instance_programs_folder_is_searched_first() {
        let dir = scratch();
        std::fs::create_dir_all(dir.join("programs")).unwrap();
        std::fs::write(dir.join("programs/zzz-agent"), b"x").unwrap();
        assert_eq!(
            find_program(&dir, "zzz-agent", None),
            Some(dir.join("programs/zzz-agent"))
        );
        assert_eq!(find_program(&dir, "no-such-agent-here", None), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn windows_finds_exe_and_cmd_installs_and_linux_does_not() {
        let dir = scratch();
        let home = dir.join("home");
        std::fs::create_dir_all(dir.join("programs")).unwrap();
        std::fs::create_dir_all(home.join("AppData/Roaming/npm")).unwrap();
        std::fs::write(dir.join("programs/zzz-agent.cmd"), b"x").unwrap();
        std::fs::write(home.join("AppData/Roaming/npm/zzz-npm.cmd"), b"x").unwrap();
        assert_eq!(
            find_program_on(&dir, "zzz-agent", None, true),
            Some(dir.join("programs/zzz-agent.cmd"))
        );
        assert_eq!(
            find_program_on(&dir, "zzz-npm", Some(&home), true),
            Some(home.join("AppData/Roaming/npm/zzz-npm.cmd"))
        );
        assert_eq!(find_program_on(&dir, "zzz-agent", None, false), None);
        assert_eq!(find_program_on(&dir, "zzz-npm", Some(&home), false), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chat_prefers_the_signed_in_entry_over_an_imported_default() {
        let order = prefer_ready(["imported default", "signed in"], |row| *row == "signed in");
        assert_eq!(order, ["signed in", "imported default"]);
        let order = prefer_ready(["imported only"], |_| false);
        assert_eq!(
            order,
            ["imported only"],
            "a lone unready entry still names the agent"
        );
    }

    #[test]
    fn only_entries_chat_can_run_now_are_ready() {
        use safety_core::secret::{Secret, SecretFields};
        let env = crate::modules::ai_keyring_env(&"42".repeat(32));
        let cipher = SecretCipher::ai(&env).unwrap();
        let keys = portability::secrets::resolve_keyring(
            "JARVIS_AI_SECRET_KEY",
            "JARVIS_AI_SECRET_KEY_ID",
            "JARVIS_AI_SECRET_KEYS",
            "jarv1s-development-ai-secret",
            &env,
        )
        .unwrap();
        let marker = portability::secrets::JsonSecretCipher::new(keys, "AI credential")
            .encrypt_json(json!({"cli":true}).as_object().unwrap());
        let token =
            cipher.seal(&SecretFields::new().with("apiKey", Secret::new("synthetic-token")));
        let owner = uuid::Uuid::new_v4();
        let entry = |agent, kind, auth, stored| Entry {
            agent,
            kind,
            auth,
            stored,
            owner,
        };
        let check = |e: Entry| ready(&e, None, Some(&cipher));
        assert!(check(entry(Some("claude-acp"), "anthropic", "cli", &token)));
        assert!(
            !check(entry(Some("claude-acp"), "anthropic", "cli", &marker)),
            "imported marker"
        );
        assert!(!check(entry(
            Some("opencode"),
            "openai-compatible",
            "cli",
            &marker
        )));
        assert!(check(entry(None, "openai-compatible", "api_key", &token)));
        assert!(
            !check(entry(Some("antigravity-acp"), "google", "cli", &token)),
            "no chat agent"
        );
        assert!(
            !check(entry(None, "system-one", "api_key", &token)),
            "no chat agent"
        );
        assert!(
            !check(entry(Some("codex-acp"), "openai-compatible", "cli", &token)),
            "no runner"
        );
    }
}
