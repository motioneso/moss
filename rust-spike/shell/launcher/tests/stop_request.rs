//! The run loop asks the server to stop every 100 ms, so one refused write must never end it.
use moss_launcher::service::request_stop;

fn folder() -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("moss-stop-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn writes_the_server_pid() {
    let dir = folder();
    request_stop(&dir, 4242);
    assert_eq!(
        std::fs::read_to_string(dir.join(moss_network::tls::STOP_FILE)).unwrap(),
        "4242"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn replaces_a_request_the_server_cannot_read() {
    let dir = folder();
    let request = dir.join(moss_network::tls::STOP_FILE);
    std::fs::write(&request, "1").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&request, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    request_stop(&dir, 4242);
    assert_eq!(std::fs::read_to_string(&request).unwrap(), "4242");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_refused_write_is_dropped_not_reported() {
    let dir = folder().join("missing");
    request_stop(&dir, 4242);
    assert!(!dir.exists());
}
