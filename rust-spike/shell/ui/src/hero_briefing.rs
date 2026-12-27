//! Reads the caller's Briefings records and turns them into the Today hero note.
//! The rule itself lives in `moss_shell_contract::hero_note` so it tests natively.

use moss_shell_contract::hero_note::{
    hero_note, parse_local_stamp, BriefingDefinition, BriefingRun,
};
use serde::Deserialize;
use wasm_bindgen::{JsCast, JsValue};

use crate::api;

#[derive(Deserialize)]
struct Definitions {
    definitions: Vec<BriefingDefinition>,
}

#[derive(Deserialize)]
struct Runs {
    runs: Vec<BriefingRun>,
}

/// The browser's local day key and minutes for an instant in `zone`, or the browser zone
/// when `zone` is missing or not valid. `instant` is `None` for now.
pub fn local_stamp(instant: Option<&str>, zone: Option<&str>) -> Option<(u32, u32)> {
    let date = match instant {
        Some(text) => js_sys::Date::new(&JsValue::from_str(text)),
        None => js_sys::Date::new_0(),
    };
    if date.get_time().is_nan() {
        return None;
    }
    let format = |zone: Option<&str>| -> Option<String> {
        let options = js_sys::Object::new();
        let set = |k: &str, v: &str| {
            let _ = js_sys::Reflect::set(&options, &k.into(), &v.into());
        };
        if let Some(zone) = zone {
            set("timeZone", zone);
        }
        for key in ["year", "month", "day", "hour", "minute"] {
            set(key, if key == "year" { "numeric" } else { "2-digit" });
        }
        set("hourCycle", "h23");
        // Called through a Function so an invalid zone comes back as an error, not a trap.
        let method = js_sys::Reflect::get(&date, &"toLocaleString".into())
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        method
            .call2(&date, &"en-US".into(), &options)
            .ok()?
            .as_string()
    };
    parse_local_stamp(&format(zone).or_else(|| format(None))?)
}

/// Everything Today reads from Briefings. Missing Briefings leaves every field empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BriefingState {
    /// The reason there is no morning briefing yet, if any.
    pub note: Option<String>,
    /// True when a Briefings package answered.
    pub available: bool,
    pub morning_on: bool,
    /// True once the evening wind-down has started for the person.
    pub evening: bool,
    /// A readable morning briefing exists for today.
    pub morning_readable: bool,
    /// "Prepared 6:58 AM" for that briefing.
    pub prepared: Option<String>,
    /// Today's evening run has a summary.
    pub evening_summary: bool,
}

fn clock_text(instant: &str, zone: Option<&str>) -> Option<String> {
    let date = js_sys::Date::new(&JsValue::from_str(instant));
    if date.get_time().is_nan() {
        return None;
    }
    let options = js_sys::Object::new();
    for (k, v) in [("hour", "numeric"), ("minute", "2-digit")] {
        let _ = js_sys::Reflect::set(&options, &k.into(), &v.into());
    }
    if let Some(zone) = zone {
        let _ = js_sys::Reflect::set(&options, &"timeZone".into(), &zone.into());
    }
    let method = js_sys::Reflect::get(&date, &"toLocaleTimeString".into())
        .ok()?
        .dyn_into::<js_sys::Function>()
        .ok()?;
    let locale = js_sys::Reflect::get(&js_sys::global(), &"navigator".into())
        .ok()
        .and_then(|n| js_sys::Reflect::get(&n, &"language".into()).ok())
        .unwrap_or_else(|| "en-US".into());
    method
        .call2(&date, &locale, &options)
        .ok()?
        .as_string()
        .map(|t| format!("Prepared {t}"))
}

fn is_today(run: &BriefingRun, today: u32, zone: Option<&str>) -> bool {
    local_stamp(Some(&run.created_at), zone).map(|s| s.0) == Some(today)
}

async fn runs_today(def: &BriefingDefinition, today: u32, zone: Option<&str>) -> Vec<BriefingRun> {
    api::get_json::<Runs>(&format!("/api/m/briefings/definitions/{}/runs", def.id))
        .await
        .map(|r| r.runs)
        .unwrap_or_default()
        .into_iter()
        .filter(|r| is_today(r, today, zone))
        .collect()
}

/// Reads the caller's Briefings records. `zone` is the person's saved zone, when known.
/// A Briefings package that does not answer, or an empty list, gives the default state.
pub async fn load_state(zone: Option<&str>) -> BriefingState {
    let Ok(defs) = api::get_json::<Definitions>("/api/m/briefings/definitions")
        .await
        .map(|d| d.definitions)
    else {
        return BriefingState::default();
    };
    let mut state = BriefingState {
        available: true,
        ..BriefingState::default()
    };
    let morning = defs.iter().find(|d| d.briefing_type == "morning");
    let evening = defs.iter().find(|d| d.briefing_type == "evening");
    let zone = zone.or_else(|| morning.and_then(|m| m.schedule_metadata.timezone.as_deref()));
    let Some((today, now_minutes)) = local_stamp(None, zone) else {
        return state;
    };
    state.morning_on = morning.is_some_and(|m| m.enabled);
    let latest = match morning {
        Some(m) if m.enabled => runs_today(m, today, zone)
            .await
            .into_iter()
            .max_by_key(|r| js_sys::Date::parse(&r.created_at) as i64),
        _ => None,
    };
    state.morning_readable = latest
        .as_ref()
        .is_some_and(|r| !r.summary_text.trim().is_empty());
    if state.morning_readable {
        state.prepared = latest
            .as_ref()
            .and_then(|r| clock_text(&r.created_at, zone));
    }
    state.note = hero_note(&defs, latest.as_ref(), now_minutes);
    if let Some(e) = evening.filter(|e| e.enabled) {
        let target = e
            .schedule_metadata
            .target_time
            .as_deref()
            .and_then(moss_shell_contract::hero_note::parse_target_minutes)
            .unwrap_or(19 * 60);
        state.evening = now_minutes >= target;
        state.evening_summary = runs_today(e, today, zone)
            .await
            .iter()
            .any(|r| !r.summary_text.trim().is_empty());
    }
    state
}
