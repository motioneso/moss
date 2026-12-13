//! Dates and text order the way the owner's region shows them, matching the old app's
//! `Intl.DateTimeFormat` and `localeCompare`.

use std::cmp::Ordering;

use chrono::{DateTime, Datelike, NaiveDate, Timelike};
use icu::calendar::Date;
use icu::collator::{options::CollatorOptions, Collator, CollatorPreferences};
use icu::datetime::{
    fieldsets::{T, YMD},
    options::TimePrecision,
    preferences::HourCycle,
    DateTimeFormatter, DateTimeFormatterPreferences,
};
use icu::locale::Locale;
use icu::time::{DateTime as IcuDateTime, Time};

/// A saved zone name read ignoring case, as the old app's `Intl` does. `None` when unknown.
pub fn parse_zone(name: &str) -> Option<chrono_tz::Tz> {
    moss_zone::parse(name)
}

fn zone_or_default(name: &str) -> chrono_tz::Tz {
    parse_zone(name).unwrap_or(chrono_tz::America::Los_Angeles)
}

/// A moment as a medium date in the owner's zone and region, for example "Dec 7, 2026" for
/// en-US. Text that is not a date comes back unchanged.
pub fn format_date(instant: &str, zone: &str, region: &str) -> String {
    let day = DateTime::parse_from_rfc3339(instant)
        .ok()
        .map(|t| {
            let tz: chrono_tz::Tz = zone_or_default(zone);
            t.with_timezone(&tz).date_naive()
        })
        .or_else(|| NaiveDate::parse_from_str(instant, "%Y-%m-%d").ok());
    let Some(day) = day else {
        return instant.to_owned();
    };
    let Ok(date) = Date::try_new_iso(day.year(), day.month() as u8, day.day() as u8) else {
        return instant.to_owned();
    };
    let locale: Locale = region
        .parse()
        .unwrap_or_else(|_| "en-US".parse().expect("en-US is a valid tag"));
    // German, Japanese and Korean standard medium dates are numeric, but the old app showed a
    // month name, so those three are written out.
    match locale.id.language.as_str() {
        "ja" => return format!("{}年{}月{}日", day.year(), day.month(), day.day()),
        "ko" => return format!("{}년 {}월 {}일", day.year(), day.month(), day.day()),
        "de" => {
            const MONTHS: [&str; 12] = [
                "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.",
                "Nov.", "Dez.",
            ];
            return format!(
                "{}. {} {}",
                day.day(),
                MONTHS[day.month0() as usize],
                day.year()
            );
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
    let Ok(at) = DateTime::parse_from_rfc3339(instant) else {
        return instant.to_owned();
    };
    let tz: chrono_tz::Tz = zone_or_default(zone);
    let local = at.with_timezone(&tz).naive_local();
    let cycle = if twelve_hour { "h12" } else { "h23" };
    let locale: Locale = format!("{region}-u-hc-{cycle}")
        .parse()
        .or_else(|_| format!("en-US-u-hc-{cycle}").parse())
        .expect("en-US with an hour cycle is a valid tag");
    let stamp = Date::try_new_iso(local.year(), local.month() as u8, local.day() as u8)
        .ok()
        .and_then(|date| {
            Time::try_new(local.hour() as u8, local.minute() as u8, 0, 0)
                .ok()
                .map(|time| IcuDateTime { date, time })
        });
    let Some(stamp) = stamp else {
        return instant.to_owned();
    };
    let Ok(shown) =
        DateTimeFormatter::try_new(locale.into(), T::hm()).map(|f| f.format(&stamp).to_string())
    else {
        return instant.to_owned();
    };
    // Node writes a plain space before AM and PM, and pads a 24-hour hour only for US English.
    let shown = shown.replace('\u{202f}', " ");
    match shown.strip_prefix('0') {
        Some(rest) if !twelve_hour && region != "en-US" => rest.to_owned(),
        _ => shown,
    }
}

/// A moment as a medium date with hours and minutes in the owner's zone and region, for example
/// "Dec 7, 2026, 7:30 PM" for en-US with a 12-hour clock. Text that is not a moment comes back
/// unchanged.
pub fn format_date_time(instant: &str, zone: &str, region: &str, hour12: bool) -> String {
    let Ok(at) = DateTime::parse_from_rfc3339(instant) else {
        return instant.to_owned();
    };
    let tz: chrono_tz::Tz = zone_or_default(zone);
    let clock = at.with_timezone(&tz).time();
    let Ok(time) = Time::try_new(clock.hour() as u8, clock.minute() as u8, 0, 0) else {
        return instant.to_owned();
    };
    let locale: Locale = region
        .parse()
        .unwrap_or_else(|_| "en-US".parse().expect("en-US is a valid tag"));
    let language = locale.id.language.as_str().to_owned();
    let mut prefs = DateTimeFormatterPreferences::from(&locale);
    prefs.hour_cycle = Some(if hour12 {
        HourCycle::H12
    } else {
        HourCycle::H23
    });
    let Ok(shown) = DateTimeFormatter::try_new(
        prefs,
        T::medium().with_time_precision(TimePrecision::Minute),
    )
    // The old app's runtime writes a plain space before AM or PM, where ICU writes a narrow one.
    .map(|f| f.format(&time).to_string().replace('\u{202f}', " ")) else {
        return instant.to_owned();
    };
    // The old app's runtime pads a 24-hour hour only for these regions.
    let padded = matches!(
        region.to_ascii_lowercase().as_str(),
        "en" | "en-us" | "en-au" | "en-ca" | "ko-kr"
    ) || language == "ko";
    // The 12-hour clock never pads the hour. The 24-hour clock pads it only for the regions above.
    let shown = match shown.strip_prefix('0') {
        Some(rest) if (hour12 || !padded) && rest.starts_with(|c: char| c.is_ascii_digit()) => {
            rest.to_owned()
        }
        _ => shown,
    };
    // Korean shows Latin AM and PM, and Japanese counts midnight as 0, in the old app's runtime.
    let shown = match (language.as_str(), hour12) {
        ("ko", true) => shown.replace("오전", "AM").replace("오후", "PM"),
        ("ja", true) if clock.hour() == 0 => shown.replace("午前12", "午前0"),
        _ => shown,
    };
    let joiner = if matches!(language.as_str(), "ja" | "ko" | "zh" | "sv") {
        " "
    } else {
        ", "
    };
    format!("{}{joiner}{shown}", format_date(instant, zone, region)).replace('\u{202f}', " ")
}

/// The calendar day of a moment in the owner's zone as `YYYY-MM-DD`, like `localDay` in the old app.
pub fn local_day(instant: &str, zone: &str) -> String {
    let Ok(at) = DateTime::parse_from_rfc3339(instant) else {
        return instant.to_owned();
    };
    let tz: chrono_tz::Tz = zone_or_default(zone);
    at.with_timezone(&tz).format("%Y-%m-%d").to_string()
}

/// The order `localeCompare` gives two titles with the default collation.
pub fn title_order() -> impl Fn(&str, &str) -> Ordering {
    let collator =
        Collator::try_new(CollatorPreferences::default(), CollatorOptions::default()).ok();
    move |a, b| match &collator {
        Some(c) => c.compare(a, b),
        None => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lower_case_zone_reads_like_the_canonical_one() {
        let at = "2026-12-07T03:00:00Z";
        assert_eq!(
            format_date(at, "america/los_angeles", "en-US"),
            format_date(at, "America/Los_Angeles", "en-US")
        );
        assert_eq!(format_date(at, "asia/tokyo", "en-US"), "Dec 7, 2026");
        assert_eq!(local_day(at, "asia/tokyo"), local_day(at, "Asia/Tokyo"));
        assert_eq!(local_day(at, "ASIA/TOKYO"), "2026-12-07");
        assert_eq!(
            format_time(at, "europe/london", "en-GB", false),
            format_time(at, "Europe/London", "en-GB", false)
        );
        assert_eq!(
            format_date_time(at, "asia/tokyo", "en-US", true),
            format_date_time(at, "Asia/Tokyo", "en-US", true)
        );
    }

    #[test]
    fn an_unknown_zone_reads_as_the_default() {
        let at = "2026-12-07T03:00:00Z";
        assert!(parse_zone("nowhere/land").is_none());
        assert_eq!(
            local_day(at, "nowhere/land"),
            local_day(at, "America/Los_Angeles")
        );
    }

    #[test]
    fn a_us_owner_reads_month_first() {
        assert_eq!(
            format_date("2026-12-07T03:00:00Z", "America/Los_Angeles", "en-US"),
            "Dec 6, 2026"
        );
    }

    #[test]
    fn a_british_owner_reads_day_first() {
        assert_eq!(
            format_date("2026-12-07T12:00:00Z", "Europe/London", "en-GB"),
            "7 Dec 2026"
        );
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
        assert_eq!(
            format_date("2026-12-07T12:00:00Z", "UTC", "de-DE"),
            "7. Dez. 2026"
        );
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
        assert_eq!(
            format_time("2026-06-07T09:05:00Z", "America/New_York", "en-US", true),
            "5:05 AM"
        );
        assert_eq!(format_time("soon", "UTC", "en-US", true), "soon");
    }

    #[test]
    fn date_and_time_follow_the_clock_choice_and_region() {
        let at = |r: &str, h: bool| {
            format_date_time("2026-12-08T03:30:00Z", "America/Los_Angeles", r, h)
        };
        assert_eq!(at("en-US", true), "Dec 7, 2026, 7:30 PM");
        assert_eq!(at("en-US", false), "Dec 7, 2026, 19:30");
        assert_eq!(at("en-GB", false), "7 Dec 2026, 19:30");
    }

    #[test]
    fn other_regions_match_what_the_old_runtime_wrote() {
        // Expected values come from Intl.DateTimeFormat with year, short month, day, numeric hour and 2-digit minute.
        let at = |r: &str, h: bool| format_date_time("2026-12-08T09:05:00Z", "UTC", r, h);
        assert_eq!(at("en-GB", false), "8 Dec 2026, 9:05");
        assert_eq!(at("de-DE", false), "8. Dez. 2026, 9:05");
        assert_eq!(at("fr-FR", false), "8 d\u{e9}c. 2026, 9:05");
        assert_eq!(at("en-US", false), "Dec 8, 2026, 09:05");
        assert_eq!(
            at("ja-JP", true),
            "2026\u{5e74}12\u{6708}8\u{65e5} \u{5348}\u{524d}9:05"
        );
        assert_eq!(
            at("ko-KR", true),
            "2026\u{b144} 12\u{c6d4} 8\u{c77c} AM 9:05"
        );
        assert_eq!(at("sv-SE", false), "8 dec. 2026 9:05");
        assert_eq!(at("it-IT", true), "8 dic 2026, 9:05 AM");
    }

    #[test]
    fn the_local_day_follows_the_owners_zone() {
        assert_eq!(
            local_day("2026-12-08T03:30:00Z", "America/Los_Angeles"),
            "2026-12-07"
        );
        assert_eq!(
            local_day("2026-12-08T03:30:00Z", "Europe/London"),
            "2026-12-08"
        );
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
