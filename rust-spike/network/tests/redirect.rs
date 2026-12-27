//! A server that took over an old port redirects plain http and still serves TLS.

use axum::{routing::get, Router};
use moss_network::tls;
use std::{
    io::{Read, Write},
    net::TcpStream,
    process::{Command, Stdio},
};

fn start(redirect: bool) -> (u16, tempfile::TempDir) {
    start_with(redirect, vec!["https://localhost:1533".to_owned()])
}

fn start_with(redirect: bool, origins: Vec<String>) -> (u16, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    tls::local_certificate(&dir.path().join("tls"), &origins).unwrap();
    let acceptor = tls::acceptor(
        &dir.path().join("tls/certificate.pem"),
        &dir.path().join("tls/key.pem"),
    )
    .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(async move {
                let origins = origins;
                let (mut listening, _switch) =
                    tls::Listening::bind(([127, 0, 0, 1], 0).into(), false)
                        .await
                        .unwrap();
                if redirect {
                    listening = listening.redirect_plain_http(origins.clone());
                }
                tx.send(listening.port()).unwrap();
                let app = Router::new().route("/ping", get(|| async { "pong" }));
                let _ = tls::serve_switched(listening, acceptor, app, None).await;
            });
    });
    (rx.recv().unwrap(), dir)
}

fn plain(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(8)))
        .unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut out = String::new();
    let _ = stream.read_to_string(&mut out);
    out
}

#[test]
fn plain_http_gets_only_a_redirect_and_tls_is_unchanged() {
    let (port, dir) = start(true);
    let reply = plain(
        port,
        "GET /sign-in?next=%2F HTTP/1.1\r\nHost: localhost:1533\r\n\r\n",
    );
    assert!(reply.starts_with("HTTP/1.1 308 "), "{reply}");
    assert!(
        reply.contains("Location: https://localhost:1533/sign-in?next=%2F\r\n"),
        "{reply}"
    );
    assert!(
        !reply.contains("pong") && !reply.contains("<html"),
        "{reply}"
    );
    let reply = plain(port, "GET /ping HTTP/1.1\r\nHost: attacker.example\r\n\r\n");
    assert!(reply.starts_with("HTTP/1.1 421 "), "{reply}");
    // A real TLS client still reaches the app on the same port.
    let mut client = Command::new("openssl")
        .args([
            "s_client",
            "-quiet",
            "-connect",
            &format!("127.0.0.1:{port}"),
            "-CAfile",
        ])
        .arg(dir.path().join("tls/certificate.pem"))
        .args(["-servername", "localhost"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    client
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"GET /ping HTTP/1.1\r\nHost: localhost:1533\r\nConnection: close\r\n\r\n")
        .unwrap();
    let out = client.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("pong"), "{text}");
}

#[test]
fn without_the_option_plain_http_gets_no_http_answer() {
    let (port, _dir) = start(false);
    let reply = plain(port, "GET /ping HTTP/1.1\r\nHost: localhost:1533\r\n\r\n");
    // Only a TLS alert (or nothing) comes back, never an http answer.
    assert!(!reply.contains("HTTP/"), "{reply}");
}

/// A front that forwards plain http, as it did to the old app, is answered with a redirect to
/// its own address and so loops. A front that forwards https reaches the app, whatever name
/// it connects by, because the front's host is carried in the Host header.
#[test]
fn a_front_must_forward_https_and_then_reaches_the_app() {
    let origins = vec![
        "https://localhost:1533".to_owned(),
        "https://moss.example.org".to_owned(),
    ];
    let (port, dir) = start_with(true, origins);
    let reply = plain(port, "GET /ping HTTP/1.1\r\nHost: moss.example.org\r\n\r\n");
    assert!(reply.starts_with("HTTP/1.1 308 "), "{reply}");
    assert!(
        reply.contains("Location: https://moss.example.org/ping\r\n"),
        "{reply}"
    );
    assert!(!reply.contains("pong"), "{reply}");
    let mut client = Command::new("openssl")
        .args([
            "s_client",
            "-quiet",
            "-connect",
            &format!("127.0.0.1:{port}"),
            "-CAfile",
        ])
        .arg(dir.path().join("tls/certificate.pem"))
        .args(["-servername", "localhost"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    client
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"GET /ping HTTP/1.1\r\nHost: moss.example.org\r\nConnection: close\r\n\r\n")
        .unwrap();
    let out = client.wait_with_output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("pong"));
}
