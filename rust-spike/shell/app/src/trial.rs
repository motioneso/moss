//! The start the updater makes before it switches to a new version. The new server runs once
//! against the fenced, migrated copy, checks itself, prints one fixed line and exits.

use std::path::{Path, PathBuf};
use std::sync::{atomic::AtomicBool, Arc, OnceLock};
use std::time::Duration;

use bundled_db::{
    cluster::{self, Endpoint},
    layout::Layout,
    secrets, APP_DATABASE,
};
use moss_module_host::{postgres::PostgresCatalog, store::CatalogStore};
use moss_network::{config::Config, instance, tls};
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database, RuntimeRole},
    http::Platform,
    secret::SecretCipher,
};
use tokio_postgres::error::SqlState;

/// The updater requires this line. `update-switch/src/generation.rs` holds the same text.
const PASSED: &str = "moss-trial passed";

/// The updater stops a slow trial itself. This ends a trial whose updater has died.
const BACKSTOP: Duration = Duration::from_secs(120);
/// The same for the module build, which the updater allows 30 minutes.
const BUILD_BACKSTOP: Duration = Duration::from_secs(31 * 60);

const READ_ONLY: &str = "options=-c%20default_transaction_read_only%3Don";

/// A statement that changes no rows and that a read-only connection still refuses.
const WRITE_PROBE: &str = "UPDATE app.users SET id = id WHERE false";

static COPY: OnceLock<DataCopy> = OnceLock::new();

/// Where the copy lives, so that settings naming the live instance resolve inside the copy.
pub(crate) struct DataCopy {
    live: PathBuf,
    folder: PathBuf,
    database: String,
}

impl DataCopy {
    pub(crate) fn path(&self, path: &Path) -> PathBuf {
        match path.strip_prefix(&self.live) {
            Ok(rest) => self.folder.join(rest),
            Err(_) => path.to_path_buf(),
        }
    }

    /// Where compiled module code may be written: beside the module data when the copy holds
    /// it, and at the top of the copy otherwise.
    fn cache_home<'a>(&'a self, data: &'a Path) -> &'a Path {
        if data.starts_with(&self.folder) {
            data
        } else {
            &self.folder
        }
    }

    /// Keeps the role and password, points at the copy's database and asks for a read-only
    /// connection. An address without a login comes back empty, so it cannot connect.
    pub(crate) fn url(&self, url: &str) -> String {
        match url.rsplit_once('@') {
            Some((login, _)) => {
                format!("{login}@{}/{APP_DATABASE}?{READ_ONLY}", self.database)
            }
            None => String::new(),
        }
    }
}

/// Set only in a trial process.
pub(crate) fn data_copy() -> Option<&'static DataCopy> {
    COPY.get()
}

/// Runs `moss-server trial --instance <copy> [--build-modules]` and returns the exit code.
pub(crate) fn command(args: &[String]) -> i32 {
    match run(args) {
        Ok(()) => {
            println!("{PASSED}");
            0
        }
        // The codes are fixed words, so nothing private reaches the updater's log.
        Err(code) => {
            println!("moss-trial failed {code}");
            1
        }
    }
}

/// Refuses any folder the updater has not fenced, so a trial can never be a second server on
/// live data.
fn require_fenced(install: &Path, folder: &Path) -> Result<(), &'static str> {
    if !folder.join(portability::update_fence::FILE).is_file() {
        return Err("not_fenced");
    }
    portability::installed_instances::check(install, folder, true).map_err(|_| "not_fenced")
}

fn run(args: &[String]) -> Result<(), &'static str> {
    let (folder, building) = match args {
        [flag, folder] if flag == "--instance" => (folder, false),
        [flag, folder, step] if flag == "--instance" && step == "--build-modules" => (folder, true),
        _ => return Err("usage"),
    };
    let folder = std::path::absolute(folder).map_err(|_| "usage")?;
    let executable = std::env::current_exe().map_err(|_| "install")?;
    let install = executable.parent().ok_or("install")?.to_path_buf();
    require_fenced(&install, &folder)?;
    let backstop = if building { BUILD_BACKSTOP } else { BACKSTOP };
    std::thread::spawn(move || {
        std::thread::sleep(backstop);
        std::process::exit(1);
    });

    let network = folder.join(instance::NETWORK_FILE);
    let mut config = Config::read(&network).map_err(|_| "configuration")?;
    // The copy's settings still name the live instance folder, which holds the credentials.
    let live = config.credentials.parent().ok_or("configuration")?;
    let (database, layout, endpoint) = copy_database(&folder)?;
    let copy = COPY.get_or_init(|| DataCopy {
        live: live.to_path_buf(),
        folder: folder.clone(),
        database,
    });
    config.certificate = copy.path(&config.certificate);
    config.private_key = copy.path(&config.private_key);
    config.credentials = copy.path(&config.credentials);
    config.sharing = false;
    config.redirect_plain_http = false;

    check_schema(&install, &layout, &endpoint)?;

    let modules = Some(folder.join("modules.json")).filter(|path| path.is_file());
    let runtime = tokio::runtime::Runtime::new().map_err(|_| "start")?;
    // Compiling every module can outlast the trial's limit after an engine change, so the
    // updater has it done first. The trial then loads the compiled code.
    if building {
        pause("modules-building")?;
        return runtime.block_on(async {
            let platform = config
                .platform_at(|address| copy.url(address))
                .await
                .map_err(|_| "start")?;
            crate::use_module_secrets(&config);
            check_modules(&platform, modules.as_deref()).await
        });
    }
    let args = crate::Args {
        network,
        instance: Some(folder.clone()),
        web: install.join("web"),
        runner: install
            .join(program_name("moss-runner"))
            .is_file()
            .then(|| folder.join("runner")),
        modules: modules.clone(),
    };
    let authority = config
        .local_origin()
        .map(|origin| origin.trim_start_matches("https://").to_owned())
        .ok_or("configuration")?;
    let stop = Arc::new(AtomicBool::new(false));
    let assembled = runtime
        .block_on(crate::assemble(&args, modules.clone(), stop, Some(config)))
        .map_err(|_| "start")?;
    let platform = assembled.platform.clone();
    runtime.block_on(async {
        check_roles(&platform, modules.as_deref()).await?;
        check_modules(&platform, modules.as_deref()).await?;
        check_pages(assembled, &args.web, &authority).await
    })?;
    check_runner(&install)?;
    pause("trial-running")?;
    // Compiled code for module data outside the copy was only for this trial.
    let _ = std::fs::remove_dir_all(folder.join("compiled-code"));
    Ok(())
}

fn program_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// The address of the copy's running database, in the form a connection address takes.
fn copy_database(folder: &Path) -> Result<(String, Layout, Endpoint), &'static str> {
    let layout = Layout::open(&folder.join("database")).map_err(|_| "database")?;
    let state = cluster::read_state(&layout).map_err(|_| "database")?;
    let endpoint = Endpoint::from_json(&state["endpoint"], &layout.run).ok_or("database")?;
    let host = match &endpoint.socket_dir {
        Some(folder) => folder
            .to_str()
            .ok_or("database")?
            .bytes()
            .map(|byte| match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    char::from(byte).to_string()
                }
                _ => format!("%{byte:02X}"),
            })
            .collect(),
        None => "127.0.0.1".to_owned(),
    };
    Ok((format!("{host}:{}", endpoint.port), layout, endpoint))
}

/// Every migration this version ships is recorded in the copy, unchanged.
fn check_schema(install: &Path, layout: &Layout, endpoint: &Endpoint) -> Result<(), &'static str> {
    let owner = "jarvis_migration_owner";
    let password = secrets::existing(layout, owner).map_err(|_| "database")?;
    let mut client = endpoint
        .connect(owner, &password, APP_DATABASE)
        .map_err(|_| "database")?;
    client
        .batch_execute("SET default_transaction_read_only = on")
        .map_err(|_| "database")?;
    let applied: std::collections::HashMap<String, String> = client
        .query("SELECT version, checksum FROM app.schema_migrations", &[])
        .map_err(|_| "schema")?
        .iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect();
    let shipped = bundled_db::migrate::shipped(&install.join("schema")).map_err(|_| "schema")?;
    let current = !shipped.is_empty()
        && shipped
            .iter()
            .all(|(version, checksum)| applied.get(version) == Some(checksum));
    current.then_some(()).ok_or("schema")
}

/// Opens each runtime role and tries one harmless write, which must be refused as read-only.
async fn check_roles(platform: &Platform, modules: Option<&Path>) -> Result<(), &'static str> {
    let access = AccessContext::new(Default::default(), "update-trial");
    let refused = |result: Result<u64, tokio_postgres::Error>| match result {
        Err(error) if error.code() == Some(&SqlState::READ_ONLY_SQL_TRANSACTION) => Ok(()),
        _ => Err("write_allowed"),
    };

    let app = DataContext::open(&platform.app, &access)
        .await
        .map_err(|_| "app_role")?;
    refused(app.db().execute(WRITE_PROBE, &[]).await)?;

    let auth = platform.auth.auth_client().await.map_err(|_| "auth_role")?;
    refused(auth.execute(WRITE_PROBE, &[]).await)?;

    if let Some(path) = modules {
        let settings = crate::modules::read_settings(path).map_err(|_| "module_settings")?;
        let worker = Database::connect(&settings.worker_url, 1, RuntimeRole::Worker)
            .await
            .map_err(|_| "worker_role")?;
        let context = DataContext::open(&worker, &access)
            .await
            .map_err(|_| "worker_role")?;
        refused(context.db().execute(WRITE_PROBE, &[]).await)?;
    }
    Ok(())
}

/// The module host creates its table when it first installs a module.
async fn has_module_list(platform: &Platform) -> Result<bool, &'static str> {
    let access = AccessContext::new(Default::default(), "update-trial");
    let context = DataContext::open(&platform.app, &access)
        .await
        .map_err(|_| "modules")?;
    let row = context
        .db()
        .query_one(
            "SELECT to_regclass('moss_modules.catalog') IS NOT NULL",
            &[],
        )
        .await
        .map_err(|_| "modules")?;
    Ok(row.get(0))
}

async fn check_modules(platform: &Platform, modules: Option<&Path>) -> Result<(), &'static str> {
    let Some(path) = modules else {
        return Ok(());
    };
    let settings = crate::modules::read_settings(path).map_err(|_| "module_settings")?;
    let Some(admin) = settings.admin_user_id else {
        return Ok(());
    };
    if !has_module_list(platform).await? {
        return Ok(());
    }
    let database = platform.app.clone();
    tokio::task::spawn_blocking(move || {
        let cipher = SecretCipher::connectors(&crate::modules::connector_keyring_env(
            &settings.connector_key,
        ))
        .map_err(|_| "module_settings")?;
        let state = PostgresCatalog::new(database, AccessContext::new(admin, "update-trial"))
            .map(|catalog| catalog.with_cipher(Arc::new(cipher)))
            .and_then(|catalog| catalog.load())
            .map_err(|_| "modules")?;
        let version = "0.1.0".parse().map_err(|_| "modules")?;
        // The copy carries the live server's compiled code, so unchanged modules load quickly.
        // Module data kept outside the server folder is live, so its cache goes in the copy.
        let cache = data_copy().and_then(|copy| {
            crate::modules::compiled_cache(copy.cache_home(&settings.data), &settings.connector_key)
        });
        moss_module_host::store::check_installed(&settings.data, &state, &version, cache)
            .map_err(|_| "modules")
    })
    .await
    .map_err(|_| "modules")?
}

/// Serves the assembled app on a random loopback port and reads it as a signed-out browser.
async fn check_pages(
    assembled: crate::Assembled,
    web: &Path,
    authority: &str,
) -> Result<(), &'static str> {
    let port = assembled.listening.port();
    tokio::spawn(tls::serve_switched(
        assembled.listening,
        assembled.acceptor,
        assembled.app,
        None,
    ));
    // The certificate was already opened above. This client only ever talks to this process.
    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .http1_only()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| "pages")?;
    let get = |path: &str| {
        client
            .get(format!("https://127.0.0.1:{port}{path}"))
            .header(reqwest::header::HOST, authority)
            .send()
    };
    let status = |response: reqwest::Result<reqwest::Response>| {
        response.map(|r| r.status().as_u16()).unwrap_or_default()
    };
    if status(get("/sign-in").await) != 200 {
        return Err("sign_in_page");
    }
    if status(get("/api/me").await) != 401 {
        return Err("open_to_strangers");
    }
    let index = std::fs::read_to_string(web.join("index.html")).map_err(|_| "app_files")?;
    for file in local_references(&index) {
        let found = match file {
            // Compiled into the server, so these have no file in the web folder.
            "/moss-start.js" => web.join("app.js").is_file() && web.join("app_bg.wasm").is_file(),
            "/access.js" | "/status.js" | "/sharing.css" => true,
            _ => web.join(file.trim_start_matches('/')).is_file(),
        };
        if !found {
            return Err("app_files");
        }
    }
    Ok(())
}

/// The same-server paths a page loads through `src` or `href`.
fn local_references(page: &str) -> impl Iterator<Item = &str> {
    ["src=\"", "href=\""]
        .into_iter()
        .flat_map(move |attribute| {
            page.split(attribute)
                .skip(1)
                .filter_map(|rest| rest.split(['"', '?', '#']).next())
                .filter(|path| path.starts_with('/') && !path.starts_with("//") && path.len() > 1)
        })
}

/// Started by path, as the service starts it. `moss-run` does not accept the runner's name.
fn runner_command(install: &Path) -> std::process::Command {
    moss_launcher::runtime::quiet_command(install.join(program_name("moss-runner")))
}

/// An install that ships the chat runner must be able to start it. With no arguments it prints
/// its usage line and exits, so nothing is served.
fn check_runner(install: &Path) -> Result<(), &'static str> {
    if !install.join(program_name("moss-runner")).is_file() {
        return Ok(());
    }
    let output = runner_command(install)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|_| "runner")?;
    String::from_utf8_lossy(&output.stderr)
        .contains("usage: moss-runner")
        .then_some(())
        .ok_or("runner")
}

/// A barrier only. CI holds a start here to inspect it, or to let the updater's limit expire.
fn pause(step: &str) -> Result<(), &'static str> {
    if std::env::var("MOSS_UPDATE_PAUSE_STEP").as_deref() == Ok(step) {
        if let Some(marker) = std::env::var_os("MOSS_UPDATE_PAUSE_FILE") {
            moss_backup::test_pause(
                Path::new(&marker),
                &serde_json::json!({"step":step,"pid":std::process::id()}).to_string(),
            )
            .map_err(|_| "pause")?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy() -> DataCopy {
        DataCopy {
            live: "/moss/instance".into(),
            folder: "/moss/work/instance".into(),
            database: "%2Ftmp%2Fcopy:5432".into(),
        }
    }

    #[test]
    fn settings_that_name_the_live_instance_resolve_inside_the_copy() {
        assert_eq!(
            copy().path(Path::new("/moss/instance/modules")),
            Path::new("/moss/work/instance/modules")
        );
        assert_eq!(
            copy().path(Path::new("/elsewhere")),
            Path::new("/elsewhere")
        );
        let copy = copy();
        let inside = copy.path(Path::new("/moss/instance/modules"));
        assert_eq!(copy.cache_home(&inside), inside);
        assert_eq!(
            copy.cache_home(Path::new("/elsewhere")),
            Path::new("/moss/work/instance")
        );
    }

    #[test]
    fn every_database_address_moves_to_the_copy_and_asks_to_be_read_only() {
        assert_eq!(
            copy().url("postgres://role:pw@%2Flive:5432/moss"),
            format!("postgres://role:pw@%2Ftmp%2Fcopy:5432/moss?{READ_ONLY}")
        );
        assert_eq!(copy().url("host=live user=role"), "");
    }

    #[test]
    fn the_runner_starts_by_path_in_a_bundled_install() {
        let install =
            std::env::temp_dir().join(format!("moss-trial-runner-{}", std::process::id()));
        std::fs::create_dir_all(install.join("runtime")).unwrap();
        let command = runner_command(&install);
        std::fs::remove_dir_all(&install).unwrap();
        assert_eq!(
            command.get_program(),
            install.join(program_name("moss-runner"))
        );
    }

    #[test]
    fn only_same_server_files_are_looked_for() {
        let page = r#"<link href="/app.css?v=1"><script src="/boot.js"></script><a href="//x.y/z"><a href="https://x.y/">"#;
        let mut found: Vec<_> = local_references(page).collect();
        found.sort_unstable();
        assert_eq!(found, ["/app.css", "/boot.js"]);
    }
}
