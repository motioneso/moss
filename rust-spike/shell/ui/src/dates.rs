//! Dates and times as settings pages write them, in the reader's own locale and time zone.
use js_sys::{Date, Object, Reflect};
use wasm_bindgen::JsValue;

const DAY_MS: f64 = 86_400_000.0;

fn options(pairs: &[(&str, &str)]) -> Object {
    let bag = Object::new();
    for (key, value) in pairs {
        let _ = Reflect::set(&bag, &(*key).into(), &(*value).into());
    }
    bag
}

fn parse(stamp: &str) -> Option<Date> {
    let date = Date::new(&JsValue::from_str(stamp));
    (!date.get_time().is_nan()).then_some(date)
}

fn page() -> Option<web_sys::Element> {
    web_sys::window()?.document()?.document_element()
}

/// Puts the person's clock choice on the page, where module screens read it too.
pub fn set_clock(twelve: bool) {
    if let Some(root) = page() {
        let _ = root.set_attribute("data-clock", if twelve { "12" } else { "24" });
    }
}

pub fn twelve_hour() -> bool {
    page()
        .and_then(|root| root.get_attribute("data-clock"))
        .as_deref()
        == Some("12")
}

/// Date format options for a time of day on the chosen clock.
pub fn time_options() -> Object {
    if twelve_hour() {
        options(&[
            ("hour", "numeric"),
            ("minute", "2-digit"),
            ("hourCycle", "h12"),
        ])
    } else {
        options(&[
            ("hour", "2-digit"),
            ("minute", "2-digit"),
            ("hourCycle", "h23"),
        ])
    }
}

pub fn time(date: &Date) -> String {
    let bag = time_options();
    date.to_locale_string("default", &bag).into()
}

/// "today" or "yesterday", or nothing for any other day.
fn near(date: &Date) -> Option<&'static str> {
    let own = date.to_date_string();
    let ago = |days: f64| Date::new(&(Date::now() - days * DAY_MS).into()).to_date_string();
    if own == ago(0.0) {
        Some("today")
    } else if own == ago(1.0) {
        Some("yesterday")
    } else {
        None
    }
}

fn written(date: &Date) -> String {
    let same_year = date.get_full_year() == Date::new_0().get_full_year();
    let third = if same_year {
        ("weekday", "short")
    } else {
        ("year", "numeric")
    };
    let bag = options(&[("month", "short"), ("day", "numeric"), third]);
    date.to_locale_date_string("default", &bag).into()
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// "Today", "Yesterday" or "Mon, Dec 21". Empty when the stamp does not parse.
pub fn day(stamp: &str) -> String {
    parse(stamp).map_or_else(String::new, |date| {
        near(&date).map_or_else(|| written(&date), capital)
    })
}

/// "Today 14:05", "Yesterday 09:30" or "Mon, Dec 21, 09:30". Empty when the stamp does
/// not parse.
pub fn moment(stamp: &str) -> String {
    parse(stamp).map_or_else(String::new, |date| match near(&date) {
        Some(word) => format!("{} {}", capital(word), time(&date)),
        None => format!("{}, {}", written(&date), time(&date)),
    })
}

/// A moment to follow other words, as in "Last active today 14:05".
pub fn moment_after(words: &str, stamp: &str) -> Option<String> {
    let date = parse(stamp)?;
    Some(match near(&date) {
        Some(word) => format!("{words} {word} {}", time(&date)),
        None => format!("{words} {}, {}", written(&date), time(&date)),
    })
}
