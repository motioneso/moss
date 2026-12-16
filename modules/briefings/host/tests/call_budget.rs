//! A morning run reads Calendar, Tasks and Connectors through many host calls inside one
//! module call. A slow computer needs more than the 5 second default to finish it.
use moss_module_host::runtime::Limits;
use std::time::Duration;

#[test]
fn briefings_asks_for_the_longest_call_time_the_host_allows() {
    let manifest = moss_briefings_host::package::manifest().unwrap();
    let deadline = Limits::default().effective_deadline(manifest.call_limit_ms);
    assert!(
        deadline >= Duration::from_secs(30),
        "a morning run gets only {deadline:?} per call"
    );
}
