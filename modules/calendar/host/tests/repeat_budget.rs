//! Repeated manual briefings accumulate blocks on the same day plan. Exercise the real Wasm:
//! native guest tests cannot observe the host's instruction budget.
use access_context::AccessContext;
use anyhow::Context;
use moss_module_host::runtime::{CallScope, Host, Limits, Ports, Request};
use moss_module_sdk::query::{Compare, Filter, Kind, Query};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

const ACTOR: &str = "22222222-2222-4222-8222-222222222222";

#[derive(Default)]
struct Rows(Mutex<BTreeMap<String, Vec<Value>>>);

fn matches(row: &Value, filter: &Filter) -> bool {
    match filter {
        // This single-account stand-in exercises Wasm fuel, not database authorization.
        Filter::All | Filter::Owned => true,
        Filter::And { filters } => filters.iter().all(|f| matches(row, f)),
        Filter::Compare {
            column,
            op: Compare::Eq,
            value,
        } => row[column] == *value,
        Filter::In { column, values } => values.contains(&row[column]),
        _ => panic!("unsupported fixture filter: {filter:?}"),
    }
}

impl Ports for Rows {
    fn invoke(&self, _: &CallScope, port: &str, request: &Request) -> anyhow::Result<Value> {
        match port {
            "context" => {
                return Ok(
                    json!({"id":uuid::Uuid::new_v4(),"actorUserId":ACTOR,"now":"2026-12-12T08:00:00Z"}),
                )
            }
            "kv" if request.resource == "calendar.task-reference" => {
                return Ok(json!({"task":{"id":request.parameters["id"],"ownerUserId":ACTOR}}));
            }
            "db" => {}
            _ => anyhow::bail!("unexpected port {port}"),
        }
        let q: Query = serde_json::from_value(request.parameters.clone())?;
        let filter = &q.filter;
        let mut tables = self.0.lock().unwrap();
        let rows = tables.entry(request.resource.clone()).or_default();
        match q.kind {
            Kind::Select => {
                let mut selected: Vec<_> = rows
                    .iter()
                    .filter(|r| matches(r, &filter))
                    .cloned()
                    .collect();
                for order in q.order.iter().rev() {
                    selected.sort_by_key(|r| r[&order.column].as_i64().unwrap_or(0));
                    if order.descending {
                        selected.reverse();
                    }
                }
                Ok(json!(selected
                    .into_iter()
                    .skip(q.offset as usize)
                    .take(q.limit.unwrap_or(1000) as usize)
                    .collect::<Vec<_>>()))
            }
            Kind::Insert => {
                let mut row = Value::Object(q.values.into_iter().collect());
                if row["id"].is_null() {
                    row["id"] = json!(uuid::Uuid::new_v4());
                }
                rows.push(row.clone());
                Ok(json!([row]))
            }
            Kind::Update => {
                let mut changed = vec![];
                for row in rows.iter_mut().filter(|r| matches(r, &filter)) {
                    for (key, value) in &q.values {
                        row[key] = value.clone();
                    }
                    changed.push(row.clone());
                }
                Ok(json!(changed))
            }
            _ => anyhow::bail!("unexpected query"),
        }
    }
}

fn repeat(fuel: Option<u64>) -> anyhow::Result<()> {
    let core = std::fs::read(std::env::var("CALENDAR_CORE_WASM")?)?;
    let component = moss_calendar_host::package::component(&core)?;
    let mut manifest = moss_calendar_host::package::manifest()?;
    manifest.fuel_limit = fuel;
    let manifest = Arc::new(manifest);
    let host = Host::new(Limits {
        fuel_ceiling: 250_000_000,
        ..Limits::default()
    })?;
    let rows = Arc::new(Rows::default());
    let task = uuid::Uuid::new_v4().to_string();
    for trigger in 0..6 {
        let run = uuid::Uuid::new_v4();
        let signals: Vec<_> = (0..6).map(|i| {
            let target = format!("calendar:prep_needed:fixture-{i}");
            json!({"type":"prep_needed","summary":format!("Fixture meeting {i} likely needs prep before it starts."),
                "suggestedActions":["create_task","block_time"],
                "followThrough":{"taskId":task,"targetRef":target,"intents":[
                    {"kind":"block_time","targetRef":target,"window":{"start":"2026-12-12T09:00:00.000Z","durationMinutes":60}}]}})
        }).collect();
        let payload = json!({"name":"reserveAutoPlan","parameters":{
            "runId":run,"definitionId":uuid::Uuid::new_v4(),"localDay":"2026-12-12","timeZone":"UTC","signals":signals,
        }}).to_string();
        let out = host
            .call(
                &component,
                manifest.clone(),
                AccessContext::new(ACTOR.parse().unwrap(), "calendar-repeat-budget"),
                rows.clone(),
                "api",
                &payload,
            )
            .with_context(|| format!("manual trigger {}", trigger + 1))?;
        let out: Value = serde_json::from_str(&out)?;
        assert!(out["reservation"]["operationId"].is_string(), "{out}");
        assert_eq!(
            out["reservation"]["autoBlockIds"].as_array().unwrap().len(),
            6
        );
        assert_eq!(out["reservation"]["revisionRace"], false);
    }
    let tables = rows.0.lock().unwrap();
    assert_eq!(tables["app.day_plan_operations"].len(), 6);
    assert_eq!(tables["app.day_plan_blocks"].len(), 36);
    Ok(())
}

#[test]
fn repeated_manual_briefings_reserve_with_the_shipped_calendar_budget() {
    repeat(moss_calendar_host::package::manifest().unwrap().fuel_limit).unwrap();
}

#[test]
fn the_old_default_budget_exhausts_fuel_on_the_same_repetition() {
    let error = repeat(None).unwrap_err();
    assert!(format!("{error:#}").contains("fuel"), "{error:#}");
    assert_ne!(
        error.to_string(),
        "manual trigger 1",
        "the baseline must succeed before repetition fails"
    );
}
