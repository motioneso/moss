//! The model router: route and model selection with privacy, pins, budgets and receipts.

mod availability;
mod receipt;
mod resolve;
mod types;

pub use availability::{availability, summarize, Availability, UsageSummary, NEAR_CAP_PCT};
pub use receipt::{
    decide, decide_shadow, AbArm, Choice, DecideError, DecisionReceipt, Experiment,
    RoutingTelemetryStore,
};
pub use resolve::{
    policy_limits, quality, resolve_shadow, resolve_v2, within_pin, within_privacy_bound, Rejected,
    Rejection, RoutingError,
};
pub use types::*;
