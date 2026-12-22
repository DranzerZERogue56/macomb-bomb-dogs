//! Stripe (design §7, P3, P4, P9). The server only ever talks to Stripe's
//! fixed address; card numbers never reach us.
//!
//! Promises:
//! - Prices sent to Stripe come from our database, never from the browser (P1).
//! - A Stripe message is believed only if its signature checks out with our
//!   secret, compared in constant time, and it is under 5 minutes old (P4).
//! - `Fake` stands in for Stripe while building (no account, no money). It is
//!   refused in production by the server's settings check.
use crate::crypto::constant_time_eq;
use hmac::{Hmac, Mac};
use serde::Deserialize;
use sha2::Sha256;
use std::time::Duration;

/// Stripe messages older than this are refused (replay guard).
pub const SIGNATURE_TOLERANCE_SECS: i64 = 300;
/// Stripe's checkout page lasts 30 minutes, its shortest allowed (C8).
pub const CHECKOUT_PAGE_SECS: i64 = 30 * 60;
/// Holds outlive the page by 15 minutes, so a page never outlives its hold (C8).
pub const HOLD_SECS: i32 = 45 * 60;

const STRIPE_API: &str = "https://api.stripe.com/v1";

#[derive(Clone)]
pub enum Payments {
    /// Real Stripe, test-mode keys only until Phase 5 (P9).
    Stripe {
        secret_key: String,
        client: reqwest::Client,
    },
    /// Stand-in for building and testing: the "checkout page" is our own test
    /// page, and payments are simulated with correctly signed messages.
    Fake,
}

impl std::fmt::Debug for Payments {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Payments::Stripe { .. } => f.write_str("Payments::Stripe(***)"),
            Payments::Fake => f.write_str("Payments::Fake"),
        }
    }
}

/// The webhook signing secret. Never shown in logs.
#[derive(Clone)]
pub struct WebhookSecret(pub String);

impl std::fmt::Debug for WebhookSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WebhookSecret(***)")
    }
}

/// One line on Stripe's page, priced by us.
#[derive(Debug, Clone)]
pub struct PageLine {
    pub name: String,
    pub unit_cents: i64,
    pub qty: i32,
}

#[derive(Debug, Clone)]
pub struct PageRequest {
    pub order_id: uuid::Uuid,
    pub attempt: i32,
    pub email: String,
    pub lines: Vec<PageLine>,
    pub success_url: String,
    pub cancel_url: String,
    pub expires_at_unix: i64,
}

#[derive(Debug, Clone)]
pub struct Page {
    pub id: String,
    pub url: String,
}

#[derive(Deserialize)]
struct CreatedPage {
    id: String,
    url: String,
}

/// Why a call to Stripe didn't work. Details are for logs only.
#[derive(Debug)]
pub struct PayError(pub String);

impl Payments {
    pub fn stripe(secret_key: String) -> Result<Self, String> {
        // Fixed address, HTTPS only, never follows a redirect (SSRF guard, U7).
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self::Stripe { secret_key, client })
    }

    pub fn is_fake(&self) -> bool {
        matches!(self, Payments::Fake)
    }

    /// Makes Stripe's checkout page for an order (P3).
    pub async fn create_page(&self, req: &PageRequest, site_url: &str) -> Result<Page, PayError> {
        match self {
            Payments::Fake => Ok(Page {
                id: format!("cs_test_fake_{}", req.order_id.simple()),
                url: format!("{site_url}/checkout/test-pay?order={}", req.order_id),
            }),
            Payments::Stripe { secret_key, client } => {
                let res = client
                    .post(format!("{STRIPE_API}/checkout/sessions"))
                    .basic_auth(secret_key, Some(""))
                    .header(
                        "Idempotency-Key",
                        format!("{}:{}", req.order_id, req.attempt),
                    )
                    .form(&page_form(req))
                    .send()
                    .await
                    .map_err(|e| PayError(e.to_string()))?;
                if !res.status().is_success() {
                    return Err(PayError(format!("Stripe said {}", res.status())));
                }
                let page: CreatedPage = res.json().await.map_err(|e| PayError(e.to_string()))?;
                // Only ever send buyers to Stripe's own checkout address.
                if !page.url.starts_with("https://checkout.stripe.com/") {
                    return Err(PayError("unexpected checkout address".into()));
                }
                Ok(Page {
                    id: page.id,
                    url: page.url,
                })
            }
        }
    }

    /// Closes a checkout page so it can't be paid any more (used on cancel).
    pub async fn expire_page(&self, page_id: &str) -> Result<(), PayError> {
        match self {
            Payments::Fake => Ok(()),
            Payments::Stripe { secret_key, client } => {
                if !valid_stripe_id(page_id, "cs_") {
                    return Err(PayError("bad page id".into()));
                }
                let res = client
                    .post(format!("{STRIPE_API}/checkout/sessions/{page_id}/expire"))
                    .basic_auth(secret_key, Some(""))
                    .send()
                    .await
                    .map_err(|e| PayError(e.to_string()))?;
                // 400 means it was already closed or paid: nothing more to do.
                if res.status().is_success() || res.status().as_u16() == 400 {
                    Ok(())
                } else {
                    Err(PayError(format!("Stripe said {}", res.status())))
                }
            }
        }
    }

    /// Refunds a whole payment. The idempotency key stops it happening twice.
    pub async fn refund(
        &self,
        payment_intent: &str,
        idempotency_key: &str,
    ) -> Result<(), PayError> {
        self.refund_cents(payment_intent, None, idempotency_key)
            .await
    }

    /// Refunds part of a payment (or all of it, with `None`). Asking again with
    /// the same key and amount refunds only once (Stripe's idempotency keys).
    pub async fn refund_cents(
        &self,
        payment_intent: &str,
        amount_cents: Option<i64>,
        idempotency_key: &str,
    ) -> Result<(), PayError> {
        if amount_cents.is_some_and(|c| !(1..=99_999_999).contains(&c)) {
            return Err(PayError("refund amount out of range".into()));
        }
        match self {
            Payments::Fake => Ok(()),
            Payments::Stripe { secret_key, client } => {
                if !valid_stripe_id(payment_intent, "pi_") {
                    return Err(PayError("bad payment id".into()));
                }
                let res = client
                    .post(format!("{STRIPE_API}/refunds"))
                    .basic_auth(secret_key, Some(""))
                    .header("Idempotency-Key", idempotency_key)
                    .form(&refund_form(payment_intent, amount_cents))
                    .send()
                    .await
                    .map_err(|e| PayError(e.to_string()))?;
                if res.status().is_success() {
                    Ok(())
                } else {
                    Err(PayError(format!("Stripe said {}", res.status())))
                }
            }
        }
    }
}

/// The form Stripe's "refund" call takes.
fn refund_form(payment_intent: &str, amount_cents: Option<i64>) -> Vec<(&'static str, String)> {
    let mut f = vec![("payment_intent", payment_intent.to_owned())];
    if let Some(c) = amount_cents {
        f.push(("amount", c.to_string()));
    }
    f
}

/// Stripe IDs are a known prefix then letters, digits and underscores.
pub fn valid_stripe_id(id: &str, prefix: &str) -> bool {
    id.starts_with(prefix)
        && id.len() <= 255
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The form Stripe's "create checkout page" call takes. Pure, so it's tested.
pub fn page_form(req: &PageRequest) -> Vec<(String, String)> {
    let mut f = vec![
        ("mode".to_owned(), "payment".to_owned()),
        ("client_reference_id".to_owned(), req.order_id.to_string()),
        ("metadata[order_id]".to_owned(), req.order_id.to_string()),
        (
            "payment_intent_data[metadata][order_id]".to_owned(),
            req.order_id.to_string(),
        ),
        ("customer_email".to_owned(), req.email.clone()),
        ("success_url".to_owned(), req.success_url.clone()),
        ("cancel_url".to_owned(), req.cancel_url.clone()),
        ("expires_at".to_owned(), req.expires_at_unix.to_string()),
        ("payment_method_types[0]".to_owned(), "card".to_owned()),
    ];
    for (i, l) in req.lines.iter().enumerate() {
        let p = format!("line_items[{i}]");
        f.push((format!("{p}[quantity]"), l.qty.to_string()));
        f.push((format!("{p}[price_data][currency]"), "usd".to_owned()));
        f.push((
            format!("{p}[price_data][unit_amount]"),
            l.unit_cents.to_string(),
        ));
        f.push((
            format!("{p}[price_data][product_data][name]"),
            l.name.clone(),
        ));
    }
    f
}

// ---------- Stripe's signed messages (P4) ----------

/// A Stripe message whose signature didn't check out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadSignature;

/// Needs: the raw body, the `Stripe-Signature` header, our secret and the time
/// now. Gives: Ok only if one of the header's `v1` signatures equals
/// HMAC-SHA256(secret, "<t>.<body>") and `t` is within 5 minutes of now.
pub fn verify_signature(
    body: &[u8],
    header: &str,
    secret: &str,
    now_unix: i64,
) -> Result<(), BadSignature> {
    if header.len() > 2048 || secret.is_empty() {
        return Err(BadSignature);
    }
    let mut timestamp: Option<i64> = None;
    let mut signatures: Vec<&str> = Vec::new();
    for part in header.split(',') {
        match part.trim().split_once('=') {
            Some(("t", v)) => timestamp = v.parse().ok(),
            Some(("v1", v)) => signatures.push(v),
            _ => {}
        }
    }
    let t = timestamp.ok_or(BadSignature)?;
    if now_unix.abs_diff(t) > SIGNATURE_TOLERANCE_SECS.unsigned_abs() {
        return Err(BadSignature);
    }
    let expected = hex::encode(sign_raw(body, secret, t).map_err(|()| BadSignature)?);
    if signatures
        .iter()
        .any(|s| constant_time_eq(s.as_bytes(), expected.as_bytes()))
    {
        Ok(())
    } else {
        Err(BadSignature)
    }
}

fn sign_raw(body: &[u8], secret: &str, t: i64) -> Result<Vec<u8>, ()> {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret.as_bytes()).map_err(|_| ())?;
    mac.update(t.to_string().as_bytes());
    mac.update(b".");
    mac.update(body);
    Ok(mac.finalize().into_bytes().to_vec())
}

/// Makes a `Stripe-Signature` header the way Stripe does. Used by the test
/// stand-in and by tests; real messages are signed by Stripe.
pub fn sign(body: &[u8], secret: &str, t: i64) -> String {
    let sig = sign_raw(body, secret, t)
        .map(hex::encode)
        .unwrap_or_default();
    format!("t={t},v1={sig}")
}

/// The parts of a Stripe message we read. Everything else is ignored (I8).
#[derive(Debug, Deserialize)]
pub struct Event {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub data: EventData,
}

#[derive(Debug, Deserialize)]
pub struct EventData {
    pub object: serde_json::Value,
}

/// A checkout page, as Stripe reports it.
#[derive(Debug, Deserialize)]
pub struct PageObject {
    pub id: String,
    pub client_reference_id: Option<String>,
    pub amount_total: Option<i64>,
    pub currency: Option<String>,
    pub payment_status: Option<String>,
    pub payment_intent: Option<String>,
}

/// A charge, as Stripe reports it (for refunds).
#[derive(Debug, Deserialize)]
pub struct ChargeObject {
    pub payment_intent: Option<String>,
    pub amount_refunded: i64,
    pub currency: String,
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const SECRET: &str = "whsec_test_secret";

    #[test]
    fn good_signature_passes() {
        let body = br#"{"id":"evt_1"}"#;
        let header = sign(body, SECRET, 1_700_000_000);
        assert!(verify_signature(body, &header, SECRET, 1_700_000_000).is_ok());
        assert!(verify_signature(body, &header, SECRET, 1_700_000_299).is_ok());
    }

    #[test]
    fn stale_wrong_or_missing_signatures_fail() {
        let body = br#"{"id":"evt_1"}"#;
        let header = sign(body, SECRET, 1_700_000_000);
        assert!(
            verify_signature(body, &header, SECRET, 1_700_000_301).is_err(),
            "too old"
        );
        assert!(verify_signature(body, &header, "whsec_other", 1_700_000_000).is_err());
        assert!(verify_signature(br#"{"id":"evt_2"}"#, &header, SECRET, 1_700_000_000).is_err());
        assert!(verify_signature(body, "", SECRET, 1_700_000_000).is_err());
        assert!(verify_signature(body, "t=1700000000", SECRET, 1_700_000_000).is_err());
        assert!(verify_signature(body, "v1=abc", SECRET, 1_700_000_000).is_err());
    }

    #[test]
    fn matches_stripes_published_scheme() {
        // HMAC-SHA256 of "12345.{}" with key "whsec_x", worked out independently.
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(b"whsec_x").unwrap();
        mac.update(b"12345.{}");
        let want = hex::encode(mac.finalize().into_bytes());
        assert_eq!(sign(b"{}", "whsec_x", 12345), format!("t=12345,v1={want}"));
    }

    #[test]
    fn page_form_uses_our_prices() {
        let req = PageRequest {
            order_id: uuid::Uuid::nil(),
            attempt: 1,
            email: "a@b.co".into(),
            lines: vec![PageLine {
                name: "Hoodie".into(),
                unit_cents: 4500,
                qty: 2,
            }],
            success_url: "https://lba.test/checkout/done".into(),
            cancel_url: "https://lba.test/checkout/cancelled".into(),
            expires_at_unix: 99,
        };
        let f = page_form(&req);
        let get = |k: &str| f.iter().find(|(a, _)| a == k).map(|(_, b)| b.as_str());
        assert_eq!(get("line_items[0][price_data][unit_amount]"), Some("4500"));
        assert_eq!(get("line_items[0][quantity]"), Some("2"));
        assert_eq!(get("line_items[0][price_data][currency]"), Some("usd"));
        assert_eq!(
            get("client_reference_id"),
            Some(uuid::Uuid::nil().to_string().as_str())
        );
        assert_eq!(get("mode"), Some("payment"));
    }

    #[test]
    fn stripe_ids_are_checked() {
        assert!(valid_stripe_id("pi_3Abc_123", "pi_"));
        assert!(!valid_stripe_id("pi_../../x", "pi_"));
        assert!(!valid_stripe_id("cs_x", "pi_"));
        assert!(!valid_stripe_id("pi_x?y=1", "pi_"));
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        /// Changing any single byte of the body breaks the signature.
        #[test]
        fn any_tampering_is_caught(body in proptest::collection::vec(any::<u8>(), 1..300), pos in any::<usize>(), flip in 1u8..=255) {
            let header = sign(&body, SECRET, 1_000);
            let mut tampered = body.clone();
            let i = pos % tampered.len();
            tampered[i] ^= flip;
            prop_assert!(verify_signature(&body, &header, SECRET, 1_000).is_ok());
            prop_assert!(verify_signature(&tampered, &header, SECRET, 1_000).is_err());
        }

        /// Random headers never pass.
        #[test]
        fn random_headers_never_pass(header in ".{0,200}") {
            let body: &[u8] = b"{}";
            prop_assert!(verify_signature(body, &header, SECRET, 1_000).is_err());
        }
    }
}
