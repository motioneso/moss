//! One lookup for a saved time zone name. The old app read names through `Intl`, which ignores
//! case, so "america/los_angeles" names the same zone as "America/Los_Angeles". Every reader of
//! a saved zone goes through here so they all agree.

use chrono_tz::Tz;

/// The zone a saved name stands for, or `None` when the name is unknown. An exact spelling wins;
/// otherwise the first zone whose name matches ignoring case.
pub fn parse(name: &str) -> Option<Tz> {
    if let Ok(zone) = name.parse::<Tz>() {
        return Some(zone);
    }
    chrono_tz::TZ_VARIANTS
        .iter()
        .copied()
        .find(|zone| zone.name().eq_ignore_ascii_case(name))
}

/// The proper spelling of a saved name, or `None` when the name is unknown.
pub fn canonical(name: &str) -> Option<&'static str> {
    parse(name).map(|zone| zone.name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lower_case_name_is_the_canonical_zone() {
        assert_eq!(
            parse("america/los_angeles"),
            Some(chrono_tz::America::Los_Angeles)
        );
        assert_eq!(parse("EUROPE/PARIS"), Some(chrono_tz::Europe::Paris));
        assert_eq!(canonical("asia/tokyo"), Some("Asia/Tokyo"));
    }

    #[test]
    fn the_exact_spelling_and_utc_still_read() {
        assert_eq!(canonical("Asia/Tokyo"), Some("Asia/Tokyo"));
        assert_eq!(canonical("utc"), parse("UTC").map(|z| z.name()));
    }

    #[test]
    fn an_unknown_name_is_none() {
        assert_eq!(parse("nowhere/land"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse(" asia/tokyo"), None);
    }
}
