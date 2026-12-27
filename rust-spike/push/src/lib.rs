//! Web push sending: the VAPID signature (RFC 8292) and the encrypted body (RFC 8291,
//! aes128gcm). It matches what the old `web-push` library produced, so a subscription made
//! before the move keeps working under the same signing key.
//!
//! This crate holds no database or network code. The caller decrypts the stored key and
//! subscription, calls [`request`], and sends the result.

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use ring::{
    aead, agreement, hkdf,
    rand::{SecureRandom, SystemRandom},
    signature,
};
use url::Url;

/// What the push service needs to receive: where to post and what to send.
#[derive(Debug)]
pub struct Request {
    pub url: Url,
    pub authorization: String,
    pub body: Vec<u8>,
}

pub struct Subscription {
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

/// The instance's single VAPID key pair, both halves base64url as the old app stored them.
pub struct Vapid {
    pub public_key: String,
    pub private_key: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Endpoint,
    Keys,
    Crypto,
}

/// A destination host that production sends refuse: IP literals, single-label and local names.
const PRIVATE_SUFFIXES: [&str; 6] = [
    ".localhost",
    ".local",
    ".internal",
    ".home.arpa",
    ".lan",
    ".arpa",
];

/// Accepts only public https endpoints, the same rule the old delivery worker applied.
pub fn check_endpoint(endpoint: &str) -> Result<Url, Refused> {
    let url = Url::parse(endpoint).map_err(|_| Refused::Endpoint)?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || endpoint.len() > 2048
    {
        return Err(Refused::Endpoint);
    }
    let host = url
        .host_str()
        .ok_or(Refused::Endpoint)?
        .to_ascii_lowercase();
    let host = host.trim_end_matches('.');
    let private = host.is_empty()
        || host.parse::<std::net::IpAddr>().is_ok()
        || host.starts_with('[')
        || !host.contains('.')
        || PRIVATE_SUFFIXES.iter().any(|s| host.ends_with(s));
    if private {
        return Err(Refused::Endpoint);
    }
    Ok(url)
}

fn sign_jwt(vapid: &Vapid, audience: &str, subject: &str, expires: u64) -> Result<String, Refused> {
    let private = B64.decode(&vapid.private_key).map_err(|_| Refused::Keys)?;
    let public = B64.decode(&vapid.public_key).map_err(|_| Refused::Keys)?;
    let rng = SystemRandom::new();
    let pair = signature::EcdsaKeyPair::from_private_key_and_public_key(
        &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
        &private,
        &public,
        &rng,
    )
    .map_err(|_| Refused::Keys)?;
    let header = B64.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
    let claims = B64
        .encode(serde_json::json!({"aud": audience, "exp": expires, "sub": subject}).to_string());
    let signing_input = format!("{header}.{claims}");
    let signed = pair
        .sign(&rng, signing_input.as_bytes())
        .map_err(|_| Refused::Crypto)?;
    Ok(format!("{signing_input}.{}", B64.encode(signed.as_ref())))
}

struct Len(usize);
impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand(prk: &hkdf::Prk, info: &[&[u8]], out: &mut [u8]) -> Result<(), Refused> {
    prk.expand(info, Len(out.len()))
        .and_then(|o| o.fill(out))
        .map_err(|_| Refused::Crypto)
}

/// RFC 8291 aes128gcm body for one message, with a record size that holds it.
pub fn encrypt(sub: &Subscription, message: &[u8]) -> Result<Vec<u8>, Refused> {
    let ua_public = B64.decode(&sub.p256dh).map_err(|_| Refused::Keys)?;
    let auth = B64.decode(&sub.auth).map_err(|_| Refused::Keys)?;
    if ua_public.len() != 65 || ua_public[0] != 4 || auth.len() != 16 || message.len() > 3000 {
        return Err(Refused::Keys);
    }
    let rng = SystemRandom::new();
    let ours = agreement::EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng)
        .map_err(|_| Refused::Crypto)?;
    let our_public = ours.compute_public_key().map_err(|_| Refused::Crypto)?;
    let shared = agreement::agree_ephemeral(
        ours,
        &agreement::UnparsedPublicKey::new(&agreement::ECDH_P256, &ua_public),
        |s| s.to_vec(),
    )
    .map_err(|_| Refused::Keys)?;

    let mut ikm = [0u8; 32];
    let first = hkdf::Salt::new(hkdf::HKDF_SHA256, &auth).extract(&shared);
    expand(
        &first,
        &[b"WebPush: info\0", &ua_public, our_public.as_ref()],
        &mut ikm,
    )?;

    let mut salt = [0u8; 16];
    rng.fill(&mut salt).map_err(|_| Refused::Crypto)?;
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &salt).extract(&ikm);
    let (mut key, mut nonce) = ([0u8; 16], [0u8; 12]);
    expand(&prk, &[b"Content-Encoding: aes128gcm\0"], &mut key)?;
    expand(&prk, &[b"Content-Encoding: nonce\0"], &mut nonce)?;

    let mut record = message.to_vec();
    record.push(2); // last-record delimiter, no padding
    let sealing = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_128_GCM, &key).map_err(|_| Refused::Crypto)?,
    );
    sealing
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::empty(),
            &mut record,
        )
        .map_err(|_| Refused::Crypto)?;

    let mut body = Vec::with_capacity(86 + record.len());
    body.extend_from_slice(&salt);
    body.extend_from_slice(&4096u32.to_be_bytes());
    body.push(65);
    body.extend_from_slice(our_public.as_ref());
    body.extend_from_slice(&record);
    Ok(body)
}

/// Builds the signed, encrypted request for one subscription. `now` is unix seconds.
pub fn request(
    vapid: &Vapid,
    subject: &str,
    sub: &Subscription,
    message: &[u8],
    now: u64,
) -> Result<Request, Refused> {
    let url = check_endpoint(&sub.endpoint)?;
    let audience = url.origin().ascii_serialization();
    let jwt = sign_jwt(vapid, &audience, subject, now + 12 * 3600)?;
    Ok(Request {
        authorization: format!("vapid t={jwt}, k={}", vapid.public_key),
        body: encrypt(sub, message)?,
        url,
    })
}

#[cfg(test)]
mod tests;
