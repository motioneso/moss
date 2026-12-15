use super::*;
use crate::archive::{
    ArchiveWriter, ENTRY_DUMP, ENTRY_END, ENTRY_FILE, ENTRY_MANIFEST, ENTRY_ROLES,
};
use keystore::{custody::MasterKey, recovery::RecoveryKey};
use std::path::PathBuf;

fn plan() -> Plan {
    Plan {
        capacity_bytes: 1 << 30,
        max_schema_version: 9999,
        available_modules: vec![],
        placements: vec![Placement {
            archive_root: "source-vault".into(),
            destination: "vault/private".into(),
        }],
        renames: BTreeMap::new(),
        path_columns: vec![],
        shared_os_user: true,
        default_missing: false,
    }
}

fn fixture(root: &Path, names: &[&str]) -> (PathBuf, Vec<String>) {
    fixture_rows(root, names, json!({}))
}

/// Same archive, with the old database's per-table row inventory given by `rows`.
fn fixture_rows(root: &Path, names: &[&str], rows: Value) -> (PathBuf, Vec<String>) {
    let master = MasterKey::generate();
    let recovery = RecoveryKey::generate();
    let credentials = json!({"kind":"moss-docker-credentials","version":1,"containers":[{"environment":[format!("BETTER_AUTH_SECRET={}",hex::encode(rand::random::<[u8;32]>() ))]}]});
    let bundle = custody::wrap_bundle(&master, &recovery, credentials.to_string().as_bytes());
    let path = root.join("move.mossbak");
    let file = crate::create_private_file(&path).unwrap();
    let mut writer = ArchiveWriter::new(file, "fixture", 0, &master, &bundle).unwrap();
    let record =
        |bytes: &[u8]| json!({"size":bytes.len(),"sha256":hex::encode(Sha256::digest(bytes))});
    for (kind, name, bytes) in [
        (ENTRY_ROLES, "roles.sql", b"CREATE ROLE fixture;".as_slice()),
        (ENTRY_DUMP, "database.dump", b"synthetic dump".as_slice()),
    ] {
        writer.begin_entry(kind, name).unwrap();
        writer.segment(bytes).unwrap();
        writer.end_entry().unwrap();
    }
    let mut files = Vec::new();
    for name in names {
        writer.begin_entry(ENTRY_FILE, name).unwrap();
        writer.segment(b"bytes").unwrap();
        writer.end_entry().unwrap();
        files.push(json!({"path":name,"size":5,"sha256":hex::encode(Sha256::digest(b"bytes"))}));
    }
    let manifest = json!({"kind":"moss-docker-move","version":1,"backupId":"fixture","schemaVersion":"0330",
        "accountsCount":2,"catalog":{"rowDigests":rows,"databaseBytes":1},"modules":[{"module_id":"unported","status":"installed"},{"module_id":"tasks","status":"installed"},{"module_id":"finance","status":"installing"},{"module_id":"workshop","status":"installed"}],"credentialsNotCarried":[{"kind":"cli","reason":"sign in again"}],
        "database":{"roles":record(b"CREATE ROLE fixture;"),"dump":record(b"synthetic dump")},"files":files,
        "mounts":[{"archive":"source-vault","target":"/data/vaults","disposition":"transferred"}]});
    writer.begin_entry(ENTRY_MANIFEST, "manifest.json").unwrap();
    writer.segment(manifest.to_string().as_bytes()).unwrap();
    writer.end_entry().unwrap();
    writer.write_all(&[ENTRY_END]).unwrap();
    writer.finish().unwrap().sync_all().unwrap();
    (
        path,
        recovery.words().iter().map(|w| w.to_string()).collect(),
    )
}

#[test]
fn preflight_reports_case_collisions_before_any_extraction() {
    let root = tempfile::tempdir().unwrap();
    let (archive, words) = fixture(root.path(), &["source-vault/A.md", "source-vault/a.md"]);
    let dest = root.path().join("new");
    let facts = preflight(&archive, &words, &dest, &plan()).unwrap();
    assert_eq!(facts.report["canStage"], false);
    assert!(!facts.report["filenameCollisions"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(facts.report["accounts"], 2);
    assert_eq!(facts.report["modulesNotPorted"][0]["module_id"], "unported");
    assert_eq!(facts.report["unportableCredentials"][0]["kind"], "cli");
    assert!(!dest.exists());
    let mut renamed = plan();
    renamed.renames.insert(
        "source-vault/a.md".into(),
        "vault/private/renamed.md".into(),
    );
    assert_eq!(
        preflight(&archive, &words, &dest, &renamed).unwrap().report["canStage"],
        true
    );
}

#[test]
fn rejects_nonempty_destination_wrong_key_and_late_damage() {
    let root = tempfile::tempdir().unwrap();
    let (archive, words) = fixture(root.path(), &["source-vault/item"]);
    let dest = root.path().join("new");
    fs::create_dir(&dest).unwrap();
    fs::write(dest.join("keep"), b"original").unwrap();
    assert!(matches!(
        preflight(&archive, &words, &dest, &plan()),
        Err(Error::Destination)
    ));
    assert_eq!(fs::read(dest.join("keep")).unwrap(), b"original");
    fs::remove_dir_all(&dest).unwrap();
    let wrong = RecoveryKey::generate()
        .words()
        .iter()
        .map(|w| w.to_string())
        .collect::<Vec<_>>();
    assert!(matches!(
        preflight(&archive, &wrong, &dest, &plan()),
        Err(Error::WrongKey)
    ));
    let mut bytes = fs::read(&archive).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    fs::write(&archive, bytes).unwrap();
    assert!(matches!(
        preflight(&archive, &words, &dest, &plan()),
        Err(Error::Damaged)
    ));
    assert!(!dest.exists());
}

#[test]
fn rejects_capacity_and_path_tricks() {
    let root = tempfile::tempdir().unwrap();
    let (archive, words) = fixture(root.path(), &["source-vault/ok.md"]);
    let dest = root.path().join("new");
    let mut small = plan();
    small.capacity_bytes = 1;
    assert!(matches!(
        preflight(&archive, &words, &dest, &small),
        Err(Error::Capacity)
    ));
    let mut dangerous = plan();
    for trick in [
        "../escape",
        "vault/./x",
        "vault//x",
        "vault/a\\b",
        "vault/a:b",
        "vault/a\0b",
        "",
    ] {
        dangerous
            .renames
            .insert("source-vault/ok.md".into(), trick.into());
        assert!(
            matches!(
                preflight(&archive, &words, &dest, &dangerous),
                Err(Error::Placement)
            ),
            "{trick:?} must refuse"
        );
    }
}

#[test]
fn unicode_names_import_intact_with_matching_digests() {
    let root = tempfile::tempdir().unwrap();
    let names = [
        "source-vault/café.md",
        "source-vault/日本語/メモ.md",
        "source-vault/🙂 plan #1 (draft) & more.md",
        "source-vault/100% [x] {y} ~z @home $5 +1.md",
    ];
    let (archive, words) = fixture(root.path(), &names);
    let dest = root.path().join("new");
    let facts = preflight(&archive, &words, &dest, &plan()).unwrap();
    assert_eq!(facts.report["canStage"], true);
    assert!(facts.report["unportableFilenames"]
        .as_array()
        .unwrap()
        .is_empty());
    for name in names {
        let target = format!("vault/private/{}", &name["source-vault/".len()..]);
        assert_eq!(facts.report["placements"][name], target.as_str());
        // The archive digest check in the scan passed, so the bytes match the manifest.
        assert_eq!(
            facts.scan.manifest["files"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["path"] == name)
                .unwrap()["sha256"],
            hex::encode(Sha256::digest(b"bytes"))
        );
    }
}

#[test]
fn composed_and_decomposed_spellings_and_case_differences_collide() {
    let root = tempfile::tempdir().unwrap();
    let dest = root.path().join("new");
    for pair in [
        ["source-vault/caf\u{e9}.md", "source-vault/cafe\u{301}.md"],
        ["source-vault/Caf\u{c9}.md", "source-vault/caf\u{e9}.md"],
        ["source-vault/Stra\u{df}e.md", "source-vault/STRASSE.md"],
        ["source-vault/\u{c9}/one.md", "source-vault/e\u{301}/two.md"],
    ] {
        let (archive, words) = fixture(root.path(), &pair);
        let facts = preflight(&archive, &words, &dest, &plan()).unwrap();
        assert_eq!(facts.report["canStage"], false, "{pair:?}");
        assert!(
            !facts.report["filenameCollisions"]
                .as_array()
                .unwrap()
                .is_empty(),
            "{pair:?}"
        );
        fs::remove_file(root.path().join("move.mossbak")).unwrap();
    }
}

#[test]
fn names_the_target_cannot_hold_are_listed_with_a_reason() {
    let root = tempfile::tempdir().unwrap();
    // Exceeds both Unix's byte limit and Windows' UTF-16 component limit.
    let long = format!("source-vault/{}.md", "é".repeat(256));
    let (archive, words) = fixture(root.path(), &["source-vault/fine é.md", long.as_str()]);
    let dest = root.path().join("new");
    let report = preflight(&archive, &words, &dest, &plan()).unwrap().report;
    let bad = report["unportableFilenames"].as_array().unwrap();
    assert_eq!(bad.len(), 1);
    assert_eq!(bad[0]["name"], long.as_str());
    assert!(bad[0]["reason"].as_str().unwrap().contains("longer"));
}

#[test]
fn inactive_mount_renames_stay_in_preserved_roots() {
    let manifest =
        json!({"mounts":[{"archive":"source-vault","disposition":"preserved-inactive"}]});
    let mut plan = plan();
    plan.placements[0].destination = "preserved/source".into();
    plan.renames
        .insert("source-vault/item".into(), "vault/active/item".into());
    assert!(matches!(
        plan.place("source-vault/item", &manifest),
        Err(Error::Placement)
    ));
    plan.renames
        .insert("source-vault/item".into(), "preserved/renamed/item".into());
    assert_eq!(
        plan.place("source-vault/item", &manifest).unwrap(),
        "preserved/renamed/item"
    );
}

#[test]
fn native_custody_requires_preserved_source_keys_even_without_envelopes() {
    let keys = [
        "JARVIS_CONNECTOR_SECRET_KEY",
        "JARVIS_AI_SECRET_KEY",
        "BETTER_AUTH_SECRET",
    ];
    let environment: Vec<String> = keys
        .iter()
        .map(|key| format!("{key}={}", hex::encode(rand::random::<[u8; 32]>())))
        .collect();
    let bundle = |environment: Vec<String>| json!({"containers":[{"environment":environment}]});
    let payload = credentials::native_payload(&bundle(environment.clone())).unwrap();
    for (index, field) in ["connector_key", "ai_key", "auth_secret"]
        .iter()
        .enumerate()
    {
        assert_eq!(
            payload[*field],
            environment[index].split_once('=').unwrap().1
        );
        let mut missing = environment.clone();
        missing.remove(index);
        assert!(matches!(
            credentials::native_payload(&bundle(missing)),
            Err(Error::Credentials)
        ));
        let mut empty = environment.clone();
        empty[index] = format!("{}=", keys[index]);
        assert!(matches!(
            credentials::native_payload(&bundle(empty)),
            Err(Error::Credentials)
        ));
    }
}

#[test]
fn native_custody_carries_the_ai_key_id_and_retired_keys() {
    let secret = || hex::encode(rand::random::<[u8; 32]>());
    let retired = json!({"v1": secret(), "v0": secret()}).to_string();
    let env = |extra: Vec<String>| {
        let mut all = vec![
            format!("JARVIS_CONNECTOR_SECRET_KEY={}", secret()),
            format!("JARVIS_AI_SECRET_KEY={}", secret()),
            format!("BETTER_AUTH_SECRET={}", secret()),
        ];
        all.extend(extra);
        json!({"containers":[{"environment":all}]})
    };
    let payload = credentials::native_payload(&env(vec![
        "JARVIS_AI_SECRET_KEY_ID=v2".into(),
        format!("JARVIS_AI_SECRET_KEYS={retired}"),
    ]))
    .unwrap();
    assert_eq!(payload["module_ai_key_id"], "v2");
    assert_eq!(payload["module_ai_keys_retired"], retired);
    // No rotation: nothing extra is written.
    let plain = credentials::native_payload(&env(vec![])).unwrap();
    assert!(
        plain.get("module_ai_keys_retired").is_none() && plain.get("module_ai_key_id").is_none()
    );
    // A list the old app would refuse stops the import instead of being dropped.
    for bad in ["{not json", "[\"x\"]", "{\"v1\":\"\"}"] {
        let result =
            credentials::native_payload(&env(vec![format!("JARVIS_AI_SECRET_KEYS={bad}")]));
        assert!(matches!(result, Err(Error::Credentials)), "{bad}");
    }
}

#[test]
fn native_custody_carries_the_connector_key_id_and_retired_keys() {
    let secret = || hex::encode(rand::random::<[u8; 32]>());
    let retired = json!({"v1": secret()}).to_string();
    let env = |extra: Vec<String>| {
        let mut all = vec![
            format!("JARVIS_CONNECTOR_SECRET_KEY={}", secret()),
            format!("JARVIS_AI_SECRET_KEY={}", secret()),
            format!("BETTER_AUTH_SECRET={}", secret()),
        ];
        all.extend(extra);
        json!({"containers":[{"environment":all}]})
    };
    let payload = credentials::native_payload(&env(vec![
        "JARVIS_CONNECTOR_SECRET_KEY_ID=v2".into(),
        format!("JARVIS_CONNECTOR_SECRET_KEYS={retired}"),
    ]))
    .unwrap();
    assert_eq!(payload["module_connector_key_id"], "v2");
    assert_eq!(payload["module_connector_keys_retired"], retired);
    let plain = credentials::native_payload(&env(vec![])).unwrap();
    assert!(plain.get("module_connector_keys_retired").is_none());
    for bad in ["{not json", "[\"x\"]", "{\"v1\":\"\"}"] {
        let result =
            credentials::native_payload(&env(vec![format!("JARVIS_CONNECTOR_SECRET_KEYS={bad}")]));
        assert!(matches!(result, Err(Error::Credentials)), "{bad}");
    }
}

#[test]
fn credentials_require_retired_and_nested_family_keys() {
    use portability::secrets::{resolve_keyring, seal_family_setting, JsonSecretCipher};
    let current = hex::encode(rand::random::<[u8; 32]>());
    let retired = hex::encode(rand::random::<[u8; 32]>());
    let env: portability::secrets::Env = [
        ("NODE_ENV".into(), "production".into()),
        ("JARVIS_AI_SECRET_KEY".into(), current.clone()),
        (
            "JARVIS_AI_SECRET_KEYS".into(),
            json!({"old":retired}).to_string(),
        ),
    ]
    .into();
    let master = JsonSecretCipher::new(
        resolve_keyring(
            "JARVIS_AI_SECRET_KEY",
            "JARVIS_AI_SECRET_KEY_ID",
            "JARVIS_AI_SECRET_KEYS",
            "",
            &env,
        )
        .unwrap(),
        "fixture",
    );
    let family = seal_family_setting("family", &rand::random(), &[], &master);
    let ring = portability::secrets::family_keyring_from_setting(&family, &master).unwrap();
    let cipher = JsonSecretCipher::new(ring, "family");
    let nested = cipher.encrypt_json(
        json!({"token":hex::encode(rand::random::<[u8;32]>())})
            .as_object()
            .unwrap(),
    );
    let bundle = json!({"containers":[{"environment":env.iter().map(|(k,v)|format!("{k}={v}")).collect::<Vec<_>>()}]});
    let mut audit = credentials::Audit::new(&bundle).unwrap();
    audit.collect(&json!([nested, family])).unwrap();
    audit.finish().unwrap();
    assert_eq!(audit.count, 2);
    let mut bad = credentials::Audit::new(&json!({"containers":[{"environment":[]}]})).unwrap();
    bad.collect(&family).unwrap();
    assert!(matches!(bad.finish(), Err(Error::Credentials)));
}

fn staged(root: &Path) -> (PathBuf, String) {
    let dest = root.join("new");
    fs::create_dir(&dest).unwrap();
    fs::write(
        dest.join(portability::update_fence::FILE),
        b"awaiting approval",
    )
    .unwrap();
    let report = json!({"kind":"moss-docker-import-reconciliation","version":1,"generation":"fixture-generation","sourceFence":{},
        "preflight":{"placements":{}},"verified":{"fileHashes":{}}});
    let hash = digest(&report);
    write_json(&dest.join(REPORT), &report).unwrap();
    write_json(
        &dest.join(STATE),
        &json!({"state":"awaiting-approval","reportDigest":hash}),
    )
    .unwrap();
    (dest, hash)
}

#[test]
fn leaving_without_approval_keeps_every_consumer_fenced_and_approval_starts_once() {
    let root = tempfile::tempdir().unwrap();
    let (dest, hash) = staged(root.path());
    assert!(portability::update_fence::consumer(&dest).is_err());
    assert!(activate(&dest, &hash, false, |_| Ok(()), |_| panic!("no approval")).is_err());
    assert!(activate(&dest, "stale", true, |_| Ok(()), |_| panic!("stale report")).is_err());
    assert!(matches!(
        activate(
            &dest,
            &hash,
            true,
            |_| Err("source restarted".into()),
            |_| panic!("unfenced source")
        ),
        Err(Error::SourceFence)
    ));
    assert!(portability::update_fence::consumer(&dest).is_err());
    assert_eq!(
        activate(
            &dest,
            &hash,
            true,
            |_| Ok(()),
            |_| {
                let _consumer = portability::update_fence::consumer(&dest).unwrap();
                Ok(())
            }
        )
        .unwrap()["started"],
        true
    );
    assert_eq!(
        activate(
            &dest,
            &hash,
            true,
            |_| panic!("repeat source check"),
            |_| panic!("second worker set")
        )
        .unwrap()["started"],
        false
    );
}

#[test]
fn uncertain_activation_cannot_be_retried() {
    let root = tempfile::tempdir().unwrap();
    let (dest, hash) = staged(root.path());
    assert!(matches!(
        activate(&dest, &hash, true, |_| Ok(()), |_| Err("uncertain".into())),
        Err(Error::Activation)
    ));
    assert!(portability::update_fence::consumer(&dest).is_err());
    assert!(matches!(
        activate(
            &dest,
            &hash,
            true,
            |_| Ok(()),
            |_| panic!("repeated uncertain start")
        ),
        Err(Error::Activation)
    ));
}

#[test]
fn unchosen_roots_take_their_default_only_when_defaults_are_allowed() {
    let transferred = json!({"archive":"extra","disposition":"transferred"});
    let inactive = json!({"archive":"cache","disposition":"preserved-inactive"});
    let mut plan = plan();
    plan.placements.clear();
    // Control: without the default flag a missing placement is a placement error.
    assert!(matches!(
        plan.destination_of("extra", &transferred),
        Err(Error::Placement)
    ));
    plan.default_missing = true;
    assert_eq!(
        plan.destination_of("extra", &transferred).unwrap(),
        "vault/extra"
    );
    assert_eq!(
        plan.destination_of("vault", &json!({"archive":"vault"}))
            .unwrap(),
        "vault/private"
    );
    assert_eq!(
        plan.destination_of("cache", &inactive).unwrap(),
        "preserved/cache"
    );
}

#[test]
fn an_owner_choice_beats_the_default_and_two_choices_for_one_root_are_refused() {
    let mount = json!({"archive":"extra","disposition":"transferred"});
    let mut plan = plan();
    plan.default_missing = true;
    plan.placements = vec![Placement {
        archive_root: "extra".into(),
        destination: "vault/Archive".into(),
    }];
    assert_eq!(
        plan.destination_of("extra", &mount).unwrap(),
        "vault/Archive"
    );
    plan.placements.push(Placement {
        archive_root: "extra".into(),
        destination: "vault/Other".into(),
    });
    assert!(matches!(
        plan.destination_of("extra", &mount),
        Err(Error::Placement)
    ));
}

/// Driven by the phase 8 VM runner against a real fence receipt. Ignored in ordinary runs.
/// `PHASE8_RECEIPT` names the receipt and `PHASE8_EXPECT` is `refuse` or `activate`.
#[test]
#[ignore]
fn phase8_activation_uses_the_live_one_writer_check() {
    let receipt: Value =
        serde_json::from_slice(&fs::read(std::env::var("PHASE8_RECEIPT").unwrap()).unwrap())
            .unwrap();
    let root = tempfile::tempdir().unwrap();
    let (dest, _) = staged(root.path());
    // Same report as `staged`, but carrying the real receipt as its source fence.
    let report = json!({"kind":"moss-docker-import-reconciliation","version":1,"generation":"fixture-generation","sourceFence":receipt,
        "preflight":{"placements":{}},"verified":{"fileHashes":{}}});
    let hash = digest(&report);
    fs::remove_file(dest.join(REPORT)).unwrap();
    fs::remove_file(dest.join(STATE)).unwrap();
    write_json(&dest.join(REPORT), &report).unwrap();
    write_json(
        &dest.join(STATE),
        &json!({"state":"awaiting-approval","reportDigest":hash}),
    )
    .unwrap();
    let started = std::cell::Cell::new(false);
    let result = activate(&dest, &hash, true, crate::docker::check_fence, |_| {
        started.set(true);
        Ok(())
    });
    let state = reconciliation(&dest).unwrap()["state"].clone();
    match std::env::var("PHASE8_EXPECT").unwrap().as_str() {
        "refuse" => {
            assert!(matches!(result, Err(Error::SourceFence)));
            assert!(!started.get());
            assert_eq!(state, "awaiting-approval");
            println!("PHASE8 refused: state stays awaiting-approval, no worker start");
        }
        _ => {
            assert_eq!(result.unwrap()["started"], true);
            assert!(started.get());
            println!("PHASE8 activated");
        }
    }
}

mod big_json {
    use super::*;
    use portability::secrets::{resolve_keyring, JsonSecretCipher};
    use std::io::Write;

    #[cfg(target_os = "linux")]
    const LARGE: u64 = 69 * 1024 * 1024;

    fn key_env() -> portability::secrets::Env {
        [
            ("NODE_ENV".into(), "production".into()),
            (
                "JARVIS_AI_SECRET_KEY".into(),
                hex::encode(rand::random::<[u8; 32]>()),
            ),
        ]
        .into()
    }

    fn bundle(env: &portability::secrets::Env) -> Value {
        json!({"containers":[{"environment":env.iter().map(|(k,v)|format!("{k}={v}")).collect::<Vec<_>>()}]})
    }

    fn cipher(env: &portability::secrets::Env) -> JsonSecretCipher {
        let ring = resolve_keyring(
            "JARVIS_AI_SECRET_KEY",
            "JARVIS_AI_SECRET_KEY_ID",
            "JARVIS_AI_SECRET_KEYS",
            "",
            env,
        )
        .unwrap();
        JsonSecretCipher::new(ring, "fixture")
    }

    /// Writes an array of note-like records until the file passes `target` bytes.
    /// `extra` entries land in the middle and the end of the array.
    fn write_big(path: &Path, target: u64, extra: &[Value]) -> (u64, String) {
        let mut out = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        out.write_all(b"[").unwrap();
        let mut n = 0u64;
        let mut written = 1u64;
        let mut extras = extra.iter();
        while written < target {
            let record = json!({"id":n,"title":format!("note {n}"),"tags":["a","b",{"deep":[1,2,{"x":null}]}],
                "body":"lorem ipsum dolor sit amet ".repeat(30),"nested":"{\"not\":\"an envelope\"}"})
            .to_string();
            let mut piece = if n == 0 { String::new() } else { ",".into() };
            piece += &record;
            if n == 2000 || written > target - 200_000 {
                if let Some(e) = extras.next() {
                    piece += &format!(",{e}");
                }
            }
            out.write_all(piece.as_bytes()).unwrap();
            written += piece.len() as u64;
            n += 1;
        }
        for e in extras {
            out.write_all(format!(",{e}").as_bytes()).unwrap();
        }
        out.write_all(b"]").unwrap();
        out.flush().unwrap();
        drop(out);
        let bytes = std::fs::metadata(path).unwrap().len();
        (bytes, file_digest(path))
    }

    fn file_digest(path: &Path) -> String {
        let mut hash = Sha256::new();
        std::io::copy(&mut std::fs::File::open(path).unwrap(), &mut hash).unwrap();
        hex::encode(hash.finalize())
    }

    #[cfg(target_os = "linux")]
    fn peak_kib() -> u64 {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        status
            .lines()
            .find_map(|l| l.strip_prefix("VmHWM:"))
            .and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
            .unwrap()
    }

    fn outcome(audit: &mut credentials::Audit) -> Result<usize, Error> {
        audit.finish().map(|_| audit.count)
    }

    /// Streaming and whole-document audits must agree on every shape the old path saw.
    #[test]
    fn streaming_audit_matches_the_whole_document_audit() {
        let env = key_env();
        let sealed = cipher(&env).encrypt_json(json!({"token":"t"}).as_object().unwrap());
        let foreign = cipher(&key_env()).encrypt_json(json!({"token":"u"}).as_object().unwrap());
        let loose = json!({"ciphertext":"a","iv":"b","tag":"c"});
        let deep = |n: usize| "[".repeat(n) + &"]".repeat(n);
        let docs: Vec<String> = vec![
            "{}".into(),
            "[1,2,3]".into(),
            "7".into(),
            sealed.to_string(),
            foreign.to_string(),
            loose.to_string(),
            json!([{"a":[sealed.clone(), {"b":foreign.clone()}]}]).to_string(),
            json!({"embedded":json!([sealed.clone()]).to_string()}).to_string(),
            json!({"embedded":json!({"x":foreign.clone()}).to_string()}).to_string(),
            json!({"embedded":"{ not json"}).to_string(),
            // an envelope's own children are not walked
            json!({"algorithm":"aes-256-gcm","inner":foreign.clone()}).to_string(),
            json!({"algorithm":"aes-256-gcm","keyId":{"x":1},"iv":"a","tag":"b","ciphertext":"c"})
                .to_string(),
            json!({"k":1,"k":2,"nested":{"k":sealed.clone()}}).to_string(),
            deep(64),
            deep(65),
            deep(128),
            deep(200),
            format!("{{\"a\":{}}}", deep(70)),
            "[1,2".into(),
            "{\"a\":}".into(),
            format!("{} trailing", sealed),
            format!("{}{}", sealed, foreign),
            json!([sealed.clone(), foreign.clone()]).to_string(),
        ];
        for doc in docs {
            let mut whole = credentials::Audit::new(&bundle(&env)).unwrap();
            let mut stream = credentials::Audit::new(&bundle(&env)).unwrap();
            let a = match serde_json::from_str::<Value>(&doc) {
                Ok(v) => whole.collect(&v).and_then(|_| outcome(&mut whole)),
                Err(_) => outcome(&mut whole),
            };
            let b = stream
                .collect_reader(doc.as_bytes())
                .and_then(|_| outcome(&mut stream));
            let show = |r: &Result<usize, Error>| match r {
                Ok(n) => format!("ok {n}"),
                Err(e) => format!("{e:?}"),
            };
            assert_eq!(show(&a), show(&b), "{}", &doc[..doc.len().min(80)]);
        }
    }

    #[test]
    fn large_json_files_are_audited_not_refused() {
        let env = key_env();
        let sealed = cipher(&env).encrypt_json(json!({"token":"t"}).as_object().unwrap());
        let foreign = cipher(&key_env()).encrypt_json(json!({"token":"u"}).as_object().unwrap());
        let dir = tempfile::tempdir().unwrap();

        // No credentials: carried, counted as nothing.
        let clean = dir.path().join("clean.json");
        let (size, _) = write_big(&clean, 17 * 1024 * 1024, &[]);
        assert!(size > archive::METADATA_LIMIT);
        let mut audit = credentials::Audit::new(&bundle(&env)).unwrap();
        database::audit_file(&clean, size, &mut audit).unwrap();
        assert_eq!(outcome(&mut audit).unwrap(), 0);

        // A readable credential deep in the file is found and opened.
        let held = dir.path().join("held.json");
        let (size, _) = write_big(&held, 17 * 1024 * 1024, &[sealed]);
        let mut audit = credentials::Audit::new(&bundle(&env)).unwrap();
        database::audit_file(&held, size, &mut audit).unwrap();
        assert_eq!(outcome(&mut audit).unwrap(), 1);

        // A credential the carried keys cannot open still stops the import.
        let lost = dir.path().join("lost.json");
        let (size, _) = write_big(&lost, 17 * 1024 * 1024, std::slice::from_ref(&foreign));
        let mut audit = credentials::Audit::new(&bundle(&env)).unwrap();
        database::audit_file(&lost, size, &mut audit).unwrap();
        assert!(matches!(outcome(&mut audit), Err(Error::Credentials)));

        // A large file that is not JSON is skipped, as a small one is.
        let junk = dir.path().join("junk.json");
        let mut text = vec![b'x'; 17 * 1024 * 1024];
        text.extend_from_slice(foreign.to_string().as_bytes());
        std::fs::write(&junk, &text).unwrap();
        let mut audit = credentials::Audit::new(&bundle(&env)).unwrap();
        database::audit_file(&junk, text.len() as u64, &mut audit).unwrap();
        assert_eq!(outcome(&mut audit).unwrap(), 0);

        // Other large files are not audited, as before.
        let blob = dir.path().join("blob.bin");
        std::fs::copy(&lost, &blob).unwrap();
        let mut audit = credentials::Audit::new(&bundle(&env)).unwrap();
        database::audit_file(&blob, size, &mut audit).unwrap();
        assert_eq!(outcome(&mut audit).unwrap(), 0);
    }

    /// Linux's /proc peak-memory probe runs in its own process. The portable
    /// large_json_files_are_audited_not_refused test exercises the audit on every OS.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_69_mib_json_file_audits_in_bounded_memory() {
        if std::env::var("BIGJSON_CHILD").is_err() {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "import::tests::big_json::a_69_mib_json_file_audits_in_bounded_memory",
                    "--nocapture",
                ])
                .env("BIGJSON_CHILD", "1")
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success(),
                "{text}{}",
                String::from_utf8_lossy(&out.stderr)
            );
            for line in text.lines().filter(|l| l.starts_with("BIGJSON")) {
                println!("{line}");
            }
            return;
        }
        let env = key_env();
        let sealed = cipher(&env).encrypt_json(json!({"token":"t"}).as_object().unwrap());
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        let (size, digest) = write_big(&path, LARGE, &[sealed]);
        assert!(size >= LARGE);
        let mut audit = credentials::Audit::new(&bundle(&env)).unwrap();
        let before = peak_kib();
        database::audit_file(&path, size, &mut audit).unwrap();
        let after = peak_kib();
        assert_eq!(outcome(&mut audit).unwrap(), 1);
        // The file is untouched and still matches its digest.
        assert_eq!(file_digest(&path), digest);
        println!(
            "BIGJSON file {} MiB, peak before {} MiB, after {} MiB, growth {} MiB",
            size >> 20,
            before >> 10,
            after >> 10,
            (after - before) >> 10
        );
        assert!(
            after - before < 16 * 1024,
            "audit grew peak memory by {} KiB",
            after - before
        );
    }
}

/// Modules the shipped list carries come over active when the old app had them installed.
/// Workshop is listed as not carried, and a module still installing is neither active nor lost.
#[test]
fn carried_modules_come_over_active_and_workshop_is_listed_not_carried() {
    let root = tempfile::tempdir().unwrap();
    let (archive, words) = fixture(root.path(), &["source-vault/a"]);
    let mut carried = plan();
    carried.available_modules = ported_modules();
    let facts = preflight(&archive, &words, &root.path().join("new"), &carried).unwrap();
    assert_eq!(facts.report["modulesActive"], json!(["tasks"]));
    let missing: Vec<_> = facts.report["modulesNotPorted"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["module_id"].as_str().unwrap())
        .collect();
    assert!(missing.contains(&"workshop") && missing.contains(&"unported"));
    assert!(!missing.contains(&"tasks"));
}

/// Needs a throwaway Postgres named by `JS541_PG_URL`. Ignored in ordinary runs.
/// Builds the two old session tables, runs the import's session step, and then looks tokens
/// up with the same queries the sign-in code uses.
#[test]
#[ignore]
fn carried_sessions_end_and_no_lookup_finds_them() {
    let url = std::env::var("JS541_PG_URL").unwrap();
    let mut db = postgres::Client::connect(&url, postgres::NoTls).unwrap();
    db.batch_execute(
        "DROP SCHEMA IF EXISTS app CASCADE; CREATE SCHEMA app;
         CREATE TABLE app.users(id uuid PRIMARY KEY);
         CREATE TABLE app.better_auth_sessions(id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
           expires_at timestamptz NOT NULL, token text NOT NULL UNIQUE, user_id uuid NOT NULL REFERENCES app.users(id));
         CREATE TABLE app.auth_sessions(id uuid PRIMARY KEY, user_id uuid NOT NULL REFERENCES app.users(id),
           expires_at timestamptz NOT NULL);
         CREATE TABLE app.companion_devices(id uuid PRIMARY KEY, token text);
         INSERT INTO app.users VALUES ('14da8cd7-d1ef-4d4a-a7a0-595ace14f001');
         INSERT INTO app.better_auth_sessions(expires_at,token,user_id)
           VALUES (now()+interval '1 day','old-cookie','14da8cd7-d1ef-4d4a-a7a0-595ace14f001');
         INSERT INTO app.auth_sessions VALUES ('34da8cd7-d1ef-4d4a-a7a0-595ace14f001','14da8cd7-d1ef-4d4a-a7a0-595ace14f001',now()+interval '1 day');
         INSERT INTO app.companion_devices VALUES ('44da8cd7-d1ef-4d4a-a7a0-595ace14f001','device-token');",
    )
    .unwrap();
    let cookie = "SELECT count(*) FROM app.better_auth_sessions WHERE token = 'old-cookie' AND expires_at > now()";
    let bearer = "SELECT count(*) FROM app.auth_sessions WHERE id = '34da8cd7-d1ef-4d4a-a7a0-595ace14f001' AND expires_at > now()";
    let count = |db: &mut postgres::Client, q: &str| db.query_one(q, &[]).unwrap().get::<_, i64>(0);
    assert_eq!(
        (count(&mut db, cookie), count(&mut db, bearer)),
        (1, 1),
        "tokens sign in before the step"
    );

    assert_eq!(database::end_carried_sessions(&mut db).unwrap(), 2);

    assert_eq!(
        (count(&mut db, cookie), count(&mut db, bearer)),
        (0, 0),
        "tokens are refused after"
    );
    assert_eq!(
        count(&mut db, "SELECT count(*) FROM app.companion_devices"),
        1,
        "device tokens are not revoked"
    );
    assert_eq!(
        count(&mut db, "SELECT count(*) FROM app.users"),
        1,
        "accounts stay"
    );
}

/// Built-in features of the old app were never in its install list. They come over active
/// when their old tables hold rows, and only then.
#[test]
fn built_in_features_with_rows_come_over_active_and_empty_ones_do_not() {
    let root = tempfile::tempdir().unwrap();
    let rows = json!({
        "app.meeting_records":{"rows":3,"sha256":"x"},
        "app.meeting_capture_links":{"rows":0,"sha256":"x"},
        "app.medications":{"rows":2,"sha256":"x"},
        "app.sports_follows":{"rows":0,"sha256":"x"},
        "app.news_prefs":{"rows":1,"sha256":"x"},
        "app.tasks":{"rows":9,"sha256":"x"},
        "app.food_items":{"rows":4,"sha256":"x"},
        "app.job_search_postings":{"rows":4,"sha256":"x"}
    });
    let (archive, words) = fixture_rows(root.path(), &["source-vault/a"], rows);
    let mut carried = plan();
    carried.available_modules = ported_modules();
    let facts = preflight(&archive, &words, &root.path().join("new"), &carried).unwrap();
    // Food and Job Search hold rows but are not built-in features, so they stay off.
    assert_eq!(
        facts.report["modulesActive"],
        json!(["tasks", "meetings", "news", "wellness"])
    );
    assert_eq!(
        facts.report["modulesTurnedOn"],
        json!(["meetings", "news", "wellness"])
    );
}

/// A module the old app already listed as installed is not reported as newly turned on.
#[test]
fn an_installed_module_is_not_listed_twice() {
    let root = tempfile::tempdir().unwrap();
    let rows = json!({"app.tasks":{"rows":9,"sha256":"x"}});
    let (archive, words) = fixture_rows(root.path(), &["source-vault/a"], rows);
    let mut carried = plan();
    carried.available_modules = ported_modules();
    let facts = preflight(&archive, &words, &root.path().join("new"), &carried).unwrap();
    assert_eq!(facts.report["modulesActive"], json!(["tasks"]));
    assert_eq!(facts.report["modulesTurnedOn"], json!([]));
}
