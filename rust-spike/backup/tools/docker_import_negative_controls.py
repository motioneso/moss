#!/usr/bin/env python3
"""Each removed protection must fail the native runner's independent assertion in CI."""
import argparse
import subprocess
import sys
from pathlib import Path
from phase7_docker_import import build

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
CONTROLS = [
    ("row-reconciliation", ROOT / "src/import/database.rs",
     'if Value::Object(tables.clone()) != manifest["catalog"]["rowDigests"] {',
     'if false {', "source row hashes must match before publication"),
    ("activation-file-reconciliation", ROOT / "src/import/activation.rs",
     "check_files(destination, report)?;", "// control: omit activation file reconciliation",
     "file hashes are rechecked before worker activation"),
    ("plaintext-role-password", ROOT / "src/import/mod.rs",
     "fs::remove_file(entry.map_err(|_| Error::Database(\"filesystem\"))?.path())\n                .map_err(|_| Error::Database(\"filesystem\"))?;",
     "let _ = entry;", "imported root contains no plaintext master or active credential value"),
    ("credential-authentication", ROOT / "src/import/database.rs", "    audit.finish()?;", "    // control: omit credential authentication",
     "every credential envelope must authenticate before publication"),
    ("case-collision-report", ROOT / "src/import/archive.rs", "let (collisions, incompatible_names) = names(&mapped);",
     "let (collisions, incompatible_names) = (Vec::new(), Vec::new());",
     "case-only filenames are reported before extraction"),
    ("owner-approval", ROOT / "src/import/activation.rs", "|| !acknowledge_inactive_and_shared_notice", "|| false",
     "owner approval is required before the worker start port is called"),
    ("consumer-fence", ROOT.parent / "portability/src/update_fence.rs",
     "match fs::symlink_metadata(instance.join(FILE)) {\n        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),\n        _ => Err(io::Error::other(ERROR)),\n    }",
     "Ok(())", "leaving without approval starts no worker and refuses direct consumers"),
    ("plaintext-master", ROOT / "src/import/mod.rs",
     "write_json(&stage.join(custody::BUNDLE_FILE), &wrapped)?;",
     'write_json(&stage.join(custody::BUNDLE_FILE), &wrapped)?;\n        fs::write(stage.join("leaked-master"), opened.master.bytes()).unwrap();',
     "imported root contains no plaintext master or active credential value"),
]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", required=True)
    parser.add_argument("--postgres", required=True)
    parser.add_argument("--scratch", required=True, type=Path)
    args = parser.parse_args()
    credentials = ROOT / "src/import/credentials.rs"
    originals = {path: path.read_bytes() for _, path, *_ in CONTROLS}
    originals[credentials] = credentials.read_bytes()
    failed = []
    try:
        # This contract must reject missing source keys even when no saved envelope needs one.
        before = 'value("JARVIS_CONNECTOR_SECRET_KEY")?.ok_or(Error::Credentials)?'
        after = 'value("JARVIS_CONNECTOR_SECRET_KEY")?.unwrap_or_default()'
        pristine = originals[credentials].decode()
        if pristine.count(before) != 1:
            raise AssertionError("missing-key control patch no longer matches")
        credentials.write_bytes(pristine.replace(before, after).encode())
        try:
            result = subprocess.run([
                "cargo", "+1.95.0", "test", "--locked", "--manifest-path", str(ROOT.parent / "Cargo.toml"),
                "-p", "moss-backup", "--lib", "native_custody_requires_preserved_source_keys_even_without_envelopes",
                "--", "--test-threads=1"], capture_output=True, text=True, timeout=1800)
        finally:
            credentials.write_bytes(originals[credentials])
        expected = "test import::tests::native_custody_requires_preserved_source_keys_even_without_envelopes ... FAILED"
        if result.returncode != 101 or expected not in result.stdout.splitlines():
            print("\n".join((result.stdout + result.stderr).splitlines()[-20:]), flush=True)
            failed.append("missing-source-key")
        else:
            print("ok: missing-source-key failed its own assertion", flush=True)
        for name, path, before, after, assertion in CONTROLS:
            pristine = originals[path].decode()
            if pristine.count(before) != 1:
                raise AssertionError(f"control patch no longer matches: {name}")
            path.write_bytes(pristine.replace(before, after).encode())
            try:
                build()
                result = subprocess.run([sys.executable, str(HERE / "phase7_docker_import.py"), "--no-build",
                                         "--source", args.source, "--postgres", args.postgres,
                                         "--scratch", str(args.scratch / name)], capture_output=True, text=True, timeout=1800)
            finally:
                path.write_bytes(originals[path])
            # A passed assertion printed earlier in a later failed run is never evidence.
            lines = (result.stdout + result.stderr).splitlines()
            print(f"control {name}: exact runner exit {result.returncode}", flush=True)
            if result.returncode != 1 or assertion not in lines:
                print("\n".join(lines[-20:]), flush=True)
                failed.append(name)
            else:
                print(f"ok: {name} failed its own assertion", flush=True)
    finally:
        for path, original in originals.items():
            path.write_bytes(original)
        build()
    if failed:
        raise AssertionError(f"negative controls missed their own assertions: {failed}")
    print("Docker import negative controls PASS", flush=True)


if __name__ == "__main__":
    main()
