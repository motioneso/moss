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
        "accountsCount":2,"catalog":{"rowDigests":{},"databaseBytes":1},"modules":[{"module_id":"unported","status":"installed"},{"module_id":"tasks","status":"installed"},{"module_id":"finance","status":"installing"},{"module_id":"workshop","status":"installed"}],"credentialsNotCarried":[{"kind":"cli","reason":"sign in again"}],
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
    let long = format!("source-vault/{}.md", "é".repeat(200));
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
    let result = activate(
        &dest,
        &hash,
        true,
        |fence| crate::docker::check_fence(fence),
        |_| {
            started.set(true);
            Ok(())
        },
    );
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
