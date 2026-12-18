#[path = "registry.rs"]
mod packages;
use moss_module_host::registry::Artifact;
use std::path::Path;

pub fn publish_with_tasks(folder: &Path, bytes: &[u8]) -> (String, String, Vec<Artifact>) {
    // Keep the dependency first so callers install it before Calendar.
    let tasks = std::fs::read(
        std::env::var("CALENDAR_TASKS_PACKAGE").expect("Run modules/calendar/tools/gate.sh"),
    )
    .unwrap();
    packages::publish_packages(folder, &[(tasks.as_slice(), "tasks"), (bytes, "calendar")])
}
