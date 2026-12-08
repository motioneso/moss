//! Dates and text order the way the owner's region shows them, matching the old app's
//! `Intl.DateTimeFormat` and `localeCompare`.

use std::cmp::Ordering;

use chrono::{DateTime, Datelike, NaiveDate, Timelike};
use icu::calendar::Date;
use icu::collator::{options::CollatorOptions, Collator, CollatorPreferences};
use icu::datetime::{fieldsets::{T, YMD}, DateTimeFormatter};
use icu::time::{DateTime as IcuDateTime, Time};
use icu::locale::Locale;

/// A moment as a medium date in the owner's zone and region, for example "Dec 7, 2026" for
/// en-US. Text that is not a date comes back unchanged.
pub fn format_date(instant: &str, zone: &str, region: &str) -> String {
    let day = DateTime::parse_from_rfc3339(instant)
        .ok()
        .map(|t| {
            let tz: chrono_tz::Tz = zone.parse().unwrap_or(chrono_tz::America::Los_Angeles);
            t.with_timezone(&tz).date_naive()
        })
        .or_else(|| NaiveDate::parse_from_str(instant, "%Y-%m-%d").ok());
    let Some(day) = day else { return instant.to_owned() };
    let Ok(date) = Date::try_new_iso(day.year(), day.month() as u8, day.day() as u8) else {
        return instant.to_owned();
    };
    let locale: Locale = region.parse().unwrap_or_else(|_| "en-US".parse().expect("en-US is a valid tag"));
    // German, Japanese and Korean standard medium dates are numeric, but the old app showed a
    // month name, so those three are written out.
    match locale.id.language.as_str() {
        "ja" => return format!("{}年{}月{}日", day.year(), day.month(), day.day()),
        "ko" => return format!("{}년 {}월 {}일", day.year(), day.month(), day.day()),
        "de" => {
            const MONTHS: [&str; 12] =
                ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."];
            return format!("{}. {} {}", day.day(), MONTHS[day.month0() as usize], day.year());
        }
        _ => {}
    }
    DateTimeFormatter::try_new(locale.into(), YMD::medium())
        .map(|f| f.format(&date).to_string())
        .unwrap_or_else(|_| instant.to_owned())
}

/// A moment as a time of day in the owner's zone, region and 12 or 24 hour choice, matching
/// `Intl.DateTimeFormat` with numeric hour and two-digit minute. Text that is not a moment comes
/// back unchanged.
pub fn format_time(instant: &str, zone: &str, region: &str, twelve_hour: bool) -> String {
    let Ok(at) = DateTime::parse_from_rfc3339(instant) else { return instant.to_owned() };
    let tz: chrono_tz::Tz = zone.parse().unwrap_or(chrono_tz::America::Los_Angeles);
    let local = at.with_timezone(&tz).naive_local();
    let cycle = if twelve_hour { "h12" } else { "h23" };
    let locale: Locale = format!("{region}-u-hc-{cycle}")
        .parse()
        .or_else(|_| format!("en-US-u-hc-{cycle}").parse())
        .expect("en-US with an hour cycle is a valid tag");
    let stamp = Date::try_new_iso(local.year(), local.month() as u8, local.day() as u8).ok().and_then(|date| {
        Time::try_new(local.hour() as u8, local.minute() as u8, 0, 0).ok().map(|time| IcuDateTime { date, time })
    });
    let Some(stamp) = stamp else { return instant.to_owned() };
    let Ok(shown) = DateTimeFormatter::try_new(locale.into(), T::hm()).map(|f| f.format(&stamp).to_string()) else {
        return instant.to_owned();
    };
    // Node writes a plain space before AM and PM, and pads a 24-hour hour only for US English.
    let shown = shown.replace('\u{202f}', " ");
    match shown.strip_prefix('0') {
        Some(rest) if !twelve_hour && region != "en-US" => rest.to_owned(),
        _ => shown,
    }
}

/// The order `localeCompare` gives two titles with the default collation.
pub fn title_order() -> impl Fn(&str, &str) -> Ordering {
    let collator = Collator::try_new(CollatorPreferences::default(), CollatorOptions::default()).ok();
    move |a, b| match &collator {
        Some(c) => c.compare(a, b),
        None => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_us_owner_reads_month_first() {
        assert_eq!(format_date("2026-12-07T03:00:00Z", "America/Los_Angeles", "en-US"), "Dec 6, 2026");
    }

    #[test]
    fn a_british_owner_reads_day_first() {
        assert_eq!(format_date("2026-12-07T12:00:00Z", "Europe/London", "en-GB"), "7 Dec 2026");
    }

    #[test]
    fn regions_match_what_the_browser_showed() {
        // Expected values come from Intl.DateTimeFormat with year, short month and day.
        let at = |r: &str| format_date("2026-03-07T12:00:00Z", "UTC", r);
        assert_eq!(at("de-DE"), "7. März 2026");
        assert_eq!(at("ja-JP"), "2026年3月7日");
        assert_eq!(at("ko-KR"), "2026년 3월 7일");
        assert_eq!(at("fr-FR"), "7 mars 2026");
        assert_eq!(at("pt-BR"), "7 de mar. de 2026");
        assert_eq!(at("zh-CN"), "2026年3月7日");
        assert_eq!(format_date("2026-12-07T12:00:00Z", "UTC", "de-DE"), "7. Dez. 2026");
    }

    #[test]
    fn times_follow_the_owners_region_and_clock_choice() {
        let at = |r: &str, twelve: bool, t: &str| format_time(t, "Europe/London", r, twelve);
        let (am, pm) = ("2026-12-07T09:05:00Z", "2026-12-07T21:05:00Z");
        // Expected values come from Intl.DateTimeFormat with numeric hour and two-digit minute.
        assert_eq!(at("en-US", true, am), "9:05 AM");
        assert_eq!(at("en-US", true, pm), "9:05 PM");
        assert_eq!(at("en-US", false, am), "09:05");
        assert_eq!(at("en-GB", true, pm), "9:05 pm");
        assert_eq!(at("en-GB", false, am), "9:05");
        assert_eq!(at("en-GB", false, pm), "21:05");
        assert_eq!(at("fr-FR", false, am), "9:05");
        assert_eq!(at("de-DE", true, am), "9:05 AM");
        assert_eq!(format_time("2026-06-07T09:05:00Z", "America/New_York", "en-US", true), "5:05 AM");
        assert_eq!(format_time("soon", "UTC", "en-US", true), "soon");
    }

    #[test]
    fn text_that_is_not_a_date_is_unchanged() {
        assert_eq!(format_date("soon", "UTC", "en-US"), "soon");
    }

    #[test]
    fn accents_and_case_order_like_the_browser() {
        let cmp = title_order();
        assert_eq!(cmp("a", "B"), Ordering::Less);
        assert_eq!(cmp("resume", "résumé"), Ordering::Less);
        assert_eq!(cmp("a", "A"), Ordering::Less);
    }
}
