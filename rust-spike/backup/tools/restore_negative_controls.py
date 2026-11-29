#!/usr/bin/env python3
"""Each deliberately removed Restore protection must make the real runner fail."""
import subprocess
import sys
from pathlib import Path
from phase7_restore_new_machine import build

HERE = Path(__file__).resolve().parent
SOURCE = HERE.parent / "src/restore.rs"
CONTROLS = {
    "skip-chunk-check": (
        "    check_chunks(&mut input, &header, &master)?;",
        "    // negative control: skip preflight",
        "damaged archive is checked before any staging write",
    ),
    "keep-partial-stage": (
        "        let removed = fs::remove_dir_all(&stage).map_err(|_| Failure::Restore);",
        "        let removed: Result<(), Failure> = Ok(()); // keep failed stage",
        "failed restore removes its partial staging root",
    ),
    "plaintext-master": (
        '        event("data-checked");',
        '        event("data-checked");\n        fs::write(stage.join("leaked-master"), master.bytes()).unwrap();',
        "restored root contains no plaintext master or restored credential value",
    ),
}


def main():
    argv = sys.argv[1:]
    only = None
    if argv[:1] == ["--only"]:
        only, argv = argv[1], argv[2:]
    if argv[:1] == ["--"]:
        argv = argv[1:]
    original = SOURCE.read_text()
    failed = []
    macos_source = HERE.parent.parent / "keystore/src/macos.rs"
    macos_original = macos_source.read_text()
    flow_source = HERE.parent.parent / "shell/connect/src/restore.rs"
    flow_original = flow_source.read_text()
    CONTROLS["loopback-shared-listener"] = (
        "listen: ([0, 0, 0, 0], port).into(),",
        "listen: ([127, 0, 0, 1], port).into(),",
        "restored network retains a shared interface for later opt-in",
    )
    if sys.platform == "win32":
        CONTROLS["inherited-stage-acl"] = (
            "Some(PrivateDirectory::create(&stage).map_err(|_| Failure::Restore)?)",
            "{ fs::create_dir(&stage).map_err(|_| Failure::Restore)?; None::<PrivateDirectory> }",
            "restored Windows root has a protected user-only DACL",
        )
    if sys.platform == "darwin":
        CONTROLS["unrelated-keychain-program"] = (
            '["moss-db", "moss-server"]',
            '["moss-db", "moss-server", "keychain-access-probe"]',
            "macOS restored key refuses unrelated and replacement programs",
        )
    try:
        for name, (before, after, assertion) in CONTROLS.items():
            if only and name != only:
                continue
            source, pristine = {
                "unrelated-keychain-program": (macos_source, macos_original),
                "loopback-shared-listener": (flow_source, flow_original),
            }.get(name, (SOURCE, original))
            if pristine.count(before) != 1:
                raise AssertionError(f"control patch no longer matches: {name}")
            source.write_text(pristine.replace(before, after))
            try:
                build()
                done = subprocess.run([sys.executable, str(HERE / "phase7_restore_new_machine.py"), "--no-build", *argv],
                                      text=True, capture_output=True, timeout=2400)
            finally:
                source.write_text(pristine)
            output = done.stdout + done.stderr
            print(f"control {name}: exact runner exit {done.returncode}", flush=True)
            print("\n".join(output.splitlines()[-28:]), flush=True)
            if done.returncode != 1 or assertion not in output:
                failed.append(name)
            else:
                print(f"ok: {name} failed on its own assertion", flush=True)
    finally:
        SOURCE.write_text(original)
        macos_source.write_text(macos_original)
        flow_source.write_text(flow_original)
        build()
    if failed:
        raise AssertionError(f"negative controls did not prove their assertion: {failed}")
    print("restore negative controls PASS", flush=True)


if __name__ == "__main__":
    main()
