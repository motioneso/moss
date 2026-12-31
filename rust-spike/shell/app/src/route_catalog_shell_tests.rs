use super::*;
use crate::route_catalog::normalize_pattern;
use std::collections::BTreeSet;
use std::path::Path;

fn extract_axum_routes_from_file(path: &Path) -> Vec<(String, String)> {
    let raw = std::fs::read_to_string(path).expect("read source file");
    let prod = raw.split("#[cfg(test)]").next().unwrap_or(&raw);
    let mut found = Vec::new();
    let mut idx = 0usize;
    while let Some(pos) = prod[idx..].find(".route(") {
        let start = idx + pos + ".route(".len();
        let bytes = prod.as_bytes();
        let mut depth = 1i32;
        let mut i = start;
        let mut in_str = false;
        let mut esc = false;
        let mut top_comma = None;
        while i < bytes.len() && depth > 0 {
            let c = bytes[i] as char;
            if in_str {
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
                } else if c == '"' {
                    in_str = false;
                }
            } else {
                match c {
                    '"' => in_str = true,
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    ',' if depth == 1 && top_comma.is_none() => top_comma = Some(i),
                    _ => {}
                }
            }
            i += 1;
        }
        if let Some(comma) = top_comma {
            let path_expr = prod[start..comma].trim();
            let handler_expr = prod[comma + 1..i - 1].trim();
            let patterns: Vec<String> = if let Some(stripped) = path_expr
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
            {
                vec![normalize_pattern(stripped)]
            } else if path_expr.contains("{prefix}/") {
                let suffix = path_expr
                    .split("{prefix}")
                    .nth(1)
                    .unwrap_or("")
                    .trim_end_matches(')')
                    .trim_end_matches('"')
                    .replace("{{", "{")
                    .replace("}}", "}");
                vec![
                    normalize_pattern(&format!("/api/me/heartbeat{suffix}")),
                    normalize_pattern(&format!("/api/m/briefings/heartbeat{suffix}")),
                ]
            } else {
                vec![]
            };
            let mut methods = Vec::new();
            for m in ["get", "post", "put", "patch", "delete", "any"] {
                let pat1 = format!("{m}(");
                for (mpos, _) in handler_expr.match_indices(&pat1) {
                    let prev_ok = mpos == 0
                        || !handler_expr.as_bytes()[mpos - 1].is_ascii_alphanumeric()
                            && handler_expr.as_bytes()[mpos - 1] != b'_';
                    if prev_ok {
                        methods.push(m.to_ascii_uppercase());
                    }
                }
            }
            for p in patterns {
                // Legacy `any(dispatch)` aliases in modules.rs expand to specific HTTP methods
                // when not the `/api/m/{module}/{*path}` catch-all.
                if methods == ["ANY"]
                    && matches!(
                        p.as_str(),
                        "/api/me/weather-location"
                            | "/api/me/weather-location/{leaf}"
                            | "/api/me/weather-unit"
                            | "/api/news/images/{id}"
                            | "/api/news/favicon/{domain}"
                    )
                {
                    match p.as_str() {
                        "/api/me/weather-location" | "/api/me/weather-unit" => {
                            found.push(("GET".into(), p.clone()));
                            found.push(("PUT".into(), p));
                        }
                        _ => {
                            found.push(("GET".into(), p));
                        }
                    }
                } else {
                    for m in &methods {
                        found.push((m.clone(), p.clone()));
                    }
                }
            }
        }
        idx = i;
    }
    found
}

#[test]
fn all_axum_routes_across_server_crates_are_declared_in_shell_catalog() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let dirs = [
        "rust-spike/shell/app/src",
        "rust-spike/shell/attachments/src",
        "rust-spike/network/src",
        "rust-spike/safety-core/src",
        "rust-spike/integrations/host/src",
    ];
    let declared: BTreeSet<(String, String)> = declared_shell_routes()
        .into_iter()
        .map(|r| (r.method.to_owned(), normalize_pattern(r.pattern)))
        .collect();

    let mut actual = BTreeSet::new();
    for dir in dirs {
        for entry in std::fs::read_dir(root.join(dir)).expect("read src dir") {
            let entry = entry.expect("dir entry");
            let p = entry.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            // runner_relay.rs is an internal loopback-only LLM proxy, not mounted on moss-server's front door.
            if !name.ends_with(".rs") || name.contains("test") || name == "runner_relay.rs" {
                continue;
            }
            for pair in extract_axum_routes_from_file(&p) {
                actual.insert(pair);
            }
        }
    }

    let missing: Vec<_> = actual.difference(&declared).collect();
    assert!(
        missing.is_empty(),
        "mounted Axum routes missing from declared_shell_routes(): {missing:?}"
    );
}

#[test]
fn shipping_startup_catalog_builds_and_searches_plain_words() {
    let catalog = build_shipping_catalog().expect("shipping catalog must validate cleanly");
    assert!(
        catalog.entries().len() >= 500,
        "expected shell + 402 module routes, got {}",
        catalog.entries().len()
    );

    let enabled: BTreeSet<String> = ["weather".to_owned(), "tasks".to_owned()].into();
    let member_weather =
        catalog.find_actions(Some("weather temperature unit"), None, &enabled, false, 10);
    assert!(
        member_weather
            .iter()
            .any(|m| m.method == "PUT" && m.path == "/api/m/weather/unit"),
        "expected PUT /api/m/weather/unit in {member_weather:?}"
    );

    // Non-admin does not see admin-only routes; admin does.
    let member_sharing = catalog.find_actions(Some("sharing lan"), None, &enabled, false, 10);
    assert!(
        !member_sharing
            .iter()
            .any(|m| m.method == "PUT" && m.path == "/api/network"),
        "member must not be offered admin PUT /api/network"
    );
    let admin_sharing = catalog.find_actions(Some("sharing lan"), None, &enabled, true, 10);
    assert!(
        admin_sharing
            .iter()
            .any(|m| m.method == "PUT" && m.path == "/api/network"),
        "admin must find PUT /api/network"
    );

    // Disabled module routes are omitted.
    let disabled_sports = catalog.find_actions(Some("standings"), None, &enabled, false, 10);
    assert!(
        !disabled_sports.iter().any(|m| m.area == "sports"),
        "disabled module routes must be hidden"
    );

    // Blocked routes never appear in find_actions even when searched directly.
    let blocked_search = catalog.find_actions(Some("yolo auth keys"), None, &enabled, true, 20);
    assert!(
        !blocked_search.iter().any(|m| m.path.contains("yolo")
            || m.path.contains("/api/auth")
            || m.path.contains("/keys")),
        "blocked routes must never appear in find_actions: {blocked_search:?}"
    );
}

#[test]
fn chat_can_read_the_ask_first_switches_but_never_change_them_or_the_draft_tier() {
    use axum::http::Method;
    let catalog = build_shipping_catalog().expect("shipping catalog must validate cleanly");
    for path in [
        "/api/me/ask-before",
        "/api/me/ask-first/connectors",
        "/api/m/email/ask-first",
        "/api/m/calendar/ask-first",
    ] {
        let (entry, _) = catalog
            .match_request(&Method::GET, path)
            .unwrap_or_else(|| panic!("GET {path} is not in the catalog"));
        assert_eq!(entry.class, RouteChatClass::Read, "{path}");
    }
    for path in [
        "/api/me/ask-before/delete",
        "/api/me/ask-before/send",
        "/api/me/ask-first/connectors/send_reply",
        "/api/m/email/ask-first/send_reply",
        "/api/m/calendar/ask-first/add_event",
        "/api/m/email/draft-policy",
    ] {
        let (entry, _) = catalog
            .match_request(&Method::PUT, path)
            .unwrap_or_else(|| panic!("PUT {path} is not in the catalog"));
        assert_eq!(entry.class, RouteChatClass::Blocked, "{path}");
    }
}

#[test]
fn agent_overview_and_thread_messages_are_outside_and_mark_the_chat() {
    use crate::chat_provenance::{
        tool_admits_outside_content, MemoryProvenance, OutsideSource, ProvenancePort,
    };
    use axum::http::Method;
    use moss_module_host::manifest::RouteContentOrigin;
    use uuid::Uuid;

    let catalog = build_shipping_catalog().expect("shipping catalog must validate cleanly");
    for path in [
        "/api/agents/overview",
        "/api/agents/threads/thread-1/messages",
    ] {
        let (entry, _) = catalog
            .match_request(&Method::GET, path)
            .unwrap_or_else(|| panic!("GET {path} is not in the catalog"));
        assert_eq!(entry.content, RouteContentOrigin::Outside, "{path}");
        let source = tool_admits_outside_content(
            crate::app_actions::APP_MODULE_ID,
            crate::app_actions::CALL_ACTION_WIRE,
            Some(entry),
        );
        assert_eq!(
            source,
            Some(OutsideSource::OutsideAppRoute),
            "app_callAction read of {path} must admit outside content"
        );
        let provenance = MemoryProvenance::default();
        let thread = Uuid::new_v4();
        assert!(!provenance.is_tainted(thread));
        if let Some(source) = source {
            provenance.mark_outside(thread, source);
        }
        assert!(
            provenance.is_tainted(thread),
            "app_callAction read of {path} must mark the chat"
        );
    }
}
