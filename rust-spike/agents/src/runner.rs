//! The runner: one agent process per account, each in its own folders.
//!
//! The runner owns every agent. For each account it makes a private folder tree, starts that
//! account's agent with a launch environment built from nothing, confines it to that tree where
//! the OS allows, and gives it a Moss tool gateway with a fresh lease. Permission asks that the
//! policy cannot settle become approval cards for whoever is driving the current turn.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::Value;

use crate::approvals::CallFacts;
use crate::confine::{Confinement, SYSTEM_READ, SYSTEM_WRITE};
use crate::driver::*;
use crate::gateway::{CallFactsFn, Confirm, Confirmation, GatewayHost, ToolDef, ToolHost};
use crate::launch::{valid_agent_id, LaunchRecord};
use crate::policy;
use crate::session::AgentSession;
use crate::turn_tools::TurnTools;

/// How one account's agent is set up.
#[derive(Debug, Clone)]
pub struct AccountSetup {
    pub kind: AgentKind,
    /// How to start an ACP agent. `None` for Claude and Codex.
    pub record: Option<LaunchRecord>,
    /// The agent's native program.
    pub program: PathBuf,
    /// Where the agent finds its own sign-in. The agent can write it, so no two accounts may
    /// share one, and it must not hold the Moss data folder.
    pub sign_in_home: PathBuf,
    /// Allows the person's own home folder as the sign-in folder. The agent can then write
    /// files that run at login, so confinement is no boundary for that launch.
    pub person_home: bool,
    /// Leave empty to use the model the person set up in the agent.
    pub model: Option<String>,
    /// Effort chosen by the model router for this account's launches.
    pub effort: Option<EffortLevel>,
    /// Router decision receipt id linked to this account's launches.
    pub decision_id: Option<uuid::Uuid>,
}

#[derive(Debug, Clone)]
pub struct RunnerConfig {
    /// Holds `accounts/<id>/`. Nothing else of Moss's lives under it.
    pub root: PathBuf,
    pub gateway_bin: PathBuf,
    /// `None` runs agents unconfined. Only for systems that cannot confine yet.
    pub confine_bin: Option<PathBuf>,
}

/// Tools and conversation lifecycle for one bridged turn.
#[derive(Default)]
pub struct TurnOptions {
    pub tools: Vec<ToolDef>,
    pub bridge: Option<Arc<dyn ToolHost>>,
    pub fresh_conversation: bool,
    pub instructions: Option<String>,
}

/// One account's private folders.
#[derive(Debug, Clone, Serialize)]
pub struct AccountFolders {
    /// The agent's working folder.
    pub work: PathBuf,
    /// Moss-owned agent settings, so the person's other tool servers never load.
    pub agent_home: PathBuf,
    /// Sockets.
    pub run: PathBuf,
}

/// Who raised the ask. `moss` is a module tool through the gateway, `agent` is the agent's own
/// permission request.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ApprovalSource {
    Moss,
    Agent,
}

/// An approval card: the runner asks, the app shows it, the person answers.
#[derive(Debug, Clone, Serialize)]
pub struct ApprovalCard {
    pub source: ApprovalSource,
    pub tool: String,
    pub title: String,
    pub input: Value,
    /// The reported delete is the only reason for this card, so the person's delete switch may
    /// answer it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub delete_only: bool,
    /// Set when Moss cannot say what the agent's tool does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unknown: Option<UnknownTool>,
}

/// What the agent reported about a tool Moss does not know.
#[derive(Debug, Clone, Serialize)]
pub struct UnknownTool {
    /// The agent's display name.
    pub agent: String,
    /// The protocol's tool type.
    pub kind: Option<String>,
    pub files: Vec<String>,
    pub command: Option<String>,
}

pub type ApprovalFuture = std::pin::Pin<Box<dyn std::future::Future<Output = Confirmation> + Send>>;
pub type AskPerson = Arc<dyn Fn(ApprovalCard) -> ApprovalFuture + Send + Sync>;

/// The names of the Moss tools an agent holds right now.
type MossNames = Arc<dyn Fn() -> Vec<String> + Send + Sync>;

/// Who answers approval cards during the current turn. Empty between turns, so a late ask
/// is refused.
type Slot = Arc<Mutex<Option<AskPerson>>>;

/// Starts at most once, without holding the account list while the agent starts.
type StartCell = Arc<tokio::sync::OnceCell<Arc<tokio::sync::Mutex<Account>>>>;

struct Account {
    session: AgentSession,
    _gateway: GatewayHost,
    slot: Slot,
    tools: Arc<TurnTools>,
    /// Digest of the standing instructions this session last received. Changed instructions
    /// are sent again on the next turn.
    instructions_sent: Option<String>,
}

pub struct Runner {
    cfg: RunnerConfig,
    tools: Arc<dyn ToolHost>,
    facts: CallFactsFn,
    accounts: Mutex<HashMap<String, StartCell>>,
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Which account holds each sign-in home.
    sign_ins: Mutex<HashMap<PathBuf, String>>,
    credentials: Mutex<HashMap<String, Arc<crate::credential::Credential>>>,
}

#[derive(Debug, thiserror::Error)]
pub enum RunnerError {
    #[error("account ids are 1-64 lowercase letters, digits, - or _")]
    BadAccount,
    #[error("could not prepare the account folders: {0}")]
    Folders(std::io::Error),
    #[error("the Moss data folder must not sit inside a system folder every agent can reach")]
    RootExposed,
    #[error(
        "an agent's sign-in folder must not hold the Moss data folder or another account's folders"
    )]
    SignInOverlap,
    #[error("another account already uses this sign-in folder")]
    SignInShared,
    #[error("the sign-in folder is or holds the person's home, or sits in it outside this account's Moss folder; the agent could escape confinement")]
    PersonHome,
    #[error("the agent's launch record is missing or its id is not usable")]
    BadRecord,
    #[error("the agent asks to read a folder that is or holds the person's home or Moss's account folders")]
    ReadableExposes,
    #[error(transparent)]
    Agent(#[from] AgentError),
}

impl RunnerError {
    /// The system's name for a folder failure (for example PermissionDenied). It carries no path.
    pub fn io_kind(&self) -> Option<std::io::ErrorKind> {
        match self {
            RunnerError::Folders(e) => Some(e.kind()),
            _ => None,
        }
    }

    /// A fixed name for the failure, safe to log because it never carries agent output or paths.
    pub fn kind(&self) -> &'static str {
        match self {
            RunnerError::BadAccount => "bad-account",
            RunnerError::Folders(_) => "folders",
            RunnerError::RootExposed => "root-exposed",
            RunnerError::SignInOverlap => "sign-in-overlap",
            RunnerError::SignInShared => "sign-in-shared",
            RunnerError::PersonHome => "person-home",
            RunnerError::BadRecord => "bad-record",
            RunnerError::ReadableExposes => "readable-exposes",
            RunnerError::Agent(AgentError::Launch(_)) => "agent-launch",
            RunnerError::Agent(AgentError::Protocol(_)) => "agent-protocol",
            RunnerError::Agent(AgentError::Rpc(_)) => "agent-refused",
            RunnerError::Agent(AgentError::Exited(_)) => "agent-exited",
            RunnerError::Agent(AgentError::Timeout(_)) => "agent-timeout",
            RunnerError::Agent(AgentError::NotSignedIn(_)) => "agent-not-signed-in",
        }
    }
}

/// True when `sign_in` is the person's home, holds it, or sits anywhere in it outside the
/// account's own tree. Any such folder can hold files the person's unconfined programs run later.
pub fn touches_person_home(sign_in: &Path, person: &Path, account_tree: &Path) -> bool {
    person.starts_with(sign_in)
        || (sign_in.starts_with(person) && !sign_in.starts_with(account_tree))
}

/// What a Windows program needs to start at all. The agent still inherits nothing else, so a
/// database address or sign-in secret in the runner's own environment never reaches it.
#[cfg(windows)]
pub fn windows_environment(home: &str, run: &Path, program: &Path) -> Vec<(String, String)> {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut path = format!(r"{root}\System32;{root}");
    if let Some(dir) = program.parent() {
        path = format!("{};{path}", dir.display());
    }
    let run = run.to_string_lossy().into_owned();
    vec![
        ("PATH".into(), path),
        ("SystemRoot".into(), root.clone()),
        ("windir".into(), root.clone()),
        ("ComSpec".into(), format!(r"{root}\System32\cmd.exe")),
        ("PATHEXT".into(), ".COM;.EXE;.BAT;.CMD".into()),
        ("USERPROFILE".into(), home.to_owned()),
        ("APPDATA".into(), format!(r"{home}\AppData\Roaming")),
        ("LOCALAPPDATA".into(), format!(r"{home}\AppData\Local")),
        ("TEMP".into(), run.clone()),
        ("TMP".into(), run),
    ]
}

/// Creates `dir` if needed and closes it to other users.
fn create_private(dir: &Path) -> Result<(), RunnerError> {
    std::fs::create_dir_all(dir).map_err(RunnerError::Folders)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(RunnerError::Folders)?;
    }
    Ok(())
}

/// Account ids become folder names, so only plain characters pass.
pub fn valid_account(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

impl Runner {
    pub fn new(cfg: RunnerConfig, tools: Arc<dyn ToolHost>, facts: CallFactsFn) -> Self {
        Self {
            cfg,
            tools,
            facts,
            accounts: Default::default(),
            turns: Default::default(),
            sign_ins: Default::default(),
            credentials: Default::default(),
        }
    }

    /// Whether the agents this runner starts have local sockets closed. It takes both a launcher
    /// and a kernel that accepts the filter.
    pub fn closes_local_sockets(&self) -> bool {
        self.cfg.confine_bin.is_some() && crate::local_sockets::supported()
    }

    pub fn folders(&self, account: &str) -> AccountFolders {
        let base = self.cfg.root.join("accounts").join(account);
        AccountFolders {
            work: base.join("work"),
            agent_home: base.join("agent-home"),
            run: base.join("run"),
        }
    }

    /// A folder that reaches `run` and is short enough to hold a unix socket. Unix socket paths
    /// stop at about 100 bytes, which a deep data folder plus an account id exceeds, so a long
    /// path gets a short symlink under the runner root, or under a private per-user folder when the
    /// runner root itself is too deep.
    fn socket_dir(&self, account: &str, run: &Path) -> std::io::Result<PathBuf> {
        // Loopback listeners have no path, so any depth works there.
        // Room for the longest socket name, "/gw-<12 chars>.sock".
        if crate::ipc::loopback() || run.as_os_str().len() + 20 <= 100 {
            return Ok(run.to_path_buf());
        }
        let mut hash = 0xcbf29ce484222325u64;
        for byte in self
            .cfg
            .root
            .as_os_str()
            .as_encoded_bytes()
            .iter()
            .chain(account.as_bytes())
        {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
        }
        let name = format!("{:08x}", hash & 0xffff_ffff);
        let inside = self.cfg.root.join("s");
        if inside.join(&name).as_os_str().len() + 20 <= 100 {
            return Self::link_to(&inside, &name, run);
        }
        // A deep data folder cannot hold a socket path. A short folder that only this user can
        // open can. The per-user runtime folder is preferred; the temp folder is the fallback.
        #[cfg(unix)]
        {
            let base = std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute() && p.is_dir())
                .unwrap_or_else(std::env::temp_dir);
            let short = Self::private_dir(&base.join("moss-s"))?;
            return Self::link_to(&short, &name, run);
        }
        #[allow(unreachable_code)]
        Err(std::io::Error::other(
            "the Moss data folder is too deep for the chat runner's sockets",
        ))
    }

    /// Creates `dir` for this user alone. A folder that already exists must be a real folder
    /// owned by this user with no group or world access, or the call fails.
    #[cfg(unix)]
    fn private_dir(dir: &Path) -> std::io::Result<PathBuf> {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt};
        match std::fs::DirBuilder::new().mode(0o700).create(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        let meta = std::fs::symlink_metadata(dir)?;
        if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the short socket folder is not private to this user",
            ));
        }
        Ok(dir.to_path_buf())
    }

    /// Points `dir/name` at `run`, replacing any stale link, and returns the link.
    #[cfg(unix)]
    fn link_to(dir: &Path, name: &str, run: &Path) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let link = dir.join(name);
        if std::fs::read_link(&link).ok().as_deref() != Some(run) {
            let temporary = dir.join(format!(".{name}.{}", std::process::id()));
            let _ = std::fs::remove_file(&temporary);
            std::os::unix::fs::symlink(run, &temporary)?;
            std::fs::rename(&temporary, &link)?;
        }
        Ok(link)
    }
    #[cfg(not(unix))]
    fn link_to(_: &Path, _: &str, _: &Path) -> std::io::Result<PathBuf> {
        Err(std::io::Error::other("unix sockets are not available here"))
    }

    /// Fills in what the runner decides for itself. An agent that is new to Moss gets its own
    /// home folder under the account, whatever the account file says. Claude, Codex and OpenCode
    /// keep the folder that already holds their sign-in.
    pub fn settled(
        &self,
        account: &str,
        setup: &AccountSetup,
    ) -> Result<AccountSetup, RunnerError> {
        let mut setup = setup.clone();
        if setup.kind != AgentKind::Acp {
            return Ok(setup);
        }
        let record = setup.record.as_ref().ok_or(RunnerError::BadRecord)?;
        if !valid_account(account) {
            return Err(RunnerError::BadAccount);
        }
        if !valid_agent_id(&record.id) {
            return Err(RunnerError::BadRecord);
        }
        if !record.is_opencode() {
            let home = self.agent_folder(account, &record.id).join("home");
            create_private(&home)?;
            setup.sign_in_home = home;
            setup.person_home = false;
        }
        Ok(setup)
    }

    /// Holds one agent's home and what Moss records about it.
    fn agent_folder(&self, account: &str, agent: &str) -> PathBuf {
        self.cfg
            .root
            .join("accounts")
            .join(account)
            .join("agents")
            .join(agent)
    }

    /// Refuses a launch whose readable folders would open more than the program. A new agent's
    /// program folder is checked the same way.
    fn check_readable(&self, root: &Path, setup: &AccountSetup) -> Result<(), RunnerError> {
        let Some(record) = &setup.record else {
            return Ok(());
        };
        let person = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .and_then(|h| std::fs::canonicalize(h).ok());
        let mut folders = record.readable.clone();
        if !record.is_opencode() {
            folders.extend(crate::confine::program_folder(&setup.program));
        }
        for folder in folders {
            let folder = std::fs::canonicalize(folder).map_err(RunnerError::Folders)?;
            // Programs Moss installed live under the root, apart from every account.
            let installed = ["programs", "runtimes"]
                .iter()
                .any(|d| folder.starts_with(root.join(d)));
            let holds_home = person.as_ref().is_some_and(|p| p.starts_with(&folder));
            let holds_accounts = root.starts_with(&folder);
            if holds_home || holds_accounts || (folder.starts_with(root) && !installed) {
                return Err(RunnerError::ReadableExposes);
            }
        }
        Ok(())
    }

    fn prepare(&self, account: &str, setup: &AccountSetup) -> Result<AccountFolders, RunnerError> {
        if !valid_account(account) {
            return Err(RunnerError::BadAccount);
        }
        std::fs::create_dir_all(&self.cfg.root).map_err(RunnerError::Folders)?;
        let root = std::fs::canonicalize(&self.cfg.root).map_err(RunnerError::Folders)?;
        if SYSTEM_READ
            .iter()
            .chain(SYSTEM_WRITE)
            .chain(["/tmp", "/dev"].iter())
            .any(|s| root.starts_with(s))
        {
            return Err(RunnerError::RootExposed);
        }
        let home = std::fs::canonicalize(&setup.sign_in_home).map_err(RunnerError::Folders)?;
        if !setup.person_home {
            // Without a resolvable home the check cannot be made, so the launch is refused.
            let person = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .and_then(|h| std::fs::canonicalize(h).ok())
                .ok_or(RunnerError::PersonHome)?;
            if touches_person_home(&home, &person, &root.join("accounts").join(account)) {
                return Err(RunnerError::PersonHome);
            }
        }
        if root.starts_with(&home)
            || (home.starts_with(&root) && !home.starts_with(root.join("accounts").join(account)))
        {
            return Err(RunnerError::SignInOverlap);
        }
        self.check_readable(&root, setup)?;
        {
            let mut taken = self.sign_ins.lock().unwrap();
            let clash = taken.iter().any(|(h, owner)| {
                owner != account && (h.starts_with(&home) || home.starts_with(h))
            });
            if clash {
                return Err(RunnerError::SignInShared);
            }
            taken.insert(home, account.to_string());
        }
        let f = self.folders(account);
        let base = f.work.parent().expect("account folder").to_path_buf();
        for d in [&f.work, &f.agent_home, &f.run, &base] {
            create_private(d)?;
        }
        if setup.record.as_ref().is_some_and(LaunchRecord::is_opencode) {
            let mark = |folder: &Path| {
                crate::opencode_folder::mark_installed(folder).map_err(RunnerError::Folders)
            };
            mark(&f.agent_home.join("opencode"))?;

            // OpenCode also loads this folder when it exists. A person's own copy is theirs.
            let in_home = setup.sign_in_home.join(".opencode");
            if !setup.person_home && in_home.is_dir() {
                mark(&in_home)?;
            }
        }
        Ok(f)
    }

    /// The launch for one account. Public so tests can check exactly what an agent receives.
    pub fn launch_spec(
        &self,
        setup: &AccountSetup,
        f: &AccountFolders,
        tools: ToolServer,
    ) -> LaunchSpec {
        let home = setup.sign_in_home.to_string_lossy().into_owned();
        // The record's settings come first, so Moss's own win over them.
        let mut env = setup
            .record
            .as_ref()
            .map_or_else(Vec::new, |r| r.env.clone());
        env.extend([
            ("HOME".to_string(), home.clone()),
            (
                "PATH".to_string(),
                "/usr/local/bin:/usr/bin:/bin".to_string(),
            ),
            ("LANG".to_string(), "C.UTF-8".to_string()),
            ("TERM".to_string(), "dumb".to_string()),
            ("NO_COLOR".to_string(), "1".to_string()),
            ("TMPDIR".to_string(), f.run.to_string_lossy().into_owned()),
        ]);
        #[cfg(windows)]
        env.extend(windows_environment(&home, &f.run, &setup.program));
        let agent_home = f.agent_home.to_string_lossy().into_owned();
        match setup.kind {
            AgentKind::Codex => env.push((
                "CODEX_HOME".into(),
                setup
                    .sign_in_home
                    .join(".codex")
                    .to_string_lossy()
                    .into_owned(),
            )),
            AgentKind::Acp if setup.record.as_ref().is_some_and(LaunchRecord::is_opencode) => {
                env.push(("XDG_CONFIG_HOME".into(), agent_home));
                env.push(("XDG_DATA_HOME".into(), format!("{home}/.local/share")));
                // Without this OpenCode loads, and installs into, every `.opencode` folder from the
                // work folder up to the disk root.
                env.push(("OPENCODE_DISABLE_PROJECT_CONFIG".into(), "true".into()));
                // Every OpenCode launch, signed in by CLI or by Moss's provider config, asks
                // before it runs shell commands, changes files or uses the web.
                crate::opencode_config::ensure_permission_ask(&mut env);
            }
            // Claude is kept to Moss's settings by its launch flags. A new agent's settings live
            // in its own home.
            AgentKind::Claude | AgentKind::Acp => {}
        }

        let confinement = self.cfg.confine_bin.as_ref().map(|launcher| {
            let mut read: Vec<PathBuf> = SYSTEM_READ.iter().map(PathBuf::from).collect();
            for p in [&setup.program, &self.cfg.gateway_bin] {
                read.extend(crate::confine::program_folder(p));
            }
            if let Some(record) = &setup.record {
                // Granted by real path, which is the path `prepare` checked.
                read.extend(
                    record
                        .readable
                        .iter()
                        .filter_map(|p| std::fs::canonicalize(p).ok()),
                );
            }
            let mut write: Vec<PathBuf> = SYSTEM_WRITE
                .iter()
                .map(PathBuf::from)
                .filter(|p| p.exists())
                .collect();
            // Agents keep sessions and caches beside their sign-in, so that folder is writable.
            write.extend([setup.sign_in_home.clone(), f.work.clone(), f.run.clone()]);
            // OpenCode reads its settings here, so no other agent may change them.
            if setup.record.as_ref().is_some_and(LaunchRecord::is_opencode) {
                write.push(f.agent_home.clone());
            }
            Confinement {
                read,
                write,
                launcher: launcher.clone(),
                open_local_sockets: false,
            }
        });

        LaunchSpec {
            kind: setup.kind,
            record: setup.record.clone(),
            program: setup.program.clone(),
            cwd: f.work.clone(),
            env,
            model: setup.model.clone(),
            effort: setup.effort,
            decision_id: setup.decision_id,
            tools: Some(tools),
            confinement,
        }
    }

    /// Starts the account's agent if it is not running. One agent per account, ever.
    async fn account(
        &self,
        account: &str,
        setup: &AccountSetup,
        tools: Vec<ToolDef>,
    ) -> Result<Arc<tokio::sync::Mutex<Account>>, RunnerError> {
        let cell = self
            .accounts
            .lock()
            .unwrap()
            .entry(account.to_string())
            .or_default()
            .clone();
        let acct = cell
            .get_or_try_init(|| self.start(account, setup, tools))
            .await?;
        Ok(acct.clone())
    }

    async fn start(
        &self,
        account: &str,
        setup: &AccountSetup,
        definitions: Vec<ToolDef>,
    ) -> Result<Arc<tokio::sync::Mutex<Account>>, RunnerError> {
        let setup = &self.settled(account, setup)?;
        let f = self.prepare(account, setup)?;
        let slot: Slot = Arc::default();

        let gw_slot = slot.clone();
        let confirm: Confirm = Arc::new(move |tool, input| {
            let ask = gw_slot.lock().unwrap().clone();
            Box::pin(async move {
                match ask {
                    Some(ask) => {
                        ask(ApprovalCard {
                            source: ApprovalSource::Moss,
                            title: tool.clone(),
                            tool,
                            input,
                            delete_only: false,
                            unknown: None,
                        })
                        .await
                    }
                    None => Ok(Answer::Deny),
                }
            })
        });
        let account_tools = Arc::new(TurnTools::new(account, definitions, self.tools.clone()));
        // An agent without local sockets reaches Moss over loopback and proves itself with its
        // session's lease. The agent can read that lease, which opens only its own tools.
        let loopback = crate::ipc::loopback() || self.closes_local_sockets();
        let gateway_dir = if loopback {
            f.run.clone()
        } else {
            self.socket_dir(account, &f.run)
                .map_err(RunnerError::Folders)?
        };
        let gateway = GatewayHost::start_on(
            account,
            &gateway_dir,
            account_tools.clone(),
            confirm,
            self.facts.clone(),
            loopback,
        )
        .map_err(RunnerError::Folders)?;
        let tools = ToolServer {
            command: self.cfg.gateway_bin.clone(),
            args: vec![],
            env: vec![
                (
                    "MOSS_TOOL_SOCKET".into(),
                    gateway.socket.to_string_lossy().into(),
                ),
                (
                    "MOSS_TOOL_LEASE_FILE".into(),
                    gateway.lease_file.to_string_lossy().into_owned(),
                ),
            ],
        };
        let mut spec = self.launch_spec(setup, &f, tools);
        if let Some(credential) = self.credentials.lock().unwrap().get(account) {
            credential.apply(&mut spec).map_err(RunnerError::Folders)?;
        }
        let agent = setup
            .record
            .as_ref()
            .map_or_else(|| setup.kind.label().to_string(), |r| r.name.clone());
        // An agent outside the tool table is judged by the names Moss hands it.
        let moss_names = setup.record.as_ref().filter(|r| !r.is_opencode()).map(|_| {
            let tools = account_tools.clone();
            let account = account.to_string();
            Arc::new(move || tools.tools(&account).into_iter().map(|t| t.name).collect())
                as MossNames
        });
        let approve = approver(
            f.work.clone(),
            setup.sign_in_home.clone(),
            slot.clone(),
            agent,
            moss_names,
            setup.record.as_ref().is_some_and(LaunchRecord::is_opencode),
        );
        let session = AgentSession::start(&spec, approve).await?;
        if let (Some(record), Some(answer)) = (&setup.record, session.initialize()) {
            self.keep_initialize(account, &record.id, answer)?;
        }
        Ok(Arc::new(tokio::sync::Mutex::new(Account {
            session,
            _gateway: gateway,
            slot,
            tools: account_tools,
            instructions_sent: None,
        })))
    }

    /// Keeps the agent's `initialize` answer where the agent cannot write it.
    fn keep_initialize(
        &self,
        account: &str,
        agent: &str,
        answer: &Value,
    ) -> Result<(), RunnerError> {
        let mut answer = answer.clone();
        if let Some(credential) = self.credentials.lock().unwrap().get(account) {
            crate::credential::scrub(&mut answer, credential.secret());
        }
        let folder = self.agent_folder(account, agent);
        create_private(&folder)?;
        std::fs::write(folder.join("initialize.json"), answer.to_string())
            .map_err(RunnerError::Folders)
    }

    /// Runs one chat turn for the account. Turns for one account run one at a time.
    pub async fn chat(
        &self,
        account: &str,
        setup: &AccountSetup,
        text: &str,
        events: &EventSink,
        ask: AskPerson,
        tools: Vec<ToolDef>,
    ) -> Result<TurnOutcome, RunnerError> {
        self.chat_with_bridge(
            account,
            setup,
            text,
            events,
            ask,
            TurnOptions {
                tools,
                ..TurnOptions::default()
            },
        )
        .await
    }

    /// A fresh conversation is explicit: Codex cannot adopt a changed list mid-conversation.
    pub async fn chat_with_bridge(
        &self,
        account: &str,
        setup: &AccountSetup,
        text: &str,
        events: &EventSink,
        ask: AskPerson,
        options: TurnOptions,
    ) -> Result<TurnOutcome, RunnerError> {
        let TurnOptions {
            tools,
            bridge,
            fresh_conversation,
            instructions,
        } = options;
        let turn_lock = self
            .turns
            .lock()
            .unwrap()
            .entry(account.into())
            .or_default()
            .clone();
        let _turn = turn_lock.lock().await;
        if fresh_conversation {
            self.stop(account).await;
        }
        let acct = self.account(account, setup, tools.clone()).await?;
        let mut a = acct.lock().await;
        if a.tools.refresh(setup.kind, tools) {
            a._gateway.tools_changed();
        }
        a.tools.set_bridge(bridge);
        *a.slot.lock().unwrap() = Some(ask);
        let mut applied_instructions = None;
        let standing = instructions
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|instr| (instr, instructions_digest(instr)));
        let prompt_text: std::borrow::Cow<'_, str> = match standing {
            Some((instr, digest)) if a.instructions_sent.as_deref() != Some(digest.as_str()) => {
                let lines = instr.lines().count();
                let bytes = instr.len();
                eprintln!(
                    "moss-runner: standing instructions attached to session for {account} (kind={}, lines={lines}, bytes={bytes}, fnv64={digest})",
                    setup.kind.label()
                );
                applied_instructions = Some(digest);
                std::borrow::Cow::Owned(format!(
                    "<moss-instructions>\n{instr}\n</moss-instructions>\n\n{text}"
                ))
            }
            _ => std::borrow::Cow::Borrowed(text),
        };
        let out = a.session.prompt(&prompt_text, events).await;
        if out.is_ok() && applied_instructions.is_some() {
            a.instructions_sent = applied_instructions;
        }
        *a.slot.lock().unwrap() = None;
        a.tools.set_bridge(None);
        if out.is_err() {
            // A failed agent is started fresh next turn rather than reused half-broken.
            drop(a);
            drop(acct);
            self.stop(account).await;
        }
        Ok(out?)
    }

    pub async fn pid(&self, account: &str) -> Option<u32> {
        let cell = self.accounts.lock().unwrap().get(account)?.clone();
        let acct = cell.get()?.clone();
        let pid = acct.lock().await.session.pid();
        pid
    }

    /// Credentials live only in this process. A change closes the old signed-in agent before
    /// the next turn. Serialize with turns so a settings save cannot interrupt a running job.
    pub async fn configure(
        &self,
        account: &str,
        credential: Option<crate::credential::Credential>,
    ) -> Result<(), RunnerError> {
        if !valid_account(account) {
            return Err(RunnerError::BadAccount);
        }
        let lock = self
            .turns
            .lock()
            .unwrap()
            .entry(account.into())
            .or_default()
            .clone();
        let _turn = lock.lock().await;
        let changed = {
            let mut map = self.credentials.lock().unwrap();
            if map.get(account).map(AsRef::as_ref) == credential.as_ref() {
                false
            } else {
                match credential {
                    Some(value) => {
                        map.insert(account.into(), Arc::new(value));
                    }
                    None => {
                        map.remove(account);
                    }
                }
                true
            }
        };
        if changed {
            self.stop(account).await;
        }
        Ok(())
    }

    pub async fn stop(&self, account: &str) {
        let cell = self.accounts.lock().unwrap().remove(account);
        let acct = cell
            .and_then(|c| Arc::try_unwrap(c).ok())
            .and_then(|c| c.into_inner());
        if let Some(Ok(a)) = acct.map(Arc::try_unwrap) {
            a.into_inner().session.shutdown().await;
        }
    }
}

/// Short non-reversible digest for metadata-only logging of standing instructions.
fn instructions_digest(text: &str) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in text.as_bytes() {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// A path as the card shows it, relative to the agent's working folder when inside it.
fn shown_path(path: &str, cwd: &Path) -> String {
    let climbs = |inside: &Path| inside.components().any(|c| c.as_os_str() == "..");
    match Path::new(path).strip_prefix(cwd) {
        Ok(inside) if !inside.as_os_str().is_empty() && !climbs(inside) => {
            inside.display().to_string()
        }
        _ => path.to_string(),
    }
}

/// The agent's own permission asks. The policy settles most; the rest become approval cards.
/// `home` is the agent's HOME. As in the TypeScript chat, anything under it is refused outright,
/// so a person cannot approve an agent reading its own sign-in token.
fn approver(
    cwd: PathBuf,
    home: PathBuf,
    slot: Slot,
    agent: String,
    untested: Option<MossNames>,
    opencode: bool,
) -> Approver {
    Arc::new(move |ask: PermissionAsk| {
        let request = policy::Request {
            tool_name: ask.tool_name.as_deref(),
            raw_input: &ask.raw_input,
            locations: &ask.paths,
        };
        let folders = policy::Folders {
            cwd: &cwd,
            home: Some(&home),
        };
        let name = ask.tool_name.as_deref();
        let family = name.map(policy::family);
        let (decision, is_moss, listed) = match &untested {
            Some(moss_names) => {
                let moss = moss_names();
                (
                    policy::classify_untested(&request, &folders, &moss),
                    name.is_some_and(|n| policy::is_handed_over(n, &moss)),
                    false,
                )
            }
            None => (
                policy::classify(&request, &folders),
                family == Some(policy::Family::Moss),
                family.is_some_and(|f| f != policy::Family::Unknown),
            ),
        };
        let unknown = (!is_moss && !listed).then(|| UnknownTool {
            agent: agent.clone(),
            kind: ask.kind.clone(),
            files: ask
                .paths
                .iter()
                .map(|path| shown_path(path, &cwd))
                .collect(),
            command: command_of(&ask.raw_input),
        });
        let person = slot.lock().unwrap().clone();

        // A reported delete asks even where the table allows the change. Moss's own tools
        // raise their own card. OpenCode file changes ask too: Moss told OpenCode to ask before
        // changing a file, so allowing it here would turn that ask into a silent change.
        let delete_only = ask.deletes && decision == policy::Decision::Allow && !is_moss;
        let opencode_change = opencode
            && !is_moss
            && family == Some(policy::Family::Write)
            && decision == policy::Decision::Allow;

        Box::pin(async move {
            match decision {
                policy::Decision::Allow if !delete_only && !opencode_change => Answer::Allow,
                policy::Decision::Deny { .. } => Answer::Deny,
                policy::Decision::Allow | policy::Decision::Ask => match person {
                    Some(person) => person(ApprovalCard {
                        source: ApprovalSource::Agent,
                        tool: ask.tool_name.unwrap_or_else(|| "unknown".into()),
                        title: ask.title,
                        input: ask.raw_input,
                        delete_only,
                        unknown,
                    })
                    .await
                    .unwrap_or(Answer::Deny),
                    None => Answer::Deny,
                },
            }
        })
    })
}

/// The command a tool input names, as one line.
fn command_of(input: &Value) -> Option<String> {
    match &input["command"] {
        Value::String(command) => Some(command.clone()),
        Value::Array(words) => Some(
            words
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    }
}

/// Facts for a runner with no YOLO switch, outside-content taint or marks yet: every call
/// routes on its tool alone.
pub fn plain_facts() -> CallFactsFn {
    Arc::new(CallFacts::default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_kind_names_the_failure_without_its_text() {
        assert_eq!(RunnerError::RootExposed.kind(), "root-exposed");
        let launch = RunnerError::Agent(AgentError::Launch("/secret/path: nope".into()));
        assert_eq!(launch.kind(), "agent-launch");
        assert!(!launch.kind().contains("secret"));
        assert_eq!(RunnerError::PersonHome.kind(), "person-home");
        let folders = RunnerError::Folders(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "/secret/path",
        ));
        assert_eq!(
            folders.io_kind(),
            Some(std::io::ErrorKind::PermissionDenied)
        );
        assert_eq!(RunnerError::RootExposed.io_kind(), None);
    }

    struct NoTools;
    impl ToolHost for NoTools {
        fn tools(&self, _: &str) -> Vec<crate::gateway::ToolDef> {
            vec![]
        }
        fn call(&self, _: &str, _: &str, _: Value) -> crate::gateway::ToolFuture {
            Box::pin(async { Err("none".into()) })
        }
    }

    fn runner(root: &Path) -> Runner {
        Runner::new(
            RunnerConfig {
                root: root.into(),
                gateway_bin: "/bin/true".into(),
                confine_bin: Some("/bin/moss-confine".into()),
            },
            Arc::new(NoTools),
            plain_facts(),
        )
    }

    // Exercises Unix socket paths and /tmp.
    /// Runs `f` with the per-user runtime folder pointed at `dir`.
    #[cfg(unix)]
    fn with_runtime_dir<T>(dir: &Path, f: impl FnOnce() -> T) -> T {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let old = std::env::var_os("XDG_RUNTIME_DIR");
        std::env::set_var("XDG_RUNTIME_DIR", dir);
        let out = f();
        match old {
            Some(v) => std::env::set_var("XDG_RUNTIME_DIR", v),
            None => std::env::remove_var("XDG_RUNTIME_DIR"),
        }
        out
    }

    #[cfg(unix)]
    #[test]
    fn the_short_socket_folder_is_private_and_a_loose_one_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let runtime = tmp.path().join("rt");
        std::fs::create_dir_all(&runtime).unwrap();
        let deep = tmp.path().join("d".repeat(90));
        std::fs::create_dir_all(&deep).unwrap();
        let run = deep.join("run");
        std::fs::create_dir_all(&run).unwrap();
        let first = with_runtime_dir(&runtime, || runner(&deep).socket_dir("x", &run).unwrap());
        let folder = runtime.join("moss-s");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&folder), 0o700);
        // Reuse is fine while the folder stays private.
        let again = with_runtime_dir(&runtime, || runner(&deep).socket_dir("x", &run).unwrap());
        assert_eq!(first, again);
        // A folder another user could open is not trusted.
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
        let refused = with_runtime_dir(&runtime, || runner(&deep).socket_dir("x", &run));
        assert_eq!(
            refused.unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        // A link planted in place of the folder is not followed.
        std::fs::remove_dir_all(&folder).unwrap();
        let elsewhere = tmp.path().join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &folder).unwrap();
        assert!(with_runtime_dir(&runtime, || runner(&deep).socket_dir("x", &run)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_deep_data_folder_still_gets_a_socket_sized_path() {
        let tmp = tempfile::tempdir().unwrap();
        let deep = tmp.path().join("a".repeat(20));
        std::fs::create_dir_all(&deep).unwrap();
        let r = runner(&deep);
        let run = deep.join("accounts").join("x".repeat(36)).join("run");
        std::fs::create_dir_all(&run).unwrap();
        let dir = r.socket_dir("x", &run).unwrap();
        assert!(dir.as_os_str().len() + 20 <= 100, "{dir:?}");
        assert_eq!(
            std::fs::canonicalize(&dir).unwrap(),
            std::fs::canonicalize(&run).unwrap()
        );
        let too_deep = tmp.path().join("c".repeat(90));
        std::fs::create_dir_all(&too_deep).unwrap();
        let runtime = tmp.path().join("rt");
        std::fs::create_dir_all(&runtime).unwrap();
        let far = with_runtime_dir(&runtime, || {
            runner(&too_deep).socket_dir("x", &run).unwrap()
        });
        assert!(far.as_os_str().len() + 20 <= 100, "{far:?}");
        assert_eq!(
            std::fs::canonicalize(&far).unwrap(),
            std::fs::canonicalize(&run).unwrap()
        );
        let short = runner(tmp.path());
        let small = tmp.path().join("run");
        std::fs::create_dir_all(&small).unwrap();
        assert_eq!(short.socket_dir("x", &small).unwrap(), small);
    }

    fn setup(home: &Path) -> AccountSetup {
        AccountSetup {
            kind: AgentKind::Codex,
            record: None,
            program: "/bin/sh".into(),
            sign_in_home: home.into(),
            person_home: false,
            model: None,
            effort: None,
            decision_id: None,
        }
    }

    /// The test folders sit under the person's home, so checks other than that one need the
    /// setting to be reached.
    fn setup_in_home(home: &Path) -> AccountSetup {
        AccountSetup {
            person_home: true,
            ..setup(home)
        }
    }

    // Exercises Unix socket paths and /tmp.
    #[cfg(unix)]
    #[test]
    fn data_root_under_a_system_folder_is_refused() {
        let r = runner(Path::new("/tmp/moss-runner-test"));
        let home = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        assert!(matches!(
            r.prepare("alice", &setup(home.path())),
            Err(RunnerError::RootExposed)
        ));
    }

    #[test]
    fn sign_in_home_holding_the_data_folder_is_refused() {
        let home = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let r = runner(&home.path().join("moss"));
        assert!(matches!(
            r.prepare("alice", &setup_in_home(home.path())),
            Err(RunnerError::SignInOverlap)
        ));
        // Inside the data folder but in another account's tree.
        let bob = home.path().join("moss/accounts/bob/home");
        std::fs::create_dir_all(&bob).unwrap();
        assert!(matches!(
            r.prepare("alice", &setup_in_home(&bob)),
            Err(RunnerError::SignInOverlap)
        ));
    }

    #[test]
    fn the_persons_home_and_login_folders_are_refused_as_sign_in() {
        let (p, tree) = (Path::new("/home/p"), Path::new("/home/p/moss/accounts/a"));
        for bad in [
            "/home/p",
            "/home",
            "/",
            "/home/p/.config/systemd",
            "/home/p/.cargo",
            "/home/p/bin",
            "/home/p/.gnupg",
        ] {
            assert!(touches_person_home(Path::new(bad), p, tree), "{bad}");
        }
        for ok in ["/home/p/moss/accounts/a/home", "/srv/moss/a"] {
            assert!(!touches_person_home(Path::new(ok), p, tree), "{ok}");
        }
    }

    #[test]
    fn the_runners_own_home_needs_the_explicit_setting() {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return;
        };
        let root = tempfile::tempdir_in(&home).unwrap();
        let r = runner(root.path());
        let mut s = setup(&home);
        assert!(matches!(
            r.prepare("alice", &s),
            Err(RunnerError::PersonHome)
        ));
        // With the setting, the person's-home check is passed and the next check, that the data
        // folder (here under HOME) is not inside the sign-in folder, is the one that refuses.
        s.person_home = true;
        assert!(matches!(
            r.prepare("alice", &s),
            Err(RunnerError::SignInOverlap)
        ));
    }

    #[test]
    fn two_accounts_cannot_share_a_sign_in_home() {
        let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let home = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let r = runner(dir.path());
        r.prepare("alice", &setup_in_home(home.path())).unwrap();
        r.prepare("alice", &setup_in_home(home.path())).unwrap();
        assert!(matches!(
            r.prepare("bob", &setup_in_home(home.path())),
            Err(RunnerError::SignInShared)
        ));
        let inner = home.path().join("sub");
        std::fs::create_dir_all(&inner).unwrap();
        assert!(matches!(
            r.prepare("bob", &setup_in_home(&inner)),
            Err(RunnerError::SignInShared)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_launch_record_cannot_open_other_folders() {
        let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap().join("data");
        let program = dir.path().join("tool/bin/goose");
        for folder in ["accounts/bob", "programs/goose", "../tool/bin"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        std::fs::write(&program, "").unwrap();
        let r = runner(&root);
        let check = |readable: PathBuf| {
            let mut record = crate::launch::built_in("goose").unwrap();
            record.readable = vec![readable];
            r.check_readable(
                &root,
                &AccountSetup {
                    kind: AgentKind::Acp,
                    record: Some(record),
                    program: program.clone(),
                    ..setup(dir.path())
                },
            )
        };

        assert!(check(root.join("programs/goose")).is_ok());

        let person = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap();
        for folder in [root.join("accounts/bob"), root.clone(), person.into()] {
            assert!(
                matches!(check(folder.clone()), Err(RunnerError::ReadableExposes)),
                "{folder:?}"
            );
        }
    }

    #[test]
    fn only_opencode_may_write_its_settings_folder() {
        let dir = tempfile::tempdir().unwrap();
        let r = runner(dir.path());
        let folders = r.folders("alice");
        for (id, expected) in [("opencode", true), ("goose", false)] {
            let spec = r.launch_spec(
                &AccountSetup {
                    kind: AgentKind::Acp,
                    record: crate::launch::built_in(id),
                    ..setup(dir.path())
                },
                &folders,
                ToolServer {
                    command: "/bin/true".into(),
                    args: vec![],
                    env: vec![],
                },
            );
            let write = spec.confinement.expect("confined").write;
            assert_eq!(write.contains(&folders.agent_home), expected, "{id}");
        }
    }

    #[test]
    fn a_card_shows_a_working_folder_file_by_its_short_path() {
        let cwd = Path::new("/srv/work");
        assert_eq!(
            shown_path("/srv/work/garden/plan.md", cwd),
            "garden/plan.md"
        );
        assert_eq!(shown_path("/srv/other/plan.md", cwd), "/srv/other/plan.md");
        assert_eq!(shown_path("/srv/work", cwd), "/srv/work");
        assert_eq!(shown_path("/srv/work/../x", cwd), "/srv/work/../x");
    }

    #[tokio::test]
    async fn a_new_agent_asks_before_a_tool_a_tested_agent_runs_freely() {
        for (untested, expected) in [(false, Answer::Allow), (true, Answer::Deny)] {
            let asked: Slot = Arc::new(Mutex::new(Some(Arc::new(|_| {
                Box::pin(async { Ok(Answer::Deny) }) as ApprovalFuture
            }))));
            let names = untested.then(|| Arc::new(Vec::new) as MossNames);
            let approve = approver(
                "/srv/work".into(),
                "/home/p".into(),
                asked,
                "goose".into(),
                names,
                false,
            );
            let ask = PermissionAsk {
                tool_name: Some("Read".into()),
                tool_call_id: "t1".into(),
                title: "Read".into(),
                raw_input: serde_json::json!({"file_path": "/srv/work/a.txt"}),
                paths: vec!["/srv/work/a.txt".into()],
                kind: None,
                deletes: false,
            };
            assert_eq!(approve(ask).await, expected, "untested: {untested}");
        }
    }

    #[tokio::test]
    async fn reading_inside_the_agent_home_is_refused_not_asked() {
        let asked: Slot = Arc::new(Mutex::new(Some(Arc::new(|_| {
            Box::pin(async { Ok(Answer::Allow) }) as ApprovalFuture
        }))));
        let approve = approver(
            "/srv/work".into(),
            "/home/p".into(),
            asked,
            "Claude".into(),
            None,
            false,
        );
        let ask = PermissionAsk {
            tool_name: Some("Read".into()),
            tool_call_id: "t1".into(),
            title: "Read".into(),
            raw_input: serde_json::json!({"file_path": "/home/p/.codex/auth.json"}),
            paths: vec!["/home/p/.codex/auth.json".into()],
            kind: None,
            deletes: false,
        };
        assert_eq!(approve(ask).await, Answer::Deny);
    }

    #[tokio::test]
    async fn an_opencode_file_change_inside_the_work_folder_asks_the_person() {
        let asked: Slot = Arc::new(Mutex::new(Some(Arc::new(|_| {
            Box::pin(async { Ok(Answer::Deny) }) as ApprovalFuture
        }))));
        let approve = approver(
            "/srv/work".into(),
            "/home/p".into(),
            asked,
            "OpenCode".into(),
            None,
            true,
        );
        let ask = PermissionAsk {
            tool_name: Some("write".into()),
            tool_call_id: "t1".into(),
            title: "Write a file".into(),
            raw_input: serde_json::json!({"path": "/srv/work/a.txt", "content": "x"}),
            paths: vec!["/srv/work/a.txt".into()],
            kind: Some("edit".into()),
            deletes: false,
        };
        assert_eq!(approve(ask).await, Answer::Deny);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn gateway_secret_is_kept_out_of_names_and_launch_settings() {
        use std::os::unix::fs::PermissionsExt;
        // Socket paths are capped near 108 bytes, so this one stays short.
        let dir = tempfile::tempdir().unwrap();
        let gw = GatewayHost::start(
            "alice",
            dir.path(),
            Arc::new(NoTools),
            Arc::new(|_, _| Box::pin(async { Ok(Answer::Deny) })),
            plain_facts(),
        )
        .unwrap();
        let lease = std::fs::read_to_string(&gw.lease_file).unwrap();
        assert_eq!(
            std::fs::metadata(&gw.lease_file)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert!(!gw.socket.to_string_lossy().contains(&lease[..12]));
        let r = runner(dir.path());
        let tools = ToolServer {
            command: "/bin/true".into(),
            args: vec![],
            env: vec![
                (
                    "MOSS_TOOL_SOCKET".into(),
                    gw.socket.to_string_lossy().into(),
                ),
                (
                    "MOSS_TOOL_LEASE_FILE".into(),
                    gw.lease_file.to_string_lossy().into(),
                ),
            ],
        };
        let home = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let spec = r.launch_spec(&setup(home.path()), &r.folders("alice"), tools);
        let launch = format!("{:?}", spec);
        assert!(
            !launch.contains(lease.trim()),
            "the lease reached the agent's launch"
        );
    }

    #[test]
    fn launch_spec_carries_effort_and_decision_id_without_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let r = runner(dir.path());
        let decision = uuid::Uuid::new_v4();
        let setup = AccountSetup {
            effort: Some(EffortLevel::High),
            decision_id: Some(decision),
            ..setup(dir.path())
        };
        let spec = r.launch_spec(
            &setup,
            &r.folders("alice"),
            ToolServer {
                command: "/bin/true".into(),
                args: vec![],
                env: vec![],
            },
        );
        assert_eq!(spec.effort, Some(EffortLevel::High));
        assert_eq!(spec.decision_id, Some(decision));
        let debug = format!("{spec:?}");
        assert!(debug.contains("decision_id"));
        assert!(debug.contains("effort"));
        for name in [
            "CLAUDE_CODE_OAUTH_TOKEN",
            "ANTHROPIC_AUTH_TOKEN",
            "MOSS_AI_KEY",
        ] {
            assert!(!spec.env.iter().any(|(k, _)| k == name));
        }
    }

    #[test]
    fn a_runner_without_a_launcher_leaves_local_sockets_open() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = runner(dir.path());
        assert_eq!(r.closes_local_sockets(), crate::local_sockets::supported());
        r.cfg.confine_bin = None;
        assert!(!r.closes_local_sockets());
    }

    #[test]
    fn device_rules_leave_out_shared_memory() {
        assert!(!SYSTEM_WRITE
            .iter()
            .any(|p| Path::new("/dev/shm/x").starts_with(p)));
    }

    #[test]
    fn account_ids_cannot_escape_the_accounts_folder() {
        for bad in ["", "../other", "a/b", "A", ".", "x".repeat(65).as_str()] {
            assert!(!valid_account(bad), "{bad:?}");
        }
        assert!(valid_account("ben-1_a"));
    }

    #[test]
    fn launch_carries_no_runner_secrets_and_confines_to_own_folders() {
        let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let r = runner(dir.path());
        let setup = AccountSetup {
            kind: AgentKind::Codex,
            record: None,
            program: "/bin/sh".into(),
            sign_in_home: "/home/someone".into(),
            person_home: false,
            model: None,
            effort: None,
            decision_id: None,
        };
        let f = r.folders("alice");
        let spec = r.launch_spec(
            &setup,
            &f,
            ToolServer {
                command: "/bin/true".into(),
                args: vec![],
                env: vec![],
            },
        );
        let names: Vec<&str> = spec.env.iter().map(|(k, _)| k.as_str()).collect();
        for banned in ["DATABASE_URL", "MOSS_AUTH_SECRET", "MOSS_ENCRYPTION_KEY"] {
            assert!(!names.contains(&banned));
        }
        assert!(names.contains(&"CODEX_HOME"));
        let c = spec.confinement.unwrap();
        let bob = r.folders("bob");
        for p in c.read.iter().chain(c.write.iter()) {
            assert!(
                !bob.work.starts_with(p),
                "{p:?} would expose another account"
            );
            assert!(!dir.path().starts_with(p) || p.starts_with(dir.path().join("accounts/alice")));
        }
    }
}
