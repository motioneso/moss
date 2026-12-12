//! Activation of the approved reminder seam. Queue parameters contain only a medication id;
//! an owner-only database table holds the next slot and the last handled slot. Notification and state
//! writes use the same host invocation transaction.
use crate::{medications, schedule};
use chrono::{DateTime, Duration, Utc};
use moss_module_sdk::{
    query::{Compare, Filter, Query},
    Client, Error, Host, Result,
};
use serde_json::{json, Value};

pub const QUEUE: &str = "wellness-medication-reminder";
pub const TABLE: &str = "app.wellness_medication_reminders";

fn instant(value: &Value) -> Option<i64> {
    DateTime::parse_from_rfc3339(value.as_str()?)
        .ok()
        .map(|t| t.timestamp_millis())
}

fn now<H: Host + ?Sized>(host: &H) -> Result<i64> {
    instant(&host.call("context", "read", "call", json!({}))?["now"])
        .ok_or_else(|| Error::new("Host clock unavailable"))
}

fn load<H: Host + ?Sized>(host: &H, id: &str) -> Result<Value> {
    // Updating the key to itself locks this record until the invocation commits. Route
    // reconciliation and two simultaneous workers cannot both consume the same pending slot.
    Ok(Client(host)
        .query(
            TABLE,
            &Query::update(
                Filter::eq("id", id),
                [("id".into(), json!(id))].into_iter().collect(),
            ),
        )?
        .first()
        .map(|row| row["state"].clone())
        .unwrap_or(Value::Null))
}

fn lock_medication<H: Host + ?Sized>(host: &H, id: &str) -> Result<Option<Value>> {
    // Take the medication lock before the reminder lock. A list or worker holding an old
    // row must observe a completed disable/edit before it can arm or send another reminder.
    Ok(Client(host)
        .query(
            medications::MEDICATIONS,
            &Query::update(
                Filter::eq("id", id),
                [("id".into(), json!(id))].into_iter().collect(),
            ),
        )?
        .into_iter()
        .next())
}

pub fn clear<H: Host + ?Sized>(host: &H) -> Result<()> {
    for row in medications::all(host)? {
        let id = row["id"]
            .as_str()
            .ok_or_else(|| Error::new("Medication id missing"))?;
        lock_medication(host, id)?;
        let mut record = load(host, id)?;
        stop(host, id, &mut record)?;
    }
    Client(host).query(TABLE, &Query::delete(Filter::Owned))?;
    Ok(())
}

fn save<H: Host + ?Sized>(host: &H, id: &str, state: &Value) -> Result<()> {
    let values = [("state".into(), state.clone())].into_iter().collect();
    let changed = Client(host).query(TABLE, &Query::update(Filter::eq("id", id), values))?;
    if changed.is_empty() {
        Client(host).query(
            TABLE,
            &Query::insert(
                [("id".into(), json!(id)), ("state".into(), state.clone())]
                    .into_iter()
                    .collect(),
            ),
        )?;
    }
    Ok(())
}

fn enabled(row: &Value) -> bool {
    row["active"] == true
        && row["reminders_enabled"] == true
        && row["frequency_type"] != "as_needed"
}

/// Use the same schedule engine as the dose screen, including its legacy UTC calendar rules
/// and the explicit zones used by interval/monthly schedules. Adjacent dates cover every zone.
fn slots(med: &schedule::Med, at: i64) -> Vec<Value> {
    let day = DateTime::<Utc>::from_timestamp_millis(at)
        .unwrap_or_default()
        .date_naive();
    (-1..=2)
        .flat_map(|offset| {
            schedule::compute(std::slice::from_ref(med), &[], day + Duration::days(offset))
        })
        .collect()
}

fn is_slot(med: &schedule::Med, at: i64) -> bool {
    slots(med, at)
        .iter()
        .any(|s| instant(&s["scheduledFor"]) == Some(at))
}

fn next_slot(med: &schedule::Med, at: i64, last: Option<i64>) -> Option<i64> {
    slots(med, at)
        .iter()
        .filter_map(|s| instant(&s["scheduledFor"]))
        .filter(|slot| *slot >= at && last.is_none_or(|sent| *slot > sent))
        .min()
}

fn stop<H: Host + ?Sized>(host: &H, id: &str, record: &mut Value) -> Result<()> {
    // A medication which never opted in has no schedule to remove.
    if !record.is_null() {
        record["pending"] = Value::Null;
        if let Some(schedule_id) = record["scheduleId"].as_str() {
            host.call("jobs", "unschedule", QUEUE, json!({"id":schedule_id}))?;
        }
        record["scheduleId"] = Value::Null;
        save(host, id, record)?;
    }
    Ok(())
}

/// Arm the next dose, with a daily maintenance fire for schedules beyond the lookahead.
/// A repeated enqueue uses the stored slot's key and cannot add a second queued job.
pub fn reconcile<H: Host + ?Sized>(host: &H, row: &Value) -> Result<()> {
    let id = row["id"]
        .as_str()
        .ok_or_else(|| Error::new("Medication id missing"))?;
    let current = lock_medication(host, id)?;
    let mut record = load(host, id)?;
    let Some(row) = current.as_ref() else {
        return stop(host, id, &mut record);
    };
    if !enabled(row) {
        return stop(host, id, &mut record);
    }
    let at = now(host)?;
    let med = schedule::med_from_row(row)?;
    let scheduled = host.call(
        "jobs",
        "schedule",
        QUEUE,
        json!({
            "cron":"0 0 * * *","timezone":"UTC","key":id,"keepExisting":true,
            "params":{"medication-id":id}
        }),
    )?;
    if record.is_null() {
        record = json!({"pending":null,"lastSentFor":null});
    }
    record["scheduleId"] = json!(scheduled["id"]
        .as_str()
        .ok_or_else(|| Error::new("Reminder schedule id unavailable"))?);
    let last = instant(&record["lastSentFor"]);
    let pending = instant(&record["pending"]["scheduledFor"]);
    let next = next_slot(&med, at, last);
    if !pending.is_some_and(|slot| {
        last.is_none_or(|sent| slot > sent)
            && is_slot(&med, slot)
            && next.is_none_or(|earliest| slot <= earliest)
    }) {
        record["pending"] = Value::Null;
        if let Some(slot) = next {
            let key = host.call("context", "uuid", "new", json!({}))?["id"]
                .as_str()
                .ok_or_else(|| Error::new("Reminder key unavailable"))?
                .to_owned();
            record["pending"] = json!({"scheduledFor":schedule::iso_ms(slot),"key":key});
        }
    }
    let pending = record["pending"].clone();
    save(host, id, &record)?;
    if let Some(at) = pending["scheduledFor"].as_str() {
        host.call(
            "jobs",
            "enqueue-options",
            QUEUE,
            json!({
                "params":{"medication-id":id},"idempotencyKey":pending["key"],"availableAt":at
            }),
        )?;
    }
    Ok(())
}

fn logged<H: Host + ?Sized>(host: &H, id: &str, at: i64) -> Result<bool> {
    let edge = |op, ms| Filter::Compare {
        column: "scheduled_for".into(),
        op,
        value: json!(schedule::iso_ms(ms)),
    };
    let query = Query::select(Filter::And {
        filters: vec![
            Filter::eq("medication_id", id),
            Filter::In {
                column: "status".into(),
                values: vec![json!("taken"), json!("skipped")],
            },
            edge(Compare::Gt, at - 60_000),
            edge(Compare::Lt, at + 60_000),
        ],
    });
    Ok(!Client(host).query(medications::LOGS, &query)?.is_empty())
}

pub fn run<H: Host + ?Sized>(host: &H, payload: &Value) -> Result<String> {
    let id = payload["parameters"]["medication-id"]
        .as_str()
        .ok_or_else(|| Error::new("Medication id missing"))?;
    let Some(row) = lock_medication(host, id)? else {
        let mut record = load(host, id)?;
        stop(host, id, &mut record)?;
        return Ok("{}".into());
    };
    reconcile(host, &row)?;
    if !enabled(&row) {
        return Ok("{}".into());
    }
    let at = now(host)?;
    let mut record = load(host, id)?;
    let Some(slot) = instant(&record["pending"]["scheduledFor"]).filter(|slot| *slot <= at) else {
        return Ok("{}".into());
    };
    if !logged(host, id, slot)? {
        host.call(
            "notify",
            "post",
            "wellness",
            json!({
                "text":"Medication reminder","body":"It's time for your scheduled medication.",
                "href":"/wellness","eventKey":format!("medication:{id}:{slot}"),"urgency":"normal"
            }),
        )?;
    }
    record["lastSentFor"] = json!(schedule::iso_ms(slot));
    record["pending"] = Value::Null;
    save(host, id, &record)?;
    reconcile(host, &row)?;
    Ok("{}".into())
}
