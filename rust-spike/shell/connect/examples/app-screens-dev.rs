//! Real local dev instance of the desktop first run, servers, desktop settings and update
//! screens. Every action calls the same library code the app calls; nothing is mocked except
//! the disk result when a fixture is named (a runner has no controlled disk encryption).
//! Usage: app-screens-dev DATA INSTALL INSTANCE WEB PORT TRACE [real|on|off|unknown|unclaimed]
//! Loopback-only; never shipped in the install.
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use bundled_db::at_rest::Status;
use moss_app::docker_import::Flow as ImportFlow;
use moss_app::restore::Flow as RestoreFlow;
use moss_app::store::Target;
use moss_app::updates::{self, Next, Updates};
use moss_app::{disk, servers};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

struct App {
    updates: Updates,
    data: PathBuf,
    install: PathBuf,
    instance: PathBuf,
    web: PathBuf,
    trace: PathBuf,
    origin: String,
    disk: String,
    auto_update: Mutex<bool>,
    /// The release the person was offered.
    version: Mutex<String>,
    /// What the polling page shows while the updater runs, then once it ends.
    live: Mutex<Value>,
}
type Shared = Arc<App>;

fn allowed(headers: &HeaderMap, app: &App) -> bool {
    headers.get("origin").and_then(|h| h.to_str().ok()) == Some(app.origin.as_str())
}

fn mark(app: &App, event: &str) {
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&app.trace)
    {
        let _ = writeln!(file, "{event}");
    }
}

fn disk_state(app: &App) -> Value {
    let message = "Fixture result for the runner";
    match app.disk.as_str() {
        "on" => disk::state(Status::Verified, true, message),
        "off" => disk::state(Status::Off, false, message),
        "unclaimed" => disk::state(Status::Verified, false, message),
        "unknown" => disk::state(Status::Unknown, false, message),
        _ => disk::check(&app.data),
    }
}

fn servers_state(app: &App) -> Value {
    let folder = app.instance.clone();
    let running = moss_network::instance::Running::read(&folder).is_ok();
    let target = Target::Local {
        instance: "default".into(),
        folder,
    };
    let row = servers::row(&target, if running { "Running" } else { "Stopped" });
    json!({"screen":"servers","servers":[row],
        "extra":{"update":app.updates.version_row(),"login":false}})
}

fn desktop_state(app: &App) -> Value {
    json!({"screen":"desktop","tray":true,"version":app.updates.version_row(),
        "autoUpdate":*app.auto_update.lock().unwrap(),"supported":true,"login":false,
        "notifications":false,"code":"","error":null})
}

/// Runs the updater off the request thread and records progress where `/state` reads it.
fn start_update(app: &Shared) -> Value {
    let version = app.version.lock().unwrap().clone();
    let first = json!({"screen":"updating","version":version,"done":0});
    *app.live.lock().unwrap() = first.clone();
    let app = app.clone();
    std::thread::spawn(move || {
        let progress = |done: usize| {
            *app.live.lock().unwrap() = json!({"screen":"updating","version":app.version.lock().unwrap().clone(),"done":done});
        };
        let state = app.updates.apply(progress);
        mark(&app, &format!("update-finished {}", state["screen"]));
        *app.live.lock().unwrap() = if state["screen"] == "update-done" {
            servers_state(&app)
        } else {
            state
        };
    });
    first
}

async fn action(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(value): Json<Value>,
) -> Response {
    if !allowed(&headers, &app) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let kind = value["do"].as_str().unwrap_or("").to_owned();
    mark(&app, &format!("action {kind}"));
    let state = match kind.as_str() {
        "retry" | "first-run" => json!({"screen":"first-run"}),
        "this-computer" => disk_state(&app),
        "disk-continue" => servers_state(&app),
        "disk-settings" => {
            mark(&app, "disk-settings");
            disk_state(&app)
        }
        "another" => json!({"screen":"add","first":false,"address":""}),
        "restore" => RestoreFlow::new(&app.data, &app.install).state(),
        "docker-import" => ImportFlow::new(&app.data, &app.install).state(),
        "servers" | "update-later" => servers_state(&app),
        "desktop" => desktop_state(&app),
        "auto-update" => {
            *app.auto_update.lock().unwrap() = value["enabled"].as_bool().unwrap_or(false);
            desktop_state(&app)
        }
        "backups" => {
            let origin = moss_network::instance::Running::read(&app.instance)
                .map(|r| r.origin)
                .unwrap_or_default();
            json!({"open": format!("{origin}/settings/backups")})
        }
        "check-updates" => {
            let app2 = app.clone();
            let found = tokio::task::spawn_blocking(move || app2.updates.check())
                .await
                .unwrap();
            match updates::next(&found, true, *app.auto_update.lock().unwrap()) {
                Next::Offer(version) => {
                    *app.version.lock().unwrap() = version.clone();
                    json!({"screen":"update-ready","version":version,"current":found["current"]})
                }
                Next::Install(version) => {
                    *app.version.lock().unwrap() = version;
                    start_update(&app)
                }
                _ => found,
            }
        }
        "update-now" => start_update(&app),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    Json(state).into_response()
}

async fn state(State(app): State<Shared>) -> Response {
    Json(app.live.lock().unwrap().clone()).into_response()
}

async fn asset(State(app): State<Shared>, Path(path): Path<String>) -> Response {
    let (kind, bytes): (&str, Vec<u8>) = match path.as_str() {
        "connect.js" => (
            "text/javascript",
            include_bytes!("../assets/connect.js").to_vec(),
        ),
        "restore.js" => (
            "text/javascript",
            include_bytes!("../assets/restore.js").to_vec(),
        ),
        "import.js" => (
            "text/javascript",
            include_bytes!("../assets/import.js").to_vec(),
        ),
        "app.js" => (
            "text/javascript",
            include_bytes!("../assets/app.js").to_vec(),
        ),
        "connect.css" => ("text/css", include_bytes!("../assets/connect.css").to_vec()),
        "dev.js" => (
            "text/javascript",
            include_bytes!("../assets/app-screens-dev.js").to_vec(),
        ),
        "app.css" => (
            "text/css",
            std::fs::read(app.web.join("app.css")).unwrap_or_default(),
        ),
        "boot-theme.js" => ("text/javascript", Vec::new()),
        p if p.starts_with("fonts/") && !p.contains("..") => (
            "font/woff2",
            std::fs::read(app.web.join(p)).unwrap_or_default(),
        ),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([("content-type", kind)], bytes).into_response()
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert!(
        args.len() == 7 || args.len() == 8,
        "app-screens-dev DATA INSTALL INSTANCE WEB PORT TRACE [DISK]"
    );
    let data = std::path::absolute(&args[1]).unwrap();
    let install = std::path::absolute(&args[2]).unwrap();
    let instance = std::path::absolute(&args[3]).unwrap();
    let web = std::path::absolute(&args[4]).unwrap();
    let port: u16 = args[5].parse().unwrap();
    moss_app::store::private_dir(&data).unwrap();
    let updates = Updates::new(&install, &instance).expect("INSTALL must be programs/versions/X");
    let origin = format!("https://127.0.0.1:{port}");
    let tls = data.join("dev-tls");
    moss_network::tls::local_certificate_with_command(
        &tls,
        std::slice::from_ref(&origin),
        moss_launcher::runtime::command(&install, "openssl"),
    )
    .unwrap();
    let acceptor =
        moss_network::tls::acceptor(&tls.join("certificate.pem"), &tls.join("key.pem")).unwrap();
    let app = Arc::new(App {
        updates,
        data,
        install,
        instance,
        web,
        trace: args[6].clone().into(),
        origin,
        disk: args.get(7).cloned().unwrap_or_else(|| "real".into()),
        auto_update: Mutex::new(false),
        version: Mutex::new(String::new()),
        live: Mutex::new(Value::Null),
    });
    let html = include_str!("../assets/index.html").replace(
        "<script src=\"/restore.js\"",
        "<script src=\"/dev.js\"></script><script src=\"/restore.js\"",
    );
    let router = Router::new()
        .route("/", get(move || async { Html(html) }))
        .route("/action", post(action))
        .route("/state", get(state))
        .route("/{*path}", get(asset))
        .with_state(app);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .unwrap();
    println!("app-screens-dev ready");
    moss_network::tls::serve(listener, acceptor, router)
        .await
        .unwrap();
}
