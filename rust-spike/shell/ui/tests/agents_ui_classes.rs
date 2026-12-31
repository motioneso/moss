use std::collections::BTreeSet;
use std::path::Path;

fn collect_css_classes(dir: &Path, out: &mut BTreeSet<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_css_classes(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("css") {
            let Ok(raw) = std::fs::read_to_string(&path) else {
                continue;
            };
            let bytes = raw.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'.' {
                    let start = i + 1;
                    let mut end = start;
                    while end < bytes.len()
                        && (bytes[end].is_ascii_alphanumeric()
                            || bytes[end] == b'-'
                            || bytes[end] == b'_')
                    {
                        end += 1;
                    }
                    if end > start && bytes[start].is_ascii_alphabetic() {
                        out.insert(raw[start..end].to_owned());
                    }
                    i = end;
                } else {
                    i += 1;
                }
            }
        }
    }
}

fn extract_used_classes(source: &str) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    for attr in ["class=\"", "class:"] {
        for tail in source.split(attr).skip(1) {
            if attr == "class:" {
                if let Some(name) = tail.split('=').next() {
                    let trimmed = name.trim();
                    if !trimmed.is_empty() {
                        used.insert(trimmed.to_owned());
                    }
                }
            } else if let Some(val) = tail.split('"').next() {
                for tok in val.split_whitespace() {
                    if !tok.contains('{') && !tok.contains('}') {
                        used.insert(tok.to_owned());
                    }
                }
            }
        }
    }
    used
}

#[test]
fn agents_phase3_ui_uses_only_defined_design_system_and_agents_classes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut defined = BTreeSet::new();
    collect_css_classes(&root.join("packages/ui/src/styles"), &mut defined);
    collect_css_classes(&root.join("apps/web/src/styles"), &mut defined);

    let sources = [
        ("agent_asks.rs", include_str!("../src/agent_asks.rs")),
        ("agents_pages.rs", include_str!("../src/agents_pages.rs")),
        (
            "agents_artifact.rs",
            include_str!("../src/agents_artifact.rs"),
        ),
        (
            "agents_board_card.rs",
            include_str!("../src/agents_board_card.rs"),
        ),
        (
            "agents_new_task.rs",
            include_str!("../src/agents_new_task.rs"),
        ),
        (
            "agents_send_back.rs",
            include_str!("../src/agents_send_back.rs"),
        ),
        (
            "agents_task_detail.rs",
            include_str!("../src/agents_task_detail.rs"),
        ),
    ];

    let mut undefined = Vec::new();
    for (file, src) in sources {
        for cls in extract_used_classes(src) {
            if (cls.starts_with("jds-") || cls.starts_with("agents-")) && !defined.contains(&cls) {
                undefined.push(format!("{file}: {cls}"));
            }
        }
    }
    assert!(
        undefined.is_empty(),
        "Undefined jds-* or agents-* CSS classes in Phase 3 UI: {undefined:?}"
    );
}
