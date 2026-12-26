use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{Duration, Utc};
use moss_app_update::{
    trust, Artifact, Client, Index, Seen, RELEASE_SIGNING_KEY_ID, RELEASE_SIGNING_PUBLIC_KEY,
};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};

const EXPECTED_APP_KEY_ID: &str = "moss-app-2026";
const EXPECTED_APP_PUBLIC_KEY: &str = "1uBvRhQOhD0JULsL6WkeMvaF5TXiUl4TnL1lXsTPCEY=";
const EXPECTED_APP_RAW_FINGERPRINT: &str =
    "5cee545a5687579fa4e6c1a12a4e2c12af11d163ac26d62f679e9176705b1bb5";
const EXPECTED_APP_SEEN_FINGERPRINT: &str =
    "e71a39417fef92ac973f5ca065d4304aaa5c74a7d6d19c8e143586cf0e156b3f";
const MODULE_REGISTRY_PUBLIC_KEY: &str = "m7/GNptTPDpD5TBbC3AIKWruIb6R8o84JM7WvG11xbM=";

fn sample_index(signing_key: &str) -> Index {
    Index {
        serial: 1,
        expires: Utc::now() + Duration::hours(1),
        signing_key: signing_key.into(),
        artifacts: vec![Artifact {
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            version: "1.0.0".into(),
            url: "https://github.com/motioneso/moss/releases/download/v1.0.0/moss.tar".into(),
            digest: trust::digest(b"release-artifact"),
            size: 16,
            schema_min: 1,
            schema_max: 100,
            notes: String::new(),
        }],
    }
}

#[test]
fn release_client_pins_real_production_app_update_key_and_rejects_test_keys() {
    assert_eq!(RELEASE_SIGNING_KEY_ID, EXPECTED_APP_KEY_ID);
    assert_eq!(RELEASE_SIGNING_PUBLIC_KEY, EXPECTED_APP_PUBLIC_KEY);
    assert_ne!(
        RELEASE_SIGNING_PUBLIC_KEY, MODULE_REGISTRY_PUBLIC_KEY,
        "App update key must remain separate from the module registry key"
    );

    let decoded = STANDARD.decode(RELEASE_SIGNING_PUBLIC_KEY).unwrap();
    assert_eq!(decoded.len(), 32, "Ed25519 public key must be 32 bytes");
    assert_eq!(STANDARD.encode(&decoded), RELEASE_SIGNING_PUBLIC_KEY);
    assert_eq!(trust::digest(&decoded), EXPECTED_APP_RAW_FINGERPRINT);
    assert_eq!(
        trust::digest(RELEASE_SIGNING_PUBLIC_KEY.as_bytes()),
        EXPECTED_APP_SEEN_FINGERPRINT
    );

    let release_client = Client::release(std::env::consts::OS, std::env::consts::ARCH, 42);
    assert_eq!(release_client.key_id, EXPECTED_APP_KEY_ID);
    assert_eq!(release_client.public_key, EXPECTED_APP_PUBLIC_KEY);

    // An old/throwaway test key must be accepted by a test client, and rejected by the release client
    // both under its test key ID and when spoofing the real production key ID.
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let test_key = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
    let test_public = STANDARD.encode(test_key.public_key().as_ref());

    for (key_id, expect_test_client_ok) in [
        ("generated-ci", true),
        ("test-app", true),
        (EXPECTED_APP_KEY_ID, false),
    ] {
        let index = sample_index(key_id);
        let bytes = serde_json::to_vec(&index).unwrap();
        let sig = STANDARD.encode(test_key.sign(&bytes).as_ref());

        let test_client = Client {
            key_id: key_id.into(),
            public_key: test_public.clone(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            schema: 42,
        };
        if expect_test_client_ok {
            assert!(test_client
                .check(&bytes, &sig, &Seen::default(), Utc::now())
                .is_ok());
        }

        let err = release_client
            .check(&bytes, &sig, &Seen::default(), Utc::now())
            .expect_err("release client must reject feed signed by a test key");
        assert!(
            err.to_string().contains("signature does not match"),
            "unexpected error for {key_id}: {err:#}"
        );
    }

    // Even if a test feed uses a matching key fingerprint in `Seen`, the release client rejects it
    // because the public key fingerprint does not match the pinned production key.
    let stale_seen = Seen {
        serial: 1,
        index_digest: trust::digest(b"old"),
        key_fingerprint: trust::digest(test_public.as_bytes()),
    };
    let index = sample_index(EXPECTED_APP_KEY_ID);
    let bytes = serde_json::to_vec(&index).unwrap();
    let sig = STANDARD.encode(test_key.sign(&bytes).as_ref());
    assert!(release_client
        .check(&bytes, &sig, &stale_seen, Utc::now())
        .is_err());
}
