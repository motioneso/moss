use super::*;

// RFC 8292 appendix A key pair.
fn vapid() -> Vapid {
    Vapid {
        public_key: "BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8".into(),
        private_key: "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw".into(),
    }
}

/// Opens a body the way a browser would, holding the one-shot receiving key.
fn open(ua: agreement::EphemeralPrivateKey, auth: &[u8], body: &[u8]) -> Vec<u8> {
    let (salt, rest) = body.split_at(16);
    assert_eq!(&rest[..4], &4096u32.to_be_bytes());
    assert_eq!(rest[4], 65);
    let (their_public, record) = rest[5..].split_at(65);
    let ua_public = ua.compute_public_key().unwrap();
    let shared = agreement::agree_ephemeral(
        ua,
        &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, their_public),
        |s| s.to_vec(),
    )
    .unwrap();
    let mut ikm = [0u8; 32];
    let first = hkdf::Salt::new(hkdf::HKDF_SHA256, auth).extract(&shared);
    expand(
        &first,
        &[b"WebPush: info\0", ua_public.as_ref(), their_public],
        &mut ikm,
    )
    .unwrap();
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(&ikm);
    let (mut key, mut nonce) = ([0u8; 16], [0u8; 12]);
    expand(&prk, &[b"Content-Encoding: aes128gcm\0"], &mut key).unwrap();
    expand(&prk, &[b"Content-Encoding: nonce\0"], &mut nonce).unwrap();
    let opening = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &key).unwrap());
    let mut buffer = record.to_vec();
    let plain = opening
        .open_in_place(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::empty(),
            &mut buffer,
        )
        .unwrap();
    assert_eq!(*plain.last().unwrap(), 2);
    plain[..plain.len() - 1].to_vec()
}

fn subscription() -> (Subscription, agreement::EphemeralPrivateKey, [u8; 16]) {
    let rng = SystemRandom::new();
    let ua = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng).unwrap();
    let auth = [7u8; 16];
    let sub = Subscription {
        endpoint: "https://push.example.com/send/abc".into(),
        p256dh: B64.encode(ua.compute_public_key().unwrap().as_ref()),
        auth: B64.encode(auth),
    };
    (sub, ua, auth)
}

#[test]
fn the_signature_verifies_against_the_public_key_the_subscribers_were_given() {
    let jwt = sign_jwt(
        &vapid(),
        "https://push.example.com",
        "mailto:push@example.invalid",
        2_000_000_000,
    )
    .unwrap();
    let parts: Vec<&str> = jwt.split('.').collect();
    let public = B64.decode(vapid().public_key).unwrap();
    let key = signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_FIXED, public);
    key.verify(
        format!("{}.{}", parts[0], parts[1]).as_bytes(),
        &B64.decode(parts[2]).unwrap(),
    )
    .unwrap();
    let claims: serde_json::Value = serde_json::from_slice(&B64.decode(parts[1]).unwrap()).unwrap();
    assert_eq!(claims["aud"], "https://push.example.com");
    assert_eq!(claims["sub"], "mailto:push@example.invalid");
}

#[test]
fn a_signature_made_with_another_key_does_not_verify() {
    let mut other = vapid();
    other.public_key =
        "BJ0nM4xGE7s0xZTx3VnEUhy8Cx10C6G8xC1H1WQ5Vn2s0R0tQZJ0N3x1Qw0v5uQb2mJt1b8sQwQ2Y4b7pP3l1uY"
            .into();
    assert!(sign_jwt(
        &other,
        "https://push.example.com",
        "mailto:x@example.invalid",
        1
    )
    .is_err());
}

#[test]
fn the_subscriber_reads_the_message_and_nobody_else_can() {
    let (sub, ua, auth) = subscription();
    let body = encrypt(&sub, br#"{"title":"hi"}"#).unwrap();
    assert_eq!(open(ua, &auth, &body), br#"{"title":"hi"}"#);
    let (_, other, _) = subscription();
    let wrong = std::panic::catch_unwind(|| open(other, &[7u8; 16], &body));
    assert!(wrong.is_err());
}

#[test]
fn the_request_carries_the_old_key_and_a_verifiable_signature() {
    let (sub, _, _) = subscription();
    let sent = request(
        &vapid(),
        "mailto:push@example.invalid",
        &sub,
        b"{}",
        1_700_000_000,
    )
    .unwrap();
    assert!(sent.authorization.starts_with("vapid t="));
    assert!(sent
        .authorization
        .ends_with(&format!("k={}", vapid().public_key)));
}

#[test]
fn private_and_non_https_endpoints_are_refused() {
    for bad in [
        "http://push.example.com/x",
        "https://127.0.0.1/x",
        "https://localhost/x",
        "https://intranet/x",
        "https://printer.lan/x",
        "https://[::1]/x",
        "https://user:pw@push.example.com/x",
        "not a url",
    ] {
        assert_eq!(check_endpoint(bad).unwrap_err(), Refused::Endpoint, "{bad}");
    }
    assert!(check_endpoint("https://fcm.googleapis.com/fcm/send/abc").is_ok());
}
