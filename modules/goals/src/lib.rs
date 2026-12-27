//! Goals package: long-running goals and their evidence, private to each owner. All effects
//! cross the guest-safe SDK Host interface. Chat tools share the route mutations; the Today package screen reads active goals.
mod chat;
pub mod goals;
pub mod input;
pub mod sync;
pub mod tools;
pub mod util;

#[cfg(target_arch = "wasm32")]
mod component;

use moss_module_sdk::{Host, Response, RouteRequest};
use serde_json::json;

/// Routes use the module-relative path template. A host failure leaves as a fixed message,
/// because host errors can carry request text.
pub fn route<H: Host + ?Sized>(host: &H, request: RouteRequest) -> Response {
    let result = match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/goals/today") => tools::today(host),
        ("POST", "/goals/tools/run") => tools::run(host, &request.body),
        ("GET", "/goals") => goals::list(host),
        ("POST", "/goals") => goals::create(host, &request),
        ("GET", "/goals/:id") => goals::get(host, &request),
        ("PATCH", "/goals/:id") => goals::change(host, &request),
        ("POST", "/goals/:id/evidence") => goals::add_evidence(host, &request),
        _ => return Response::new(404, json!({"message":"Route not found"})),
    };
    result.unwrap_or_else(|_| Response::new(500, json!({"error":"Internal server error"})))
}

/// The same entry point runs natively in tests and inside the packaged component.
pub fn handle<H: Host + ?Sized>(
    host: &H,
    kind: &str,
    payload: &str,
) -> moss_module_sdk::Result<String> {
    match kind {
        "health" | "install" => Ok("{}".into()),
        "tool" => {
            let result = serde_json::from_str(payload)
                .map_err(|_| moss_module_sdk::Error::new("Invalid Goals tool request"))
                .and_then(|request| tools::handle(host, request))
                .map_err(|_| moss_module_sdk::Error::new("Goals tool failed"))?;
            Ok(serde_json::to_string(&result)?)
        }
        "api" => {
            let call: serde_json::Value = serde_json::from_str(payload)?;
            if call["name"] != "prepareChatAction" {
                return Err(moss_module_sdk::Error::new("Unknown Goals API"));
            }
            Ok(chat::prepare(host, &call["parameters"])?.to_string())
        }
        "job" => sync::handle(host, payload),
        "job-failed" => sync::failed(host, payload),
        "route" => {
            let request: RouteRequest = serde_json::from_str(payload)?;
            Ok(serde_json::to_string(&route(host, request))?)
        }
        _ => Err(moss_module_sdk::Error::new("Unsupported Goals invocation")),
    }
}
