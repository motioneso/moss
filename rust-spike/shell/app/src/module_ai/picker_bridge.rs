//! Optional read-in of picker v2 data (`catalog_overlay.json`, `allowances.json`,
//! `spend.json`, `outcomes.json`). Standalone Moss works with none of these files; when a
//! directory is supplied, the bridge hydrates Postgres without overwriting locked prices or
//! double-counting bridged spend.
use super::{telemetry::unix_now, AiStore};
use anyhow::{ensure, Context, Result};
use moss_platform_routing::router::WindowKind;
use safety_core::{
    access::AccessContext,
    db::{DataContext, Database},
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Optional adapter for a picker v2 data folder. Standalone Moss never needs one.
pub(crate) struct PickerV2Bridge {
    dir: PathBuf,
}

impl PickerV2Bridge {
    pub(crate) fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub(crate) async fn sync(
        &self,
        database: &Database,
        worker_url: Option<String>,
        access: &AccessContext,
    ) -> Result<PickerSyncSummary> {
        sync_picker_v2_dir(database, worker_url, access, &self.dir).await
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PickerSyncSummary {
    pub prices_updated: usize,
    pub prices_locked_skipped: usize,
    pub allowances_written: usize,
    pub spend_inserted: usize,
    pub spend_duplicates: usize,
    pub outcomes_inserted: usize,
}

fn read_json(dir: &Path, name: &str) -> Result<Option<Value>> {
    let path = dir.join(name);
    if !path.is_file() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path).with_context(|| format!("read {name}"))?;
    Ok(Some(
        serde_json::from_str(&raw).with_context(|| format!("parse {name}"))?,
    ))
}

fn array<'a>(value: &'a Value, name: &str) -> Result<&'a [Value]> {
    value
        .get("items")
        .and_then(Value::as_array)
        .or_else(|| value.as_array())
        .map(Vec::as_slice)
        .ok_or_else(|| anyhow::anyhow!("{name} must hold an array or an items array"))
}

fn parse_window_kind(raw: &str) -> Option<WindowKind> {
    match raw {
        "five_hour" => Some(WindowKind::FiveHour),
        "daily" => Some(WindowKind::Daily),
        "weekly" => Some(WindowKind::Weekly),
        "monthly" => Some(WindowKind::Monthly),
        "credits" => Some(WindowKind::Credits),
        _ => None,
    }
}

fn window_kind_str(kind: WindowKind) -> &'static str {
    match kind {
        WindowKind::FiveHour => "five_hour",
        WindowKind::Daily => "daily",
        WindowKind::Weekly => "weekly",
        WindowKind::Monthly => "monthly",
        WindowKind::Credits => "credits",
    }
}

fn id_of(value: &Value, keys: &[&str]) -> Option<Uuid> {
    keys.iter()
        .find_map(|k| value.get(*k).and_then(Value::as_str))
        .and_then(|s| s.parse().ok())
}

/// Imports every file present in `dir`. Safe to call repeatedly: prices with `price_locked`
/// stay untouched, bridged spend dedupes by `(owner, source, external_call_id)`, outcomes
/// dedupe by their fixed fields, and allowances upsert by route window.
pub(crate) async fn sync_picker_v2_dir(
    database: &Database,
    worker_url: Option<String>,
    access: &AccessContext,
    dir: &Path,
) -> Result<PickerSyncSummary> {
    let mut summary = PickerSyncSummary::default();
    let overlay = read_json(dir, "catalog_overlay.json")?;
    let allowances = read_json(dir, "allowances.json")?;
    let spend = read_json(dir, "spend.json")?;
    let outcomes = read_json(dir, "outcomes.json")?;

    if let Some(overlay) = &overlay {
        let items = array(overlay, "catalog_overlay.json")?;
        let cx = DataContext::open(database, access)
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
        for item in items {
            let Some(route_id) = id_of(item, &["route_id", "routeId", "id"]) else {
                continue;
            };
            let Some(pricing) = item.get("pricing").filter(|v| v.is_object()) else {
                continue;
            };
            let updated = cx
                .db()
                .execute(
                    "UPDATE app.ai_provider_configs \
                     SET pricing = $2::jsonb, updated_at = now() \
                     WHERE id = $1 AND price_locked = false",
                    &[&route_id, pricing],
                )
                .await
                .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
            if updated > 0 {
                summary.prices_updated += 1;
            } else {
                let locked = cx
                    .db()
                    .query_opt(
                        "SELECT price_locked FROM app.ai_provider_configs WHERE id = $1",
                        &[&route_id],
                    )
                    .await
                    .map_err(|_| anyhow::anyhow!("Database unavailable"))?
                    .is_some_and(|r| r.get::<_, bool>(0));
                if locked {
                    summary.prices_locked_skipped += 1;
                }
            }
        }
        cx.commit()
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    }

    if let Some(allowances) = &allowances {
        let items = array(allowances, "allowances.json")?;
        let store = AiStore::new(database.clone(), None).with_worker_url(worker_url.clone());
        let actor = moss_platform_contracts::Actor::from_authenticated_session(
            access.actor_user_id(),
            Uuid::new_v4(),
        );
        let writer = store
            .open_allowance_writer(actor)
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
        let now = unix_now();
        for item in items {
            let Some(route_id) = id_of(item, &["route_id", "routeId"]) else {
                continue;
            };
            let Some(kind) = item
                .get("window_kind")
                .or_else(|| item.get("windowKind"))
                .and_then(Value::as_str)
                .and_then(parse_window_kind)
            else {
                continue;
            };
            let used = item
                .get("used_pct")
                .or_else(|| item.get("usedPct"))
                .and_then(Value::as_f64);
            let elapsed = item
                .get("elapsed_pct")
                .or_else(|| item.get("elapsedPct"))
                .and_then(Value::as_f64);
            let reset = item
                .get("reset_at")
                .or_else(|| item.get("resetAt"))
                .and_then(Value::as_i64);
            let observed = item
                .get("observed_at")
                .or_else(|| item.get("observedAt"))
                .and_then(Value::as_i64)
                .unwrap_or(now);
            let stale = item
                .get("stale_after_secs")
                .or_else(|| item.get("staleAfterSecs"))
                .and_then(Value::as_u64)
                .and_then(|v| i32::try_from(v).ok())
                .unwrap_or(900);
            let reserve = match (elapsed, used) {
                (Some(e), Some(u)) => Some((e - u) as f32),
                _ => item
                    .get("reserve_pct")
                    .and_then(Value::as_f64)
                    .map(|v| v as f32),
            };
            let route_source = item
                .get("route_source")
                .or_else(|| item.get("routeSource"))
                .and_then(Value::as_str)
                .unwrap_or("provider");
            let owner = (route_source == "agent_user").then(|| access.actor_user_id());
            let ok = writer
                .db()
                .execute(
                    "INSERT INTO app.ai_route_allowances ( \
                       route_source, route_id, owner_user_id, window_kind, \
                       used_pct, elapsed_pct, reserve_pct, reset_at, observed_at, \
                       stale_after_secs, source \
                     ) VALUES ( \
                       $1, $2, $3, $4, $5::float8::real, $6::float8::real, $7::float8::real, \
                       to_timestamp($8::float8), to_timestamp($9::float8), $10, 'picker_v2_bridge' \
                     ) ON CONFLICT (route_source, route_id, owner_user_id, window_kind) \
                     DO UPDATE SET \
                       used_pct = EXCLUDED.used_pct, \
                       elapsed_pct = EXCLUDED.elapsed_pct, \
                       reserve_pct = EXCLUDED.reserve_pct, \
                       reset_at = EXCLUDED.reset_at, \
                       observed_at = EXCLUDED.observed_at, \
                       stale_after_secs = EXCLUDED.stale_after_secs, \
                       source = EXCLUDED.source \
                     WHERE app.ai_route_allowances.source <> 'direct_probe' \
                        OR EXCLUDED.observed_at >= app.ai_route_allowances.observed_at",
                    &[
                        &route_source,
                        &route_id,
                        &owner,
                        &window_kind_str(kind),
                        &used.map(|v| v as f32),
                        &elapsed.map(|v| v as f32),
                        &reserve,
                        &reset.map(|v| v as f64),
                        &(observed as f64),
                        &stale,
                    ],
                )
                .await
                .map(|_| ())
                .is_ok();
            if ok {
                summary.allowances_written += 1;
            }
        }
        let _ = writer.commit().await;
    }

    if let Some(spend) = &spend {
        let items = array(spend, "spend.json")?;
        let cx = DataContext::open(database, access)
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
        for item in items {
            let Some(route_id) = id_of(item, &["route_id", "routeId"]) else {
                continue;
            };
            let Some(call_id) = item
                .get("external_call_id")
                .or_else(|| item.get("externalCallId"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= 200)
            else {
                continue;
            };
            let route_source = item
                .get("route_source")
                .or_else(|| item.get("routeSource"))
                .and_then(Value::as_str)
                .unwrap_or("provider");
            ensure!(
                route_source == "provider" || route_source == "agent_user",
                "invalid route source"
            );
            let usd = item
                .get("estimated_usd")
                .or_else(|| item.get("estimatedUsd"))
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(0.0);
            let occurred = item
                .get("occurred_at")
                .or_else(|| item.get("occurredAt"))
                .and_then(Value::as_i64)
                .unwrap_or_else(unix_now);
            let decision_id = id_of(item, &["decision_id", "decisionId"]);
            let logical_model_id = item
                .get("logical_model_id")
                .or_else(|| item.get("logicalModelId"))
                .and_then(Value::as_str);
            let token = |keys: &[&str]| -> Option<i64> {
                keys.iter()
                    .find_map(|k| item.get(*k).and_then(Value::as_i64))
                    .filter(|v| *v >= 0)
            };
            let inserted = cx
                .db()
                .execute(
                    "INSERT INTO app.ai_spend_ledger ( \
                       owner_user_id, decision_id, route_source, route_id, logical_model_id, \
                       tokens_in_fresh, tokens_in_cached, tokens_out, tokens_reasoning, \
                       estimated_usd, source, external_call_id, occurred_at \
                     ) VALUES ( \
                       app.current_actor_user_id(), $1, $2, $3, $4, \
                       $5, $6, $7, $8, $9::text::numeric, 'picker_v2_bridge', $10, \
                       to_timestamp($11::float8) \
                     ) ON CONFLICT (owner_user_id, source, external_call_id) DO NOTHING",
                    &[
                        &decision_id,
                        &route_source,
                        &route_id,
                        &logical_model_id,
                        &token(&["tokens_in_fresh", "tokensInFresh"]),
                        &token(&["tokens_in_cached", "tokensInCached"]),
                        &token(&["tokens_out", "tokensOut"]),
                        &token(&["tokens_reasoning", "tokensReasoning"]),
                        &format!("{usd:.8}"),
                        &call_id,
                        &(occurred as f64),
                    ],
                )
                .await
                .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
            if inserted > 0 {
                summary.spend_inserted += 1;
            } else {
                summary.spend_duplicates += 1;
            }
        }
        cx.commit()
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    }

    if let Some(outcomes) = &outcomes {
        let items = array(outcomes, "outcomes.json")?;
        let cx = DataContext::open(database, access)
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
        for item in items {
            let Some(route_id) = id_of(item, &["route_id", "routeId"]) else {
                continue;
            };
            let Some(decision_id) = id_of(item, &["decision_id", "decisionId"]) else {
                continue;
            };
            let Some(task_type) = item
                .get("task_type")
                .or_else(|| item.get("taskType"))
                .and_then(Value::as_str)
            else {
                continue;
            };
            let Some(outcome) = item.get("outcome").and_then(Value::as_str) else {
                continue;
            };
            let route_source = item
                .get("route_source")
                .or_else(|| item.get("routeSource"))
                .and_then(Value::as_str)
                .unwrap_or("provider");
            let logical_model_id = item
                .get("logical_model_id")
                .or_else(|| item.get("logicalModelId"))
                .and_then(Value::as_str);
            let effort = item.get("effort").and_then(Value::as_str);
            let failure_code = item
                .get("failure_code")
                .or_else(|| item.get("failureCode"))
                .and_then(Value::as_str);
            let duration_ms = item
                .get("duration_ms")
                .or_else(|| item.get("durationMs"))
                .and_then(Value::as_i64);
            let review_rounds = item
                .get("review_rounds")
                .or_else(|| item.get("reviewRounds"))
                .and_then(Value::as_i64)
                .and_then(|v| i32::try_from(v).ok());
            let gate_passed = item
                .get("gate_passed")
                .or_else(|| item.get("gatePassed"))
                .and_then(Value::as_bool);
            let tokens = item.get("tokens").and_then(Value::as_i64);
            let inserted = cx
                .db()
                .execute(
                    "INSERT INTO app.ai_task_outcomes ( \
                       owner_user_id, decision_id, logical_model_id, route_source, route_id, \
                       task_type, effort, outcome, failure_code, duration_ms, review_rounds, \
                       gate_passed, tokens \
                     ) SELECT app.current_actor_user_id(), $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12 \
                     WHERE NOT EXISTS ( \
                       SELECT 1 FROM app.ai_task_outcomes WHERE owner_user_id = app.current_actor_user_id() \
                         AND decision_id = $1 AND route_source = $3 AND route_id = $4 \
                         AND task_type = $5 AND outcome = $7 \
                     )",
                    &[
                        &decision_id,
                        &logical_model_id,
                        &route_source,
                        &route_id,
                        &task_type,
                        &effort,
                        &outcome,
                        &failure_code,
                        &duration_ms,
                        &review_rounds,
                        &gate_passed,
                        &tokens,
                    ],
                )
                .await
                .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
            if inserted > 0 {
                summary.outcomes_inserted += 1;
            }
        }
        cx.commit()
            .await
            .map_err(|_| anyhow::anyhow!("Database unavailable"))?;
    }

    Ok(summary)
}
