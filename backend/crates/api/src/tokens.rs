//! Random tokens for email links and fingerprints (design U6).
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngCore;
use sha2::{Digest, Sha256};

/// A new 32-byte random token: the text to email, and the fingerprint to store.
pub fn new_token() -> (String, Vec<u8>) {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let text = URL_SAFE_NO_PAD.encode(bytes);
    let hash = sha256(text.as_bytes());
    (text, hash)
}

/// Checks a token's shape before hashing it: 43 URL-safe characters.
pub fn token_hash(text: &str) -> Option<Vec<u8>> {
    let ok = text.len() == 43
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then(|| sha256(text.as_bytes()))
}

pub fn sha256(data: &[u8]) -> Vec<u8> {
    Sha256::digest(data).to_vec()
}

/// A fingerprint used as a rate-limit or idempotency subject, so raw emails
/// and IP addresses are never stored there.
pub fn subject(kind: &str, value: &str) -> Vec<u8> {
    sha256(format!("{kind}:{value}").as_bytes())
}
