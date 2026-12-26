use access_context::AccessContext;
use moss_module_host::runtime::{authorize, DenyPorts, Host, Limits, Request};
use serde_json::{json, Value};
use std::sync::Arc;

fn component() -> Vec<u8> {
    std::fs::read(
        std::env::var("NEWS_COMPONENT_WASM")
            .expect("Run modules/news/tools/check.sh to build the component"),
    )
    .unwrap()
}
fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}
fn call(kind: &str, payload: &str) -> anyhow::Result<String> {
    Host::new(Limits::default()).unwrap().call(
        &component(),
        Arc::new(moss_news_host::package::manifest().unwrap()),
        AccessContext::new(uuid::Uuid::new_v4(), "news-package"),
        Arc::new(DenyPorts),
        kind,
        payload,
    )
}

#[test]
fn the_component_loads_with_the_real_host() {
    assert_eq!(call("health", "{}").unwrap(), "{}");
}

#[test]
fn an_unknown_route_is_a_plain_404() {
    let out = call(
        "route",
        r#"{"method":"GET","path":"/nope","params":{},"query":{},"body":null}"#,
    )
    .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap()["status"], 404);
}

#[test]
fn a_job_is_refused_with_fixed_text() {
    let err = call(
        "job",
        &json!({"queue":"news-x","payload":{"title":"SECRET-TITLE"}}).to_string(),
    )
    .unwrap_err();
    assert!(!format!("{err:#}").contains("SECRET-TITLE"));
}

#[test]
fn the_package_builds_and_the_manifest_validates() {
    let files = moss_news_host::package::files(&root(), &component()).unwrap();
    assert_eq!(files.keys().filter(|k| k.starts_with("sql/")).count(), 10);
    for needed in [
        "moss.module.json",
        "code/module.wasm",
        "LICENSE",
        "NOTICE",
        "CHANGELOG.md",
    ] {
        assert!(files.contains_key(needed), "{needed} missing");
    }
    assert!(moss_news_host::package::pack(&root(), &component()).is_ok());
}

#[test]
fn the_screens_and_the_menu_entry_are_declared_and_shipped() {
    let manifest = moss_news_host::package::manifest().unwrap();
    let files = moss_news_host::package::files(&root(), &component()).unwrap();
    assert_eq!(
        manifest.screens.get("/news").map(String::as_str),
        Some("ui/index.html")
    );
    assert_eq!(
        manifest
            .screens
            .get("/news/today-widget")
            .map(String::as_str),
        Some("ui/widget.html")
    );
    for file in manifest.screens.values() {
        assert!(files.contains_key(file), "{file} missing from the package");
    }
    assert_eq!(manifest.navigation.len(), 1);
    assert_eq!(manifest.navigation[0]["path"], "/news");
    for helper in [
        "ui/screen-api.mjs",
        "ui/story-menu.mjs",
        "ui/app.mjs",
        "ui/widget.mjs",
        "ui/view.mjs",
        "ui/lead-art.mjs",
        "ui/news.css",
        "ui/widget.css",
    ] {
        assert!(files.contains_key(helper), "{helper} missing");
    }
}

#[test]
fn the_settings_screen_ships_with_every_file_it_loads() {
    let files = moss_news_host::package::files(&root(), &component()).unwrap();
    let manifest = moss_news_host::package::manifest().unwrap();
    assert_eq!(manifest.screens["/settings/news"], "ui/settings.html");
    for name in [
        "settings.html",
        "settings.mjs",
        "topics.mjs",
        "add-source.mjs",
        "feedback.mjs",
        "parts.mjs",
        "domain.mjs",
        "api.mjs",
        "dom.mjs",
        "guest-bridge.mjs",
        "news-settings.css",
    ] {
        assert!(
            files.contains_key(&format!("ui/{name}")),
            "ui/{name} missing"
        );
    }
}

#[test]
fn the_package_asks_only_for_its_own_resources() {
    let manifest = moss_news_host::package::manifest().unwrap();
    let ask = |port: &str, operation: &str, resource: &str, parameters: Value| {
        authorize(
            &manifest,
            port,
            &Request {
                operation: operation.into(),
                resource: resource.into(),
                parameters,
            },
        )
    };
    let select = || json!({"kind":"select"});
    assert!(ask("db", "query", "app.news_prefs", select()).is_ok());
    assert!(ask("db", "query", "app.users", select()).is_err());
    assert!(ask("db", "query", "app.preferences", select()).is_err());
    assert!(ask("db", "query", "app.sports_follows", select()).is_err());
    assert!(ask("kv", "preference.read", "locale", json!({})).is_err());
    assert!(ask("kv", "get", "memory.core", json!({})).is_err());
    assert!(ask("jobs", "schedule", "news-x", json!({})).is_err());
    assert!(ask("network", "fetch", "example.test", json!({})).is_err());
}

#[test]
fn changing_one_byte_of_the_legacy_sql_stops_the_build() {
    let scratch = tempfile::tempdir().unwrap();
    let copy = scratch.path();
    std::fs::copy(root().join("LICENSE"), copy.join("LICENSE")).unwrap();
    let from = root().join("packages/news");
    let to = copy.join("packages/news/sql");
    std::fs::create_dir_all(&to).unwrap();
    for entry in std::fs::read_dir(from.join("sql")).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
    }
    let own = copy.join("modules/news/sql");
    std::fs::create_dir_all(&own).unwrap();
    for entry in std::fs::read_dir(root().join("modules/news/sql")).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), own.join(entry.file_name())).unwrap();
    }
    assert!(
        moss_news_host::package::files(copy, &component()).is_ok(),
        "untouched copy builds"
    );
    let first = moss_news_host::package::manifest()
        .unwrap()
        .database
        .migrations[0]
        .clone();
    let target = copy.join("packages/news").join(first);
    let mut bytes = std::fs::read(&target).unwrap();
    bytes.push(b' ');
    std::fs::write(&target, bytes).unwrap();
    let err = moss_news_host::package::files(copy, &component()).unwrap_err();
    assert!(
        format!("{err:#}").contains("Legacy News SQL changed"),
        "{err:#}"
    );
}
