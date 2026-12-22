//! One reading of every allowance window on a route.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::types::{PaymentRoute, RouteReading, Window, WindowKind};

pub const NEAR_CAP_PCT: f64 = 90.0;

/// Ordered from best to worst, so the worst window decides the route.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Available,
    NearCap,
    NoData,
    HeldBack,
    Exhausted,
    Expired,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub used_pct: Option<f64>,
    /// Elapsed minus used. Above zero is spare allowance.
    pub reserve_pct: Option<f64>,
    pub tightest_window: Option<WindowKind>,
    pub stale_secs: Option<i64>,
}

fn window_status(w: &Window, hold_back: Option<f64>, now: DateTime<Utc>) -> Availability {
    let reset_passed = w.reset_at.is_some_and(|at| at <= now);
    if reset_passed {
        // Spent credits do not come back. A rolled-over window needs a fresh reading.
        return if w.kind == WindowKind::Credits {
            Availability::Expired
        } else {
            Availability::NoData
        };
    }
    let Some(used) = w.used_pct.filter(|u| u.is_finite()) else {
        return Availability::NoData;
    };
    // A full window stays full until it resets, however old the reading is.
    if used >= 100.0 {
        return Availability::Exhausted;
    }
    if (now - w.observed_at).num_seconds() > i64::from(w.stale_after_secs) {
        return Availability::NoData;
    }
    if hold_back.is_some_and(|kept| used >= 100.0 - kept) {
        return Availability::HeldBack;
    }
    if used >= NEAR_CAP_PCT {
        return Availability::NearCap;
    }
    Availability::Available
}

/// Missing, stale or failed readings give `NoData`, which is never treated as spare allowance.
pub fn availability(
    route: &PaymentRoute,
    reading: Option<&RouteReading>,
    now: DateTime<Utc>,
) -> Availability {
    if route.expires_at.is_some_and(|at| at <= now) {
        return Availability::Expired;
    }
    let unmetered = if route.metered {
        Availability::NoData
    } else {
        Availability::Available
    };
    let Some(reading) = reading else {
        return unmetered;
    };
    let worst = reading
        .windows
        .iter()
        .map(|w| window_status(w, route.hold_back_pct, now))
        .max();
    if reading.errored {
        return worst.map_or(Availability::NoData, |w| w.max(Availability::NoData));
    }
    match worst {
        Some(status) => status,
        None if reading.unused_quota => Availability::Available,
        None => unmetered,
    }
}

/// The compact figures a receipt keeps for a route.
pub fn summarize(reading: Option<&RouteReading>, now: DateTime<Utc>) -> UsageSummary {
    let tightest = reading.and_then(|r| {
        r.windows
            .iter()
            .filter(|w| w.used_pct.is_some_and(f64::is_finite))
            .max_by(|a, b| {
                a.used_pct
                    .unwrap_or_default()
                    .total_cmp(&b.used_pct.unwrap_or_default())
                    .then(b.kind.cmp(&a.kind))
            })
    });
    let reserve_pct = reading.and_then(|r| {
        r.windows
            .iter()
            .filter(|w| w.reset_at.is_none_or(|at| at > now))
            .filter_map(|w| Some(w.elapsed_pct? - w.used_pct?))
            .filter(|r| r.is_finite())
            .min_by(f64::total_cmp)
    });
    UsageSummary {
        used_pct: tightest.and_then(|w| w.used_pct),
        reserve_pct,
        tightest_window: tightest.map(|w| w.kind),
        stale_secs: tightest.map(|w| (now - w.observed_at).num_seconds().max(0)),
    }
}
