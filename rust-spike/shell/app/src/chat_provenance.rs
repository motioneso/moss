//! Durable and mid-turn conversation provenance + live YOLO / per-call policy resolution (F116 §3.4).
use crate::app_actions::{
    facts_for_entry, parse_call_input, preflight_call, AppActionCaller, APP_MODULE_ID,
    CALL_ACTION_WIRE,
};
use crate::route_catalog::CatalogEntry;
use crate::yolo_routes;
use moss_agents::approvals::{CallFacts, Tier};
use moss_agents::gateway::{ResolvedToolCall, ToolDef};
use moss_module_host::manifest::{RouteChatClass, RouteContentOrigin};
use moss_shell_contract::{ChangedField, CompletedWrite};
use safety_core::access::AccessContext;
use safety_core::db::{DataContext, Database};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutsideSource {
    Web,
    Notes,
    Mail,
    Attachment,
    ConnectedService,
    RecalledMemory,
    OutsideAppRoute,
}

impl OutsideSource {
    pub fn admission_path(self) -> &'static str {
        match self {
            Self::Web => "agent.web",
            Self::Notes => "module.notes",
            Self::Mail => "module.email",
            Self::Attachment => "chat.attachment",
            Self::ConnectedService => "module.connected_service",
            Self::RecalledMemory => "chat.recalled_memory",
            Self::OutsideAppRoute => "app.outside_route",
        }
    }
}

pub trait ProvenancePort: Send + Sync {
    fn is_tainted(&self, thread: Uuid) -> bool;
    fn mark_outside(&self, thread: Uuid, source: OutsideSource);
    fn yolo_active(&self) -> bool;
}

pub type Source = Arc<dyn ProvenancePort>;

pub struct PgProvenance {
    database: Database,
    access: AccessContext,
    runtime: tokio::runtime::Handle,
    /// In-memory cache of tainted threads so mid-turn marks remain tainted even if a subsequent
    /// DB read encounters transient pool contention.
    tainted_cache: Mutex<HashSet<Uuid>>,
}

impl PgProvenance {
    pub fn new(database: Database, access: AccessContext) -> Arc<Self> {
        Arc::new(Self {
            database,
            access,
            runtime: tokio::runtime::Handle::current(),
            tainted_cache: Mutex::new(HashSet::new()),
        })
    }

    fn block_on<F: std::future::Future>(&self, work: F) -> F::Output {
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::task::block_in_place(|| self.runtime.block_on(work))
        } else {
            self.runtime.block_on(work)
        }
    }
}

pub async fn mark_outside_in_tx(
    db: &tokio_postgres::Client,
    thread: Uuid,
    owner: Uuid,
    source: OutsideSource,
) -> Result<(), tokio_postgres::Error> {
    db.execute(
        "INSERT INTO app.chat_conversation_provenance \
           (thread_id, owner_user_id, tainted_at, first_admission_path) \
         VALUES ($1, $2, now(), $3) \
         ON CONFLICT (thread_id) DO UPDATE \
           SET tainted_at = EXCLUDED.tainted_at, \
               first_admission_path = EXCLUDED.first_admission_path \
         WHERE app.chat_conversation_provenance.tainted_at IS NULL",
        &[&thread, &owner, &source.admission_path()],
    )
    .await?;
    Ok(())
}

impl ProvenancePort for PgProvenance {
    fn is_tainted(&self, thread: Uuid) -> bool {
        if self
            .tainted_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&thread)
        {
            return true;
        }
        let database = self.database.clone();
        let access = self.access.clone();
        let queried = self.block_on(async move {
            let cx = DataContext::open(&database, &access).await.ok()?;
            let row = cx
                .db()
                .query_opt(
                    "SELECT tainted_at IS NOT NULL FROM app.chat_conversation_provenance WHERE thread_id = $1",
                    &[&thread],
                )
                .await
                .ok()?;
            let _ = cx.commit().await;
            // Fail closed: missing provenance row counts as tainted (`0291` contract).
            Some(match row {
                Some(r) => r.get::<_, bool>(0),
                None => true,
            })
        });
        let tainted = queried.unwrap_or(true);
        if tainted {
            self.tainted_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(thread);
        }
        tainted
    }

    fn mark_outside(&self, thread: Uuid, source: OutsideSource) {
        self.tainted_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(thread);
        let database = self.database.clone();
        let access = self.access.clone();
        self.block_on(async move {
            if let Ok(cx) = DataContext::open(&database, &access).await {
                let _ = mark_outside_in_tx(cx.db(), thread, access.actor_user_id(), source).await;
                let _ = cx.commit().await;
            }
        });
    }

    fn yolo_active(&self) -> bool {
        let database = self.database.clone();
        let access = self.access.clone();
        self.block_on(async move {
            let Ok(cx) = DataContext::open(&database, &access).await else {
                return false;
            };
            let active = yolo_routes::yolo_active(&cx).await.unwrap_or(false);
            let _ = cx.commit().await;
            active
        })
    }
}

/// Deterministic in-memory provenance for unit tests that run without Postgres.
#[derive(Default)]
pub struct MemoryProvenance {
    tainted: Mutex<HashSet<Uuid>>,
    yolo: std::sync::atomic::AtomicBool,
}

impl MemoryProvenance {
    pub fn clean() -> Arc<Self> {
        Arc::new(Self::default())
    }

    #[cfg(test)]
    pub fn set_yolo(&self, active: bool) {
        self.yolo.store(active, std::sync::atomic::Ordering::SeqCst);
    }
}

impl ProvenancePort for MemoryProvenance {
    fn is_tainted(&self, thread: Uuid) -> bool {
        self.tainted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&thread)
    }

    fn mark_outside(&self, thread: Uuid, _source: OutsideSource) {
        self.tainted
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(thread);
    }

    fn yolo_active(&self) -> bool {
        self.yolo.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// Identifies whether executing a tool admits outside content into the conversation (§3.4).
pub fn tool_admits_outside_content(
    module: &str,
    wire_name: &str,
    matched_app_entry: Option<&CatalogEntry>,
) -> Option<OutsideSource> {
    if module == APP_MODULE_ID {
        if wire_name == moss_chat_attachments::WIRE_NAME {
            return Some(OutsideSource::Attachment);
        }
        if wire_name == crate::agent_chat_search::SEARCH_AGENT_CHATS_WIRE {
            return Some(OutsideSource::RecalledMemory);
        }
        if wire_name == CALL_ACTION_WIRE {
            if let Some(entry) = matched_app_entry {
                if entry.content == RouteContentOrigin::Outside {
                    return Some(OutsideSource::OutsideAppRoute);
                }
            }
        }
        return None;
    }
    match module {
        "notes" => Some(OutsideSource::Notes),
        "email" => Some(OutsideSource::Mail),
        "web" => Some(OutsideSource::Web),
        "memory" => {
            if matches!(wire_name, "memory_remember" | "memory.remember") {
                None
            } else {
                Some(OutsideSource::RecalledMemory)
            }
        }
        // Modules that only hold the person's own typed data.
        "tasks" | "goals" | "meals" | "scratchpad" | "wellness" => None,
        // Every other module (including third-party ones) may carry outside content.
        _ => Some(OutsideSource::ConnectedService),
    }
}

/// What stays the same for every call in one turn.
pub struct TurnScope<'a> {
    pub defs: &'a [ToolDef],
    pub provenance: &'a dyn ProvenancePort,
    pub thread: Uuid,
    pub app_caller: Option<&'a AppActionCaller>,
    pub actor: Option<&'a AccessContext>,
    pub runtime: Option<&'a tokio::runtime::Handle>,
}

/// Resolves live `(ToolFacts, CallFacts)` (and any deterministic preflight refusal) for one call.
pub fn resolve_turn_call(
    scope: TurnScope<'_>,
    wire_name: &str,
    arguments: &Value,
    ask_first: &dyn Fn(&str, &str) -> bool,
) -> Option<ResolvedToolCall> {
    let TurnScope {
        defs,
        provenance,
        thread,
        app_caller,
        actor,
        runtime,
    } = scope;
    let def = defs.iter().find(|d| d.name == wire_name)?;
    let yolo = provenance.yolo_active();
    let tainted = provenance.is_tainted(thread);

    if wire_name == CALL_ACTION_WIRE {
        let Some(caller) = app_caller else {
            return Some(ResolvedToolCall {
                tool_facts: def.facts.clone(),
                call_facts: CallFacts {
                    yolo,
                    tainted,
                    marked: tainted,
                    ..Default::default()
                },
                refusal: Some(
                    r#"{"ok":false,"error":"unavailable","message":"App actions are unavailable."}"#
                        .to_owned(),
                ),
            });
        };
        let parsed = match parse_call_input(arguments) {
            Ok(p) => p,
            Err(err_json) => {
                return Some(ResolvedToolCall {
                    tool_facts: def.facts.clone(),
                    call_facts: CallFacts::default(),
                    refusal: Some(err_json.to_string()),
                })
            }
        };
        let check_db = actor.is_some() && runtime.is_some();
        let entry_res = if let (Some(act), Some(rt)) = (actor, runtime) {
            let fut = preflight_call(caller, act, &parsed, check_db);
            if tokio::runtime::Handle::try_current().is_ok() {
                tokio::task::block_in_place(|| rt.block_on(fut))
            } else {
                rt.block_on(fut)
            }
        } else {
            let guard = caller.catalog.read().unwrap_or_else(|e| e.into_inner());
            match guard.match_request(&parsed.method, &parsed.path) {
                Some((e, _)) if e.class != RouteChatClass::Blocked => Ok(e.clone()),
                Some(_) => Err(serde_json::json!({
                    "ok": false,
                    "error": "blocked_action",
                    "message": "This route is blocked from chat access."
                })),
                None => Err(serde_json::json!({
                    "ok": false,
                    "error": "unknown_action",
                    "message": "Unknown Moss route."
                })),
            }
        };
        match entry_res {
            Ok(entry) => Some(ResolvedToolCall {
                tool_facts: facts_for_entry(&entry),
                call_facts: CallFacts {
                    per_call_resolved: true,
                    yolo,
                    tainted,
                    marked: tainted,
                    ..Default::default()
                },
                refusal: None,
            }),
            Err(refusal_json) => Some(ResolvedToolCall {
                tool_facts: def.facts.clone(),
                call_facts: CallFacts::default(),
                refusal: Some(refusal_json.to_string()),
            }),
        }
    } else {
        // Respect explicit user-saved `AlwaysConfirm` override on module write tools even under YOLO,
        // unless that `stored_tier` came only from static attachment fallback when `tainted` is tracked here.
        let user_pinned_confirm = matches!(
            &def.facts.family,
            Some(Some(f)) if f.stored_tier == Some(Tier::AlwaysConfirm) && f.default_tier == Tier::TrustedAuto
        );
        // A switched tool reads the person's own switch fresh for every call. The recipient test
        // is made on this call's inputs. Neither YOLO nor the outside-content mark is used for it
        // beyond row 3 of the decision table (see `approvals::route`).
        let (switch_on, open_recipients) = match &def.facts.switch {
            Some(switch) => (
                Some(ask_first(wire_name, &switch.key)),
                switch.open_for(arguments),
            ),
            None => (None, false),
        };
        Some(ResolvedToolCall {
            tool_facts: def.facts.clone(),
            call_facts: CallFacts {
                confirm_override: user_pinned_confirm,
                yolo,
                tainted,
                marked: tainted,
                ask_first: switch_on,
                open_recipients,
                ..Default::default()
            },
            refusal: None,
        })
    }
}

/// Builds a completed-change receipt (`DoneRow`) when `app_callAction` completes a plain `Write`,
/// or a delete or send that ran with no card.
pub fn receipt_for_app_write(
    call_id: &str,
    entry: &CatalogEntry,
    arguments: &Value,
    reply_text: &str,
    ran_unasked: bool,
) -> Option<CompletedWrite> {
    let plain = entry.class == RouteChatClass::Write;
    if !plain && (!ran_unasked || entry.class == RouteChatClass::Read) {
        return None;
    }
    let parsed: Value = serde_json::from_str(reply_text).ok()?;
    if parsed.get("ok").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let title = entry
        .title
        .clone()
        .unwrap_or_else(|| "Updated setting".to_owned());
    let mut changed = Vec::new();
    if let Some(body_obj) = arguments.get("body").and_then(Value::as_object) {
        for (k, v) in body_obj.iter().take(4) {
            let after = match v {
                Value::String(s) => s.clone(),
                other => serde_json::to_string(other).unwrap_or_default(),
            };
            changed.push(ChangedField {
                label: format!("{title} · {k}"),
                before: String::new(),
                after: crate::app_actions::clean_secret_text(&after),
            });
        }
    }
    if changed.is_empty() {
        changed.push(ChangedField {
            label: title,
            before: String::new(),
            after: if plain { "Saved" } else { "Done" }.to_owned(),
        });
    }
    Some(CompletedWrite {
        id: call_id.to_owned(),
        changed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{chat_tools::module_tool_facts, route_catalog_shell::build_shipping_catalog};
    use moss_agents::approvals::{route, Risk, Route, ToolFacts};
    use moss_module_host::chat_tools::ChatToolRule;
    use std::sync::{OnceLock, RwLock};

    #[test]
    fn outside_sources_classify_accurately_and_memory_remember_stays_clean() {
        assert_eq!(
            tool_admits_outside_content("notes", "notes_search", None),
            Some(OutsideSource::Notes)
        );
        assert_eq!(
            tool_admits_outside_content("email", "email_list", None),
            Some(OutsideSource::Mail)
        );
        assert_eq!(
            tool_admits_outside_content("web", "web_read", None),
            Some(OutsideSource::Web)
        );
        assert_eq!(
            tool_admits_outside_content("_moss", moss_chat_attachments::WIRE_NAME, None),
            Some(OutsideSource::Attachment)
        );
        assert_eq!(
            tool_admits_outside_content("memory", "memory_remember", None),
            None
        );
        assert_eq!(
            tool_admits_outside_content("memory", "memory_recall", None),
            Some(OutsideSource::RecalledMemory)
        );
        assert_eq!(
            tool_admits_outside_content("tasks", "tasks_create", None),
            None
        );
    }

    #[test]
    fn per_call_resolution_switches_write_from_auto_to_confirm_on_taint_and_back_under_yolo() {
        let catalog = Arc::new(RwLock::new(build_shipping_catalog().unwrap()));
        let defs = crate::app_actions::tool_defs();
        let prov = MemoryProvenance::clean();
        let thread = Uuid::new_v4();

        let pool = |role| Database::unconnected("postgres://nobody@127.0.0.1:1/none", role);
        let mut env = portability::secrets::Env::new();
        env.insert("NODE_ENV".into(), "test".into());
        let platform = Arc::new(safety_core::http::Platform {
            app: pool(safety_core::db::RuntimeRole::App),
            auth: pool(safety_core::db::RuntimeRole::Auth),
            sessions: safety_core::auth::SessionCookies::from_env(&env).unwrap(),
            connectors: safety_core::secret::SecretCipher::connectors(
                &portability::secrets::Env::new(),
            )
            .unwrap(),
            origins: safety_core::origin::TrustedOrigins::from_env(
                &portability::secrets::Env::new(),
                4000,
            )
            .unwrap(),
            act_as: Default::default(),
        });
        let caller = AppActionCaller {
            catalog,
            source_pack: None,
            front_door: Arc::new(OnceLock::new()),
            local_origin: "https://localhost:4000".into(),
            local_authority: "localhost:4000".into(),
            platform,
            modules: Arc::new(Mutex::new(None)),
        };

        let write_args = serde_json::json!({
            "method": "PUT",
            "path": "/api/me/weather-unit",
            "body": { "unit": "metric" }
        });
        let destructive_args = serde_json::json!({
            "method": "DELETE",
            "path": "/api/network/legacy"
        });
        let blocked_args = serde_json::json!({
            "method": "PUT",
            "path": "/api/me/yolo",
            "body": { "enabled": true }
        });

        // 1. Clean thread, YOLO off -> write auto-runs; destructive asks; blocked refuses immediately.
        let r_clean = resolve_turn_call(
            TurnScope {
                defs: &defs,
                provenance: &*prov,
                thread,
                app_caller: Some(&caller),
                actor: None,
                runtime: None,
            },
            CALL_ACTION_WIRE,
            &write_args,
            &|_, _| true,
        )
        .unwrap();
        assert!(r_clean.refusal.is_none());
        assert_eq!(
            route(&r_clean.tool_facts, &r_clean.call_facts),
            Route::AutoRun
        );

        let r_destr = resolve_turn_call(
            TurnScope {
                defs: &defs,
                provenance: &*prov,
                thread,
                app_caller: Some(&caller),
                actor: None,
                runtime: None,
            },
            CALL_ACTION_WIRE,
            &destructive_args,
            &|_, _| true,
        )
        .unwrap();
        assert_eq!(
            route(&r_destr.tool_facts, &r_destr.call_facts),
            Route::Confirm
        );

        let r_blocked = resolve_turn_call(
            TurnScope {
                defs: &defs,
                provenance: &*prov,
                thread,
                app_caller: Some(&caller),
                actor: None,
                runtime: None,
            },
            CALL_ACTION_WIRE,
            &blocked_args,
            &|_, _| true,
        )
        .unwrap();
        assert!(r_blocked.refusal.is_some());

        // 2. Outside content enters mid-turn -> write now asks when YOLO is off.
        prov.mark_outside(thread, OutsideSource::Web);
        let r_tainted = resolve_turn_call(
            TurnScope {
                defs: &defs,
                provenance: &*prov,
                thread,
                app_caller: Some(&caller),
                actor: None,
                runtime: None,
            },
            CALL_ACTION_WIRE,
            &write_args,
            &|_, _| true,
        )
        .unwrap();
        assert_eq!(
            route(&r_tainted.tool_facts, &r_tainted.call_facts),
            Route::Confirm
        );

        // 3. YOLO switched on -> tainted write runs (`YoloRun`), while destructive still asks (`YoloConfirm`).
        prov.set_yolo(true);
        let r_yolo_write = resolve_turn_call(
            TurnScope {
                defs: &defs,
                provenance: &*prov,
                thread,
                app_caller: Some(&caller),
                actor: None,
                runtime: None,
            },
            CALL_ACTION_WIRE,
            &write_args,
            &|_, _| true,
        )
        .unwrap();
        assert_eq!(
            route(&r_yolo_write.tool_facts, &r_yolo_write.call_facts),
            Route::YoloRun
        );
        let r_yolo_destr = resolve_turn_call(
            TurnScope {
                defs: &defs,
                provenance: &*prov,
                thread,
                app_caller: Some(&caller),
                actor: None,
                runtime: None,
            },
            CALL_ACTION_WIRE,
            &destructive_args,
            &|_, _| true,
        )
        .unwrap();
        assert_eq!(
            route(&r_yolo_destr.tool_facts, &r_yolo_destr.call_facts),
            Route::YoloConfirm
        );
    }

    #[test]
    fn search_agent_chats_admits_outside_content_and_taints_thread() {
        assert_eq!(
            tool_admits_outside_content(
                APP_MODULE_ID,
                crate::agent_chat_search::SEARCH_AGENT_CHATS_WIRE,
                None
            ),
            Some(OutsideSource::RecalledMemory)
        );
        let prov = MemoryProvenance::default();
        let thread = Uuid::new_v4();
        let defs = vec![crate::agent_chat_search::tool_def()];
        assert!(!prov.is_tainted(thread));
        let resolved = resolve_turn_call(
            TurnScope {
                defs: &defs,
                provenance: &prov,
                thread,
                app_caller: None,
                actor: None,
                runtime: None,
            },
            crate::agent_chat_search::SEARCH_AGENT_CHATS_WIRE,
            &serde_json::json!({ "question": "what did we decide?" }),
            &|_, _| true,
        )
        .unwrap();
        assert!(resolved.refusal.is_none());
        if let Some(src) = tool_admits_outside_content(
            APP_MODULE_ID,
            crate::agent_chat_search::SEARCH_AGENT_CHATS_WIRE,
            None,
        ) {
            prov.mark_outside(thread, src);
        }
        assert!(
            prov.is_tainted(thread),
            "searching agent chats must mark the conversation as holding outside content"
        );
    }

    fn entry(class: RouteChatClass, outbound: bool) -> CatalogEntry {
        CatalogEntry {
            owner: crate::route_catalog::RouteOwner::Core,
            method: axum::http::Method::DELETE,
            pattern: "/api/test/thing".to_owned(),
            class,
            title: None,
            blocked_because: None,
            content: RouteContentOrigin::Own,
            consent: moss_module_host::manifest::RouteConsentGate::None,
            outbound,
            covered_by: None,
            admin_only: false,
        }
    }

    fn with_switches_off(facts: &ToolFacts, ask_policy: bool) -> Route {
        route(
            facts,
            &CallFacts {
                yolo: true,
                confirm_override: ask_policy,
                ask_delete: Some(false),
                ask_send: Some(false),
                ..Default::default()
            },
        )
    }

    #[test]
    fn the_apps_own_delete_and_send_follow_the_switches() {
        let call = CallFacts {
            per_call_resolved: true,
            yolo: true,
            ..Default::default()
        };
        for (class, outbound) in [
            (RouteChatClass::Destructive, false),
            (RouteChatClass::Read, true),
            (RouteChatClass::Write, true),
        ] {
            let facts = facts_for_entry(&entry(class, outbound));
            assert_eq!(route(&facts, &call), Route::YoloConfirm);
            assert_eq!(with_switches_off(&facts, false), Route::YoloRun);
        }
        // Actions Moss cannot identify, and blocked routes, ask whatever the switches say.
        for facts in [
            facts_for_entry(&entry(RouteChatClass::Blocked, false)),
            crate::app_actions::tool_defs().remove(2).facts,
        ] {
            assert_eq!(with_switches_off(&facts, false), Route::YoloConfirm);
        }
    }

    #[test]
    fn the_delete_switch_lifts_only_deletes_in_the_shipped_routes() {
        let catalog = build_shipping_catalog().unwrap();
        let lifted: Vec<String> = catalog
            .entries()
            .iter()
            .filter(|e| e.class == RouteChatClass::Destructive)
            .filter(|e| with_switches_off(&facts_for_entry(e), false) == Route::YoloRun)
            .map(|e| format!("{} {}", e.method, e.pattern))
            .collect();
        let (removals, others): (Vec<_>, Vec<_>) =
            lifted.iter().partition(|r| r.starts_with("DELETE "));
        // A new removal route must be added here before the switch covers it unnoticed.
        assert_eq!(
            removals,
            [
                "DELETE /api/me/sessions/others",
                "DELETE /api/me/sessions/{id}",
                "DELETE /api/me/heartbeat/mutes/{id}",
                "DELETE /api/m/briefings/heartbeat/mutes/{id}",
                "DELETE /api/modules/registries/{id}",
                "DELETE /api/m/meetings/devices/{id}",
                "DELETE /api/admin/users/{id}",
                "DELETE /api/admin/devices/{id}",
                "DELETE /api/integrations/{id}",
                "DELETE /api/m/backtrack/segments",
                "DELETE /api/m/connectors/accounts/{id}",
                "DELETE /api/m/meetings/records/{id}",
                "DELETE /api/m/memory/graph/facts/{id}",
                "DELETE /api/m/memory/graph/entities/{id}",
                "DELETE /api/m/news/prefs/{id}",
                "DELETE /api/m/news/source-exclusions/{id}",
                "DELETE /api/m/news/topics/{id}",
                "DELETE /api/m/news/sources/{id}",
                "DELETE /api/m/scratchpad/account/data",
                "DELETE /api/m/sports/follows/{id}",
                "DELETE /api/m/sports/sources/{id}/photos",
                "DELETE /api/m/sports/sources/{id}",
                "DELETE /api/m/tasks/tasks/{id}/tags/{tag_id}",
                "DELETE /api/m/tasks/tasks/lists/{list_id}/tags/{tag_id}",
                "DELETE /api/m/tasks/tasks/lists/{list_id}",
            ]
        );
        assert_eq!(others, ["POST /api/m/finance/finance/targets/remove"]);
    }

    #[test]
    fn a_delete_that_ran_with_no_card_leaves_a_receipt() {
        let delete = entry(RouteChatClass::Destructive, false);
        let receipt = |ran_unasked| {
            receipt_for_app_write("call", &delete, &Value::Null, r#"{"ok":true}"#, ran_unasked)
        };
        assert_eq!(receipt(true).unwrap().changed[0].after, "Done");
        // An approved card is already the record of a delete that asked.
        assert!(receipt(false).is_none());
    }

    #[test]
    fn a_module_delete_or_send_follows_the_switch_and_the_persons_own_ask() {
        for (risk, pinned) in [
            (Risk::Destructive, false),
            (Risk::Destructive, true),
            (Risk::Outbound, false),
        ] {
            let rule = ChatToolRule::Card { pinned };
            let facts = module_tool_facts(risk, &rule, None, false);
            let defs = [ToolDef {
                name: "notes_delete".into(),
                module: Some("notes".into()),
                description: String::new(),
                input_schema: serde_json::json!({}),
                facts,
            }];
            let provenance = MemoryProvenance::clean();
            let resolved = resolve_turn_call(
                TurnScope {
                    defs: &defs,
                    provenance: provenance.as_ref(),
                    thread: Uuid::new_v4(),
                    app_caller: None,
                    actor: None,
                    runtime: None,
                },
                "notes_delete",
                &serde_json::json!({}),
                &|_, _| true,
            )
            .unwrap();
            assert!(!resolved.call_facts.confirm_override);
            assert_eq!(
                with_switches_off(&resolved.tool_facts, false),
                Route::YoloRun
            );
            let asked = module_tool_facts(risk, &rule, None, true);
            assert_eq!(with_switches_off(&asked, true), Route::YoloConfirm);
        }
    }

    #[test]
    fn the_shipped_module_deletes_ask_until_their_switch_is_off() {
        for (manifest, name) in [
            (
                include_str!("../../../../modules/tasks/moss.module.json"),
                "tasks.deleteList",
            ),
            (
                include_str!("../../../../modules/notes/moss.module.json"),
                "notes.delete",
            ),
        ] {
            let manifest: moss_module_host::manifest::Manifest =
                serde_json::from_str(manifest).unwrap();
            let tool = &manifest.tools[name];
            assert_eq!(tool.risk, "destructive", "{name}");
            let rule = moss_module_host::chat_tools::chat_tool_rule(tool, None);
            let facts = module_tool_facts(
                Risk::Destructive,
                &rule,
                tool.approval_switch.clone(),
                false,
            );
            // The two switches differ, so only the delete switch can explain the result.
            let auto_approve = |ask_delete: bool| CallFacts {
                yolo: true,
                ask_delete: Some(ask_delete),
                ask_send: Some(!ask_delete),
                ..Default::default()
            };
            assert_eq!(
                route(&facts, &auto_approve(true)),
                Route::YoloConfirm,
                "{name}"
            );
            assert_eq!(
                route(&facts, &auto_approve(false)),
                Route::YoloRun,
                "{name}"
            );
        }
    }

    #[test]
    fn outside_attachments_leave_deletes_and_sends_to_the_switches() {
        let mut defs = [Risk::Destructive, Risk::Outbound].map(|risk| ToolDef {
            name: "thing".into(),
            module: Some("notes".into()),
            description: String::new(),
            input_schema: serde_json::json!({}),
            facts: module_tool_facts(risk, &ChatToolRule::Card { pinned: false }, None, false),
        });
        moss_chat_attachments::require_write_approval(&mut defs);
        for def in &defs {
            assert_eq!(with_switches_off(&def.facts, false), Route::YoloRun);
        }
    }
}
