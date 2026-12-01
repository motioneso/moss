#!/usr/bin/env python3
"""Each removed protection must fail the native runner's independent assertion in CI."""
import argparse
import subprocess
import sys
from pathlib import Path
from phase7_docker_import import build

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
ACTIVATION = ROOT / "src/import/activation.rs"
UNIT_CONTROLS = [
    ("missing-source-key", ROOT / "src/import/credentials.rs",
     'value("JARVIS_CONNECTOR_SECRET_KEY")?.ok_or(Error::Credentials)?',
     'value("JARVIS_CONNECTOR_SECRET_KEY")?.unwrap_or_default()',
     "native_custody_requires_preserved_source_keys_even_without_envelopes"),
    ("approval-digest", ACTIVATION,
     'current["approvalDigest"].as_str() != Some(approval_digest)', 'false',
     "leaving_without_approval_keeps_every_consumer_fenced_and_approval_starts_once"),
    ("source-fence-verification", ACTIVATION,
     'verify_source(&report["sourceFence"]).map_err(|_| Error::SourceFence)?;',
     'let _ = verify_source;',
     "leaving_without_approval_keeps_every_consumer_fenced_and_approval_starts_once"),
    ("active-state-idempotency", ACTIVATION,
     '    if current["state"] == "active" {\n        return Ok(json!({"state":"active","started":false}));\n    }\n', '',
     "leaving_without_approval_keeps_every_consumer_fenced_and_approval_starts_once"),
    ("uncertain-start-retry", ACTIVATION,
     '    if current["state"] != "awaiting-approval" {\n        return Err(Error::Activation);\n    }\n', '',
     "uncertain_activation_cannot_be_retried"),
    ("inactive-mount-placement", ROOT / "src/import/mod.rs",
     '!target.starts_with("preserved/")', 'false',
     "inactive_mount_renames_stay_in_preserved_roots"),
]
CONTROLS = [
    ("startup-once", ACTIVATION,
     '    if current["state"] == "active" {\n        return Ok(json!({"state":"active","started":false}));\n    }\n'
     '    if current["state"] != "awaiting-approval" {\n        return Err(Error::Activation);\n    }\n'
     '    if !destination.join(portability::update_fence::FILE).is_file() {\n        return Err(Error::Reconciliation);\n    }\n',
     '    // control: omit the cooperating state and fence checks against repeat startup\n',
     "approval calls startup exactly once across concurrent processes",
     # The missing fence also prevents a repeat callback through remove_file's error.
     # Remove that cooperating check so the independent request counter sees both calls.
     ('    fs::remove_file(destination.join(portability::update_fence::FILE))\n'
      '        .map_err(|_| Error::Activation)?;',
      '    let _ = fs::remove_file(destination.join(portability::update_fence::FILE));')),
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
    originals = {path: path.read_bytes() for _, path, *_ in CONTROLS + UNIT_CONTROLS}
    failed = []
    try:
        for name, path, before, after, test in UNIT_CONTROLS:
            pristine = originals[path].decode()
            if pristine.count(before) != 1:
                raise AssertionError(f"control patch no longer matches: {name}")
            path.write_bytes(pristine.replace(before, after).encode())
            try:
                result = subprocess.run([
                    "cargo", "+1.95.0", "test", "--locked", "--manifest-path", str(ROOT.parent / "Cargo.toml"),
                    "-p", "moss-backup", "--lib", test,
                    "--", "--test-threads=1"], capture_output=True, text=True, timeout=1800)
            finally:
                path.write_bytes(originals[path])
            expected = f"test import::tests::{test} ... FAILED"
            if result.returncode != 101 or expected not in result.stdout.splitlines():
                print("\n".join((result.stdout + result.stderr).splitlines()[-20:]), flush=True)
                failed.append(name)
            else:
                print(f"ok: {name} failed its own assertion", flush=True)
        for name, path, before, after, assertion, *extra_patches in CONTROLS:
            pristine = originals[path].decode()
            mutated = pristine
            for old, new in [(before, after), *extra_patches]:
                if mutated.count(old) != 1:
                    raise AssertionError(f"control patch no longer matches: {name}")
                mutated = mutated.replace(old, new)
            path.write_bytes(mutated.encode())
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
