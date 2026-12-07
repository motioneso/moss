//! Dates and text order the way the owner's region shows them, matching the old app's
//! `Intl.DateTimeFormat` and `localeCompare`.

use std::cmp::Ordering;

use chrono::{DateTime, Datelike, NaiveDate, Timelike};
use icu::calendar::Date;
use icu::collator::{options::CollatorOptions, Collator, CollatorPreferences};
use icu::datetime::{
    fieldsets::{YMD, YMDT},
    options::TimePrecision,
    preferences::HourCycle,
    DateTimeFormatter, DateTimeFormatterPreferences,
};
use icu::locale::Locale;
use icu::time::{DateTime as IcuDateTime, Time};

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

/// A moment as a medium date with hours and minutes in the owner's zone and region, for example
/// "Dec 7, 2026, 7:30 PM" for en-US with a 12-hour clock. Text that is not a moment comes back
/// unchanged.
pub fn format_date_time(instant: &str, zone: &str, region: &str, hour12: bool) -> String {
    let Ok(at) = DateTime::parse_from_rfc3339(instant) else { return instant.to_owned() };
    let tz: chrono_tz::Tz = zone.parse().unwrap_or(chrono_tz::America::Los_Angeles);
    let local = at.with_timezone(&tz);
    let (day, clock) = (local.date_naive(), local.time());
    let Ok(date) = Date::try_new_iso(day.year(), day.month() as u8, day.day() as u8) else {
        return instant.to_owned();
    };
    let Ok(time) = Time::try_new(clock.hour() as u8, clock.minute() as u8, 0, 0) else {
        return instant.to_owned();
    };
    let locale: Locale = region.parse().unwrap_or_else(|_| "en-US".parse().expect("en-US is a valid tag"));
    let mut prefs = DateTimeFormatterPreferences::from(&locale);
    prefs.hour_cycle = Some(if hour12 { HourCycle::H12 } else { HourCycle::H23 });
    DateTimeFormatter::try_new(prefs, YMDT::medium().with_time_precision(TimePrecision::Minute))
        // The old app's runtime writes a plain space before AM or PM, where ICU writes a narrow one.
        .map(|f| f.format(&IcuDateTime { date, time }).to_string().replace('\u{202f}', " "))
        .unwrap_or_else(|_| instant.to_owned())
}

/// The calendar day of a moment in the owner's zone as `YYYY-MM-DD`, like `localDay` in the old app.
pub fn local_day(instant: &str, zone: &str) -> String {
    let Ok(at) = DateTime::parse_from_rfc3339(instant) else { return instant.to_owned() };
    let tz: chrono_tz::Tz = zone.parse().unwrap_or(chrono_tz::America::Los_Angeles);
    at.with_timezone(&tz).format("%Y-%m-%d").to_string()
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
    fn date_and_time_follow_the_clock_choice_and_region() {
        let at = |r: &str, h: bool| format_date_time("2026-12-08T03:30:00Z", "America/Los_Angeles", r, h);
        assert_eq!(at("en-US", true), "Dec 7, 2026, 7:30 PM");
        assert_eq!(at("en-US", false), "Dec 7, 2026, 19:30");
        assert_eq!(at("en-GB", false), "7 Dec 2026, 19:30");
    }

    #[test]
    fn the_local_day_follows_the_owners_zone() {
        assert_eq!(local_day("2026-12-08T03:30:00Z", "America/Los_Angeles"), "2026-12-07");
        assert_eq!(local_day("2026-12-08T03:30:00Z", "Europe/London"), "2026-12-08");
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
