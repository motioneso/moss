//! Provider rate-limit and reset response-header parser (`direct_probe`).
use moss_platform_routing::router::{UnixSecs, Window, WindowKind};
use reqwest::header::HeaderMap;
use std::collections::BTreeMap;

pub const DIRECT_PROBE_STALE_SECS: u32 = 900;

/// Parses provider rate-limit and reset response headers (`anthropic-ratelimit-*`,
/// `x-ratelimit-*`, `retry-after`) into at most one tightest `Window` per `WindowKind`.
pub fn parse_rate_limit_headers(headers: &HeaderMap, status: u16, now: UnixSecs) -> Vec<Window> {
    let mut best: BTreeMap<WindowKind, Window> = BTreeMap::new();
    let mut insert = |window: Window| {
        let replace = match best.get(&window.kind) {
            None => true,
            Some(existing) => {
                window.used_pct.unwrap_or(-1.0) > existing.used_pct.unwrap_or(-1.0)
                    || (window.used_pct == existing.used_pct && window.reset_at > existing.reset_at)
            }
        };
        if replace {
            best.insert(window.kind, window);
        }
    };

    let str_header = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
    };
    let num_header = |name: &str| {
        str_header(name)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|n| n.is_finite())
    };

    let throttled = str_header("anthropic-ratelimit-unified-status")
        .is_some_and(|s| s.eq_ignore_ascii_case("rejected") || s.eq_ignore_ascii_case("throttled"));
    for (util_h, reset_h, kind, span) in [
        (
            "anthropic-ratelimit-unified-5h-utilization",
            "anthropic-ratelimit-unified-5h-reset",
            WindowKind::FiveHour,
            5 * 3600_i64,
        ),
        (
            "anthropic-ratelimit-unified-7d-utilization",
            "anthropic-ratelimit-unified-7d-reset",
            WindowKind::Weekly,
            7 * 86_400_i64,
        ),
    ] {
        let reset_at = str_header(reset_h).and_then(|r| parse_reset_timestamp(r, now));
        if let Some(u) = num_header(util_h) {
            let pct = (u * 100.0).clamp(0.0, 100.0);
            insert(make_window(kind, Some(span), pct, reset_at, now));
        } else if throttled && kind == WindowKind::FiveHour && reset_at.is_some() {
            insert(make_window(kind, Some(span), 100.0, reset_at, now));
        }
    }

    for (limit_h, rem_h, reset_h) in [
        (
            "anthropic-ratelimit-requests-limit",
            "anthropic-ratelimit-requests-remaining",
            "anthropic-ratelimit-requests-reset",
        ),
        (
            "anthropic-ratelimit-tokens-limit",
            "anthropic-ratelimit-tokens-remaining",
            "anthropic-ratelimit-tokens-reset",
        ),
        (
            "anthropic-ratelimit-input-tokens-limit",
            "anthropic-ratelimit-input-tokens-remaining",
            "anthropic-ratelimit-input-tokens-reset",
        ),
        (
            "anthropic-ratelimit-output-tokens-limit",
            "anthropic-ratelimit-output-tokens-remaining",
            "anthropic-ratelimit-output-tokens-reset",
        ),
        (
            "x-ratelimit-limit-requests",
            "x-ratelimit-remaining-requests",
            "x-ratelimit-reset-requests",
        ),
        (
            "x-ratelimit-limit-tokens",
            "x-ratelimit-remaining-tokens",
            "x-ratelimit-reset-tokens",
        ),
        (
            "x-ratelimit-limit",
            "x-ratelimit-remaining",
            "x-ratelimit-reset",
        ),
    ] {
        let (Some(limit), Some(rem)) = (num_header(limit_h), num_header(rem_h)) else {
            continue;
        };
        if limit <= 0.0 || rem < 0.0 {
            continue;
        }
        let used = (((limit - rem.min(limit)) / limit) * 100.0).clamp(0.0, 100.0);
        let reset_at = str_header(reset_h).and_then(|r| parse_reset_timestamp(r, now));
        let (kind, span) = classify_window(reset_at, now);
        insert(make_window(kind, span, used, reset_at, now));
    }

    if let Some(ra) = str_header("retry-after") {
        let reset_at = parse_reset_timestamp(ra, now);
        if status == 429 || (status == 503 && reset_at.is_some()) {
            let (kind, span) = classify_window(reset_at, now);
            insert(make_window(kind, span, 100.0, reset_at, now));
        }
    }

    best.into_values().collect()
}

fn classify_window(reset_at: Option<UnixSecs>, now: UnixSecs) -> (WindowKind, Option<i64>) {
    let Some(reset) = reset_at else {
        return (WindowKind::FiveHour, None);
    };
    let rem = (reset - now).max(0);
    if rem <= 5 * 3600 {
        (WindowKind::FiveHour, Some(5 * 3600))
    } else if rem <= 86_400 {
        (WindowKind::Daily, Some(86_400))
    } else if rem <= 7 * 86_400 {
        (WindowKind::Weekly, Some(7 * 86_400))
    } else {
        (WindowKind::Monthly, Some(30 * 86_400))
    }
}

fn make_window(
    kind: WindowKind,
    span: Option<i64>,
    used_pct: f64,
    reset_at: Option<UnixSecs>,
    now: UnixSecs,
) -> Window {
    let elapsed_pct = match (span, reset_at) {
        (Some(span), Some(reset)) if span > 0 => {
            let remaining = (reset - now).clamp(0, span);
            Some((((span - remaining) as f64 / span as f64) * 100.0).clamp(0.0, 100.0))
        }
        _ => None,
    };
    Window {
        kind,
        used_pct: Some(used_pct),
        elapsed_pct,
        reset_at,
        observed_at: now,
        stale_after_secs: DIRECT_PROBE_STALE_SECS,
    }
}

pub(crate) fn parse_reset_timestamp(raw: &str, now: UnixSecs) -> Option<UnixSecs> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<f64>() {
        if !n.is_finite() || n < 0.0 {
            return None;
        }
        return Some(if n >= 1_000_000_000.0 {
            n.ceil() as UnixSecs
        } else {
            now.saturating_add(n.ceil() as UnixSecs)
        });
    }
    if let Some(secs) = parse_duration_secs(s) {
        return Some(now.saturating_add(secs));
    }
    parse_rfc3339_secs(s)
}

fn parse_duration_secs(mut s: &str) -> Option<UnixSecs> {
    let mut total = 0.0_f64;
    let mut matched = false;
    while !s.is_empty() {
        let end_num = s
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .filter(|&i| i > 0)?;
        let value: f64 = s[..end_num].parse().ok()?;
        if !value.is_finite() || value < 0.0 {
            return None;
        }
        let rest = &s[end_num..];
        let end_unit = rest
            .find(|c: char| c.is_ascii_digit() || c == '.')
            .unwrap_or(rest.len());
        let mult = match &rest[..end_unit] {
            "ms" => 0.001,
            "s" => 1.0,
            "m" => 60.0,
            "h" => 3600.0,
            "d" => 86_400.0,
            _ => return None,
        };
        total += value * mult;
        matched = true;
        s = &rest[end_unit..];
    }
    matched.then(|| total.ceil() as UnixSecs)
}

pub(crate) fn parse_rfc3339_secs(s: &str) -> Option<UnixSecs> {
    let (date, rest) = s.split_once(['T', 't', ' '])?;
    let mut d = date.split('-');
    let year: i64 = digits(d.next()?)?;
    let month: i64 = digits(d.next()?)?;
    let day: i64 = digits(d.next()?)?;
    if d.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (time_part, offset_secs) = if let Some(t) = rest.strip_suffix(['Z', 'z']) {
        (t, 0_i64)
    } else if let Some(idx) = rest.rfind(['+', '-']).filter(|&i| i >= 8) {
        let sign = if &rest[idx..=idx] == "+" {
            1_i64
        } else {
            -1_i64
        };
        let (oh_s, om_s) = rest[idx + 1..].split_once(':')?;
        let oh: u32 = digits(oh_s)?;
        let om: u32 = digits(om_s)?;
        if oh > 23 || om > 59 {
            return None;
        }
        let offset = sign * (i64::from(oh) * 3600 + i64::from(om) * 60);
        (&rest[..idx], offset)
    } else {
        return None;
    };
    let mut t = time_part.split(':');
    let hour: u32 = digits(t.next()?)?;
    let minute: u32 = digits(t.next()?)?;
    let sec_str = t.next()?;
    let sec_whole = sec_str.split('.').next()?;
    let second: u32 = digits(sec_whole)?;
    if t.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(
        days * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second)
            - offset_secs,
    )
}

/// Parses a field made of ASCII digits only, so a signed value is refused.
fn digits<T: std::str::FromStr>(s: &str) -> Option<T> {
    s.bytes()
        .all(|b| b.is_ascii_digit())
        .then_some(s)?
        .parse()
        .ok()
}
