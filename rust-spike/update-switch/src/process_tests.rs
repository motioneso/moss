//! Exercise real Windows handle inheritance without a database or installed instance.
use super::*;
use std::io::Read;
use std::sync::mpsc;

#[test]
#[ignore = "subprocess fixture, invoked only by the captured updater"]
fn restarted_child_fixture() {
    assert!(std::env::var_os("MOSS_UPDATE_PIPE_FIXTURE").is_some());
    std::thread::sleep(Duration::from_secs(30));
}

#[test]
#[ignore = "subprocess fixture, invoked only by the capture regression"]
fn captured_updater_fixture() {
    let marker = std::env::var_os("MOSS_UPDATE_PIPE_FIXTURE").expect("fixture marker");
    if std::env::var_os("MOSS_UPDATE_PIPE_CONTROL").is_none() {
        prepare_process();
    }
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "process_tests::restarted_child_fixture",
            "--ignored",
            "--nocapture",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0800_0000);
    let child = command.spawn().unwrap();
    fs::write(marker, child.id().to_string()).unwrap();
}

#[test]
fn updater_capture_finishes_while_a_restarted_child_is_alive() {
    for control in [true, false] {
        let scratch = tempfile::tempdir().unwrap();
        let marker = scratch.path().join("child.pid");
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "process_tests::captured_updater_fixture",
                "--ignored",
                "--nocapture",
            ])
            .env("MOSS_UPDATE_PIPE_FIXTURE", &marker)
            .env_remove("MOSS_UPDATE_PIPE_CONTROL")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if control {
            command.env("MOSS_UPDATE_PIPE_CONTROL", "1");
        }
        let mut parent = command.spawn().unwrap();
        let mut pipe = parent.stderr.take().unwrap();
        let (sent, received) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let result = pipe.read_to_end(&mut Vec::new());
            let _ = sent.send(result.is_ok());
        });
        let status = parent.wait().unwrap();
        let finished = received.recv_timeout(Duration::from_secs(2)).ok();
        // Only this fixture's own child is stopped, including when the assertion will fail.
        let pid: u32 = fs::read_to_string(&marker).unwrap().parse().unwrap();
        let stopped = Command::new("taskkill.exe")
            .args(["/PID", &pid.to_string(), "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        reader.join().unwrap();
        assert!(status.success());
        assert!(
            stopped.success(),
            "fixture child must still be alive before cleanup"
        );
        assert_eq!(
            finished,
            if control { None } else { Some(true) },
            "capture must close only when the updater blocks inherited standard handles"
        );
    }
}
