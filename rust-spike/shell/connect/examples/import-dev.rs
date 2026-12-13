//! Real local dev instance of the desktop Docker import screen. No mocked replies.
//! Usage: import-dev DATA INSTALL PORT TRACE [PICK]. Loopback-only; never shipped in the install.
//! PICK stands in for the native file chooser: Choose selects that path instead of an upload,
//! so an export larger than the upload limit still goes through the real screen.
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use moss_app::docker_import::Flow;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

struct App {
    flow: Mutex<Flow>,
    words: Mutex<Vec<String>>,
    install: PathBuf,
    data: PathBuf,
    trace: PathBuf,
    origin: String,
    pick: Option<PathBuf>,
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

/// The export the owner chose: the picked path when one was given, otherwise the upload.
fn chosen(app: &App, flow: &Flow) -> std::path::PathBuf {
    app.pick.clone().unwrap_or_else(|| {
        app.data
            .join(flow.state()["file"].as_str().unwrap_or("selected.mossbak"))
    })
}

async fn choose(State(app): State<Shared>, headers: HeaderMap, bytes: Bytes) -> Response {
    if !allowed(&headers, &app) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some(path) = app.pick.clone() {
        return Json(app.flow.lock().unwrap().select(path)).into_response();
    }
    let name = headers
        .get("x-moss-filename")
        .and_then(|v| v.to_str().ok())
        .filter(|n| !n.contains(['/', '\\', ':']) && n.ends_with(".mossbak"))
        .unwrap_or("selected.mossbak");
    let path = app.data.join(name);
    if moss_network::config::private_write(&path, &bytes).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    Json(app.flow.lock().unwrap().select(path)).into_response()
}

async fn action(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(value): Json<Value>,
) -> Response {
    if !allowed(&headers, &app) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match value["do"].as_str().unwrap_or("") {
        "retry" | "docker-import" => Json(app.flow.lock().unwrap().state()).into_response(),
        "first-run" => {
            *app.flow.lock().unwrap() = Flow::new(&app.data, &app.install);
            Json(json!({"screen":"first-run"})).into_response()
        }
        "import-check" => {
            let mut words: Vec<String> = value["words"]
                .as_str()
                .unwrap_or("")
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            if words.is_empty() {
                words = app.words.lock().unwrap().clone();
            }
            *app.words.lock().unwrap() = words.clone();
            let rejected = value
                .get("destinations")
                .and_then(|chosen| app.flow.lock().unwrap().set_destinations(chosen).err());
            let path = chosen(&app, &app.flow.lock().unwrap());
            let app2 = app.clone();
            let result =
                tokio::task::spawn_blocking(move || app2.flow.lock().unwrap().check(path, &words))
                    .await
                    .unwrap();
            let result = match rejected {
                Some(reason) => Flow::with_refusal(result, reason),
                None => result,
            };
            Json(result).into_response()
        }
        "import-move" => {
            let words = app.words.lock().unwrap().clone();
            let app2 = app.clone();
            let result = tokio::task::spawn_blocking(move || {
                let flow = app2.flow.lock().unwrap();
                let path = chosen(&app2, &flow);
                flow.run(&path, &words, |event| mark(&app2, event))
            })
            .await
            .unwrap();
            Json(result).into_response()
        }
        "import-report" => Json(app.flow.lock().unwrap().reconciliation()).into_response(),
        "import-activate" => {
            let app2 = app.clone();
            let result = tokio::task::spawn_blocking(move || {
                let flow = app2.flow.lock().unwrap();
                let digest = flow.reconciliation()["approvalDigest"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                // Same start step as the desktop's activation.
                flow.activate(&digest, |_| {
                    mark(&app2, "import-started");
                    moss_launcher::database::ensure_database(
                        &app2.install,
                        &flow.destination,
                        false,
                    )
                    .map_err(|_| "database start failed".to_string())
                })
            })
            .await
            .unwrap();
            Json(result).into_response()
        }
        "import-open" => {
            let destination = app.flow.lock().unwrap().destination.clone();
            Json(json!({"screen":"docker-import-done","destination":destination})).into_response()
        }
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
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
            include_bytes!("../assets/import-dev.js").to_vec(),
        ),
        "app.css" => (
            "text/css",
            std::fs::read(app.install.join("web/app.css")).unwrap_or_default(),
        ),
        "boot-theme.js" => ("text/javascript", Vec::new()),
        p if p.starts_with("fonts/") && !p.contains("..") => (
            "font/woff2",
            std::fs::read(app.install.join("web").join(p)).unwrap_or_default(),
        ),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([("content-type", kind)], bytes).into_response()
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    assert!(
        matches!(args.len(), 5 | 6),
        "import-dev DATA INSTALL PORT TRACE [PICK]"
    );
    let data = std::path::absolute(&args[1]).unwrap();
    let install = std::path::absolute(&args[2]).unwrap();
    let port: u16 = args[3].parse().unwrap();
    moss_app::store::private_dir(&data).unwrap();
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
        flow: Mutex::new(Flow::new(&data, &install)),
        words: Mutex::new(Vec::new()),
        install,
        data,
        trace: args[4].clone().into(),
        origin,
        pick: args.get(5).map(|p| std::path::absolute(p).unwrap()),
    });
    let html = include_str!("../assets/index.html")
        .replace(
            "<script src=\"/restore.js\"",
            "<script src=\"/dev.js\"></script><script src=\"/restore.js\"",
        )
        .replace(
            "<script src=\"/dev.js\"",
            if args.len() == 6 {
                "<script>window.mossDevPick = true;</script><script src=\"/dev.js\""
            } else {
                "<script src=\"/dev.js\""
            },
        );
    let router = Router::new()
        .route("/", get(move || async { Html(html) }))
        .route("/choose", post(choose))
        .route("/action", post(action))
        .route("/{*path}", get(asset))
        .layer(DefaultBodyLimit::max(1024 * 1024 * 1024))
        .with_state(app);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .unwrap();
    println!("import-dev ready");
    moss_network::tls::serve(listener, acceptor, router)
        .await
        .unwrap();
}
