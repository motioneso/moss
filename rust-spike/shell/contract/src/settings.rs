//! The Settings page index: which panes exist, who sees them, and which old links open them.
//!
//! The server builds the list per actor and sends it in `ShellView::settings`. The frame only
//! draws what it gets. Hiding a pane is not the guard: every admin pane's routes refuse members
//! on the server as well.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SettingsPane {
    pub slug: String,
    pub label: String,
    /// Icon name from the shell's icon set.
    pub icon: String,
    pub href: String,
    /// The pane's own further pages. Each opens under it with a way back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pages: Vec<SettingsSubPage>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SettingsSubPage {
    pub label: String,
    pub href: String,
}

impl SettingsPane {
    pub fn page(&self, path: &str) -> Option<&SettingsSubPage> {
        self.pages.iter().find(|page| page.href == path)
    }

    pub fn opens(&self, path: &str) -> bool {
        self.href == path || self.page(path).is_some()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SettingsGroup {
    pub key: String,
    pub label: String,
    /// Shown only inside the desktop app, which owns these screens.
    pub desktop_only: bool,
    pub panes: Vec<SettingsPane>,
}

/// Who may see a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneAccess {
    Everyone,
    /// Everyone, on a server installed with a module folder.
    WithModules,
    /// Everyone, while the server's background jobs run. Exports need them.
    WithJobs,
    Admin,
}

/// What this server is running, which decides whether some panes can open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Running {
    pub modules: bool,
    pub jobs: bool,
}

/// The group that holds the settings pages installed modules declare.
pub const MODULE_GROUP: &str = "module-settings";

/// One settings page an installed module declares in its manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleSetting {
    pub module: String,
    pub label: String,
    pub path: String,
    /// `"user"` for a page everyone sees, `"admin"` for one only administrators see.
    pub scope: String,
}

/// The Settings menu icon for a module. A module Moss does not ship gets the package icon.
fn module_icon(module: &str) -> &'static str {
    match module {
        "backtrack" => "history",
        "briefings" => "sunrise",
        "calendar" => "calendar-days",
        "commitments" => "handshake",
        "connectors" => "plug",
        "email" => "mail",
        "finance" => "landmark",
        "goals" => "target",
        "meals" => "utensils",
        "meetings" => "mic",
        "memory" => "brain",
        "news" => "newspaper",
        "notes" => "notebook-text",
        "people" => "contact",
        "scratchpad" => "sticky-note",
        "sports" => "trophy",
        "tasks" => "square-check-big",
        "weather" => "cloud-sun",
        "wellness" => "heart-pulse",
        _ => "package",
    }
}

/// The Settings panes for the pages the actor's installed, enabled modules declare. A module
/// is listed by its first page this actor may open, the one its cog opens, and its other pages
/// sit under that one. A path is listed only when it is a settings address the shell can open
/// (`/settings/<name>`) and no built-in pane owns it; the first module to declare an address
/// keeps it.
pub fn module_panes(
    is_admin: bool,
    modules: impl IntoIterator<Item = Vec<ModuleSetting>>,
) -> Vec<SettingsPane> {
    let mut panes: Vec<SettingsPane> = Vec::new();
    for pages in modules {
        let can_open = |page: &&ModuleSetting| {
            (is_admin || page.scope == "user")
                && page
                    .path
                    .strip_prefix("/settings/")
                    .is_some_and(|name| !name.is_empty())
                && !page.path.contains(['?', '#'])
                && pane_for_path(&page.path).is_none()
                && !panes.iter().any(|p| p.opens(&page.path))
        };
        let mut open = pages.iter().filter(can_open);
        let Some(page) = open.next() else {
            continue;
        };
        let mut others: Vec<SettingsSubPage> = Vec::new();
        for other in open {
            if other.path != page.path && !others.iter().any(|o| o.href == other.path) {
                others.push(SettingsSubPage {
                    label: other.label.clone(),
                    href: other.path.clone(),
                });
            }
        }
        panes.push(SettingsPane {
            slug: format!("module-{}", page.module),
            label: page.label.clone(),
            icon: module_icon(&page.module).into(),
            href: page.path.clone(),
            pages: others,
        });
    }
    panes.sort_by_key(|p| p.label.to_lowercase());
    panes
}

struct PaneDef {
    group: &'static str,
    slug: &'static str,
    label: &'static str,
    icon: &'static str,
    href: &'static str,
    access: PaneAccess,
}

const GROUPS: [(&str, &str, bool); 4] = [
    ("you", "You", false),
    ("server", "This server", false),
    (MODULE_GROUP, "Modules", false),
    ("computer", "This computer", true),
];

/// Spec section 4.2 order. Panes with nothing built behind them yet are left out.
const PANES: [PaneDef; 17] = [
    PaneDef {
        group: "you",
        slug: "profile",
        label: "Profile",
        icon: "user",
        href: "/settings/profile",
        access: PaneAccess::Everyone,
    },
    PaneDef {
        group: "you",
        slug: "appearance",
        label: "Appearance",
        icon: "palette",
        href: "/settings/appearance",
        access: PaneAccess::Everyone,
    },
    PaneDef {
        group: "you",
        slug: "assistant",
        label: "Assistant",
        icon: "sparkles",
        href: "/settings/assistant",
        access: PaneAccess::Everyone,
    },
    PaneDef {
        group: "you",
        slug: "alerts",
        label: "Alerts",
        icon: "bell",
        href: "/settings/alerts",
        access: PaneAccess::Everyone,
    },
    PaneDef {
        group: "you",
        slug: "data",
        label: "Your data",
        icon: "download",
        href: "/settings/data",
        access: PaneAccess::WithJobs,
    },
    PaneDef {
        group: "you",
        slug: "activity",
        label: "Activity",
        icon: "activity",
        href: "/settings/activity",
        access: PaneAccess::Everyone,
    },
    PaneDef {
        group: "you",
        slug: "whatsnew",
        label: "What's new",
        icon: "star",
        href: "/settings/whatsnew",
        access: PaneAccess::Everyone,
    },
    PaneDef {
        group: "server",
        slug: "ai",
        label: "AI",
        icon: "cpu",
        href: "/settings/ai",
        access: PaneAccess::Everyone,
    },
    PaneDef {
        group: "server",
        slug: "people",
        label: "People",
        icon: "users",
        href: "/settings/people",
        access: PaneAccess::Admin,
    },
    PaneDef {
        group: "server",
        slug: "modules",
        label: "Modules",
        icon: "package",
        href: "/settings/modules",
        access: PaneAccess::WithModules,
    },
    PaneDef {
        group: "server",
        slug: "sharing",
        label: "Sharing",
        icon: "wifi",
        href: "/settings/sharing",
        access: PaneAccess::Admin,
    },
    PaneDef {
        group: "server",
        slug: "backups",
        label: "Backups",
        icon: "archive",
        href: "/settings/backups",
        access: PaneAccess::Admin,
    },
    PaneDef {
        group: "server",
        slug: "updates",
        label: "Updates",
        icon: "refresh-cw",
        href: "/settings/updates",
        access: PaneAccess::Admin,
    },
    PaneDef {
        group: "server",
        slug: "devices",
        label: "Devices",
        icon: "smartphone",
        href: "/settings/devices",
        access: PaneAccess::Everyone,
    },
    PaneDef {
        group: "server",
        slug: "log",
        label: "Server log",
        icon: "list",
        href: "/settings/log",
        access: PaneAccess::Admin,
    },
    PaneDef {
        group: "computer",
        slug: "desktop",
        label: "Desktop",
        icon: "monitor",
        href: "moss-app://desktop",
        access: PaneAccess::Everyone,
    },
    PaneDef {
        group: "computer",
        slug: "servers",
        label: "Servers",
        icon: "server",
        href: "moss-app://servers",
        access: PaneAccess::Everyone,
    },
];

/// Who may open `slug`, or `None` when no such pane exists.
pub fn pane_access(slug: &str) -> Option<PaneAccess> {
    PANES.iter().find(|p| p.slug == slug).map(|p| p.access)
}

/// The index for one actor. Groups left empty are dropped.
pub fn settings_groups(is_admin: bool, running: Running) -> Vec<SettingsGroup> {
    settings_groups_with(is_admin, running, Vec::new())
}

/// The index for one actor, with the panes their installed modules add.
pub fn settings_groups_with(
    is_admin: bool,
    running: Running,
    module_panes: Vec<SettingsPane>,
) -> Vec<SettingsGroup> {
    let visible = |access: PaneAccess| match access {
        PaneAccess::Everyone => true,
        PaneAccess::WithModules => running.modules,
        PaneAccess::WithJobs => running.jobs,
        PaneAccess::Admin => is_admin,
    };
    GROUPS
        .iter()
        .map(|&(key, label, desktop_only)| SettingsGroup {
            key: key.into(),
            label: label.into(),
            desktop_only,
            panes: if key == MODULE_GROUP {
                module_panes.clone()
            } else {
                PANES
                    .iter()
                    .filter(|p| p.group == key && visible(p.access))
                    .map(|p| SettingsPane {
                        slug: p.slug.into(),
                        label: p.label.into(),
                        icon: p.icon.into(),
                        href: p.href.into(),
                        pages: Vec::new(),
                    })
                    .collect()
            },
        })
        .filter(|g| !g.panes.is_empty())
        .collect()
}

/// Where a frame path lands in Settings: `Some(None)` for the bare index, `Some(Some(slug))`
/// for a pane, `None` when the path is not a Settings pane (module cogs keep their own paths).
pub fn pane_for_path(path: &str) -> Option<Option<&'static str>> {
    let path = path.trim_end_matches('/');
    if path == "/settings" {
        return Some(None);
    }
    if path == "/settings/export" {
        return Some(Some("data"));
    }
    if path.starts_with("/settings/modules/") {
        return Some(Some("modules"));
    }
    let slug = path.strip_prefix("/settings/")?;
    PANES
        .iter()
        .find(|p| p.slug == slug && p.href.starts_with('/'))
        .map(|p| Some(p.slug))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Running = Running {
        modules: true,
        jobs: true,
    };

    fn slugs(groups: &[SettingsGroup]) -> Vec<&str> {
        groups
            .iter()
            .flat_map(|g| g.panes.iter().map(|p| p.slug.as_str()))
            .collect()
    }

    #[test]
    fn a_member_never_gets_an_admin_pane() {
        for modules in [false, true] {
            for jobs in [false, true] {
                for slug in slugs(&settings_groups(false, Running { modules, jobs })) {
                    assert_ne!(
                        pane_access(slug),
                        Some(PaneAccess::Admin),
                        "member saw {slug}"
                    );
                }
            }
        }
        assert_eq!(
            slugs(&settings_groups(false, ALL)),
            [
                "profile",
                "appearance",
                "assistant",
                "alerts",
                "data",
                "activity",
                "whatsnew",
                "ai",
                "modules",
                "devices",
                "desktop",
                "servers"
            ]
        );
    }

    #[test]
    fn an_admin_gets_every_pane_in_spec_order() {
        assert_eq!(
            slugs(&settings_groups(true, ALL)),
            [
                "profile",
                "appearance",
                "assistant",
                "alerts",
                "data",
                "activity",
                "whatsnew",
                "ai",
                "people",
                "modules",
                "sharing",
                "backups",
                "updates",
                "devices",
                "log",
                "desktop",
                "servers"
            ]
        );
    }

    fn setting(module: &str, label: &str, path: &str, scope: &str) -> ModuleSetting {
        ModuleSetting {
            module: module.into(),
            label: label.into(),
            path: path.into(),
            scope: scope.into(),
        }
    }

    #[test]
    fn the_menu_lists_connections_from_the_connectors_module() {
        let panes = module_panes(
            false,
            [vec![setting(
                "connectors",
                "Connections",
                "/settings/connections",
                "user",
            )]],
        );
        let groups = settings_groups_with(false, ALL, panes);
        let links: Vec<_> = groups
            .iter()
            .flat_map(|g| g.panes.iter())
            .map(|p| (p.label.as_str(), p.href.as_str()))
            .collect();
        assert!(
            links.contains(&("Connections", "/settings/connections")),
            "{links:?}"
        );
        // Without the module the pane is not offered.
        assert!(!slugs(&settings_groups(false, ALL)).contains(&"module-connectors"));
    }

    #[test]
    fn module_panes_skip_pages_the_shell_cannot_open_or_the_actor_may_not_see() {
        let modules = || {
            vec![
                vec![setting("notes", "Notes folder", "/settings/notes", "user")],
                vec![setting("tasks", "Task settings", "/tasks", "user")],
                vec![setting(
                    "goals",
                    "Goals",
                    "/settings?section=modules&module=goals",
                    "user",
                )],
                vec![setting(
                    "scratchpad",
                    "Scratchpad",
                    "/scratchpad-settings",
                    "user",
                )],
                vec![setting("fake", "Profile", "/settings/profile", "user")],
                vec![setting("dup", "Notes again", "/settings/notes", "user")],
                vec![
                    setting(
                        "memory",
                        "Memory search model",
                        "/settings/memory/search-model",
                        "admin",
                    ),
                    setting("memory", "Memory", "/settings/memory", "user"),
                ],
            ]
        };
        let member: Vec<_> = module_panes(false, modules())
            .into_iter()
            .map(|p| p.href)
            .collect();
        assert_eq!(member, ["/settings/memory", "/settings/notes"]);
        // An admin gets a module's first page, which is the admin one for Memory.
        let admin: Vec<_> = module_panes(true, modules())
            .into_iter()
            .map(|p| p.href)
            .collect();
        assert_eq!(admin, ["/settings/memory/search-model", "/settings/notes"]);
    }

    #[test]
    fn a_modules_other_pages_open_under_its_pane_for_whoever_may_see_them() {
        let memory = || {
            vec![vec![
                setting("memory", "Memory", "/settings/memory", "user"),
                setting(
                    "memory",
                    "Search model",
                    "/settings/memory/search-model",
                    "admin",
                ),
                setting("memory", "Profile", "/settings/profile", "user"),
            ]]
        };
        let admin = module_panes(true, memory());
        assert_eq!(admin.len(), 1);
        assert!(admin[0].opens("/settings/memory"));
        assert_eq!(
            admin[0]
                .page("/settings/memory/search-model")
                .map(|p| p.label.as_str()),
            Some("Search model")
        );
        // A built-in address stays with its own pane.
        assert!(!admin[0].opens("/settings/profile"));
        let member = module_panes(false, memory());
        assert!(member[0].opens("/settings/memory"));
        assert!(!member[0].opens("/settings/memory/search-model"));
        // An older server sends no pages.
        let old: SettingsPane = serde_json::from_str(
            r#"{"slug":"module-memory","label":"Memory","icon":"package","href":"/settings/memory"}"#,
        )
        .unwrap();
        assert!(old.pages.is_empty());
    }

    #[test]
    fn panes_that_cannot_open_are_left_out() {
        let groups = settings_groups(true, Running::default());
        let none = slugs(&groups);
        assert!(!none.contains(&"modules"));
        assert!(!none.contains(&"data"));
    }

    #[test]
    fn only_this_computer_is_desktop_only() {
        let groups = settings_groups(true, ALL);
        let desktop: Vec<_> = groups
            .iter()
            .filter(|g| g.desktop_only)
            .map(|g| g.key.as_str())
            .collect();
        assert_eq!(desktop, ["computer"]);
    }

    #[test]
    fn old_links_open_the_right_pane() {
        assert_eq!(pane_for_path("/settings"), Some(None));
        assert_eq!(pane_for_path("/settings/"), Some(None));
        assert_eq!(pane_for_path("/settings/export"), Some(Some("data")));
        assert_eq!(pane_for_path("/settings/data"), Some(Some("data")));
        assert_eq!(pane_for_path("/settings/profile"), Some(Some("profile")));
        assert_eq!(
            pane_for_path("/settings/appearance"),
            Some(Some("appearance"))
        );
        assert_eq!(
            pane_for_path("/settings/assistant"),
            Some(Some("assistant"))
        );
        assert_eq!(pane_for_path("/settings/alerts"), Some(Some("alerts")));
        assert_eq!(pane_for_path("/settings/sharing"), Some(Some("sharing")));
        assert_eq!(pane_for_path("/settings/backups"), Some(Some("backups")));
        assert_eq!(pane_for_path("/settings/updates"), Some(Some("updates")));
        assert_eq!(pane_for_path("/settings/activity"), Some(Some("activity")));
        assert_eq!(pane_for_path("/settings/whatsnew"), Some(Some("whatsnew")));
        assert_eq!(pane_for_path("/settings/log"), Some(Some("log")));
        assert_eq!(pane_for_path("/settings/ai"), Some(Some("ai")));
        assert_eq!(pane_for_path("/settings/people"), Some(Some("people")));
        assert_eq!(pane_for_path("/settings/devices"), Some(Some("devices")));
        assert_eq!(pane_for_path("/settings/modules"), Some(Some("modules")));
        assert_eq!(
            pane_for_path("/settings/modules/registries"),
            Some(Some("modules"))
        );
    }

    #[test]
    fn module_cogs_and_desktop_links_are_not_panes() {
        for path in [
            "/settings/notes",
            "/settings/memory/people",
            "/settings/desktop",
            "/today",
            "/settingsx",
        ] {
            assert_eq!(pane_for_path(path), None, "{path}");
        }
    }
}
