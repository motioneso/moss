//! Ignored proofs for the state machine audit. Each asserts the correct outcome, so it fails
//! while its bug exists.
use moss_on_device::{FileSpec, OnDevice, Status};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

/// Answers every request with status 200 and a short page, as a captive portal does.
fn portal() -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).unwrap_or(0) == 0 {
                    break;
                }
                head.push(byte[0]);
            }
            seen.fetch_add(1, Ordering::SeqCst);
            let page = "<html>Sign in to this network</html>";
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{page}",
                page.len()
            );
        }
    });
    (port, hits)
}

/// F-11-2: a 200 answer of the wrong size must end the download as failed.
#[test]
#[ignore = "F-11-2: fails while the bug exists"]
fn a_short_page_instead_of_the_model_ends_the_download() {
    let (port, hits) = portal();
    let root = tempfile::tempdir().unwrap();
    let device = OnDevice::with_files(
        root.path(),
        vec![FileSpec {
            name: "model.onnx".into(),
            url: format!("http://127.0.0.1:{port}/model.onnx"),
            sha256: "0".repeat(64),
            bytes: 300_000,
        }],
    );
    device.start_download(false);
    let end = Instant::now() + Duration::from_secs(5);
    while !matches!(device.status(), Status::Failed(_)) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    let status = device.status();
    assert!(
        matches!(status, Status::Failed(_)),
        "still {status:?} after {} requests in 5 seconds",
        hits.load(Ordering::SeqCst)
    );
}
