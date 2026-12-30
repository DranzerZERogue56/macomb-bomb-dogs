//! Passwords (Argon2id), authenticator-app codes (TOTP, RFC 6238) and the
//! encryption of authenticator secrets (AES-256-GCM). Design §9.
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use hmac::{Hmac, Mac};
use rand::RngCore;
use subtle::ConstantTimeEq;

/// OWASP's minimum for Argon2id: 19 MiB memory, 2 passes, 1 thread.
fn argon() -> Result<Argon2<'static>, String> {
    let params = Params::new(19 * 1024, 2, 1, None).map_err(|e| e.to_string())?;
    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

/// Slow on purpose (~50 ms). Call only on the blocking pool (design C1).
pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut rand::rngs::OsRng);
    argon()?
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    argon().is_ok_and(|a| a.verify_password(password.as_bytes(), &parsed).is_ok())
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    rand::rngs::OsRng.fill_bytes(&mut b);
    b
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

// ---------- authenticator secrets ----------

pub struct Encrypted {
    pub ciphertext: Vec<u8>,
    pub nonce: [u8; 12],
}

pub fn encrypt(key: &[u8; 32], plain: &[u8]) -> Result<Encrypted, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| e.to_string())?;
    let nonce = random_bytes::<12>();
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce), plain)
        .map_err(|e| e.to_string())?;
    Ok(Encrypted { ciphertext, nonce })
}

pub fn decrypt(key: &[u8; 32], ciphertext: &[u8], nonce: &[u8]) -> Result<Vec<u8>, String> {
    if nonce.len() != 12 {
        return Err("bad nonce".into());
    }
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|e| e.to_string())?;
    cipher
        .decrypt(Nonce::from_slice(nonce), ciphertext)
        .map_err(|e| e.to_string())
}

// ---------- TOTP (RFC 6238: SHA-1, 30 s steps, 6 digits) ----------

pub const STEP_SECS: u64 = 30;

pub fn totp_at_step(secret: &[u8], step: u64) -> Result<u32, String> {
    let mut mac = <Hmac<sha1::Sha1> as Mac>::new_from_slice(secret).map_err(|e| e.to_string())?;
    mac.update(&step.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = usize::from(digest.last().copied().unwrap_or(0) & 0x0f);
    let slice = digest
        .get(offset..offset.saturating_add(4))
        .ok_or("short digest")?;
    let mut word = [0u8; 4];
    word.copy_from_slice(slice);
    let value = u32::from_be_bytes(word) & 0x7fff_ffff;
    Ok(value % 1_000_000)
}

/// Checks a 6-digit code against the current step and one step either side
/// (phone clocks drift). Returns the matching step, so the caller can refuse
/// any step already used (no code works twice).
pub fn totp_check(secret: &[u8], code: &str, unix_now: u64) -> Option<u64> {
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let wanted: u32 = code.parse().ok()?;
    let now = unix_now / STEP_SECS;
    [now.saturating_sub(1), now, now.saturating_add(1)]
        .into_iter()
        .find(|s| totp_at_step(secret, *s).ok() == Some(wanted))
}

/// The address an authenticator app reads from the QR code.
pub fn otpauth_uri(secret: &[u8], email: &str) -> String {
    let b32 = data_encoding::BASE32_NOPAD.encode(secret);
    let label: String = email
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '@' | '.' | '-' | '_' | '+'))
        .collect();
    format!("otpauth://totp/LBA:{label}?secret={b32}&issuer=LBA&algorithm=SHA1&digits=6&period=30")
}

pub fn qr_svg(data: &str) -> Result<String, String> {
    let code = qrcode::QrCode::new(data.as_bytes()).map_err(|e| e.to_string())?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(200, 200)
        .dark_color(qrcode::render::svg::Color("#0A0A0A"))
        .light_color(qrcode::render::svg::Color("#FFFFFF"))
        .build())
}

/// Ten single-use recovery codes like `k7q2-m9xp-4hza`.
pub fn recovery_codes() -> Vec<String> {
    const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    (0..10)
        .map(|_| {
            let bytes = random_bytes::<12>();
            let chars: String = bytes
                .iter()
                .map(|b| {
                    char::from(
                        ALPHABET
                            .get(usize::from(*b) % ALPHABET.len())
                            .copied()
                            .unwrap_or(b'a'),
                    )
                })
                .collect();
            format!(
                "{}-{}-{}",
                chars.get(0..4).unwrap_or(""),
                chars.get(4..8).unwrap_or(""),
                chars.get(8..12).unwrap_or("")
            )
        })
        .collect()
}

pub fn normalise_recovery_code(raw: &str) -> String {
    raw.trim().to_ascii_lowercase().replace(' ', "")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn rfc6238_vectors() {
        // RFC 6238 appendix B, SHA-1, last 6 digits.
        let secret = b"12345678901234567890";
        for (t, want) in [
            (59u64, 287_082u32),
            (1_111_111_109, 81_804),
            (1_111_111_111, 50_471),
            (1_234_567_890, 5_924),
            (2_000_000_000, 279_037),
        ] {
            assert_eq!(totp_at_step(secret, t / 30).unwrap(), want, "t={t}");
        }
        assert_eq!(totp_check(secret, "287082", 59), Some(1));
        assert_eq!(
            totp_check(secret, "287082", 59 + 30),
            Some(1),
            "one step late still works"
        );
        assert_eq!(
            totp_check(secret, "287082", 59 + 90),
            None,
            "three steps late doesn't"
        );
        assert_eq!(totp_check(secret, "28708", 59), None);
        assert_eq!(totp_check(secret, "abcdef", 59), None);
    }

    #[test]
    fn passwords_and_secrets() {
        let h = hash_password("Bomb Dogs win at home!").unwrap();
        assert!(h.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
        assert!(verify_password("Bomb Dogs win at home!", &h));
        assert!(!verify_password("bomb dogs win at home!", &h));
        assert!(!verify_password("x", "not a hash"));
        let key = random_bytes::<32>();
        let e = encrypt(&key, b"secret!").unwrap();
        assert_eq!(decrypt(&key, &e.ciphertext, &e.nonce).unwrap(), b"secret!");
        assert!(decrypt(&random_bytes::<32>(), &e.ciphertext, &e.nonce).is_err());
        let codes = recovery_codes();
        assert_eq!(codes.len(), 10);
        assert!(codes.iter().all(|c| c.len() == 14));
    }
}
