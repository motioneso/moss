//! The Moss desktop app. It connects to a Moss server on this computer, starting it when
//! needed, or to one on another computer. Everything else runs on the server.
//!
//! The app's own screens are served from `moss-app://`. Server pages open in a separate web
//! view with its own profile. Public-mode views use OS trust; pinned views retain the
//! certificate checks and platform limitations documented in the trust modules.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod desktop;
mod external_link;
mod launch;
mod link;
mod notifier;
mod pin;
mod provision;
mod reach;
mod recovery_export;
mod restore_picker;
use moss_app::docker_import::Flow as ImportFlow;
use moss_app::restore::Flow as RestoreFlow;
use moss_app::servers::row as server_row;
use moss_app::view_visibility::set_visible as set_view_visible;
use moss_app::{disk, updates};
#[cfg(all(test, target_os = "linux"))]
mod runtime_proof;
use moss_app::store;
#[cfg(all(test, windows))]
mod windows_proof;

#[cfg(target_os = "linux")]
mod trust_linux;
#[cfg(target_os = "macos")]
mod trust_macos;
#[cfg(windows)]
mod trust_windows;

use reach::Problem;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::path::PathBuf;
use store::{Remote, Servers, Store, Target};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use wry::http::{header, Request, Response, StatusCode};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

const SCHEME: &str = "moss-app";
const HOME: &str = "moss-app://localhost/index.html";
const SERVERS_LINK: &str = "moss-app://servers";
/// The Settings page's Desktop pane links here.
const DESKTOP_LINK: &str = "moss-app://desktop";
const RECOVERY_LINK: &str = "moss-app://recovery-key";
const _: &str = RECOVERY_LINK;

enum UserEvent {
    Ipc(String),
    /// A page on this computer's server asked for a backup folder.
    PickFolder(String),
    Notice {
        server: String,
        kind: String,
        receipt: String,
    },
    Show(Value),
    Open(Opened),
    PublicServer(String),
    ShowServers,
    ShowDesktop,
    /// Another program asked this window to show a saved server, and maybe one of its pages.
    OpenLink {
        server: Option<String>,
        path: Option<String>,
    },
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Reveal,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    TrayUnavailable,
    TrayStop,
    /// The tray's Check for updates item and the Servers button.
    CheckUpdates,
    UpdateChecked {
        state: Value,
        manual: bool,
    },
    UpdateProgress(usize),
    UpdateFinished(Value),
    /// The disk encryption result, shown before the setup that created it goes on.
    Disk(Box<UserEvent>, Value),
    Quit,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Desktop,
    Stopped {
        id: String,
        turn: u64,
        result: Result<(), Problem>,
    },
    Connect(String),
    RecoveryPending(Box<PendingCustody>),
    CustodyReady(String),
    /// A server page failed to load; check whether the server is still there.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Check(String),
    /// A server page arrived over a certificate other than the pinned one. Holds its
    /// fingerprint, if it had a certificate at all.
    WrongCertificate(String, Option<String>),
    /// A background result, dropped if the user has acted since it started.
    Later(u64, Box<UserEvent>),
}

/// A prepared migration whose plain file still stands. It only commits once
/// the owner has checked the recovery words.
struct PendingCustody {
    prepared: keystore::custody::Prepared,
    store: Box<dyn keystore::custody::OsKeyStore + Send>,
    service: String,
    id: String,
    instance: String,
}

impl PendingCustody {
    fn words(&self) -> Vec<String> {
        self.prepared
            .words()
            .iter()
            .map(|w| w.to_string())
            .collect()
    }
    fn state(&self) -> Value {
        json!({
            "screen": "recovery-key",
            "words": self.words(),
            "ask": [4, 11, 19],
            "instance": self.instance,
            "id": self.id
        })
    }
}

struct Opened {
    id: String,
    name: String,
    origin: String,
    certificate: Vec<u8>,
    os_trust: bool,
    /// The server runs on this computer, so its folders are this computer's folders.
    local: bool,
}

/// Declared in this order so the web view drops before the profile it uses.
struct ServerView {
    id: String,
    origin: String,
    local: bool,
    view: WebView,
    _profile: Box<WebContext>,
}

struct App {
    store: Store,
    servers: Servers,
    install: PathBuf,
    runtime: tokio::runtime::Runtime,
    proxy: EventLoopProxy<UserEvent>,
    window: Window,
    connect: WebView,
    /// Declared after `connect` so the web view drops before the profile it uses.
    _home_profile: Option<Box<WebContext>>,
    server: Option<ServerView>,
    /// A page to land on once the named server opens.
    pending_link: Option<(String, String)>,
    current: Option<String>,
    /// The address and code on the certificate screen, the only pin the user can confirm.
    shown_pin: Option<(String, String)>,
    turn: u64,
    screen: String,
    pending_stop: Option<String>,
    restore: Option<RestoreFlow>,
    restore_entry: bool,
    docker_import: Option<ImportFlow>,
    import_entry: bool,
    pending_import_path: Option<PathBuf>,
    pending_import_words: Vec<String>,
    pending_recovery: Option<(Vec<String>, Vec<usize>, String)>,
    pending_custody: Option<(String, String)>,
    pending_custody_state: Option<PendingCustody>,
    stopping: Option<String>,
    /// What setup does after the person continues from the disk result.
    after_disk: Option<Box<UserEvent>>,
    /// An update is running; a second one never starts.
    updating: bool,
    update_version: String,
    preferences: desktop::Preferences,
    last_notice: [Option<std::time::Instant>; 2],
    tray: Option<desktop::Tray>,
    quit: bool,
}

struct Args {
    restore_entry: bool,
    import_entry: bool,
    data: PathBuf,
    install: PathBuf,
}

fn custody_code(error: &keystore::custody::CustodyError) -> &'static str {
    match error {
        keystore::custody::CustodyError::Locked => "app_keystore_locked",
        _ => "app_keystore_unavailable",
    }
}

/// Builds the recovery-key problem screen and logs the cause to stderr.
fn custody_failure(error: &keystore::custody::CustodyError) -> Value {
    eprintln!("key custody problem: {error:?}");
    json!({"screen": "recovery-key", "code": custody_code(error), "reason": error.reason()})
}

/// Sets up key custody for one instance. Ok(Some) holds the recovery words to show.
/// Ok(None) means custody was already set up. Err holds the recovery-key problem screen.
fn custody_setup(
    folder: &std::path::Path,
    instance: &str,
) -> Result<Option<PendingCustody>, Value> {
    use keystore::custody::{prepare_instance, setup_route, SetupRoute};
    if folder.join(keystore::custody::BUNDLE_FILE).exists()
        && !folder.join(keystore::custody::LEGACY_CREDENTIALS).exists()
    {
        // Custody is done. Only make sure the server settings name the bundle.
        let network_file = folder.join(moss_network::instance::NETWORK_FILE);
        if let Ok(mut config) = moss_network::config::Config::read(&network_file) {
            if config.credentials != folder.join(keystore::custody::BUNDLE_FILE) {
                config.credentials = folder.join(keystore::custody::BUNDLE_FILE);
                let _ = config.write(&network_file);
            }
        }
        // A migrated instance still refuses to open when its key store is
        // locked or empty, with the custody screen instead of a generic one.
        let store = keystore::platform::platform_store();
        let service = keystore::platform::service_name(instance);
        let key_file = keystore::custody::recorded_key_file(folder);
        let opened = keystore::custody::read_bundle(folder).and_then(|bundle| {
            let master =
                keystore::custody::load_master(store.as_ref(), &service, key_file.as_deref())?;
            keystore::custody::unwrap_with_master(&bundle, &master).map(|_| ())
        });
        if let Err(error) = opened {
            return Err(custody_failure(&error));
        }
        return Ok(None);
    }
    let mut store: Box<dyn keystore::custody::OsKeyStore + Send> =
        keystore::platform::platform_store();
    match setup_route(true, store.probe()) {
        SetupRoute::OsStore => {}
        // The desktop app is a desktop session, so it never offers a key file.
        SetupRoute::KeyFileChoice => {
            let error = keystore::custody::CustodyError::Unavailable("no key store".into());
            return Err(custody_failure(&error));
        }
        SetupRoute::Stop(error) => {
            return Err(custody_failure(&error));
        }
    }
    // An unlocked key store is not permission to display the owner's recovery sheet.
    if keystore::reauth::authorize().is_err() {
        return Err(json!({"screen":"recovery-key", "code":"app_recovery_authorization_required"}));
    }
    let service = keystore::platform::service_name(instance);
    let prepared = match prepare_instance(folder, store.as_mut(), &service) {
        Ok(prepared) => prepared,
        Err(error) => {
            return Err(custody_failure(&error));
        }
    };
    if let Err(error) = keystore::custody::clear_key_file_choice(folder) {
        return Err(custody_failure(&error));
    }
    // Point the server settings at the bundle before the old file is deleted.
    // The old file still stands until the owner checks the words, so quitting
    // here loses nothing and the next launch shows the words again.
    let network_file = folder.join(moss_network::instance::NETWORK_FILE);
    let saved = moss_network::config::Config::read(&network_file).and_then(|mut config| {
        config.credentials = prepared.bundle_path().to_path_buf();
        config.write(&network_file)
    });
    if let Err(detail) = saved {
        let error = keystore::custody::CustodyError::Unavailable(detail);
        return Err(custody_failure(&error));
    }
    Ok(Some(PendingCustody {
        prepared,
        store,
        service,
        id: store::local_id(instance),
        instance: instance.to_owned(),
    }))
}

fn parse_args() -> Result<Args, String> {
    let install = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default();
    let mut args = Args {
        restore_entry: false,
        import_entry: false,
        data: store::default_data_dir().ok_or("no home folder")?,
        install,
    };
    let mut raw = std::env::args().skip(1);
    while let Some(flag) = raw.next() {
        let value = raw.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--entry" if value == "restore" => args.restore_entry = true,
            "--entry" if value == "docker-import" => args.import_entry = true,
            "--data" => args.data = PathBuf::from(value),
            "--install" => args.install = PathBuf::from(value),
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    args.data = std::path::absolute(&args.data).map_err(|_| "Cannot resolve the data folder")?;
    args.install =
        std::path::absolute(&args.install).map_err(|_| "Cannot resolve the install folder")?;
    Ok(args)
}

fn main() {
    #[cfg(target_os = "macos")]
    if let Some(refusal) = std::env::current_exe()
        .ok()
        .and_then(|exe| moss_launcher::translocation_refusal(&exe))
    {
        moss_launcher::notify_translocation();
        eprintln!("moss-app: {refusal}");
        std::process::exit(2);
    }
    if std::env::args().nth(1).as_deref() == Some("notifier") {
        std::process::exit(notifier::command(std::env::args().skip(2).collect()));
    }
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("moss-app: {e}");
            std::process::exit(2);
        }
    };
    // One window per data folder. A second launch asks the first to come forward and leaves.
    let _ = store::private_dir(&args.data);
    let Some(_window_lock) = link::window_lock(&args.data) else {
        // A destination already waiting for the first window must not be overwritten.
        if !args.data.join("open-request.json").exists() {
            let _ = link::write_request(
                &args.data,
                &link::Request {
                    server: None,
                    path: None,
                },
            );
        }
        std::process::exit(0);
    };
    let store = Store::new(args.data);
    // The app logs every step and failure to its own rotating file in its data folder.
    safety_core::diag::use_file(&store.data.join(safety_core::diag::APP_LOG_FILE));
    safety_core::diag::step("desktop-app", "started");
    let servers = store.load().unwrap_or_else(|_| {
        safety_core::diag::fail(
            "desktop-app",
            "server-list-unreadable",
            "the saved server list could not be read",
        );
        eprintln!("moss-app: the server list is unreadable; starting with an empty list");
        Servers::default()
    });
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Moss")
        .with_inner_size(LogicalSize::new(1360.0, 860.0))
        .with_min_inner_size(LogicalSize::new(360.0, 560.0))
        .build(&event_loop)
        .expect("window");
    #[cfg(target_os = "macos")]
    desktop::app_menu(proxy.clone());

    let hand_off = proxy.clone();
    let hand_off_data = store.data.clone();
    std::thread::spawn(move || loop {
        if let Some(request) = link::take_request(&hand_off_data) {
            let event = UserEvent::OpenLink {
                server: request.server,
                path: request.path,
            };
            if hand_off.send_event(event).is_err() {
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
    });

    let web = args.install.join("web");
    let ipc = proxy.clone();
    // On Windows the web engine keeps its profile beside the program by default. That folder
    // sits inside the install, so the profile goes under the data folder instead.
    #[cfg(windows)]
    let mut home_profile = store
        .profile("moss-app-home")
        .ok()
        .map(|dir| Box::new(WebContext::new(Some(dir))));
    #[cfg(not(windows))]
    let home_profile: Option<Box<WebContext>> = None;
    #[cfg(windows)]
    let builder = match home_profile.as_mut() {
        Some(profile) => WebViewBuilder::new_with_web_context(profile),
        None => WebViewBuilder::new(),
    };
    #[cfg(not(windows))]
    let builder = WebViewBuilder::new();
    let builder = builder
        .with_clipboard(true)
        .with_custom_protocol(SCHEME.into(), move |_, request| asset(&web, request))
        .with_ipc_handler(move |request: Request<String>| {
            // Only the app's own pages may send actions.
            if request.uri().scheme_str() == Some(SCHEME) || is_app_page(&request.uri().to_string())
            {
                let _ = ipc.send_event(UserEvent::Ipc(request.into_body()));
            }
        })
        .with_navigation_handler(|url| {
            if is_app_page(&url) {
                return true;
            }
            external_link::open(&url);
            false
        })
        .with_new_window_req_handler(|url, _| {
            external_link::open(&url);
            NewWindowResponse::Deny
        })
        .with_url(HOME);
    let connect = build(builder, &window);
    // The web engine can take focus while it initializes. Present the welcome window
    // once it is ready, without stealing focus again during background work.
    #[cfg(windows)]
    window.set_focus();

    let preferences = desktop::Preferences::load(&store).unwrap_or_default();
    let tray = desktop::tray(proxy.clone());
    let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
    let tray_store = store.clone();
    runtime.spawn(async move {
        loop {
            let saved = tray_store.load().unwrap_or_default();
            let locals: Vec<_> = tray_store
                .targets(&saved)
                .into_iter()
                .filter(|t| matches!(t, Target::Local { .. }))
                .collect();
            let target = locals
                .iter()
                .find(|t| Some(t.id()) == saved.last)
                .or_else(|| locals.first());
            let status = if let Some(target @ Target::Local { folder, .. }) = target {
                let (label, running) = match reach::local(folder).await {
                    Ok((server, _)) => (format!("Running · {}", server.version), true),
                    Err(_) => ("Stopped".into(), false),
                };
                Some((target.id(), label, running))
            } else {
                None
            };
            desktop::set_server_status(status);
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });
    let mut app = App {
        store,
        servers,
        install: args.install,
        runtime,
        proxy,
        window,
        connect,
        _home_profile: home_profile,
        server: None,
        pending_link: None,
        current: None,
        shown_pin: None,
        turn: 0,
        screen: String::new(),
        pending_recovery: None,
        pending_custody: None,
        pending_custody_state: None,
        pending_stop: None,
        restore: None,
        restore_entry: args.restore_entry,
        docker_import: None,
        import_entry: args.import_entry,
        pending_import_path: None,
        pending_import_words: Vec::new(),
        stopping: None,
        after_disk: None,
        updating: false,
        update_version: String::new(),
        preferences,
        last_notice: [None; 2],
        tray,
        quit: false,
    };
    let _ = app.proxy.send_event(UserEvent::UpdateChecked {
        state: Value::Null,
        manual: false,
    });
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if hides_on_close(app.tray.is_some()) {
                    app.window.set_visible(false);
                } else {
                    *control_flow = ControlFlow::Exit;
                }
            }
            // A click on the Dock icon. Only macOS sends it.
            Event::Reopen { .. } => {
                app.window.set_minimized(false);
                app.bring_forward();
            }
            Event::UserEvent(event) => app.handle(event),
            _ => {}
        }
        if app.quit {
            *control_flow = ControlFlow::Exit;
        }
    });
}

/// True when the close button hides the window instead of quitting. A Mac app keeps running
/// with its window closed, and its Dock icon brings the window back. Elsewhere the window hides
/// to the tray, and the app quits when there is no tray.
fn hides_on_close(tray: bool) -> bool {
    cfg!(target_os = "macos") || tray
}

fn build(builder: WebViewBuilder, window: &Window) -> WebView {
    #[cfg(target_os = "linux")]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder
            .build_gtk(window.default_vbox().expect("vbox"))
            .expect("webview")
    }
    #[cfg(not(target_os = "linux"))]
    {
        builder.build(window).expect("webview")
    }
}

/// True for a page this app serves itself. The Windows web engine cannot load a custom scheme, so
/// there the same pages arrive as `http://moss-app.localhost/`.
fn is_app_page(url: &str) -> bool {
    url.starts_with("moss-app://localhost/")
        || (cfg!(windows) && url.starts_with("http://moss-app.localhost/"))
}

/// The app's own pages come from this binary; the stylesheet, fonts and theme come from the
/// installed web build, so the screens match the server's.
fn asset(web: &std::path::Path, request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = request.uri().path();
    let embedded: Option<(&str, &'static [u8])> = match path {
        "/" | "/index.html" => Some(("text/html", include_bytes!("../assets/index.html"))),
        "/restore.js" => Some(("text/javascript", include_bytes!("../assets/restore.js"))),
        "/import.js" => Some(("text/javascript", include_bytes!("../assets/import.js"))),
        "/app.js" => Some(("text/javascript", include_bytes!("../assets/app.js"))),
        "/status.js" => Some((
            "text/javascript",
            include_bytes!("../../../network/assets/status.js"),
        )),
        "/connect.js" => Some(("text/javascript", include_bytes!("../assets/connect.js"))),
        "/connect.css" => Some(("text/css", include_bytes!("../assets/connect.css"))),
        _ => None,
    };
    let reply = |status: StatusCode, kind: &str, body: Cow<'static, [u8]>| {
        Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, kind)
            .header(
                "content-security-policy",
                "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'",
            )
            .body(body)
            .expect("response")
    };
    if let Some((kind, body)) = embedded {
        return reply(StatusCode::OK, kind, Cow::Borrowed(body));
    }
    let file = match path {
        "/app.css" | "/boot-theme.js" | "/icon.svg" | "/textures/hero-contours.svg" => {
            Some(path.trim_start_matches('/').to_owned())
        }
        p if p.starts_with("/fonts/") && !p.contains("..") && p.ends_with(".woff2") => {
            Some(p.trim_start_matches('/').to_owned())
        }
        _ => None,
    };
    let kind = match path.rsplit('.').next() {
        Some("css") => "text/css",
        Some("js") => "text/javascript",
        Some("svg") => "image/svg+xml",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    };
    match file.and_then(|f| std::fs::read(web.join(f)).ok()) {
        Some(bytes) => reply(StatusCode::OK, kind, Cow::Owned(bytes)),
        None => reply(StatusCode::NOT_FOUND, "text/plain", Cow::Borrowed(b"")),
    }
}

impl App {
    fn handle(&mut self, event: UserEvent) {
        match event {
            UserEvent::Notice {
                server,
                kind,
                receipt,
            } => {
                if self.current.as_ref() != Some(&server) {
                    return;
                }
                let Some(view) = self.server.as_ref().filter(|view| view.id == server) else {
                    return;
                };
                let (slot, title, body) = match kind.as_str() {
                    "chat" => (0, "Moss chat", "A new reply is ready in Moss."),
                    "reminder" => (
                        1,
                        "Moss notification",
                        "A new notification is waiting in Moss.",
                    ),
                    _ => return,
                };
                if self.preferences.notifications {
                    if self.last_notice[slot].is_some_and(|last| last.elapsed().as_secs() < 3) {
                        return; // No receipt: the next poll retries this batch.
                    }
                    if desktop::notify(title, body).is_err() {
                        return;
                    }
                    self.last_notice[slot] = Some(std::time::Instant::now());
                }
                // JSON encoding keeps the opaque document token out of executable source.
                if let Ok(token) = serde_json::to_string(&receipt) {
                    let _ = view
                        .view
                        .evaluate_script(&format!("window.mossNoticeAck?.({token});"));
                }
            }
            UserEvent::PickFolder(server) => {
                let current = |app: &Self| {
                    app.current.as_ref() == Some(&server)
                        && app
                            .server
                            .as_ref()
                            .is_some_and(|v| v.id == server && v.local)
                };
                if !current(self) {
                    return;
                }
                let picked = restore_picker::choose_folder();
                // The view may have changed while the picker was open.
                if !current(self) {
                    return;
                }
                let path = picked.map(|p| p.to_string_lossy().into_owned());
                if let (Some(view), Ok(reply)) =
                    (self.server.as_ref(), serde_json::to_string(&path))
                {
                    let _ = view
                        .view
                        .evaluate_script(&format!("window.mossFolderPicked?.({reply});"));
                }
            }
            UserEvent::Ipc(body) => {
                if let Ok(message) = serde_json::from_str::<Value>(&body) {
                    self.turn += 1;
                    self.action(&message);
                }
            }
            UserEvent::Later(turn, event) => {
                if turn == self.turn {
                    self.handle(*event);
                } else {
                    eprintln!(
                        "setup: a late result was dropped (turn {turn}, now {})",
                        self.turn
                    );
                }
            }
            UserEvent::CustodyReady(id) => {
                self.pending_custody_state = None;
                self.pending_recovery = None;
                self.pending_custody = None;
                self.connect(id);
            }
            UserEvent::RecoveryPending(pending) => {
                let state = pending.state();
                self.pending_recovery =
                    Some((pending.words(), vec![4, 11, 19], pending.id.clone()));
                self.pending_custody = Some((pending.instance.clone(), pending.id.clone()));
                self.pending_custody_state = Some(*pending);
                self.show(state)
            }
            UserEvent::Show(state) => {
                if state["screen"] == "recovery-key" {
                    if let (Some(words), Some(id)) =
                        (state["words"].as_array(), state["id"].as_str())
                    {
                        let words: Vec<String> = words
                            .iter()
                            .filter_map(|w| w.as_str().map(str::to_owned))
                            .collect();
                        let ask: Vec<usize> = state["ask"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(|v| v.as_u64().map(|n| n as usize))
                                    .collect()
                            })
                            .unwrap_or_else(|| vec![4, 11, 19]);
                        self.pending_recovery = Some((words, ask, id.to_owned()));
                        if let Some(instance) = state["instance"].as_str() {
                            self.pending_custody = Some((instance.to_owned(), id.to_owned()));
                        }
                    } else if let (Some(instance), Some(id)) =
                        (state["instance"].as_str(), state["id"].as_str())
                    {
                        self.pending_custody = Some((instance.to_owned(), id.to_owned()));
                    }
                }
                self.show(state)
            }
            UserEvent::Open(opened) => self.open(opened),
            UserEvent::PublicServer(origin) => self.add_remote(origin, String::new()),
            UserEvent::ShowServers => {
                self.turn += 1;
                self.list_servers();
            }
            UserEvent::ShowDesktop => {
                self.turn += 1;
                self.show_desktop(None);
            }
            UserEvent::OpenLink { server, path } => {
                self.bring_forward();
                let Some(id) = server else { return };
                self.turn += 1;
                if self.store.find(&self.servers, &id).is_none() {
                    return self.list_servers();
                }
                let shown = self.current.as_deref() == Some(id.as_str());
                if let (true, Some(view), Some(path)) = (shown, self.server.as_ref(), path.as_ref())
                {
                    if view.id == id {
                        let _ = view.view.load_url(&format!("{}{path}", view.origin));
                        self.screen.clear();
                        self.restore_views();
                        return;
                    }
                }
                self.pending_link = path.map(|p| (id.clone(), p));
                self.choose(id);
            }
            UserEvent::TrayStop => {
                if let Some((id, _, true)) = desktop::server_status() {
                    self.turn += 1;
                    self.bring_forward();
                    self.confirm_stop(id);
                }
            }
            UserEvent::CheckUpdates => {
                self.turn += 1;
                self.bring_forward();
                self.check_updates(true);
            }
            UserEvent::UpdateChecked { state, manual } => {
                if state.is_null() {
                    return self.check_updates(manual);
                }
                self.update_checked(state, manual);
            }
            UserEvent::UpdateProgress(done) => {
                if self.updating {
                    let version = self.update_version.clone();
                    self.show(json!({"screen":"updating","version":version,"done":done}));
                }
            }
            UserEvent::UpdateFinished(state) => {
                self.updating = false;
                if state["screen"] == "update-done" {
                    self.turn += 1;
                    self.list_servers();
                } else {
                    self.show(state);
                }
            }
            UserEvent::Disk(next, state) => {
                eprintln!("setup: showing the disk screen");
                self.after_disk = Some(next);
                self.show(state);
            }
            UserEvent::Quit => self.quit = true,
            UserEvent::TrayUnavailable => {
                self.tray = None;
                self.window.set_visible(true);
            }
            UserEvent::Reveal => {
                self.bring_forward();
            }
            UserEvent::Desktop => {
                self.turn += 1;
                self.window.set_visible(true);
                self.window.set_focus();
                self.show_desktop(None);
            }
            UserEvent::Stopped { id, turn, result } => {
                let waiting = self.stopping.as_deref() == Some(&id) && self.screen == "stopping";
                if self.stopping.as_deref() == Some(&id) {
                    self.stopping = None;
                }
                if self.preferences.notifications && result.is_ok() {
                    let _ = desktop::notify(
                        "Moss server stopped",
                        "The local server and its database have stopped.",
                    );
                }
                if self.turn == turn || waiting {
                    match result {
                        Ok(()) => self.list_servers(),
                        Err(problem) => self.show(json!({"screen":"stop-failed", "code":if problem == Problem::ServiceFailed { problem.code() } else { "app_server_stop_failed" }, "reason":problem.reason()})),
                    }
                }
            }
            UserEvent::Connect(id) => self.choose(id),
            UserEvent::Check(id) => {
                if self.current.as_deref() == Some(id.as_str()) {
                    self.check(id);
                }
            }
            UserEvent::WrongCertificate(id, fingerprint) => {
                // Only the page on screen counts; the Servers list keeps the page but clears current.
                let showing = self.current.as_deref() == Some(id.as_str())
                    && self.server.as_ref().is_some_and(|s| s.id == id);
                if !showing {
                    return;
                }
                // No certificate means an error page, so the native check reports why.
                let Some(fingerprint) = fingerprint else {
                    return self.check(id);
                };
                self.server = None;
                let Some(target) = self.store.find(&self.servers, &id) else {
                    return self.list_servers();
                };
                self.show(problem_screen(
                    &target,
                    &Problem::CertificateChanged { fingerprint },
                ));
            }
        }
    }

    fn begin_restore(&mut self) {
        let flow = RestoreFlow::new(&self.store.data, &self.install);
        let state = flow.state();
        self.restore = Some(flow);
        self.show(state);
    }

    fn begin_import(&mut self) {
        self.pending_import_path = None;
        self.pending_import_words.clear();
        let flow = ImportFlow::new(&self.store.data, &self.install);
        let state = flow.state();
        self.docker_import = Some(flow);
        self.show(state);
    }

    fn action(&mut self, message: &Value) {
        let text = |key: &str| {
            message
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        match message
            .get("do")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "retry" if self.restore_entry => {
                self.restore_entry = false;
                self.begin_restore();
            }
            "retry" if self.import_entry => {
                self.import_entry = false;
                self.begin_import();
            }
            "restore" => self.begin_restore(),
            "docker-import" => self.begin_import(),
            "import-pick" if self.screen == "docker-import" => {
                if let Some(path) = restore_picker::choose() {
                    if let Some(flow) = self.docker_import.as_mut() {
                        self.pending_import_path = Some(path.clone());
                        let state = flow.select(path);
                        self.show(state);
                    }
                }
            }
            "import-check" if self.screen == "docker-import" => {
                if let (Some(path), Some(flow)) = (
                    self.pending_import_path.clone(),
                    self.docker_import.as_mut(),
                ) {
                    // A rejected name still re-reads the export, so the screen keeps its facts.
                    let rejected = message
                        .get("destinations")
                        .and_then(|chosen| flow.set_destinations(chosen).err());
                    let mut words: Vec<String> = text("words")
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect();
                    // Checking again after choosing folders reuses the words already typed.
                    if words.is_empty() {
                        words = self.pending_import_words.clone();
                    }
                    self.pending_import_words = words.clone();
                    // Checking reads the whole export, so it runs off the window thread.
                    let mut flow = flow.clone();
                    let turn = self.turn;
                    let proxy = self.proxy.clone();
                    self.runtime.spawn_blocking(move || {
                        let mut state = flow.check(path, &words);
                        if let Some(reason) = rejected {
                            state = ImportFlow::with_refusal(state, reason);
                        }
                        let _ = proxy
                            .send_event(UserEvent::Later(turn, Box::new(UserEvent::Show(state))));
                    });
                }
            }
            "import-move" if self.screen == "docker-import" => {
                if let (Some(flow), Some(path)) =
                    (self.docker_import.clone(), self.pending_import_path.clone())
                {
                    let words = self.pending_import_words.clone();
                    self.show(json!({"screen":"importing"}));
                    let turn = self.turn;
                    let proxy = self.proxy.clone();
                    self.runtime.spawn_blocking(move || {
                        let state = flow.run(&path, &words, |_| ());
                        let _ = proxy
                            .send_event(UserEvent::Later(turn, Box::new(UserEvent::Show(state))));
                    });
                }
            }
            "import-report" if self.screen == "docker-import-result" => {
                if let Some(flow) = self.docker_import.as_ref() {
                    self.show(flow.reconciliation());
                }
            }
            "import-activate" if self.screen == "docker-import-result" => {
                if let Some(flow) = self.docker_import.clone() {
                    let install = self.install.clone();
                    let turn = self.turn;
                    let proxy = self.proxy.clone();
                    let digest = flow.reconciliation()["approvalDigest"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned();
                    self.runtime.spawn_blocking(move || {
                        let destination = flow.destination.clone();
                        let state = flow.activate(&digest, |_| {
                            moss_launcher::database::ensure_database(&install, &destination, false)
                                .map_err(|_| "database start failed".to_string())
                        });
                        let _ = proxy
                            .send_event(UserEvent::Later(turn, Box::new(UserEvent::Show(state))));
                    });
                }
            }
            "import-open" if self.screen == "docker-import-done" => {
                if let Some(flow) = self.docker_import.take() {
                    self.choose(format!(
                        "local:{}",
                        flow.destination.file_name().unwrap().to_string_lossy()
                    ));
                }
            }
            "restore-pick" if self.screen == "restore" => {
                if let Some(path) = restore_picker::choose() {
                    if let Some(flow) = self.restore.as_mut() {
                        let state = flow.select(path);
                        self.show(state);
                    }
                }
            }
            "restore-run" if self.screen == "restore" => {
                if let Some(flow) = self.restore.clone() {
                    let words: Vec<String> = text("words")
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect();
                    self.show(json!({"screen":"restoring"}));
                    let turn = self.turn;
                    let proxy = self.proxy.clone();
                    self.runtime.spawn_blocking(move || {
                        let state = flow.run(&words, |_| ());
                        let _ = proxy
                            .send_event(UserEvent::Later(turn, Box::new(UserEvent::Show(state))));
                    });
                }
            }
            "restore-finish" if self.screen == "restore-setup" => {
                if let Some(flow) = self.restore.clone() {
                    self.show(json!({"screen":"restoring", "finishingSetup":true}));
                    let turn = self.turn;
                    let proxy = self.proxy.clone();
                    self.runtime.spawn_blocking(move || {
                        let state = flow.finish_setup();
                        let _ = proxy
                            .send_event(UserEvent::Later(turn, Box::new(UserEvent::Show(state))));
                    });
                }
            }
            "restore-open" if self.screen == "restore-done" => {
                if let Some(flow) = self.restore.take() {
                    self.choose(format!(
                        "local:{}",
                        flow.destination.file_name().unwrap().to_string_lossy()
                    ));
                }
            }
            "retry" => match self.current.clone().or_else(|| self.servers.last.clone()) {
                Some(id) => self.choose(id),
                None => self.open_first(),
            },
            "start" => {
                let id = if text("id").is_empty() {
                    self.current
                        .clone()
                        .or_else(|| self.servers.last.clone())
                        .unwrap_or_default()
                } else {
                    text("id")
                };
                if let Some(Target::Local { folder, .. }) = self.store.find(&self.servers, &id) {
                    if reach::managed(&self.install)
                        && moss_launcher::service::reset_failure(&folder).is_err()
                    {
                        self.show(problem_screen(
                            &self.store.find(&self.servers, &id).unwrap(),
                            &Problem::ServiceFailed,
                        ));
                        return;
                    }
                    // Clear only the owner's explicit Stop marker. local_or_start serializes
                    // registration and launch using the instance start lock.
                    if std::fs::remove_file(folder.join(moss_launcher::service::STOPPED))
                        .is_err_and(|e| e.kind() != std::io::ErrorKind::NotFound)
                    {
                        self.show(problem_screen(
                            &self.store.find(&self.servers, &id).unwrap(),
                            &Problem::ServiceFailed,
                        ));
                        return;
                    }
                }
                self.choose(id);
            }
            "first-run" => self.show(json!({"screen":"first-run"})),
            "this-computer" => self.this_computer(),
            "new-server" => self.show(json!({"screen":"create", "name": text("name")})),
            "create" => self.create(text("name")),
            "stop" => self.confirm_stop(text("id")),
            "confirm-stop" => {
                let id = text("id");
                if self.pending_stop.take().as_deref() == Some(&id) {
                    self.stop(id);
                }
            }
            "desktop" => self.show_desktop(None),
            "disk-continue" if self.screen == "disk" => {
                if let Some(next) = self.after_disk.take() {
                    self.handle(*next);
                }
            }
            "disk-settings" => disk::open_settings(),
            "check-updates" => self.check_updates(true),
            "update-now" => self.start_update(),
            "update-later" => self.list_servers(),
            "auto-update" => {
                let old = self.preferences.auto_update;
                self.preferences.auto_update = message["enabled"].as_bool().unwrap_or(false);
                let result = self.preferences.save(&self.store);
                if result.is_err() {
                    self.preferences.auto_update = old;
                }
                let text = if self.preferences.auto_update {
                    "Updates install automatically"
                } else {
                    "Automatic updates off"
                };
                self.desktop_result("auto-update", text, result.err(), message.clone());
            }
            "quit" => self.quit = true,
            "login" => {
                let enabled = message["enabled"].as_bool().unwrap_or(false);
                let result = desktop::set_login(&self.store, &self.install, enabled);
                let text = if enabled {
                    "Moss starts at login"
                } else {
                    "Moss won't start at login"
                };
                self.desktop_result("integration", text, result.err(), message.clone());
            }
            "notifications" => {
                let old = self.preferences.notifications;
                self.preferences.notifications =
                    message["enabled"].as_bool().unwrap_or(false) && cfg!(target_os = "linux");
                let result = self.preferences.save(&self.store);
                if result.is_err() {
                    self.preferences.notifications = old;
                }
                let text = if self.preferences.notifications {
                    "Desktop notifications on"
                } else {
                    "Desktop notifications off"
                };
                self.desktop_result("integration", text, result.err(), message.clone());
            }
            "test-notification" => {
                let error = if self.preferences.notifications {
                    desktop::notify("Moss", "Desktop notifications are on.").err()
                } else {
                    None
                };
                self.desktop_result(
                    "integration",
                    "Test notification sent",
                    error,
                    message.clone(),
                );
            }
            "another" => self.show(json!({
                "screen":"add", "first": self.servers.last.is_none(), "address": text("address"),
            })),
            "probe" => self.probe(text("address")),
            "confirm" => {
                if let Some(pin) = self.confirmed(&text("address"), &text("fingerprint")) {
                    self.add_remote(text("address"), pin);
                }
            }
            "accept-new" => {
                let id = text("id");
                let Some(origin) = self
                    .servers
                    .remotes
                    .iter()
                    .find(|r| r.id == id)
                    .map(|r| r.origin.clone())
                else {
                    return;
                };
                if let Some(pin) = self.confirmed(&origin, &text("fingerprint")) {
                    if let Some(remote) = self.servers.remotes.iter_mut().find(|r| r.id == id) {
                        remote.pin = pin;
                    }
                    self.save();
                    self.connect(id);
                }
            }
            "recovery-print"
                if self.screen == "recovery-key" && self.pending_recovery.is_some() =>
            {
                let _ = self.connect.print();
            }
            "recovery-save" if self.screen == "recovery-key" => {
                if let Some((words, _, _)) = &self.pending_recovery {
                    recovery_export::save(&words.join(" "));
                }
            }
            "recovery-settings" if self.screen == "recovery-key" => recovery_export::settings(),
            "recovery-check" => self.recovery_check(message),
            "recovery-retry" => self.recovery_retry(),
            "servers" => self.list_servers(),
            "open" => self.choose(text("id")),
            "backups" => self.handle(UserEvent::OpenLink {
                server: Some(text("id")),
                path: Some("/settings/backups".to_owned()),
            }),
            "remove" => self.remove(text("id")),
            _ => {}
        }
    }

    /// The pin the certificate screen showed for this address, when the page echoes it back.
    fn confirmed(&mut self, address: &str, fingerprint: &str) -> Option<String> {
        let (shown_address, shown) = self.shown_pin.take()?;
        (shown_address == address && shown == fingerprint).then_some(shown)
    }

    fn save(&self) {
        if self.store.save(&self.servers).is_err() {
            eprintln!("moss-app: could not save the server list");
        }
    }

    /// Opens this computer's default server, setting it up first when it does not exist yet.
    fn this_computer(&mut self) {
        let id = store::local_id("default");
        let set_up = self
            .store
            .targets(&self.servers)
            .iter()
            .any(|t| t.id() == id);
        if set_up {
            return self.choose(id);
        }
        // A server that already exists here (imported or restored) opens instead of a new one.
        if self.store.opening_local(&self.servers) != store::Opening::FirstRun {
            return self.open_local();
        }
        self.create("default".into());
    }

    fn open_local(&mut self) {
        match self.store.opening_local(&self.servers) {
            store::Opening::Open(id) => self.choose(id),
            store::Opening::List => self.list_servers(),
            store::Opening::FirstRun => self.show(json!({"screen":"first-run"})),
        }
    }

    /// Opens the only server this app can see, lists several, or asks the first-run question.
    fn open_first(&mut self) {
        match self.store.opening(&self.servers) {
            store::Opening::Open(id) => self.choose(id),
            store::Opening::List => self.list_servers(),
            store::Opening::FirstRun => self.show(json!({"screen":"first-run"})),
        }
    }

    /// Makes a local server (folder, certificate, database) and opens it.
    fn create(&mut self, name: String) {
        if !store::valid_instance(&name) {
            return self.show(
                json!({"screen":"create", "name": name, "error": provision::Failure::BadName.reason()}),
            );
        }
        let label = if name == "default" {
            "This computer".to_owned()
        } else {
            format!("This computer ({name})")
        };
        self.show(json!({"screen":"setting-up", "name": label}));
        let (proxy, turn) = (self.proxy.clone(), self.turn);
        let (store, install) = (self.store.clone(), self.install.clone());
        self.runtime.spawn(async move {
            let made = tokio::task::spawn_blocking({
                let name = name.clone();
                let store = store.clone();
                move || provision::create_instance(&store, &install, &name)
            })
            .await;
            let event = match made {
                Ok(Ok(())) => {
                    eprintln!("setup: server folder made");
                    let folder = store.instance_folder(&name);
                    let result = custody_setup(&folder, &name).map(|pending| match pending {
                        Some(pending) => UserEvent::RecoveryPending(Box::new(pending)),
                        None => UserEvent::Connect(store::local_id(&name)),
                    });
                    match result {
                        Ok(next) => {
                            eprintln!("setup: key custody done, checking disk encryption");
                            let found = {
                                let folder = folder.clone();
                                tokio::task::spawn_blocking(move || disk::check(&folder)).await
                            };
                            eprintln!("setup: disk encryption check done");
                            let found = found.unwrap_or_else(|_| {
                                disk::state(bundled_db::at_rest::Status::Unknown, false, "")
                            });
                            UserEvent::Disk(Box::new(next), found)
                        }
                        Err(mut state) => {
                            state["instance"] = json!(name);
                            state["id"] = json!(store::local_id(&name));
                            UserEvent::Show(state)
                        }
                    }
                }
                Ok(Err(failure)) => UserEvent::Show(
                    json!({"screen":"create", "name": name, "error": failure.reason()}),
                ),
                Err(_) => UserEvent::Show(
                    json!({"screen":"create", "name": name, "error": provision::Failure::Other.reason()}),
                ),
            };
            let _ = proxy.send_event(UserEvent::Later(turn, Box::new(event)));
        });
    }

    fn updater(&self) -> Option<updates::Updates> {
        updates::Updates::for_server(
            &self.install,
            &self.store,
            &self.servers,
            self.current.as_deref(),
        )
    }

    /// Asks the feed what it offers. A silent check says nothing unless a release is ready.
    fn check_updates(&mut self, manual: bool) {
        let Some(updater) = self.updater() else {
            if manual {
                self.show(json!({"screen":"update-status","status":"none","current":""}));
            }
            return;
        };
        if self.updating {
            return;
        }
        if manual {
            self.show(json!({"screen":"update-status","status":"checking"}));
        }
        let (proxy, turn) = (self.proxy.clone(), self.turn);
        self.runtime.spawn(async move {
            let state = tokio::task::spawn_blocking(move || updater.check())
                .await
                .unwrap_or_else(|_| json!({"screen":"update-status","status":"error","code":"app_update_check_failed"}));
            let event = UserEvent::UpdateChecked { state, manual };
            let _ = proxy.send_event(if manual { UserEvent::Later(turn, Box::new(event)) } else { event });
        });
    }

    fn update_checked(&mut self, state: Value, manual: bool) {
        match updates::next(&state, manual, self.preferences.auto_update) {
            updates::Next::Install(version) => {
                self.update_version = version;
                self.start_update();
            }
            updates::Next::Offer(version) => {
                self.update_version = version.clone();
                self.show(json!({"screen":"update-ready","version":version,
                    "current":state["current"]}));
            }
            updates::Next::Show => self.show(state),
            updates::Next::Nothing => {}
        }
    }

    fn start_update(&mut self) {
        let Some(updater) = self.updater() else {
            return;
        };
        if self.updating {
            return;
        }
        self.updating = true;
        self.current = None;
        self.server = None;
        let version = self.update_version.clone();
        self.show(json!({"screen":"updating","version":version,"done":0}));
        let proxy = self.proxy.clone();
        self.runtime.spawn(async move {
            let progress = proxy.clone();
            let state = tokio::task::spawn_blocking(move || {
                updater.apply(|done| {
                    let _ = progress.send_event(UserEvent::UpdateProgress(done));
                })
            })
            .await
            .unwrap_or_else(|_| {
                json!({"screen":"update-failed","code":"app_update_recovery_needed",
                "message":updates::message("app_update_recovery_needed")})
            });
            let _ = proxy.send_event(UserEvent::UpdateFinished(state));
        });
    }

    /// Redraws Desktop settings with the outcome of one change, shown under its control.
    /// A failure carries the original message so Retry can send it again.
    fn desktop_result(&mut self, control: &str, done: &str, error: Option<String>, retry: Value) {
        let result = match error {
            None => json!({"control":control, "ok":true, "text":done}),
            Some(error) => json!({"control":control, "ok":false, "text":error,
                "code":"app_desktop_integration_failed", "retry":retry}),
        };
        self.show_desktop_with(Some(result));
    }

    fn show_desktop(&mut self, error: Option<String>) {
        let result = error.map(|error| {
            json!({"control":"integration", "ok":false, "text":error,
                "code":"app_desktop_integration_failed"})
        });
        self.show_desktop_with(result);
    }

    fn show_desktop_with(&mut self, result: Option<Value>) {
        self.current = None;
        let version = self.updater().map(|u| u.version_row());
        self.show(json!({"screen":"desktop", "tray":self.tray.is_some(),
            "version":version, "autoUpdate":self.preferences.auto_update,
            "supported":cfg!(any(target_os = "linux", target_os = "macos", windows)), "login":desktop::starts_at_login(&self.store),
            "notifications":self.preferences.notifications, "result":result}));
    }

    fn confirm_stop(&mut self, id: String) {
        if self.stopping.is_some() {
            return self.show(json!({"screen":"stopping", "name":"Moss"}));
        }
        let Some(target @ Target::Local { .. }) = self.store.find(&self.servers, &id) else {
            return self.list_servers();
        };
        self.current = None;
        self.show(json!({"screen":"confirm-stop", "id":id, "name":target.name()}));
    }

    /// Serializes with any in-progress start, then stops the server and its database.
    fn stop(&mut self, id: String) {
        if self.stopping.is_some() {
            return;
        }
        let Some(Target::Local { folder, .. }) = self.store.find(&self.servers, &id) else {
            return self.list_servers();
        };
        if self.server.as_ref().is_some_and(|s| s.id == id) {
            self.server = None;
        }
        self.current = None;
        self.stopping = Some(id.clone());
        self.show(json!({"screen":"stopping", "name":"Moss"}));
        let (proxy, install, turn) = (self.proxy.clone(), self.install.clone(), self.turn);
        self.runtime.spawn(async move {
            let result = reach::stop_local(&install, &folder).await;
            let _ = proxy.send_event(UserEvent::Stopped { id, turn, result });
        });
    }

    fn choose(&mut self, id: String) {
        self.servers.last = Some(id.clone());
        self.save();
        if let Some(Target::Local {
            folder, instance, ..
        }) = self.store.find(&self.servers, &id)
        {
            if folder.join(keystore::custody::LEGACY_CREDENTIALS).exists()
                || folder.join(keystore::custody::BUNDLE_FILE).exists()
            {
                return self.check_custody(instance, id);
            }
        }
        self.connect(id);
    }

    fn check_custody(&mut self, instance: String, id: String) {
        self.pending_custody = Some((instance.clone(), id.clone()));
        self.show(json!({"screen":"recovery-key", "loading":true}));
        let folder = self.store.instance_folder(&instance);
        let (proxy, turn) = (self.proxy.clone(), self.turn);
        self.runtime.spawn(async move {
            let (worker_instance, worker_id) = (instance.clone(), id.clone());
            let result = tokio::task::spawn_blocking(move || {
                match custody_setup(&folder, &worker_instance) {
                    Ok(Some(pending)) => UserEvent::RecoveryPending(Box::new(pending)),
                    Ok(None) => UserEvent::CustodyReady(worker_id),
                    Err(mut state) => {
                        state["instance"] = json!(worker_instance);
                        state["id"] = json!(worker_id);
                        UserEvent::Show(state)
                    }
                }
            })
            .await;
            let event = result.unwrap_or_else(|_| {
                UserEvent::Show(json!({
                    "screen":"recovery-key", "code":"app_keystore_unavailable",
                    "reason":"Check your key store, then try again.", "instance":instance, "id":id
                }))
            });
            let _ = proxy.send_event(UserEvent::Later(turn, Box::new(event)));
        });
    }

    fn recovery_check(&mut self, message: &Value) {
        let Some((words, ask, id)) = self.pending_recovery.clone() else {
            return;
        };
        let checked = message.get("checked").cloned().unwrap_or(Value::Null);
        for position in &ask {
            let typed = checked
                .get(position.to_string())
                .and_then(Value::as_str)
                .unwrap_or("");
            if typed.trim().to_ascii_lowercase() != words[position - 1] {
                return self.show(json!({
                    "screen": "recovery-key", "words": words, "ask": ask,
                    "error": format!("Word {position} does not match.")
                }));
            }
        }
        // Commit and its whole-root scan must not block the window either.
        if let Some(mut pending) = self.pending_custody_state.take() {
            let folder = self.store.instance_folder(&pending.instance);
            let (proxy, turn) = (self.proxy.clone(), self.turn);
            self.show(json!({"screen":"connecting", "name":"This computer"}));
            self.runtime.spawn_blocking(move || {
                let service = pending.service.clone();
                let event = match pending.prepared.commit_with(pending.store.as_mut(), &service) {
                    Ok(_) => UserEvent::CustodyReady(id),
                    Err(error) => {
                        let network_file = folder.join(moss_network::instance::NETWORK_FILE);
                        if let Ok(mut config) = moss_network::config::Config::read(&network_file) {
                            config.credentials = folder.join(keystore::custody::LEGACY_CREDENTIALS);
                            let _ = config.write(&network_file);
                        }
                        UserEvent::Show(json!({
                            "screen":"recovery-key", "code":custody_code(&error), "reason":error.reason(),
                            "instance":pending.instance, "id":pending.id
                        }))
                    }
                };
                let _ = proxy.send_event(UserEvent::Later(turn, Box::new(event)));
            });
        } else {
            self.pending_recovery = None;
            self.pending_custody = None;
            self.connect(id);
        }
    }

    fn recovery_retry(&mut self) {
        if let Some(pending) = &self.pending_custody_state {
            return self.show(pending.state());
        }
        if let Some((instance, id)) = self.pending_custody.clone() {
            self.check_custody(instance, id);
        }
    }

    /// Shows one of the app's own screens, hiding any server page.
    fn show(&mut self, state: Value) {
        self.screen = state["screen"].as_str().unwrap_or_default().to_owned();
        self.pending_stop = if state["screen"] == "confirm-stop" {
            state["id"].as_str().map(str::to_owned)
        } else {
            None
        };
        self.shown_pin = match (
            state["screen"].as_str(),
            state["address"].as_str(),
            state["fingerprint"].as_str(),
        ) {
            (Some("check"), Some(address), Some(fingerprint)) => {
                Some((address.to_owned(), fingerprint.to_owned()))
            }
            _ => None,
        };
        if let Some(server) = &self.server {
            set_view_visible(&server.view, false);
        }
        set_view_visible(&self.connect, true);
        self.window.set_title("Moss");
        let _ = self
            .connect
            .evaluate_script(&format!("window.moss.show({state})"));
    }

    /// Raises the window. A window that is already visible is only focused, because showing it
    /// again would also show the web view that is meant to stay hidden.
    fn bring_forward(&self) {
        if !self.window.is_visible() {
            self.window.set_visible(true);
        }
        self.window.set_focus();
        self.restore_views();
    }

    /// Showing the window shows every web view in it again, so the app's own screen is hidden
    /// again whenever a server page is the one that should be on top.
    fn restore_views(&self) {
        if !self.screen.is_empty() {
            return;
        }
        if let Some(server) = &self.server {
            set_view_visible(&self.connect, false);
            set_view_visible(&server.view, true);
        }
    }

    fn connect(&mut self, id: String) {
        if self.stopping.as_deref() == Some(&id) {
            return self.show(json!({"screen":"stopping", "name":"Moss"}));
        }
        let Some(target) = self.store.find(&self.servers, &id) else {
            return self.list_servers();
        };
        self.current = Some(id.clone());
        let name = target.name();
        self.show(json!({"screen":"connecting", "name": name}));
        safety_core::diag::note(
            "desktop-connection",
            "connecting",
            &[(
                "server",
                if matches!(target, Target::Local { .. }) {
                    "this computer"
                } else {
                    "another computer"
                },
            )],
        );
        let (proxy, turn) = (self.proxy.clone(), self.turn);
        let install = self.install.clone();
        self.runtime.spawn(async move {
            let reached = match &target {
                Target::Local { folder, .. } => reach::local_or_start(&install, folder)
                    .await
                    .map(|(running, der)| (running.origin, der)),
                Target::Remote(remote) => reach::hello(&remote.origin, &remote.pin)
                    .await
                    .map(|(_, der)| (remote.origin.clone(), der)),
            };
            let event = match reached {
                Ok((origin, certificate)) => {
                    safety_core::diag::step("desktop-connection", "connected");
                    UserEvent::Open(Opened {
                    id,
                    name,
                    origin,
                    certificate,
                    os_trust: matches!(&target, Target::Remote(remote) if remote.pin.is_empty()),
                    local: matches!(&target, Target::Local { .. }),
                    })
                }
                Err(problem) => UserEvent::Show(problem_screen(&target, &problem)),
            };
            let _ = proxy.send_event(UserEvent::Later(turn, Box::new(event)));
        });
    }

    /// Re-checks the current server after a page failed to load. The page stays if it answers.
    fn check(&mut self, id: String) {
        let Some(target) = self.store.find(&self.servers, &id) else {
            return;
        };
        let (proxy, turn) = (self.proxy.clone(), self.turn);
        self.runtime.spawn(async move {
            let problem = match &target {
                Target::Local { folder, .. } => reach::local(folder).await.err(),
                Target::Remote(remote) => reach::hello(&remote.origin, &remote.pin).await.err(),
            };
            if let Some(problem) = problem {
                let screen = UserEvent::Show(problem_screen(&target, &problem));
                let _ = proxy.send_event(UserEvent::Later(turn, Box::new(screen)));
            }
        });
    }

    fn probe(&mut self, address: String) {
        let origin = match reach::parse_origin(&address) {
            Ok(origin) => origin,
            Err(error) => {
                return self.show(json!({"screen":"add", "address": address, "error": error, "first": self.servers.last.is_none()}))
            }
        };
        // Re-adding a saved address must never replace a user-confirmed pin with OS trust.
        if let Some(remote) = self.servers.remotes.iter().find(|r| r.origin == origin) {
            return self.choose(remote.id.clone());
        }
        self.show(json!({"screen":"connecting", "name": origin.trim_start_matches("https://")}));
        let first = self.servers.last.is_none();
        let (proxy, turn) = (self.proxy.clone(), self.turn);
        self.runtime.spawn(async move {
            if reach::has_os_trust(&origin).await {
                let _ = proxy.send_event(UserEvent::Later(turn, Box::new(UserEvent::PublicServer(origin))));
                return;
            }
            let state = match reach::peek_certificate(&origin).await {
                Ok(fingerprint) => json!({"screen":"check", "address": origin, "fingerprint": fingerprint}),
                Err(problem) => json!({"screen":"add", "address": origin, "error": problem.reason(), "first": first}),
            };
            let _ = proxy.send_event(UserEvent::Later(turn, Box::new(UserEvent::Show(state))));
        });
    }

    fn add_remote(&mut self, address: String, pin: String) {
        let Ok(origin) = reach::parse_origin(&address) else {
            return self.list_servers();
        };
        let name = origin.trim_start_matches("https://").to_owned();
        let id = match self.servers.remotes.iter_mut().find(|r| r.origin == origin) {
            Some(existing) => {
                existing.pin = pin;
                existing.id.clone()
            }
            None => {
                let id = uuid::Uuid::new_v4().to_string();
                self.servers.remotes.push(Remote {
                    id: id.clone(),
                    name,
                    origin,
                    pin,
                });
                id
            }
        };
        self.choose(id);
    }

    fn remove(&mut self, id: String) {
        // Only other computers can be removed; this computer's servers stay listed.
        if !self.servers.remotes.iter().any(|r| r.id == id) {
            return self.list_servers();
        }
        self.servers.remotes.retain(|r| r.id != id);
        if self.servers.last.as_deref() == Some(id.as_str()) {
            self.servers.last = None;
        }
        if self.current.as_deref() == Some(id.as_str()) {
            self.current = None;
        }
        if self.server.as_ref().is_some_and(|s| s.id == id) {
            self.server = None;
        }
        self.store.remove_profile(&id);
        self.save();
        self.list_servers();
    }

    fn list_servers(&mut self) {
        self.current = None;
        let targets = self.store.targets(&self.servers);
        let rows: Vec<Value> = targets.iter().map(|t| server_row(t, "Checking…")).collect();
        let extra = json!({
            "update": self.updater().map(|u| u.version_row()),
            "login": desktop::starts_at_login(&self.store),
        });
        self.show(json!({"screen":"servers", "servers": rows, "extra": extra}));
        let (proxy, turn) = (self.proxy.clone(), self.turn);
        let updater = self.updater();
        let login = desktop::starts_at_login(&self.store);
        self.runtime.spawn(async move {
            let mut rows = Vec::new();
            for target in &targets {
                let state = match target {
                    Target::Local { folder, .. } => match reach::local(folder).await {
                        Ok(_) => "Running",
                        Err(_) => "Stopped",
                    },
                    Target::Remote(remote) => match reach::hello(&remote.origin, &remote.pin).await
                    {
                        Ok(_) => "Reachable",
                        Err(_) => "Can't reach",
                    },
                };
                rows.push(server_row(target, state));
            }
            let extra = json!({"update": updater.map(|u| u.version_row()), "login": login});
            let rows =
                UserEvent::Show(json!({"screen":"servers", "servers": rows, "extra": extra}));
            let _ = proxy.send_event(UserEvent::Later(turn, Box::new(rows)));
        });
    }

    fn open(&mut self, opened: Opened) {
        if self.current.as_deref() != Some(opened.id.as_str()) {
            return;
        }
        let reuse = self
            .server
            .as_ref()
            .is_some_and(|s| s.id == opened.id && s.origin == opened.origin);
        let landing = match self.pending_link.take() {
            Some((id, path)) if id == opened.id => path,
            _ => String::from("/today"),
        };
        if reuse {
            if landing != "/today" {
                if let Some(server) = &self.server {
                    let _ = server.view.load_url(&format!("{}{landing}", opened.origin));
                }
            }
        } else {
            self.server = None;
            match self.server_view(&opened, &landing) {
                Ok(view) => self.server = Some(view),
                Err(error) => {
                    eprintln!("moss-app: cannot open the server's pages ({error})");
                    return self.show(json!({"screen":"problem", "name": opened.name, "reason": "This app could not open the server's pages.", "retry": false}));
                }
            }
        }
        self.screen.clear();
        self.restore_views();
        self.window.set_title(&format!("Moss · {}", opened.name));
        if self.preferences.notifications {
            let _ = desktop::notify("Moss connected", &format!("Connected to {}", opened.name));
        }
    }

    fn server_view(&self, opened: &Opened, landing: &str) -> Result<ServerView, String> {
        // A remote server's folders are on another computer, so only a local one gets the picker.
        let picker = if opened.local {
            "window.mossFolderPicker = true;"
        } else {
            ""
        };
        let dir = self.store.profile(&opened.id)?;
        let mut profile = Box::new(WebContext::new(Some(dir)));
        let origin = opened.origin.clone();
        let links = self.proxy.clone();
        let builder = WebViewBuilder::new_with_web_context(&mut profile)
            .with_navigation_handler(move |url| {
                if url == SERVERS_LINK || url == format!("{SERVERS_LINK}/") {
                    let _ = links.send_event(UserEvent::ShowServers);
                    return false;
                }
                if url == DESKTOP_LINK || url == format!("{DESKTOP_LINK}/") {
                    let _ = links.send_event(UserEvent::ShowDesktop);
                    return false;
                }
                if url == origin || url.starts_with(&format!("{origin}/")) {
                    return true;
                }
                external_link::open(&url);
                false
            })
            .with_new_window_req_handler(|url, _| {
                external_link::open(&url);
                NewWindowResponse::Deny
            })
            .with_ipc_handler({
                let proxy = self.proxy.clone();
                let server = opened.id.clone();
                let origin = opened.origin.clone();
                let data = self.store.data.clone();
                let local = opened.local;
                let pin = if opened.os_trust {
                    String::new()
                } else {
                    moss_network::instance::fingerprint(&opened.certificate)
                };
                move |request: Request<String>| {
                    if url::Url::parse(&request.uri().to_string())
                        .is_ok_and(|u| u.origin().ascii_serialization() == origin)
                    {
                        if let Ok(message) = serde_json::from_str::<Value>(request.body()) {
                            if local && message["pickFolder"].as_bool() == Some(true) {
                                let _ = proxy.send_event(UserEvent::PickFolder(server.clone()));
                            }
                            if message["heartbeat"].as_bool() == Some(true) {
                                notifier::mark_app_active(&data, &server);
                            }
                            // Signing out ends background alerts for this server.
                            if message["forget"].as_bool() == Some(true) {
                                let _ = notifier::forget(&data, &server);
                            }
                            // The page registered a device token for the notifier. The client id
                            // is the page's own, so a receipt from either side covers both.
                            if let (Some(client), Some(token)) =
                                (message["client"].as_str(), message["token"].as_str())
                            {
                                if uuid::Uuid::parse_str(client).is_ok() && token.len() <= 128 {
                                    let entry = notifier::Entry {
                                        server: server.clone(),
                                        origin: origin.clone(),
                                        pin: pin.clone(),
                                        client: client.into(),
                                        token: token.into(),
                                    };
                                    if notifier::enroll(&data, entry).is_ok() {
                                        notifier::spawn(&data);
                                    }
                                }
                            }
                            if let (Some(kind @ ("chat" | "reminder")), Some(receipt)) =
                                (message["notice"].as_str(), message["receipt"].as_str())
                            {
                                if receipt.len() <= 128 {
                                    let _ = proxy.send_event(UserEvent::Notice {
                                        server: server.clone(),
                                        kind: kind.into(),
                                        receipt: receipt.into(),
                                    });
                                }
                            }
                        }
                    }
                }
            })
            .with_initialization_script("window.mossApp = true;")
            .with_initialization_script(picker)
            .with_initialization_script(include_str!("../assets/notices.js"));
        let view = build(builder, &self.window);
        #[cfg(target_os = "linux")]
        trust_linux::install(&view, opened, self.proxy.clone())?;
        #[cfg(target_os = "macos")]
        trust_macos::install(&view, opened, self.proxy.clone())?;
        #[cfg(windows)]
        trust_windows::install(&view, opened, self.proxy.clone())?;
        view.load_url(&format!("{}{landing}", opened.origin))
            .map_err(|_| "Cannot load the server")?;
        Ok(ServerView {
            id: opened.id.clone(),
            origin: opened.origin.clone(),
            local: opened.local,
            view,
            _profile: profile,
        })
    }
}

fn problem_screen(target: &Target, problem: &Problem) -> Value {
    let name = target.name();
    let local = matches!(target, Target::Local { .. });
    safety_core::diag::fail_with(
        "desktop-connection",
        "connection-problem",
        "the app could not reach or open the server",
        &[
            ("code", problem.code()),
            (
                "server",
                if local {
                    "this computer"
                } else {
                    "another computer"
                },
            ),
        ],
    );
    let mut state = match problem {
        Problem::CertificateChanged { fingerprint } => match target {
            Target::Remote(remote) => json!({
                "screen":"check", "changed": true, "id": remote.id, "name": name,
                "address": remote.origin, "fingerprint": fingerprint,
            }),
            Target::Local { .. } => {
                return json!({"screen":"problem", "code": Problem::Unreachable.code(), "name": name, "reason": Problem::Unreachable.reason(), "retry": false, "local": true});
            }
        },
        Problem::ServerTooOld => json!({
            "screen":"version", "title": problem.reason().trim_end_matches('.'),
            "detail": format!("This app needs a newer Moss on {name}."),
        }),
        Problem::AppTooOld => json!({
            "screen":"version", "title": problem.reason().trim_end_matches('.'),
            "detail": format!("{name} needs a newer app."),
        }),
        Problem::ServiceStopped | Problem::ServiceFailed => {
            json!({"screen":"problem", "name": name, "reason": problem.reason(), "retry": false, "local": true})
        }
        Problem::NotSetUp => {
            json!({"screen":"problem", "name": name, "reason": problem.reason(), "retry": false, "local": local})
        }
        _ => {
            json!({"screen":"problem", "name": name, "reason": problem.reason(), "retry": true, "local": local})
        }
    };
    state["code"] = json!(problem.code());
    state
}

#[cfg(test)]
mod app_page_tests {
    use super::is_app_page;

    #[test]
    fn only_the_apps_own_pages_count() {
        assert!(is_app_page("moss-app://localhost/index.html"));
        assert_eq!(
            is_app_page("http://moss-app.localhost/index.html"),
            cfg!(windows)
        );
        assert!(!is_app_page(
            "http://moss-app.localhost.example.com/index.html"
        ));
        assert!(!is_app_page("https://example.com/moss-app://localhost/"));
    }
}

#[cfg(test)]
mod close_tests {
    use super::hides_on_close;

    #[test]
    #[cfg(target_os = "macos")]
    fn mac_close_button_always_hides_the_window() {
        assert!(hides_on_close(true));
        assert!(hides_on_close(false));
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn close_button_hides_to_the_tray_or_quits() {
        assert!(hides_on_close(true));
        assert!(!hides_on_close(false));
    }
}
