//! Postgres telemetry snapshots, `local_ledger` window computation from `ai_route_spend_totals`,
//! `direct_probe` allowance writes, metadata-only decision receipts, and append-only spend ledger.
use async_trait::async_trait;
use moss_platform_adapters::Protocol;
use moss_platform_contracts::{Actor, Error};
use moss_platform_routing::{
    router::{
        AbArm, DecisionReceipt, InvocationMode, Pricing, ReportCard, RouteId, RouteReading,
        RouteSource, RoutingTelemetryStore, Spend, TelemetrySnapshot, UnixSecs, Window, WindowKind,
    },
    Usage,
};
use serde_json::{json, Map, Value};
use std::{
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

use super::{
    catalog::{
        effort_str, parse_effort, parse_pricing, parse_route_source, parse_task_type, privacy_str,
        route_source_str,
    },
    AiStore,
};

const LOCAL_LEDGER_STALE_SECS: u32 = 86_400;

pub(crate) fn unix_now() -> UnixSecs {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as UnixSecs)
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

/// Exact UTC `[month_start, next_month_start)` boundaries matching Postgres
/// `date_trunc('month', ts, 'UTC')`.
pub(crate) fn utc_month_bounds(now: UnixSecs) -> (UnixSecs, UnixSecs) {
    let days = now.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(month <= 2);
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let days_from_civil = |yr: i64, mo: i64| -> i64 {
        let yr = yr - i64::from(mo <= 2);
        let er = if yr >= 0 { yr } else { yr - 399 } / 400;
        let yo = yr - er * 400;
        let m = mo + if mo > 2 { -3 } else { 9 };
        let dy = (153 * m + 2) / 5;
        let de = yo * 365 + yo / 4 - yo / 100 + dy;
        er * 146_097 + de - 719_468
    };
    (
        days_from_civil(year, month) * 86_400,
        days_from_civil(next_year, next_month) * 86_400,
    )
}

/// Computes the `local_ledger` monthly allowance window from `month_usd` and `safety_cap_usd`.
pub(crate) fn compute_local_ledger_window(
    month_usd: f64,
    safety_cap_usd: f64,
    now: UnixSecs,
) -> Option<(Window, f64)> {
    if !safety_cap_usd.is_finite() || safety_cap_usd <= 0.0 || !month_usd.is_finite() {
        return None;
    }
    let (month_start, next_month_start) = utc_month_bounds(now);
    let span = (next_month_start - month_start).max(1);
    let used_pct = (month_usd.max(0.0) / safety_cap_usd) * 100.0;
    let elapsed_pct =
        (((now - month_start).clamp(0, span) as f64) / (span as f64) * 100.0).clamp(0.0, 100.0);
    let reserve_pct = elapsed_pct - used_pct;
    Some((
        Window {
            kind: WindowKind::Monthly,
            used_pct: Some(used_pct),
            elapsed_pct: Some(elapsed_pct),
            reset_at: Some(next_month_start),
            observed_at: now,
            stale_after_secs: LOCAL_LEDGER_STALE_SECS,
        },
        reserve_pct,
    ))
}

/// A prepaid dollar budget never resets, so its reading is the share of `trial_cap_usd` spent.
pub(crate) fn compute_budget_window(total_usd: f64, cap_usd: f64, now: UnixSecs) -> Option<Window> {
    if !cap_usd.is_finite() || cap_usd <= 0.0 || !total_usd.is_finite() {
        return None;
    }
    Some(Window {
        kind: WindowKind::Credits,
        used_pct: Some((total_usd.max(0.0) / cap_usd) * 100.0),
        elapsed_pct: None,
        reset_at: None,
        observed_at: now,
        stale_after_secs: LOCAL_LEDGER_STALE_SECS,
    })
}

/// Breaks down provider-reported `Usage` into the spend ledger's 4 disjoint token buckets and
/// computes `estimated_usd` using per-million-token pricing.
pub(crate) fn compute_spend_row(
    protocol: Protocol,
    usage: Option<Usage>,
    pricing: Option<Pricing>,
) -> (Option<i64>, Option<i64>, Option<i64>, Option<i64>, f64) {
    let Some(u) = usage else {
        return (None, None, None, None, 0.0);
    };
    let cached = u.cached_input_tokens.map(i64::from);
    let reasoning = u.reasoning_tokens.map(i64::from);
    let fresh = u.input_tokens.map(|inp| {
        let deducted = match protocol {
            Protocol::OpenaiCompatible | Protocol::Google => {
                inp.saturating_sub(u.cached_input_tokens.unwrap_or(0))
            }
            Protocol::Anthropic | Protocol::AnthropicSubscription | Protocol::Ollama => inp,
        };
        i64::from(deducted)
    });
    let out = u.output_tokens.map(|o| {
        let deducted = match protocol {
            Protocol::OpenaiCompatible => o.saturating_sub(u.reasoning_tokens.unwrap_or(0)),
            Protocol::Anthropic
            | Protocol::AnthropicSubscription
            | Protocol::Google
            | Protocol::Ollama => o,
        };
        i64::from(deducted)
    });
    let usd = match pricing {
        Some(p) => {
            let reason_rate = if p.reasoning_usd > 0.0 {
                p.reasoning_usd
            } else {
                p.out_usd
            };
            let raw = (fresh.unwrap_or(0) as f64 * p.fresh_in_usd
                + cached.unwrap_or(0) as f64 * p.cached_in_usd
                + out.unwrap_or(0) as f64 * p.out_usd
                + reasoning.unwrap_or(0) as f64 * reason_rate)
                / 1_000_000.0;
            if raw.is_finite() && raw >= 0.0 {
                raw
            } else {
                0.0
            }
        }
        None => 0.0,
    };
    (fresh, cached, out, reasoning, usd)
}

#[async_trait]
impl RoutingTelemetryStore for AiStore {
    async fn snapshot(&self, actor: Actor) -> Result<TelemetrySnapshot, Error> {
        let now = unix_now();
        let (month_start, _) = utc_month_bounds(now);
        let cx = self.open(actor).await?;
        let db = cx.db();

        let allowance_rows = db
            .query(
                "SELECT route_source, route_id, window_kind, used_pct::float8, \
                        elapsed_pct::float8, EXTRACT(EPOCH FROM reset_at)::bigint, \
                        EXTRACT(EPOCH FROM observed_at)::bigint, stale_after_secs \
                 FROM app.ai_route_allowances \
                 WHERE source <> 'local_ledger'",
                &[],
            )
            .await
            .map_err(|_| Error::Database)?;
        let mut readings_map: BTreeMap<RouteId, RouteReading> = BTreeMap::new();
        for r in &allowance_rows {
            let Some(source) = parse_route_source(&r.get::<_, String>(0)) else {
                continue;
            };
            let Some(kind) = parse_window_kind(&r.get::<_, String>(2)) else {
                continue;
            };
            let route_id = RouteId {
                source,
                id: r.get(1),
            };
            let stale = u32::try_from(r.get::<_, i32>(7).max(1)).unwrap_or(900);
            readings_map
                .entry(route_id)
                .or_default()
                .windows
                .push(Window {
                    kind,
                    used_pct: r.get(3),
                    elapsed_pct: r.get(4),
                    reset_at: r.get(5),
                    observed_at: r.get(6),
                    stale_after_secs: stale,
                });
        }

        let spend_rows = db
            .query(
                "SELECT route_source, route_id, window_kind, \
                        EXTRACT(EPOCH FROM window_start)::bigint, total_usd::float8 \
                 FROM app.ai_route_spend_totals \
                 WHERE window_kind IN ('total', 'monthly')",
                &[],
            )
            .await
            .map_err(|_| Error::Database)?;
        let mut spend_map: BTreeMap<RouteId, Spend> = BTreeMap::new();
        for r in &spend_rows {
            let Some(source) = parse_route_source(&r.get::<_, String>(0)) else {
                continue;
            };
            let route_id = RouteId {
                source,
                id: r.get(1),
            };
            let wkind: String = r.get(2);
            let wstart: i64 = r.get(3);
            let usd: f64 = r.get(4);
            let entry = spend_map.entry(route_id).or_default();
            if wkind == "total" {
                entry.total_usd = usd;
            } else if wkind == "monthly" && wstart == month_start {
                entry.month_usd = usd;
            }
        }

        let cap_rows = db
            .query(
                "SELECT id, safety_cap_usd::float8, trial_cap_usd::float8 \
                 FROM app.ai_provider_configs \
                 WHERE safety_cap_usd IS NOT NULL OR trial_cap_usd IS NOT NULL",
                &[],
            )
            .await
            .map_err(|_| Error::Database)?;
        for r in &cap_rows {
            let route_id = RouteId {
                source: RouteSource::Provider,
                id: r.get(0),
            };
            let spend = spend_map.get(&route_id);
            let month = r.get::<_, Option<f64>>(1).and_then(|cap| {
                let used = spend.map_or(0.0, |s| s.month_usd);
                compute_local_ledger_window(used, cap, now).map(|(window, _)| window)
            });
            let budget = r.get::<_, Option<f64>>(2).and_then(|cap| {
                compute_budget_window(spend.map_or(0.0, |s| s.total_usd), cap, now)
            });
            // A spent window is left out. The router enforces both caps from the totals, and a
            // pinned route stays usable after its trial budget runs out.
            for window in [month, budget].into_iter().flatten() {
                if window.used_pct.is_some_and(|u| u < 100.0) {
                    let reading = readings_map.entry(route_id).or_default();
                    if !reading.windows.iter().any(|w| w.kind == window.kind) {
                        reading.windows.push(window);
                    }
                }
            }
        }

        let outcome_rows = db
            .query(
                "SELECT logical_model_id, task_type, effort, \
                        avg(CASE WHEN outcome IN ('accepted', 'ok') THEN 100.0 \
                                 WHEN outcome = 'accepted_with_fixes' THEN 75.0 \
                                 ELSE 0.0 END)::float8 \
                 FROM app.ai_task_outcomes \
                 WHERE logical_model_id IS NOT NULL \
                 GROUP BY logical_model_id, task_type, effort \
                 ORDER BY logical_model_id, task_type, effort NULLS FIRST",
                &[],
            )
            .await
            .map_err(|_| Error::Database)?;
        let mut report_cards = Vec::new();
        for r in &outcome_rows {
            let Some(model_key) = r.get::<_, Option<String>>(0) else {
                continue;
            };
            let Some(task_type) = parse_task_type(&r.get::<_, String>(1)) else {
                continue;
            };
            let effort = r
                .get::<_, Option<String>>(2)
                .as_deref()
                .and_then(parse_effort);
            let score: f64 = r.get(3);
            if score.is_finite() {
                report_cards.push(ReportCard {
                    model_key,
                    task_type,
                    effort,
                    score,
                });
            }
        }

        cx.commit().await.map_err(|_| Error::Database)?;
        Ok(TelemetrySnapshot {
            readings: readings_map.into_iter().collect(),
            spend: spend_map.into_iter().collect(),
            report_cards,
        })
    }

    async fn record_receipt(&self, actor: Actor, receipt: &DecisionReceipt) -> Result<(), Error> {
        let mode_str = match receipt.invocation_mode {
            InvocationMode::Interactive => "interactive",
            InvocationMode::Background => "background",
            InvocationMode::AgentSpawn => "agent_spawn",
            InvocationMode::PreviewNoLog => return Ok(()),
        };
        let task_str = serde_json::to_value(receipt.task_type)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_else(|| "chat".into());
        let retry_str = receipt.retry_reason.and_then(|r| {
            serde_json::to_value(r)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
        });
        let shadow_json = receipt
            .shadow_choice
            .as_ref()
            .and_then(|c| serde_json::to_value(c).ok());
        let (ab_id, ab_arm) = match &receipt.experiment {
            Some(exp) => (
                Some(exp.id),
                Some(match exp.arm {
                    AbArm::A => "a",
                    AbArm::B => "b",
                }),
            ),
            None => (None, None),
        };
        let mut usage_obj = Map::new();
        for (rid, summary) in &receipt.usage {
            if let Ok(val) = serde_json::to_value(summary) {
                usage_obj.insert(format!("{}:{}", route_source_str(rid.source), rid.id), val);
            }
        }
        let usage_json = Value::Object(usage_obj);
        let candidates_json =
            serde_json::to_value(&receipt.candidates).unwrap_or_else(|_| json!([]));
        let rejected_json = serde_json::to_value(&receipt.rejected).unwrap_or_else(|_| json!({}));

        let cx = self.open(actor).await?;
        cx.db()
            .execute(
                "INSERT INTO app.ai_decision_receipts ( \
                   decision_id, parent_decision_id, retry_reason, owner_user_id, space_id, \
                   task_type, invocation_mode, policy_version, effective_privacy_class, \
                   chosen_route_source, chosen_route_id, chosen_logical_model_id, \
                   chosen_provider_model_id, chosen_effort, effort_clamped, diversity_skipped, \
                   shadow_choice_json, ab_experiment_id, ab_arm, usage_snapshot_json, \
                   candidates_json, rejected_counts_json, created_at \
                 ) VALUES ( \
                   $1, $2, $3, app.current_actor_user_id(), $4, \
                   $5, $6, $7, $8, \
                   $9, $10, $11, \
                   $12, $13, $14, $15, \
                   $16, $17, $18, $19, \
                   $20, $21, to_timestamp($22::float8) \
                 ) ON CONFLICT (decision_id) DO NOTHING",
                &[
                    &receipt.decision_id,
                    &receipt.parent_decision_id,
                    &retry_str,
                    &receipt.space_id,
                    &task_str,
                    &mode_str,
                    &(i32::try_from(receipt.policy_version).unwrap_or(1)),
                    &privacy_str(receipt.effective_privacy),
                    &route_source_str(receipt.chosen.route.source),
                    &receipt.chosen.route.id,
                    &receipt.chosen.logical_model_id,
                    &receipt.chosen.provider_model_id,
                    &receipt.chosen.effort.map(effort_str),
                    &receipt.effort_clamped,
                    &receipt.diversity_skipped,
                    &shadow_json,
                    &ab_id,
                    &ab_arm,
                    &usage_json,
                    &candidates_json,
                    &rejected_json,
                    &(receipt.created_at as f64),
                ],
            )
            .await
            .map_err(|_| Error::Database)?;
        cx.commit().await.map_err(|_| Error::Database)?;
        Ok(())
    }
}

impl AiStore {
    pub(crate) async fn record_allowances(
        &self,
        actor: Actor,
        route: RouteId,
        windows: &[Window],
        source: &'static str,
    ) {
        if windows.is_empty() {
            return;
        }
        let Ok(cx) = self.open_allowance_writer(actor).await else {
            return;
        };
        let owner = (route.source == RouteSource::AgentUser).then(|| actor.user_id());
        for w in windows {
            let reserve = match (w.elapsed_pct, w.used_pct) {
                (Some(e), Some(u)) if (e - u).is_finite() => Some((e - u) as f32),
                _ => None,
            };
            let used = w.used_pct.filter(|v| v.is_finite()).map(|v| v as f32);
            let elapsed = w.elapsed_pct.filter(|v| v.is_finite()).map(|v| v as f32);
            let reset = w.reset_at.map(|t| t as f64);
            let observed = w.observed_at as f64;
            let stale = i32::try_from(w.stale_after_secs.max(1)).unwrap_or(900);
            if cx
                .db()
                .execute(
                    "INSERT INTO app.ai_route_allowances ( \
                       route_source, route_id, owner_user_id, window_kind, \
                       used_pct, elapsed_pct, reserve_pct, reset_at, observed_at, \
                       stale_after_secs, source \
                     ) VALUES ( \
                       $1, $2, $3, $4, $5, $6, $7, to_timestamp($8::float8), \
                       to_timestamp($9::float8), $10, $11 \
                     ) ON CONFLICT (route_source, route_id, owner_user_id, window_kind) \
                     DO UPDATE SET \
                       used_pct = EXCLUDED.used_pct, \
                       elapsed_pct = EXCLUDED.elapsed_pct, \
                       reserve_pct = EXCLUDED.reserve_pct, \
                       reset_at = EXCLUDED.reset_at, \
                       observed_at = EXCLUDED.observed_at, \
                       stale_after_secs = EXCLUDED.stale_after_secs, \
                       source = EXCLUDED.source \
                     WHERE EXCLUDED.source <> 'local_ledger' \
                        OR app.ai_route_allowances.source = 'local_ledger'",
                    &[
                        &route_source_str(route.source),
                        &route.id,
                        &owner,
                        &window_kind_str(w.kind),
                        &used,
                        &elapsed,
                        &reserve,
                        &reset,
                        &observed,
                        &stale,
                        &source,
                    ],
                )
                .await
                .is_err()
            {
                return;
            }
        }
        let _ = cx.commit().await;
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn record_spend_and_ledger_window(
        &self,
        actor: Actor,
        decision_id: Uuid,
        route: RouteId,
        logical_model_id: Option<&str>,
        protocol: Protocol,
        usage: Option<Usage>,
        pricing: Option<Pricing>,
        safety_cap_usd: Option<f64>,
        source: &'static str,
        call_id: String,
        now: UnixSecs,
    ) {
        let (fresh, cached, out, reasoning, usd) = compute_spend_row(protocol, usage, pricing);
        let usd_text = format!("{usd:.8}");
        let Ok(cx) = self.open(actor).await else {
            return;
        };
        if cx
            .db()
            .execute(
                "INSERT INTO app.ai_spend_ledger ( \
                   owner_user_id, decision_id, route_source, route_id, logical_model_id, \
                   tokens_in_fresh, tokens_in_cached, tokens_out, tokens_reasoning, \
                   estimated_usd, source, external_call_id, occurred_at \
                 ) VALUES ( \
                   app.current_actor_user_id(), $1, $2, $3, $4, \
                   $5, $6, $7, $8, \
                   $9::text::numeric, $12, $10, to_timestamp($11::float8) \
                 ) ON CONFLICT (owner_user_id, source, external_call_id) DO NOTHING",
                &[
                    &decision_id,
                    &route_source_str(route.source),
                    &route.id,
                    &logical_model_id,
                    &fresh,
                    &cached,
                    &out,
                    &reasoning,
                    &usd_text,
                    &call_id,
                    &(now as f64),
                    &source,
                ],
            )
            .await
            .is_err()
        {
            return;
        }
        let (month_start, _) = utc_month_bounds(now);
        let month_total = if safety_cap_usd.is_some() {
            cx.db()
                .query_opt(
                    "SELECT total_usd::float8 FROM app.ai_route_spend_totals \
                     WHERE route_source = $1 AND route_id = $2 \
                       AND window_kind = 'monthly' \
                       AND EXTRACT(EPOCH FROM window_start)::bigint = $3",
                    &[&route_source_str(route.source), &route.id, &month_start],
                )
                .await
                .ok()
                .flatten()
                .map(|r| r.get::<_, f64>(0))
        } else {
            None
        };
        if cx.commit().await.is_err() {
            return;
        }
        if let (Some(cap), Some(month_usd)) = (safety_cap_usd, month_total) {
            if let Some((window, _)) = compute_local_ledger_window(month_usd, cap, now) {
                self.record_allowances(actor, route, &[window], "local_ledger")
                    .await;
            }
        }
    }

    /// Charges one finished agent turn to the route its decision receipt chose, so dollar caps
    /// count chat as well as server calls. A turn is counted once, keyed by its id.
    pub(crate) async fn record_turn_spend(
        &self,
        actor: Actor,
        turn_id: &str,
        decision_id: Uuid,
        agent_kind: &str,
        mut usage: Usage,
    ) {
        let now = unix_now();
        let Ok(cx) = self.open(actor).await else {
            return;
        };
        let row = cx
            .db()
            .query_opt(
                "SELECT r.chosen_route_source, r.chosen_route_id, r.chosen_logical_model_id, \
                        p.pricing, p.price_locked, p.safety_cap_usd::float8, \
                        m.route_pricing_override \
                 FROM app.ai_decision_receipts r \
                 LEFT JOIN app.ai_provider_configs p ON p.id = r.chosen_route_id \
                 LEFT JOIN app.ai_configured_models m \
                   ON m.provider_config_id = p.id \
                  AND m.provider_model_id = r.chosen_provider_model_id \
                 WHERE r.decision_id = $1 LIMIT 1",
                &[&decision_id],
            )
            .await
            .ok()
            .flatten();
        let Some(row) = row else {
            return;
        };
        let Some(source) = parse_route_source(&row.get::<_, String>(0)) else {
            return;
        };
        let route = RouteId {
            source,
            id: row.get(1),
        };
        let locked = row.get::<_, Option<bool>>(4).unwrap_or(false);
        let price =
            |column: usize| parse_pricing(row.get::<_, Option<Value>>(column).as_ref(), locked);
        let pricing = price(6).or_else(|| price(3));
        let logical_model_id: Option<String> = row.get(2);
        let safety_cap: Option<f64> = row.get(5);
        if cx.commit().await.is_err() {
            return;
        }
        // Codex counts cached and reasoning tokens inside its input and output totals. Claude
        // counts thinking inside output. OpenCode reports all four apart.
        let protocol = match agent_kind {
            "codex" => Protocol::OpenaiCompatible,
            "claude" => {
                usage.reasoning_tokens = None;
                Protocol::Anthropic
            }
            _ => Protocol::Anthropic,
        };
        self.record_spend_and_ledger_window(
            actor,
            decision_id,
            route,
            logical_model_id.as_deref(),
            protocol,
            Some(usage),
            pricing,
            safety_cap,
            "agent_runner",
            turn_id.to_owned(),
            now,
        )
        .await;
    }
}
