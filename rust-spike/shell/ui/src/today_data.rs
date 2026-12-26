//! Reads the caller's real tasks, calendar events and briefings and turns them into the
//! Today hero. Every rule lives in `moss_shell_contract::today_rules`, which tests natively.

use moss_shell_contract::today_rules::{
    self, Clock, Counts, Mode, QuietInput, RawEvent, RawTask, Segment,
};
use serde::Deserialize;
use wasm_bindgen::{JsCast, JsValue};

use crate::api;
use crate::hero_briefing::{self, BriefingState};

/// What the hero and the page around it show.
#[derive(Clone, Debug, PartialEq)]
pub struct TodayData {
    pub eyebrow: String,
    pub headline: String,
    pub accent: String,
    pub lede: Vec<Segment>,
    pub evening: bool,
    pub briefing: BriefingState,
    pub quiet_line: bool,
    pub wellness: bool,
}

#[derive(Deserialize)]
struct LocalDay {
    #[serde(default)]
    timezone: Option<String>,
}

#[derive(Deserialize)]
struct Tasks {
    tasks: Vec<RawTask>,
}

#[derive(Deserialize)]
struct Events {
    events: Vec<RawEvent>,
}

/// The `YYYY-MM-DD` day of an instant in `zone`, or in the browser zone when `zone` is
/// missing or not valid.
fn day_key(instant: Option<&str>, zone: Option<&str>) -> Option<String> {
    let date = match instant {
        Some(text) => js_sys::Date::new(&JsValue::from_str(text)),
        None => js_sys::Date::new_0(),
    };
    if date.get_time().is_nan() {
        return None;
    }
    let format = |zone: Option<&str>| -> Option<String> {
        let options = js_sys::Object::new();
        for (k, v) in [
            ("year", "numeric"),
            ("month", "2-digit"),
            ("day", "2-digit"),
        ] {
            let _ = js_sys::Reflect::set(&options, &k.into(), &v.into());
        }
        if let Some(zone) = zone {
            let _ = js_sys::Reflect::set(&options, &"timeZone".into(), &zone.into());
        }
        // Called through a Function so an invalid zone comes back as an error, not a trap.
        let method = js_sys::Reflect::get(&date, &"toLocaleDateString".into())
            .ok()?
            .dyn_into::<js_sys::Function>()
            .ok()?;
        method
            .call2(&date, &"en-CA".into(), &options)
            .ok()?
            .as_string()
    };
    format(zone).or_else(|| format(None))
}

fn millis_of(instant: &str) -> Option<i64> {
    let ms = js_sys::Date::parse(instant);
    (!ms.is_nan()).then_some(ms as i64)
}

/// Reads everything the hero needs. A package that is not installed counts as empty. A
/// request that fails for any other reason fails the whole read.
pub async fn load() -> Result<TodayData, String> {
    let name = api::shell()
        .await
        .map(|s| s.account.display_name)
        .unwrap_or_default();
    let zone = api::get_optional::<LocalDay>("/api/m/tasks/tasks/local-day")
        .await?
        .and_then(|d| d.timezone)
        .filter(|z| !z.is_empty());
    let tasks = api::get_optional::<Tasks>("/api/m/tasks/tasks")
        .await?
        .map(|t| t.tasks)
        .unwrap_or_default();
    let events = api::get_optional::<Events>("/api/m/calendar/events")
        .await?
        .map(|e| e.events)
        .unwrap_or_default();
    // A Wellness failure only hides the rail. It never blanks the hero.
    let wellness = matches!(
        api::get_optional::<serde_json::Value>("/api/m/wellness/wellness/local-day").await,
        Ok(Some(_))
    );
    let briefing = hero_briefing::load_state(zone.as_deref()).await;

    let zone_ref = zone.as_deref();
    let today = day_key(None, zone_ref).ok_or("The browser has no clock.")?;
    let hour = hero_briefing::local_stamp(None, zone_ref).map_or(12, |(_, minutes)| minutes / 60);
    let day_of = |instant: &str| day_key(Some(instant), zone_ref);
    let clock = Clock {
        now_ms: js_sys::Date::now() as i64,
        today,
        day_of: &day_of,
        millis_of: &millis_of,
    };
    let counts: Counts = today_rules::count(&tasks, &events, &clock);
    let mode = if briefing.evening {
        Mode::Evening
    } else {
        Mode::Day
    };
    let (headline, accent) = today_rules::headline(mode, &counts);
    Ok(TodayData {
        eyebrow: today_rules::eyebrow(mode, &name, hour, briefing.morning_on),
        headline,
        accent,
        lede: today_rules::lede(mode, &counts),
        evening: mode == Mode::Evening,
        quiet_line: today_rules::quiet_line_shows(&QuietInput {
            mode,
            tasks_loaded: true,
            briefing_loaded: true,
            open_top_level: counts.open_top_level,
            morning_readable: briefing.morning_readable,
            evening_summary: briefing.evening_summary,
        }),
        briefing,
        wellness,
    })
}
