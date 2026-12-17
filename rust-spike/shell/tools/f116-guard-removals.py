#!/usr/bin/env python3
"""F116 guard-removal negative controls (G1-G10).

Copies `rust-spike/`, `modules/`, and `packages/shared/` into an isolated scratch tree under
`F116_SCRATCH` with dedicated `CARGO_TARGET_DIR` folders so the live worktree is never modified.
For every guard G1-G10, verifies:
  1. `protected` exits 0 (`1 passed; 0 failed`)
  2. `removed`   exits 101 (`0 passed; 1 failed` — fails on runtime assertion, never compile error)
  3. `restored`  exits 0 (`1 passed; 0 failed`)
"""
from __future__ import annotations

import os
from pathlib import Path
import shutil
import subprocess
import sys

REPO_ROOT = Path(__file__).resolve().parents[3]


CONTROLS: list[tuple[str, str, str, str, str, list[str]]] = [
    (
        "G1-unclassified-route-startup",
        "rust-spike/shell/app/src/route_catalog.rs",
        """    let Some(chat) = chat else {
        return Err(CatalogError::UnclassifiedRoute {
            owner: owner.label().to_owned(),
            method: method.as_str().to_owned(),
            pattern,
        });
    };""",
        """    let fallback_chat = RouteChat {
        class: RouteChatClass::Read,
        title: Some("fallback".into()),
        blocked_because: None,
        content: None,
        consent: Some(RouteConsentGate::Ai),
        outbound: None,
        covered_by: None,
    };
    let chat = chat.unwrap_or(&fallback_chat);""",
        "rust-spike/shell/app/Cargo.toml",
        [
            "--bin",
            "moss-server",
            "route_catalog::tests::unclassified_shell_route_fails_startup",
            "--",
            "--exact",
        ],
    ),
    (
        "G2-always-blocked-startup-invariant",
        "rust-spike/shell/app/src/route_catalog.rs",
        """    if let Some(required) = check_always_blocked(&method, &pattern) {
        if chat.class != RouteChatClass::Blocked {
            return Err(CatalogError::AlwaysBlockedViolation {
                method: method.as_str().to_owned(),
                pattern,
                required,
            });
        }
    }""",
        "    let _ = check_always_blocked(&method, &pattern);",
        "rust-spike/shell/app/Cargo.toml",
        [
            "--bin",
            "moss-server",
            "route_catalog::tests::always_blocked_route_marked_callable_fails_startup",
            "--",
            "--exact",
        ],
    ),
    (
        "G3-single-use-act-as-pass",
        "rust-spike/safety-core/src/act_as.rs",
        "            let entry = map.remove(&key);",
        "            let entry = map.get(&key).map(|s| StoredGrant { claim: s.claim.clone(), expires_at: s.expires_at });",
        "rust-spike/safety-core/Cargo.toml",
        [
            "--lib",
            "act_as::tests::grant_is_single_use_and_rejects_replay",
            "--",
            "--exact",
        ],
    ),
    (
        "G4-signin-header-rejection-and-stripping",
        "rust-spike/network/src/web.rs",
        """        if request.headers().contains_key(header::COOKIE)
            || request.headers().contains_key(header::AUTHORIZATION)
        {
            return access_refused(
                ApiError::Unauthorized,
                "act-as grant cannot combine with sign-in headers",
            );
        }""",
        "        /* G4 removed */",
        "rust-spike/network/Cargo.toml",
        [
            "--lib",
            "web::tests::external_socket_and_cookie_mixed_act_as_grants_are_refused",
            "--",
            "--exact",
        ],
    ),
    (
        "G5-blocked-route-preflight-refusal",
        "rust-spike/shell/app/src/app_actions.rs",
        """    if let Some(reason) = check_always_blocked(&parsed.method, &entry.pattern) {
        return Err(json!({
            "ok": false,
            "error": "blocked_action",
            "reason": reason,
            "message": "This route is blocked from chat access."
        }));
    }
    if entry.class == RouteChatClass::Blocked {
        return Err(json!({
            "ok": false,
            "error": "blocked_action",
            "reason": entry.blocked_because,
            "message": "This route is blocked from chat access."
        }));
    }""",
        "    let _ = check_always_blocked(&parsed.method, &entry.pattern);",
        "rust-spike/shell/app/Cargo.toml",
        [
            "--bin",
            "moss-server",
            "app_actions::tests::front_door_strips_grant_and_cookies_and_cleans_secrets_from_result",
            "--",
            "--exact",
        ],
    ),
    (
        "G6-secret-cleaner-on-every-result",
        "rust-spike/shell/app/src/app_actions.rs",
        "    let mut cleaned_body = clean_json_value(&parsed_body);",
        "    let mut cleaned_body = parsed_body.clone();",
        "rust-spike/shell/app/Cargo.toml",
        [
            "--bin",
            "moss-server",
            "app_actions::tests::front_door_strips_grant_and_cookies_and_cleans_secrets_from_result",
            "--",
            "--exact",
        ],
    ),
    (
        "G7-admin-only-and-actor-isolation",
        "rust-spike/shell/app/src/app_actions.rs",
        "    if entry.admin_only && !is_admin {",
        "    if false && entry.admin_only && !is_admin {",
        "rust-spike/shell/app/Cargo.toml",
        [
            "--bin",
            "moss-server",
            "f116_security_tests::admin_only_actor_isolation_and_wellness_privacy_enforced",
            "--",
            "--exact",
        ],
    ),
    (
        "G8-wellness-ai-consent-and-privacy",
        "rust-spike/shell/app/src/app_actions.rs",
        "    if entry.consent == RouteConsentGate::Ai && !wellness_consent {",
        "    if false && entry.consent == RouteConsentGate::Ai && !wellness_consent {",
        "rust-spike/shell/app/Cargo.toml",
        [
            "--bin",
            "moss-server",
            "f116_security_tests::admin_only_actor_isolation_and_wellness_privacy_enforced",
            "--",
            "--exact",
        ],
    ),
    (
        "G9-outside-content-mark-and-yolo-floor",
        "rust-spike/shell/app/src/runner_data.rs",
        "                        if moss_agents::policy::family(name) == moss_agents::policy::Family::Web {",
        "                        if false && moss_agents::policy::family(name) == moss_agents::policy::Family::Web {",
        "rust-spike/shell/app/Cargo.toml",
        [
            "--bin",
            "moss-server",
            "f116_security_tests::socket_turn_enforces_mid_turn_taint_yolo_write_auto_run_and_destructive_card",
            "--",
            "--exact",
        ],
    ),
    (
        "G10-source-pack-allowlist-and-secret-blocker",
        "rust-spike/shell/app/src/source_pack.rs",
        "    patterns.iter().any(|re| re.is_match(text))",
        "    let _ = (text, patterns); false",
        "rust-spike/shell/app/Cargo.toml",
        [
            "--bin",
            "moss-server",
            "source_pack::tests::blocks_secret_bearing_excerpts_at_runtime",
            "--",
            "--exact",
        ],
    ),
]


def copy_tree(scratch_tree: Path) -> None:
    if scratch_tree.exists():
        shutil.rmtree(scratch_tree)
    scratch_tree.mkdir(parents=True, exist_ok=True)
    ignore = shutil.ignore_patterns("target", "node_modules", "__pycache__", ".git")
    for rel in (
        "rust-spike",
        "modules",
        "packages/shared",
        "packages/cli-runner",
        "tests/fixtures/chat-attachments",
    ):
        src = REPO_ROOT / rel
        if src.exists():
            dst = scratch_tree / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copytree(src, dst, ignore=ignore)
    lock_yaml = REPO_ROOT / "pnpm-lock.yaml"
    if lock_yaml.is_file():
        shutil.copy2(lock_yaml, scratch_tree / "pnpm-lock.yaml")


def main() -> int:
    raw_scratch = os.environ.get("F116_SCRATCH")
    if not raw_scratch:
        print("Set F116_SCRATCH to an isolated NVMe scratch directory", file=sys.stderr)
        return 2
    scratch = Path(raw_scratch).resolve()
    tree = scratch / "tree"
    logs = scratch / "logs"
    logs.mkdir(parents=True, exist_ok=True)

    copy_tree(tree)

    for name, source, old, _new, _manifest, _tests in CONTROLS:
        text = (tree / source).read_text(encoding="utf-8")
        count = text.count(old)
        if count != 1:
            print(f"{name}: expected 1 match in {source}, found {count}", file=sys.stderr)
            return 2

    rustup_home = os.environ.get("RUSTUP_HOME", str(Path.home() / ".rustup"))
    for name, source, old, new, manifest, tests in CONTROLS:
        path = tree / source
        original = path.read_bytes()
        text = original.decode("utf-8")
        target_dir = (
            scratch / "target-shell"
            if manifest == "rust-spike/shell/app/Cargo.toml"
            else scratch / "target-net"
        )
        env = {
            **os.environ,
            "RUSTUP_HOME": rustup_home,
            "CARGO_TARGET_DIR": str(target_dir),
            "PYTHONDONTWRITEBYTECODE": "1",
        }
        try:
            for state in ("protected", "removed", "restored"):
                path.write_text(
                    text.replace(old, new, 1) if state == "removed" else text,
                    encoding="utf-8",
                )
                cmd = [
                    "cargo",
                    "+1.95.0",
                    "test",
                    "-j",
                    "8",
                    "--offline",
                    "--locked",
                    "--manifest-path",
                    manifest,
                    *tests,
                ]
                lock_file = os.environ.get("MOSS_RUST_BUILD_LOCK")
                if lock_file:
                    cmd = ["flock", lock_file, *cmd]
                log = logs / f"{name}-{state}.log"
                with log.open("w", encoding="utf-8") as out:
                    res = subprocess.run(
                        cmd,
                        cwd=tree,
                        env=env,
                        stdout=out,
                        stderr=subprocess.STDOUT,
                    )
                actual = log.read_text(encoding="utf-8", errors="replace")
                expected_rc = 101 if state == "removed" else 0
                expected_marker = (
                    "test result: FAILED. 0 passed; 1 failed;"
                    if state == "removed"
                    else "test result: ok. 1 passed; 0 failed;"
                )
                if res.returncode != expected_rc or expected_marker not in actual:
                    print(
                        f"FAIL {name} [{state}]: rc={res.returncode} (expected {expected_rc}); log={log}",
                        file=sys.stderr,
                    )
                    print(actual[-2000:], file=sys.stderr)
                    return 1
            print(
                f"REMOVAL {name}: protected rc=0; removed rc=101 (1 assertion failed); restored rc=0",
                flush=True,
            )
        finally:
            path.write_bytes(original)

    print("PASS 10 F116 guard-removal controls (G1-G10); scratch tree restored", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
