//! Fail-closed startup route catalog and plain-word action search (`app_findAction`, F116).
use axum::http::Method;
use moss_module_host::manifest::{
    BlockedReason, Manifest, RouteChat, RouteChatClass, RouteConsentGate, RouteContentOrigin,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RouteOwner {
    Core,
    Module(String),
}

impl RouteOwner {
    pub fn label(&self) -> &str {
        match self {
            Self::Core => "core",
            Self::Module(id) => id.as_str(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DeclaredShellRoute {
    pub method: &'static str,
    pub pattern: &'static str,
    pub admin_only: bool,
    pub chat: Option<RouteChat>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub owner: RouteOwner,
    pub method: Method,
    pub pattern: String,
    pub class: RouteChatClass,
    pub title: Option<String>,
    pub blocked_because: Option<BlockedReason>,
    pub content: RouteContentOrigin,
    pub consent: RouteConsentGate,
    pub outbound: bool,
    pub admin_only: bool,
    pub covered_by: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActionMatch {
    pub area: String,
    pub method: String,
    pub path: String,
    pub risk: RouteChatClass,
    pub title: String,
    pub admin_only: bool,
    pub outbound: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub covered_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogError {
    UnclassifiedRoute {
        owner: String,
        method: String,
        pattern: String,
    },
    DuplicateRoute {
        owner: String,
        method: String,
        pattern: String,
    },
    HostOverrideMismatch {
        module: String,
        method: String,
        pattern: String,
    },
    InvalidMethod {
        method: String,
        pattern: String,
    },
    MethodClassMismatch {
        method: String,
        pattern: String,
        class: RouteChatClass,
    },
    MissingTitle {
        method: String,
        pattern: String,
    },
    MissingBlockedReason {
        method: String,
        pattern: String,
    },
    UnexpectedBlockedReason {
        method: String,
        pattern: String,
    },
    AlwaysBlockedViolation {
        method: String,
        pattern: String,
        required: BlockedReason,
    },
    ConsentRequired {
        module: String,
        method: String,
        pattern: String,
    },
}

impl std::fmt::Display for CatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnclassifiedRoute {
                owner,
                method,
                pattern,
            } => write!(f, "route lacks risk class: [{owner}] {method} {pattern}"),
            Self::DuplicateRoute {
                owner,
                method,
                pattern,
            } => write!(
                f,
                "duplicate route in catalog: [{owner}] {method} {pattern}"
            ),
            Self::HostOverrideMismatch {
                module,
                method,
                pattern,
            } => write!(
                f,
                "module route [{module}] {method} {pattern} disagrees with host override class"
            ),
            Self::InvalidMethod { method, pattern } => {
                write!(f, "invalid HTTP method on route: {method} {pattern}")
            }
            Self::MethodClassMismatch {
                method,
                pattern,
                class,
            } => write!(
                f,
                "route method/class mismatch: {method} {pattern} cannot be {class:?}"
            ),
            Self::MissingTitle { method, pattern } => {
                write!(f, "callable route lacks plain title: {method} {pattern}")
            }
            Self::MissingBlockedReason { method, pattern } => {
                write!(f, "blocked route lacks blockedBecause: {method} {pattern}")
            }
            Self::UnexpectedBlockedReason { method, pattern } => {
                write!(
                    f,
                    "callable route carries blockedBecause: {method} {pattern}"
                )
            }
            Self::AlwaysBlockedViolation {
                method,
                pattern,
                required,
            } => write!(
                f,
                "always-blocked route must be blocked ({required:?}): {method} {pattern}"
            ),
            Self::ConsentRequired {
                module,
                method,
                pattern,
            } => write!(
                f,
                "consent-gated module [{module}] route lacks AI consent gate: {method} {pattern}"
            ),
        }
    }
}

impl std::error::Error for CatalogError {}

#[derive(Clone, Debug)]
pub struct RouteCatalog {
    entries: Vec<CatalogEntry>,
}

/// Normalizes `:param` (module manifest syntax) and `{param}` (Axum syntax) into `{param}`.
pub fn normalize_pattern(raw: &str) -> String {
    if raw == "/" {
        return "/".to_owned();
    }
    let trimmed = raw.trim_end_matches('/');
    let parts: Vec<String> = trimmed
        .split('/')
        .enumerate()
        .map(|(i, seg)| {
            if i == 0 {
                String::new()
            } else if let Some(name) = seg.strip_prefix(':') {
                format!("{{{name}}}")
            } else {
                seg.to_owned()
            }
        })
        .collect();
    parts.join("/")
}

/// RFC 3986 path-only check: refuses traversal, query/fragment smuggling, backslashes, double
/// slashes, and characters URL parsers rewrite.
pub fn canonical_app_path(raw: &str) -> Option<&str> {
    if !raw.starts_with('/') || raw.starts_with("//") || raw.contains("//") {
        return None;
    }
    if !raw.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'.'
                    | b'_'
                    | b'~'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b':'
                    | b'@'
                    | b'%'
                    | b'/'
            )
    }) {
        return None;
    }
    for seg in raw.split('/').skip(1) {
        if seg == "." || seg == ".." {
            return None;
        }
        // Reject percent-encoded slashes, backslashes, dots, or NULs so catalog matching and
        // router parameter decoding cannot see different segments.
        let lower = seg.to_ascii_lowercase();
        if lower.contains("%2f")
            || lower.contains("%5c")
            || lower.contains("%00")
            || lower == "%2e"
            || lower == "%2e%2e"
            || lower == ".%2e"
            || lower == "%2e."
        {
            return None;
        }
    }
    Some(raw)
}

/// Deterministic floor of paths Moss may never call through `app_callAction`, regardless of
/// what a declaration or manifest claims.
pub fn check_always_blocked(method: &Method, pattern: &str) -> Option<BlockedReason> {
    if pattern == "/api/auth" || pattern.starts_with("/api/auth/") {
        return Some(BlockedReason::AuthSession);
    }
    if pattern == "/api/onboarding/provider-install"
        || pattern.starts_with("/api/onboarding/provider-login/")
    {
        return Some(BlockedReason::SecretBearing);
    }
    if *method == Method::POST && pattern == "/api/ai/providers" {
        return Some(BlockedReason::SecretBearing);
    }
    if matches!(
        pattern,
        "/api/ai/chat-model-override" | "/api/ai/chat-default"
    ) {
        return Some(BlockedReason::SelfAuthority);
    }
    if pattern == "/api/me/yolo"
        || pattern == "/api/admin/yolo"
        || pattern.starts_with("/api/admin/yolo/")
    {
        return Some(BlockedReason::SelfAuthority);
    }
    if pattern.starts_with("/api/chat/") {
        return Some(BlockedReason::SelfAuthority);
    }
    if *method == Method::POST && pattern == "/api/modules/policy" {
        return Some(BlockedReason::SelfAuthority);
    }
    if pattern.starts_with("/api/modules/") && pattern.contains("/keys") {
        return Some(BlockedReason::SecretBearing);
    }
    if matches!(
        pattern,
        "/api/modules/local/sign" | "/api/modules/local/verify"
    ) {
        return Some(BlockedReason::SecretBearing);
    }
    if (*method == Method::POST && pattern == "/api/integrations")
        || (*method == Method::PATCH && pattern == "/api/integrations/{id}")
    {
        return Some(BlockedReason::SecretBearing);
    }
    if *method == Method::PUT && pattern == "/api/integrations/{id}/classifier/send-without-asking"
    {
        return Some(BlockedReason::SelfAuthority);
    }
    // Moss may read the "Ask me first" and "ask before" switches but never turn one off. The
    // email draft tier folded into "Save a draft", so it is held to the same floor.
    if *method == Method::PUT
        && (pattern.starts_with("/api/me/ask-first/")
            || pattern.starts_with("/api/me/ask-before/")
            || (pattern.starts_with("/api/m/") && pattern.contains("/ask-first/"))
            || pattern == "/api/m/email/draft-policy")
    {
        return Some(BlockedReason::SelfAuthority);
    }
    if pattern.starts_with("/api/companion/")
        || pattern == "/api/companion/backtrack"
        || pattern.starts_with("/api/m/meetings/link/")
        || pattern.starts_with("/api/notifier/")
        || pattern.starts_with("/api/desktop/")
    {
        return Some(BlockedReason::CompanionProtocol);
    }
    if pattern.starts_with("/api/me/export/download/")
        || pattern == "/api/m/wellness/wellness/export/{id}/download"
    {
        return Some(BlockedReason::BinaryStream);
    }
    if *method == Method::PUT && pattern == "/api/m/wellness/wellness/ai-consent" {
        return Some(BlockedReason::SelfAuthority);
    }
    if pattern == "/api/m/wellness/wellness/therapy-notes"
        || pattern.starts_with("/api/m/wellness/wellness/therapy-notes/")
        || pattern == "/api/m/wellness/wellness/medications"
        || pattern.starts_with("/api/m/wellness/wellness/medications/")
    {
        return Some(BlockedReason::PrivacyPromise);
    }
    if *method == Method::PUT
        && (pattern == "/api/m/notes/notes-source"
            || pattern == "/api/m/people/people/notes-settings")
    {
        return Some(BlockedReason::SelfAuthority);
    }
    if pattern == "/api/m/notes/notes-source/directories"
        || pattern == "/api/m/people/people/notes-directories"
    {
        return Some(BlockedReason::PrivacyPromise);
    }
    if *method == Method::PATCH && pattern == "/api/m/tasks/tasks/agency-auto-execute" {
        return Some(BlockedReason::SelfAuthority);
    }
    if matches!(
        pattern,
        "/api/m/connectors/google/authorize"
            | "/api/m/connectors/google/complete"
            | "/api/m/connectors/imap/test-connection"
            | "/api/m/connectors/imap/connect"
            | "/api/m/connectors/outlook-calendar/connect"
            | "/api/m/finance/finance/connect/start"
            | "/api/m/finance/finance/connect/poll"
    ) {
        return Some(BlockedReason::SecretBearing);
    }
    if *method == Method::PUT && pattern == "/api/m/connectors/accounts/{id}/feature-grants" {
        return Some(BlockedReason::SelfAuthority);
    }
    if *method == Method::POST
        && pattern == "/api/m/calendar/day-plans/{id}/operations/{operation_id}/confirm"
    {
        return Some(BlockedReason::SelfAuthority);
    }
    None
}

fn validate_and_make(
    owner: RouteOwner,
    method_str: &str,
    raw_pattern: &str,
    admin_only: bool,
    chat: Option<&RouteChat>,
    default_content: RouteContentOrigin,
    default_consent: RouteConsentGate,
) -> Result<CatalogEntry, CatalogError> {
    let pattern = normalize_pattern(raw_pattern);
    let method =
        Method::from_bytes(method_str.as_bytes()).map_err(|_| CatalogError::InvalidMethod {
            method: method_str.to_owned(),
            pattern: pattern.clone(),
        })?;
    let Some(chat) = chat else {
        return Err(CatalogError::UnclassifiedRoute {
            owner: owner.label().to_owned(),
            method: method.as_str().to_owned(),
            pattern,
        });
    };

    if let Some(required) = check_always_blocked(&method, &pattern) {
        if chat.class != RouteChatClass::Blocked {
            return Err(CatalogError::AlwaysBlockedViolation {
                method: method.as_str().to_owned(),
                pattern,
                required,
            });
        }
    }

    match (&method, chat.class) {
        (&Method::GET | &Method::HEAD, RouteChatClass::Write | RouteChatClass::Destructive) => {
            return Err(CatalogError::MethodClassMismatch {
                method: method.as_str().to_owned(),
                pattern,
                class: chat.class,
            });
        }
        (&Method::DELETE, RouteChatClass::Read | RouteChatClass::Write) => {
            return Err(CatalogError::MethodClassMismatch {
                method: method.as_str().to_owned(),
                pattern,
                class: chat.class,
            });
        }
        _ => {}
    }

    if chat.class == RouteChatClass::Blocked {
        if chat.blocked_because.is_none() {
            return Err(CatalogError::MissingBlockedReason {
                method: method.as_str().to_owned(),
                pattern,
            });
        }
        if chat.outbound == Some(true) {
            return Err(CatalogError::MethodClassMismatch {
                method: method.as_str().to_owned(),
                pattern,
                class: chat.class,
            });
        }
    } else {
        if chat.blocked_because.is_some() {
            return Err(CatalogError::UnexpectedBlockedReason {
                method: method.as_str().to_owned(),
                pattern,
            });
        }
        let has_title = chat.title.as_deref().is_some_and(|t| !t.trim().is_empty());
        if !has_title {
            return Err(CatalogError::MissingTitle {
                method: method.as_str().to_owned(),
                pattern,
            });
        }
    }

    let content = chat.content.unwrap_or(default_content);
    let consent = chat.consent.unwrap_or(default_consent);

    if let RouteOwner::Module(id) = &owner {
        if id == "wellness"
            && chat.class != RouteChatClass::Blocked
            && consent != RouteConsentGate::Ai
        {
            return Err(CatalogError::ConsentRequired {
                module: id.clone(),
                method: method.as_str().to_owned(),
                pattern,
            });
        }
    }

    Ok(CatalogEntry {
        owner,
        method,
        pattern,
        class: chat.class,
        title: chat.title.clone(),
        blocked_because: chat.blocked_because,
        content,
        consent,
        outbound: chat.outbound.unwrap_or(false),
        admin_only,
        covered_by: chat.covered_by.clone(),
    })
}

pub fn build_startup_catalog(
    shell_routes: &[DeclaredShellRoute],
    manifests: &[Manifest],
) -> Result<RouteCatalog, CatalogError> {
    let mut entries = Vec::new();
    let mut shell_index: BTreeMap<(String, String), usize> = BTreeMap::new();

    for decl in shell_routes {
        let entry = validate_and_make(
            RouteOwner::Core,
            decl.method,
            decl.pattern,
            decl.admin_only,
            decl.chat.as_ref(),
            RouteContentOrigin::Own,
            RouteConsentGate::None,
        )?;
        let key = (entry.method.as_str().to_owned(), entry.pattern.clone());
        if shell_index.contains_key(&key) {
            return Err(CatalogError::DuplicateRoute {
                owner: "core".to_owned(),
                method: key.0,
                pattern: key.1,
            });
        }
        shell_index.insert(key, entries.len());
        entries.push(entry);
    }

    for manifest in manifests {
        let defaults = manifest.chat_defaults.clone().unwrap_or_default();
        let default_content = defaults.content.unwrap_or(RouteContentOrigin::Outside);
        let default_consent = defaults.consent.unwrap_or(RouteConsentGate::None);
        let mut module_seen = BTreeSet::new();

        for route in &manifest.routes {
            let mounted = format!("/api/m/{}{}", manifest.id, route.path);
            let entry = validate_and_make(
                RouteOwner::Module(manifest.id.clone()),
                &route.method,
                &mounted,
                false,
                route.chat.as_ref(),
                default_content,
                default_consent,
            )?;
            let key = (entry.method.as_str().to_owned(), entry.pattern.clone());
            if !module_seen.insert(key.clone()) {
                return Err(CatalogError::DuplicateRoute {
                    owner: manifest.id.clone(),
                    method: key.0,
                    pattern: key.1,
                });
            }
            if let Some(&idx) = shell_index.get(&key) {
                if entries[idx].class != entry.class {
                    return Err(CatalogError::HostOverrideMismatch {
                        module: manifest.id.clone(),
                        method: key.0,
                        pattern: key.1,
                    });
                }
                continue;
            }
            entries.push(entry);
        }
    }

    Ok(RouteCatalog { entries })
}

impl RouteCatalog {
    #[cfg(test)]
    pub fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }

    /// Matches a concrete canonical path against the catalog. Wildcard catch-alls (`{*path}`)
    /// never match `app_callAction` directly; every callable module route is indexed explicitly.
    pub fn match_request(
        &self,
        method: &Method,
        concrete_path: &str,
    ) -> Option<(&CatalogEntry, BTreeMap<String, String>)> {
        let path = canonical_app_path(concrete_path)?;
        let normalized = if path.len() > 1 {
            path.trim_end_matches('/')
        } else {
            path
        };
        let req_segs: Vec<&str> = normalized.split('/').collect();

        let mut best: Option<(&CatalogEntry, BTreeMap<String, String>, usize)> = None;
        for entry in &self.entries {
            if entry.method != *method || entry.pattern.contains("{*") {
                continue;
            }
            let pat_segs: Vec<&str> = entry.pattern.split('/').collect();
            if pat_segs.len() != req_segs.len() {
                continue;
            }
            let mut params = BTreeMap::new();
            let mut exact_count = 0usize;
            let mut matched = true;
            for (pat, req) in pat_segs.iter().zip(req_segs.iter()) {
                if let Some(name) = pat.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                    if req.is_empty() {
                        matched = false;
                        break;
                    }
                    params.insert(name.to_owned(), (*req).to_owned());
                } else if pat == req {
                    exact_count += 1;
                } else {
                    matched = false;
                    break;
                }
            }
            if matched {
                let replace = match &best {
                    None => true,
                    Some((_, _, best_exact)) => exact_count > *best_exact,
                };
                if replace {
                    best = Some((entry, params, exact_count));
                }
            }
        }
        best.map(|(e, p, _)| (e, p))
    }

    pub fn find_actions(
        &self,
        query: Option<&str>,
        area: Option<&str>,
        enabled_modules: &BTreeSet<String>,
        is_admin: bool,
        limit: usize,
    ) -> Vec<ActionMatch> {
        let limit = limit.clamp(1, 50);
        let area_filter = area
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(|a| a.to_ascii_lowercase());
        let tokens: Vec<String> = query
            .unwrap_or("")
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| w.to_ascii_lowercase())
            .collect();

        let mut scored: Vec<(i64, usize, ActionMatch)> = Vec::new();
        for (idx, entry) in self.entries.iter().enumerate() {
            if entry.class == RouteChatClass::Blocked || entry.pattern.contains("{*") {
                continue;
            }
            if entry.admin_only && !is_admin {
                continue;
            }
            if let RouteOwner::Module(id) = &entry.owner {
                if !enabled_modules.contains(id) {
                    continue;
                }
            }
            let entry_area = entry.owner.label();
            if let Some(ref af) = area_filter {
                let matches_area = entry_area == af
                    || (af == "settings"
                        && (entry.pattern.contains("/settings")
                            || entry.pattern.starts_with("/api/me/")
                            || entry.pattern.starts_with("/api/network")
                            || entry.pattern.starts_with("/api/backups")));
                if !matches_area {
                    continue;
                }
            }
            let title = entry.title.clone().unwrap_or_default();
            let haystack_title = title.to_ascii_lowercase();
            let haystack_path = entry.pattern.to_ascii_lowercase();
            let haystack_area = entry_area.to_ascii_lowercase();
            let haystack_method = entry.method.as_str().to_ascii_lowercase();

            let mut score = 0i64;
            if tokens.is_empty() {
                score = 1;
            } else {
                for tok in &tokens {
                    let mut hit = 0i64;
                    if haystack_title
                        .split(|c: char| !c.is_ascii_alphanumeric())
                        .any(|w| w == tok)
                    {
                        hit += 12;
                    } else if haystack_title.contains(tok) {
                        hit += 7;
                    }
                    if haystack_area == *tok {
                        hit += 10;
                    }
                    if haystack_path
                        .split(|c: char| !c.is_ascii_alphanumeric())
                        .any(|w| w == tok)
                    {
                        hit += 8;
                    } else if haystack_path.contains(tok) {
                        hit += 4;
                    }
                    if haystack_method == *tok {
                        hit += 3;
                    }
                    score += hit;
                }
            }
            if score <= 0 {
                continue;
            }
            scored.push((
                score,
                idx,
                ActionMatch {
                    area: entry_area.to_owned(),
                    method: entry.method.as_str().to_owned(),
                    path: entry.pattern.clone(),
                    risk: entry.class,
                    title,
                    admin_only: entry.admin_only,
                    outbound: entry.outbound,
                    covered_by: entry.covered_by.clone(),
                },
            ));
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored.into_iter().take(limit).map(|(_, _, m)| m).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_shell_route(
        method: &'static str,
        pattern: &'static str,
        chat: Option<RouteChat>,
    ) -> DeclaredShellRoute {
        DeclaredShellRoute {
            method,
            pattern,
            admin_only: false,
            chat,
        }
    }

    fn chat_class(class: RouteChatClass, title: Option<&str>) -> RouteChat {
        RouteChat {
            class,
            title: title.map(str::to_owned),
            blocked_because: None,
            content: None,
            consent: None,
            outbound: None,
            covered_by: None,
        }
    }

    #[test]
    fn unclassified_shell_route_fails_startup() {
        let routes = vec![sample_shell_route("GET", "/api/hello", None)];
        let err = build_startup_catalog(&routes, &[]).expect_err("must fail closed");
        assert!(matches!(err, CatalogError::UnclassifiedRoute { .. }));
    }

    #[test]
    fn unclassified_module_route_fails_startup() {
        let mut manifest: Manifest =
            serde_json::from_str(include_str!("../../../../modules/weather/moss.module.json"))
                .expect("weather manifest");
        manifest.routes[0].chat = None;
        let err = build_startup_catalog(&[], &[manifest]).expect_err("must fail closed");
        assert!(matches!(err, CatalogError::UnclassifiedRoute { .. }));
    }

    #[test]
    fn method_class_mismatch_fails_startup() {
        let bad_get = vec![sample_shell_route(
            "GET",
            "/api/hello",
            Some(chat_class(RouteChatClass::Write, Some("Bad write GET"))),
        )];
        assert!(matches!(
            build_startup_catalog(&bad_get, &[]).unwrap_err(),
            CatalogError::MethodClassMismatch { .. }
        ));

        let bad_delete = vec![sample_shell_route(
            "DELETE",
            "/api/network/legacy",
            Some(chat_class(RouteChatClass::Write, Some("Bad write DELETE"))),
        )];
        assert!(matches!(
            build_startup_catalog(&bad_delete, &[]).unwrap_err(),
            CatalogError::MethodClassMismatch { .. }
        ));
    }

    #[test]
    fn always_blocked_route_marked_callable_fails_startup() {
        for (method, path) in [
            ("POST", "/api/auth/sign-in/email"),
            ("PUT", "/api/me/yolo"),
            ("PUT", "/api/admin/yolo/instance"),
            ("POST", "/api/ai/providers"),
            ("GET", "/api/modules/{module}/keys"),
            ("POST", "/api/chat/approvals/{id}"),
            ("PUT", "/api/m/wellness/wellness/ai-consent"),
            ("GET", "/api/m/wellness/wellness/therapy-notes"),
            ("GET", "/api/m/wellness/wellness/medications"),
        ] {
            let bad = vec![sample_shell_route(
                method,
                path,
                Some(chat_class(RouteChatClass::Read, Some("Should fail"))),
            )];
            let err = build_startup_catalog(&bad, &[])
                .expect_err(&format!("{method} {path} must fail if not blocked"));
            assert!(
                matches!(
                    err,
                    CatalogError::AlwaysBlockedViolation { .. }
                        | CatalogError::MethodClassMismatch { .. }
                ),
                "unexpected error for {method} {path}: {err}"
            );
        }
    }

    #[test]
    fn ask_first_switches_and_the_email_draft_tier_are_held_by_the_floor() {
        for path in [
            "/api/me/ask-before/{kind}",
            "/api/me/ask-first/{module}/{key}",
            "/api/m/{module}/ask-first/{key}",
            "/api/m/email/draft-policy",
        ] {
            let bad = vec![sample_shell_route(
                "PUT",
                path,
                Some(chat_class(RouteChatClass::Write, Some("Should fail"))),
            )];
            let err = build_startup_catalog(&bad, &[])
                .expect_err(&format!("PUT {path} must fail if chat may call it"));
            assert!(
                matches!(err, CatalogError::AlwaysBlockedViolation { .. }),
                "unexpected error for PUT {path}: {err}"
            );
        }
        // Reading them stays open to chat.
        assert_eq!(
            check_always_blocked(&Method::GET, "/api/me/ask-first/{module}"),
            None
        );
        assert_eq!(
            check_always_blocked(&Method::GET, "/api/me/ask-before"),
            None
        );
    }

    #[test]
    fn wellness_callable_route_without_ai_consent_fails_startup() {
        let mut manifest: Manifest = serde_json::from_str(include_str!(
            "../../../../modules/wellness/moss.module.json"
        ))
        .expect("wellness manifest");
        manifest.chat_defaults = None;
        for r in &mut manifest.routes {
            if r.path == "/wellness/checkins" && r.method == "GET" {
                r.chat = Some(RouteChat {
                    class: RouteChatClass::Read,
                    title: Some("Read wellness check-ins".into()),
                    blocked_because: None,
                    content: Some(RouteContentOrigin::Own),
                    consent: Some(RouteConsentGate::None),
                    outbound: None,
                    covered_by: None,
                });
            } else {
                r.chat = Some(RouteChat {
                    class: RouteChatClass::Blocked,
                    title: None,
                    blocked_because: Some(BlockedReason::PrivacyPromise),
                    content: None,
                    consent: None,
                    outbound: None,
                    covered_by: None,
                });
            }
        }
        let err =
            build_startup_catalog(&[], &[manifest]).expect_err("wellness requires AI consent");
        assert!(matches!(err, CatalogError::ConsentRequired { .. }));
    }

    #[test]
    fn canonical_app_path_rejects_traversal_and_ambiguous_uris() {
        assert_eq!(canonical_app_path("/api/network"), Some("/api/network"));
        assert_eq!(
            canonical_app_path("/api/m/weather/unit"),
            Some("/api/m/weather/unit")
        );
        for bad in [
            "",
            "api/network",
            "//api/network",
            "/api//network",
            "/api/../auth/sign-out",
            "/api/./network",
            "/api/%2e%2e/me",
            "/api/m/weather%2funit",
            "/api/network?sharing=true",
            "/api/network#frag",
            "/api/network\\foo",
            "/api/network foo",
        ] {
            assert_eq!(canonical_app_path(bad), None, "must reject {bad:?}");
        }
    }
}
