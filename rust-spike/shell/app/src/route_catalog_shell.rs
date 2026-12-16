//! Shell HTTP route inventory and embedded shipping module manifests for `RouteCatalog` (F116).
use crate::route_catalog::{build_startup_catalog, DeclaredShellRoute, RouteCatalog};
use moss_module_host::manifest::{
    BlockedReason, Manifest, RouteChat, RouteChatClass, RouteContentOrigin,
};

fn make_chat(
    class: RouteChatClass,
    title: Option<&str>,
    blocked_because: Option<BlockedReason>,
    content: Option<RouteContentOrigin>,
    outbound: bool,
) -> Option<RouteChat> {
    Some(RouteChat {
        class,
        title: title.map(str::to_owned),
        blocked_because,
        content,
        consent: None,
        outbound: if outbound { Some(true) } else { None },
        covered_by: None,
    })
}

fn read(method: &'static str, pattern: &'static str, title: &str) -> DeclaredShellRoute {
    DeclaredShellRoute {
        method,
        pattern,
        admin_only: false,
        chat: make_chat(RouteChatClass::Read, Some(title), None, None, false),
    }
}

fn read_outside(method: &'static str, pattern: &'static str, title: &str) -> DeclaredShellRoute {
    DeclaredShellRoute {
        method,
        pattern,
        admin_only: false,
        chat: make_chat(
            RouteChatClass::Read,
            Some(title),
            None,
            Some(RouteContentOrigin::Outside),
            false,
        ),
    }
}

fn write(method: &'static str, pattern: &'static str, title: &str) -> DeclaredShellRoute {
    DeclaredShellRoute {
        method,
        pattern,
        admin_only: false,
        chat: make_chat(RouteChatClass::Write, Some(title), None, None, false),
    }
}

fn destructive(method: &'static str, pattern: &'static str, title: &str) -> DeclaredShellRoute {
    DeclaredShellRoute {
        method,
        pattern,
        admin_only: false,
        chat: make_chat(RouteChatClass::Destructive, Some(title), None, None, false),
    }
}

fn admin_read(method: &'static str, pattern: &'static str, title: &str) -> DeclaredShellRoute {
    DeclaredShellRoute {
        method,
        pattern,
        admin_only: true,
        chat: make_chat(RouteChatClass::Read, Some(title), None, None, false),
    }
}

fn admin_write(method: &'static str, pattern: &'static str, title: &str) -> DeclaredShellRoute {
    DeclaredShellRoute {
        method,
        pattern,
        admin_only: true,
        chat: make_chat(RouteChatClass::Write, Some(title), None, None, false),
    }
}

fn admin_destructive(
    method: &'static str,
    pattern: &'static str,
    title: &str,
) -> DeclaredShellRoute {
    DeclaredShellRoute {
        method,
        pattern,
        admin_only: true,
        chat: make_chat(RouteChatClass::Destructive, Some(title), None, None, false),
    }
}

fn blocked(method: &'static str, pattern: &'static str, why: BlockedReason) -> DeclaredShellRoute {
    DeclaredShellRoute {
        method,
        pattern,
        admin_only: false,
        chat: make_chat(RouteChatClass::Blocked, None, Some(why), None, false),
    }
}

pub fn declared_shell_routes() -> Vec<DeclaredShellRoute> {
    use BlockedReason::*;
    vec![
        // Onboarding & agent sign-in (agent_signin.rs)
        read("GET", "/api/onboarding/status", "Read AI onboarding status"),
        admin_write(
            "POST",
            "/api/onboarding/provider-check",
            "Run AI provider chat check",
        ),
        blocked("POST", "/api/onboarding/provider-install", SecretBearing),
        blocked(
            "POST",
            "/api/onboarding/provider-login/begin",
            SecretBearing,
        ),
        blocked("POST", "/api/onboarding/provider-login/poll", SecretBearing),
        blocked(
            "POST",
            "/api/onboarding/provider-login/submit-token",
            SecretBearing,
        ),
        blocked(
            "POST",
            "/api/onboarding/provider-login/cancel",
            SecretBearing,
        ),
        // AI settings (ai_settings.rs)
        read(
            "GET",
            "/api/ai/providers",
            "List configured AI providers and models",
        ),
        blocked("POST", "/api/ai/providers", SecretBearing),
        read("GET", "/api/ai/models", "List available AI models"),
        admin_write(
            "POST",
            "/api/ai/models/refresh",
            "Refresh AI provider models",
        ),
        blocked("PUT", "/api/ai/chat-model-override", SelfAuthority),
        blocked("PUT", "/api/ai/chat-default", SelfAuthority),
        // YOLO / auto-approve settings (yolo_routes.rs)
        blocked("GET", "/api/me/yolo", SelfAuthority),
        blocked("PUT", "/api/me/yolo", SelfAuthority),
        blocked("GET", "/api/admin/yolo", SelfAuthority),
        blocked("PUT", "/api/admin/yolo/instance", SelfAuthority),
        blocked("PUT", "/api/admin/yolo/users/{id}", SelfAuthority),
        blocked("POST", "/api/admin/yolo/allow-all", SelfAuthority),
        // Backups (backups.rs)
        blocked("GET", "/settings/backups", InternalTransport),
        blocked("GET", "/backup-screen.js", InternalTransport),
        blocked("GET", "/backup-screen.css", InternalTransport),
        admin_read(
            "GET",
            "/api/backups",
            "List instance backups and backup settings",
        ),
        admin_write("POST", "/api/backups", "Run or manage an instance backup"),
        admin_write(
            "PUT",
            "/api/backups/settings",
            "Update automatic backup settings",
        ),
        admin_destructive(
            "POST",
            "/api/backups/restore",
            "Restore instance from backup",
        ),
        // Data export (data_export.rs)
        blocked("GET", "/settings/export", InternalTransport),
        blocked("GET", "/export-screen.js", InternalTransport),
        blocked("GET", "/export-screen.css", InternalTransport),
        write(
            "POST",
            "/api/me/export",
            "Start personal account data export",
        ),
        read(
            "GET",
            "/api/me/export/status/{id}",
            "Check personal data export status",
        ),
        blocked("GET", "/api/me/export/download/{id}", BinaryStream),
        // Digest mail preference (digest_mail.rs)
        read(
            "GET",
            "/api/me/notification-digest-preference",
            "Read email notification digest preference",
        ),
        write(
            "PUT",
            "/api/me/notification-digest-preference",
            "Update email notification digest preference",
        ),
        // Heartbeat / check-ins settings (heartbeat_routes.rs)
        read(
            "GET",
            "/api/me/heartbeat/settings",
            "Read check-in settings",
        ),
        write(
            "PUT",
            "/api/me/heartbeat/settings",
            "Update check-in settings",
        ),
        read("GET", "/api/me/heartbeat/status", "Read check-in status"),
        read(
            "GET",
            "/api/me/heartbeat/mutes",
            "List muted check-in topics",
        ),
        write("POST", "/api/me/heartbeat/mutes", "Mute a check-in topic"),
        destructive(
            "DELETE",
            "/api/me/heartbeat/mutes/{id}",
            "Unmute a check-in topic",
        ),
        read(
            "GET",
            "/api/m/briefings/heartbeat/settings",
            "Read briefing check-in settings",
        ),
        write(
            "PUT",
            "/api/m/briefings/heartbeat/settings",
            "Update briefing check-in settings",
        ),
        read(
            "GET",
            "/api/m/briefings/heartbeat/status",
            "Read briefing check-in status",
        ),
        read(
            "GET",
            "/api/m/briefings/heartbeat/mutes",
            "List briefing muted check-in topics",
        ),
        write(
            "POST",
            "/api/m/briefings/heartbeat/mutes",
            "Mute a briefing check-in topic",
        ),
        destructive(
            "DELETE",
            "/api/m/briefings/heartbeat/mutes/{id}",
            "Unmute a briefing check-in topic",
        ),
        // Module administration & catalog (module_*.rs)
        admin_read("GET", "/api/modules", "List installed modules"),
        admin_write(
            "POST",
            "/api/modules/plan",
            "Preview module installation plan",
        ),
        admin_write("POST", "/api/modules/install", "Install module package"),
        read(
            "GET",
            "/api/modules/catalog-view",
            "Browse available and installed modules",
        ),
        blocked(
            "GET",
            "/api/modules/catalog-media/{source}/{file}",
            BinaryStream,
        ),
        admin_read(
            "GET",
            "/api/m/memory/embedding",
            "Read memory embedding settings",
        ),
        admin_write(
            "PUT",
            "/api/m/memory/embedding",
            "Update memory embedding settings",
        ),
        admin_write(
            "POST",
            "/api/m/memory/embedding/download",
            "Download local embedding model",
        ),
        read(
            "GET",
            "/api/modules/requests",
            "List module install requests",
        ),
        write(
            "POST",
            "/api/modules/requests",
            "Request a module installation",
        ),
        read(
            "GET",
            "/api/modules/requests/{id}",
            "Read module install request status",
        ),
        admin_write(
            "POST",
            "/api/modules/requests/{id}/approve",
            "Approve module install request",
        ),
        admin_write(
            "POST",
            "/api/modules/requests/{id}/decline",
            "Decline module install request",
        ),
        blocked("GET", "/api/modules/{module}/keys", SecretBearing),
        blocked(
            "PUT",
            "/api/modules/{module}/keys/{credential}/{field}",
            SecretBearing,
        ),
        admin_destructive("POST", "/api/modules/remove", "Remove installed module"),
        admin_write(
            "POST",
            "/api/modules/restore",
            "Restore module from snapshot",
        ),
        admin_read(
            "GET",
            "/api/modules/snapshots",
            "List module data snapshots",
        ),
        admin_write(
            "POST",
            "/api/modules/operations/{id}/cancel",
            "Cancel pending module operation",
        ),
        read(
            "GET",
            "/api/modules/list/export",
            "Export installed module list",
        ),
        admin_write(
            "POST",
            "/api/modules/list/preview",
            "Preview module list import",
        ),
        admin_write("POST", "/api/modules/list/import", "Import module list"),
        blocked("POST", "/api/modules/local/sign", SecretBearing),
        blocked("POST", "/api/modules/local/verify", SecretBearing),
        read("GET", "/api/modules/catalog", "Read module catalog"),
        admin_write(
            "POST",
            "/api/modules/review",
            "Review module before installing",
        ),
        admin_read(
            "GET",
            "/api/modules/operations/{id}",
            "Read module operation progress",
        ),
        admin_write(
            "POST",
            "/api/modules/operations/{id}/execute",
            "Confirm and execute module operation",
        ),
        admin_write(
            "POST",
            "/api/modules/packages/import",
            "Import offline module package",
        ),
        read(
            "GET",
            "/api/modules/{module}/account-switch",
            "Read personal module on/off state",
        ),
        write(
            "POST",
            "/api/modules/{module}/account-switch",
            "Turn module on or off for your account",
        ),
        admin_write(
            "POST",
            "/api/modules/{module}/server-switch",
            "Turn module on or off for everyone",
        ),
        read(
            "GET",
            "/api/modules/policy",
            "Read module tool approval policy",
        ),
        blocked("POST", "/api/modules/policy", SelfAuthority),
        admin_write(
            "POST",
            "/api/modules/refresh",
            "Check module registries for updates",
        ),
        admin_read(
            "GET",
            "/api/modules/registries",
            "List configured module registries",
        ),
        admin_write("POST", "/api/modules/registries", "Add module registry"),
        admin_write(
            "POST",
            "/api/modules/registries/import",
            "Import offline module registry",
        ),
        admin_write(
            "POST",
            "/api/modules/registries/{id}/confirm",
            "Confirm module registry trust",
        ),
        admin_destructive(
            "DELETE",
            "/api/modules/registries/{id}",
            "Remove module registry",
        ),
        read(
            "GET",
            "/api/modules/trust/{id}",
            "Read module publisher trust details",
        ),
        admin_write(
            "POST",
            "/api/modules/local/review",
            "Review local module package",
        ),
        admin_write(
            "POST",
            "/api/modules/local/install",
            "Install local module package",
        ),
        admin_write("POST", "/api/modules/update-review", "Review module update"),
        admin_write(
            "POST",
            "/api/modules/{module}/update",
            "Update installed module",
        ),
        admin_write(
            "POST",
            "/api/modules/{module}/skip",
            "Skip module update version",
        ),
        admin_write(
            "POST",
            "/api/modules/{module}/pin",
            "Pin or unpin module version",
        ),
        // Module host dispatcher & legacy aliases (modules.rs)
        blocked("ANY", "/api/m/{module}/{*path}", InternalTransport),
        blocked("ANY", "/api/companion/backtrack", CompanionProtocol),
        read(
            "GET",
            "/api/me/weather-location",
            "Read saved weather location",
        ),
        write(
            "PUT",
            "/api/me/weather-location",
            "Update saved weather location",
        ),
        DeclaredShellRoute {
            method: "GET",
            pattern: "/api/me/weather-location/{leaf}",
            admin_only: false,
            chat: make_chat(
                RouteChatClass::Read,
                Some("Search or reverse-lookup weather location"),
                None,
                Some(RouteContentOrigin::Outside),
                true,
            ),
        },
        read(
            "GET",
            "/api/me/weather-unit",
            "Read weather temperature unit",
        ),
        write(
            "PUT",
            "/api/me/weather-unit",
            "Change weather temperature unit",
        ),
        blocked("GET", "/api/news/images/{id}", BinaryStream),
        blocked("GET", "/api/news/favicon/{domain}", BinaryStream),
        read(
            "GET",
            "/api/modules/navigation",
            "Read installed module navigation and screens",
        ),
        read(
            "GET",
            "/api/jobs/status",
            "Read background job history and status",
        ),
        blocked("GET", "/api/modules/{module}/screen", InternalTransport),
        blocked(
            "GET",
            "/module-ui/{module}/{digest}/{*path}",
            InternalTransport,
        ),
        blocked("GET", "/module-frame", InternalTransport),
        blocked("GET", "/module-frame.css", InternalTransport),
        blocked("GET", "/module-frame.js", InternalTransport),
        blocked("GET", "/module-shared/host-bridge.mjs", InternalTransport),
        // Proactive cards & usefulness feedback (proactive_feedback.rs)
        read_outside(
            "GET",
            "/api/me/proactive-cards",
            "Read proactive suggestions on Today",
        ),
        write(
            "POST",
            "/api/me/proactive-cards/refresh",
            "Refresh proactive suggestions",
        ),
        read(
            "GET",
            "/api/me/proactive-monitoring-settings",
            "Read proactive monitoring settings",
        ),
        write(
            "PATCH",
            "/api/me/proactive-monitoring-settings",
            "Update proactive monitoring settings",
        ),
        read(
            "GET",
            "/api/m/briefings/proactive-monitoring-settings",
            "Read briefing proactive monitoring settings",
        ),
        write(
            "PATCH",
            "/api/m/briefings/proactive-monitoring-settings",
            "Update briefing proactive monitoring settings",
        ),
        read(
            "GET",
            "/api/me/usefulness-feedback",
            "List usefulness feedback rules",
        ),
        write(
            "POST",
            "/api/me/usefulness-feedback",
            "Record usefulness feedback",
        ),
        write(
            "POST",
            "/api/me/usefulness-feedback/signals",
            "Record usefulness signal",
        ),
        write(
            "POST",
            "/api/me/usefulness-feedback/{id}/undo",
            "Undo usefulness feedback",
        ),
        write(
            "PATCH",
            "/api/me/usefulness-feedback/{id}",
            "Edit usefulness feedback rule",
        ),
        // Shell UI pages, notifications, companion & chat (shell_routes.rs)
        blocked("GET", "/notifications", InternalTransport),
        read_outside("GET", "/api/notifications", "List your notifications"),
        write(
            "PATCH",
            "/api/notifications/{id}/read",
            "Mark notification as read",
        ),
        write(
            "PATCH",
            "/api/notifications/read-all",
            "Mark all notifications as read",
        ),
        blocked("GET", "/settings/ai", InternalTransport),
        blocked("GET", "/settings/modules", InternalTransport),
        blocked("GET", "/settings/modules/registries", InternalTransport),
        blocked("GET", "/settings/modules/local", InternalTransport),
        read(
            "GET",
            "/api/shell",
            "Read shell navigation and signed-in account summary",
        ),
        blocked("POST", "/api/companion/protocol", CompanionProtocol),
        blocked("POST", "/api/companion/pair", CompanionProtocol),
        blocked("POST", "/api/companion/pair/attempt", CompanionProtocol),
        blocked("POST", "/api/companion/pair/decide", CompanionProtocol),
        blocked("POST", "/api/companion/pair/redeem", CompanionProtocol),
        blocked("POST", "/api/companion/pair/cancel", CompanionProtocol),
        read(
            "GET",
            "/api/m/meetings/devices",
            "List linked companion recording devices",
        ),
        write(
            "PATCH",
            "/api/m/meetings/devices/{id}",
            "Rename linked companion device",
        ),
        destructive(
            "DELETE",
            "/api/m/meetings/devices/{id}",
            "Unlink companion recording device",
        ),
        blocked("POST", "/api/m/meetings/link/attempt", CompanionProtocol),
        blocked("POST", "/api/m/meetings/link/decide", CompanionProtocol),
        blocked("GET", "/service-worker.js", InternalTransport),
        write(
            "POST",
            "/api/notifications/push/test",
            "Send a test push notification",
        ),
        blocked("POST", "/api/companion/heartbeat", CompanionProtocol),
        blocked("PATCH", "/api/companion/device", CompanionProtocol),
        blocked("POST", "/api/companion/logout", CompanionProtocol),
        blocked("GET", "/api/companion/ring-session", CompanionProtocol),
        blocked("POST", "/api/companion/ring-logout", CompanionProtocol),
        blocked("GET", "/api/desktop/notices", CompanionProtocol),
        blocked("POST", "/api/desktop/notices", CompanionProtocol),
        blocked("GET", "/api/notifier/notices", CompanionProtocol),
        blocked("POST", "/api/notifier/notices", CompanionProtocol),
        blocked("POST", "/api/desktop/notifier", CompanionProtocol),
        blocked("DELETE", "/api/desktop/notifier", CompanionProtocol),
        blocked("GET", "/api/chat/thread", SelfAuthority),
        blocked("GET", "/api/chat/threads", SelfAuthority),
        blocked("POST", "/api/chat/threads", SelfAuthority),
        blocked("POST", "/api/chat/threads/{id}/select", SelfAuthority),
        blocked("POST", "/api/chat/messages", SelfAuthority),
        blocked("POST", "/api/chat/approvals/{id}", SelfAuthority),
        // App updates (updates.rs)
        blocked("GET", "/settings/updates", InternalTransport),
        blocked("GET", "/updates-screen.js", InternalTransport),
        read(
            "GET",
            "/api/updates",
            "Read Moss app version and update status",
        ),
        // Chat attachments upload (shell/attachments/src/routes.rs)
        blocked("POST", "/api/chat/attachments", BinaryStream),
        // Network & sharing (network/src/web.rs)
        blocked("GET", "/sign-in", InternalTransport),
        blocked("GET", "/setup", InternalTransport),
        blocked("GET", "/sharing.css", InternalTransport),
        blocked("GET", "/access.js", InternalTransport),
        blocked("GET", "/moss-start.js", InternalTransport),
        read(
            "GET",
            "/api/setup/status",
            "Read initial instance setup status",
        ),
        read("GET", "/api/hello", "Check Moss server reachability"),
        blocked("GET", "/settings/sharing", InternalTransport),
        read(
            "GET",
            "/api/network",
            "Read LAN and tailnet sharing settings",
        ),
        admin_write(
            "PUT",
            "/api/network",
            "Change LAN and tailnet sharing settings",
        ),
        admin_destructive(
            "DELETE",
            "/api/network/legacy",
            "Clear legacy network sharing configuration",
        ),
        admin_write(
            "PUT",
            "/api/network/logging",
            "Change network diagnostics logging",
        ),
        read(
            "GET",
            "/api/network/certificate",
            "Read instance HTTPS public certificate",
        ),
        // Admin user management (safety-core/src/admin.rs)
        admin_read("GET", "/api/admin/users", "List instance user accounts"),
        admin_destructive("DELETE", "/api/admin/users/{id}", "Delete user account"),
        admin_write(
            "POST",
            "/api/admin/users/{id}/approve",
            "Approve pending user account",
        ),
        admin_write(
            "POST",
            "/api/admin/users/{id}/reactivate",
            "Reactivate user account",
        ),
        admin_destructive(
            "POST",
            "/api/admin/users/{id}/deactivate",
            "Deactivate user account",
        ),
        admin_destructive(
            "POST",
            "/api/admin/users/{id}/revoke-sessions",
            "Sign user out everywhere",
        ),
        admin_write(
            "POST",
            "/api/admin/users/{id}/promote",
            "Promote user to instance admin",
        ),
        admin_destructive(
            "POST",
            "/api/admin/users/{id}/demote",
            "Remove instance admin role from user",
        ),
        admin_destructive(
            "POST",
            "/api/admin/users/{id}/reject",
            "Reject pending user signup",
        ),
        // Authentication & /api/me (safety-core/src/auth.rs & views.rs)
        blocked("POST", "/api/auth/sign-up/email", AuthSession),
        blocked("POST", "/api/auth/sign-in/email", AuthSession),
        blocked("POST", "/api/auth/sign-out", AuthSession),
        read("GET", "/api/me", "Read your signed-in account profile"),
        read(
            "GET",
            "/api/connectors/accounts",
            "List connected external accounts",
        ),
        write(
            "POST",
            "/api/connectors/accounts",
            "Create connector account record",
        ),
        // External service integrations (integrations/host/src/routes.rs)
        read(
            "GET",
            "/api/integrations",
            "List connected external tool integrations",
        ),
        blocked("POST", "/api/integrations", SecretBearing),
        read_outside(
            "GET",
            "/api/integrations/{id}",
            "Read integration tools and connection status",
        ),
        blocked("PATCH", "/api/integrations/{id}", SecretBearing),
        destructive(
            "DELETE",
            "/api/integrations/{id}",
            "Remove external tool integration",
        ),
        write(
            "POST",
            "/api/integrations/{id}/refresh",
            "Check integration for new tools",
        ),
        write(
            "PUT",
            "/api/integrations/{id}/classifier/kept-out",
            "Keep integration tool in or out of classifier",
        ),
        write(
            "POST",
            "/api/integrations/{id}/classifier/sort",
            "Sort integration tools by risk",
        ),
        blocked(
            "PUT",
            "/api/integrations/{id}/classifier/send-without-asking",
            SelfAuthority,
        ),
        write(
            "POST",
            "/api/integrations/{id}/classifier/prepare",
            "Prepare integration tools for fast classifier",
        ),
    ]
}

const SHIPPING_MANIFEST_JSONS: &[(&str, &str)] = &[
    (
        "backtrack",
        include_str!("../../../../modules/backtrack/moss.module.json"),
    ),
    (
        "briefings",
        include_str!("../../../../modules/briefings/moss.module.json"),
    ),
    (
        "calendar",
        include_str!("../../../../modules/calendar/moss.module.json"),
    ),
    (
        "commitments",
        include_str!("../../../../modules/commitments/moss.module.json"),
    ),
    (
        "connectors",
        include_str!("../../../../modules/connectors/moss.module.json"),
    ),
    (
        "email",
        include_str!("../../../../modules/email/moss.module.json"),
    ),
    (
        "finance",
        include_str!("../../../../modules/finance/moss.module.json"),
    ),
    (
        "goals",
        include_str!("../../../../modules/goals/moss.module.json"),
    ),
    (
        "meals",
        include_str!("../../../../modules/meals/moss.module.json"),
    ),
    (
        "meetings",
        include_str!("../../../../modules/meetings/moss.module.json"),
    ),
    (
        "memory",
        include_str!("../../../../modules/memory/moss.module.json"),
    ),
    (
        "news",
        include_str!("../../../../modules/news/moss.module.json"),
    ),
    (
        "notes",
        include_str!("../../../../modules/notes/moss.module.json"),
    ),
    (
        "people",
        include_str!("../../../../modules/people/moss.module.json"),
    ),
    (
        "scratchpad",
        include_str!("../../../../modules/scratchpad/moss.module.json"),
    ),
    (
        "sports",
        include_str!("../../../../modules/sports/moss.module.json"),
    ),
    (
        "tasks",
        include_str!("../../../../modules/tasks/moss.module.json"),
    ),
    (
        "weather",
        include_str!("../../../../modules/weather/moss.module.json"),
    ),
    (
        "web-research",
        include_str!("../../../../modules/web-research/moss.module.json"),
    ),
    (
        "wellness",
        include_str!("../../../../modules/wellness/moss.module.json"),
    ),
];

pub fn shipping_module_manifests() -> Result<Vec<Manifest>, String> {
    let mut out = Vec::with_capacity(SHIPPING_MANIFEST_JSONS.len());
    for (folder, raw) in SHIPPING_MANIFEST_JSONS {
        let m: Manifest = serde_json::from_str(raw)
            .map_err(|e| format!("invalid manifest in modules/{folder}/moss.module.json: {e}"))?;
        out.push(m);
    }
    Ok(out)
}

pub fn build_shipping_catalog() -> Result<RouteCatalog, String> {
    let manifests = shipping_module_manifests()?;
    build_startup_catalog(&declared_shell_routes(), &manifests).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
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
}
