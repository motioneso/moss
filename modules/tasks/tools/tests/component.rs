use access_context::AccessContext;
use moss_module_host::runtime::{DenyPorts, Host, Limits};
use std::sync::Arc;

#[test]
fn rust_component_runs_without_native_adapter_or_wasi() {
    let path =
        std::env::var_os("TASKS_COMPONENT").expect("Set TASKS_COMPONENT to the built component");
    let wasm = std::fs::read(path).unwrap();
    let manifest = Arc::new(moss_tasks_checks::manifest().unwrap());
    let host = Host::new(Limits::default()).unwrap();
    host.validate(&wasm, &manifest).unwrap();
    let invoke = |kind: &str, payload: &str| {
        host.call(
            &wasm,
            manifest.clone(),
            AccessContext::new(uuid::Uuid::new_v4(), "component-check"),
            Arc::new(DenyPorts),
            kind,
            payload,
        )
    };
    assert_eq!(invoke("health", "").unwrap(), "{}");
    assert_eq!(invoke("install", "").unwrap(), "{}");
    assert!(invoke("unknown", "{}").is_err());
    let invalid = serde_json::json!({
        "method":"POST","path":"/tasks","params":{},"query":{},
        "body":{"title":"x","status":"invalid"}
    });
    let rejected: serde_json::Value =
        serde_json::from_str(&invoke("route", &invalid.to_string()).unwrap()).unwrap();
    assert_eq!(rejected["status"], 400);
    assert_eq!(
        rejected["body"]["error"],
        "body/status must be equal to one of the allowed values"
    );
}

#[test]
fn archive_contains_real_component_and_original_migrations() {
    let wasm =
        std::fs::read(std::env::var_os("TASKS_COMPONENT").expect("Build Tasks component first"))
            .unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let files = moss_tasks_checks::package_files(&root, wasm.clone()).unwrap();
    let bytes = moss_module_host::archive::pack(&files).unwrap();
    assert_eq!(bytes, moss_module_host::archive::pack(&files).unwrap());
    let package = moss_module_host::archive::Package::read(
        &bytes,
        &moss_module_host::trust::digest(&bytes),
        &"0.1.0".parse().unwrap(),
    )
    .unwrap();
    assert_eq!(package.files["code/module.wasm"], wasm);
    assert_eq!(package.manifest.database.migrations.len(), 9);
    for (path, original) in moss_tasks_checks::legacy_files(&root).unwrap() {
        assert_eq!(package.files[&path], original);
    }
    assert_eq!(package.manifest.id, "tasks");
}

/// Exercise the native server's fuel ceiling, not the unmetered native route adapter.
#[test]
fn saved_task_list_fits_the_declared_component_budget() {
    use moss_module_host::runtime::{CallScope, Ports, Request};
    use serde_json::{json, Value};

    struct SavedTasks;
    impl Ports for SavedTasks {
        fn invoke(
            &self,
            scope: &CallScope,
            port: &str,
            request: &Request,
        ) -> anyhow::Result<Value> {
            match (port, request.operation.as_str(), request.resource.as_str()) {
                ("context", "read", "call") => Ok(json!({
                    "actorUserId":scope.access().actor_user_id(),
                    "now":"2026-12-13T12:00:00.000Z"
                })),
                ("context", "local-date", "account") => Ok(json!({
                    "timezone":"America/Los_Angeles", "date":"2026-12-13",
                    "start":"2026-12-13T08:00:00.000Z", "nextStart":"2026-12-14T08:00:00.000Z"
                })),
                ("db", "query", "app.tasks") => {
                    let query: moss_module_sdk::query::Query =
                        serde_json::from_value(request.parameters.clone())?;
                    if query.filter != moss_module_sdk::query::Filter::All {
                        return Ok(json!([])); // No recurring series in this fixture.
                    }
                    Ok(json!((0..40)
                        .map(|i| json!({
                            "id":format!("00000000-0000-0000-0000-{i:012}"),
                            "owner_user_id":scope.access().actor_user_id(),
                            "list_id":"00000000-0000-0000-0001-000000000000",
                            "title":format!("F87 volume task {i}"), "status":"todo",
                            "parent_task_id":null, "description":null, "priority":null,
                            "due_at":null, "do_at":null, "effort":null, "source_ref":null,
                            "completed_at":null, "suggestion_metadata":null,
                            "recurrence":null, "recurrence_series_id":null,
                            "position":i, "source":"user",
                            "created_at":"2026-12-13T12:00:00.000Z",
                            "updated_at":"2026-12-13T12:00:00.000Z"
                        }))
                        .collect::<Vec<_>>()))
                }
                ("db", "query", "app.task_tag_assignments") => Ok(json!([])),
                _ => anyhow::bail!("Unexpected fixture call: {port}/{}", request.resource),
            }
        }
    }

    let wasm =
        std::fs::read(std::env::var_os("TASKS_COMPONENT").expect("Build Tasks component first"))
            .unwrap();
    let host = Host::new(Limits {
        fuel_ceiling: 250_000_000, // moss-app's DEFAULT_FUEL_CEILING.
        ..Limits::default()
    })
    .unwrap();
    let manifest = moss_tasks_checks::manifest().unwrap();
    assert_eq!(manifest.fuel_limit, Some(200_000_000));
    let access = AccessContext::new(uuid::Uuid::new_v4(), "saved-list-check");
    let read = |manifest| {
        host.call(
            &wasm,
            Arc::new(manifest),
            access.clone(),
            Arc::new(SavedTasks),
            "route",
            &json!({"method":"GET", "path":"/tasks", "params":{}, "query":{}, "body":null})
                .to_string(),
        )
    };
    let result = read(manifest.clone());
    let response: Value =
        serde_json::from_str(&result.expect("saved Tasks read must fit the host budget")).unwrap();
    assert_eq!(response["status"], 200);
    let tasks = response["body"]["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 40);
    for (i, task) in tasks.iter().enumerate() {
        assert_eq!(task["id"], format!("00000000-0000-0000-0000-{i:012}"));
        assert_eq!(task["title"], format!("F87 volume task {i}"));
    }

    let mut old_budget = manifest;
    old_budget.fuel_limit = None;
    let error = read(old_budget).expect_err("removing the budget must reproduce the fuel trap");
    assert!(format!("{error:#}").contains("all fuel consumed"));
}
