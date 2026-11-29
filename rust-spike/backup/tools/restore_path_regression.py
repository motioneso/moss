#!/usr/bin/env python3
"""Run the path regression with the original rebasing algorithm, then the repair.

CI only: these are sequential native library tests, never desktop mocks or snapshots.
The legacy control must fail a named assertion, not fail to build.
"""
import re
import subprocess

from phase7_backup_engine import REPO, expect

SOURCE = REPO / "rust-spike/shell/connect/src/restore.rs"
LEGACY = r'''fn rebase_module_paths(value: &mut Value, credentials: &Path, new: &Path) -> Result<(), String> {
    fn rebase(value: &mut Value, old: &Path, new: &Path) {
        match value {
            Value::String(text) => {
                if let Ok(suffix) = Path::new(text).strip_prefix(old) {
                    *text = new.join(suffix).to_string_lossy().into_owned();
                }
            }
            Value::Array(values) => {
                for value in values { rebase(value, old, new); }
            }
            Value::Object(values) => {
                for value in values.values_mut() { rebase(value, old, new); }
            }
            _ => (),
        }
    }
    rebase(value, credentials.parent().ok_or("missing old root")?, new);
    Ok(())
}
'''


def main():
    original = SOURCE.read_text()
    start = original.index("fn rebase_module_paths(")
    end = original.index("\n#[cfg(test)]", start)
    command = ["cargo", "+1.95.0", "test", "--locked", "--manifest-path",
               "rust-spike/shell/Cargo.toml", "-p", "moss-app", "--lib",
               "restore::tests::", "--", "--test-threads=1"]
    print("+ " + subprocess.list2cmdline(command), flush=True)
    try:
        SOURCE.write_text(original[:start] + LEGACY + original[end:])
        legacy = subprocess.run(command, cwd=REPO, text=True, capture_output=True)
    finally:
        SOURCE.write_text(original)
    print(f"control legacy-path-rebase: exact unit exit {legacy.returncode}", flush=True)
    assertion = r"test restore::tests::windows_and_unix_paths_only_rebase_known_module_path_fields \.\.\. FAILED"
    expect(legacy.returncode == 101 and re.search(assertion, legacy.stdout) is not None,
           "legacy path rebasing fails the cross-platform path regression assertion")
    print("+ " + subprocess.list2cmdline(command), flush=True)
    repaired = subprocess.run(command, cwd=REPO)
    print(f"repaired path regression: exact unit exit {repaired.returncode}", flush=True)
    expect(repaired.returncode == 0, "repaired path regressions pass on the native platform")


if __name__ == "__main__":
    main()
