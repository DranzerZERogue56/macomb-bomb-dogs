//! Cloudflare Turnstile bot check (design I6).
use crate::AppError;
use std::net::IpAddr;
use std::time::Duration;

#[derive(Clone, Debug)]
pub enum Turnstile {
    /// Calls Cloudflare to verify each token.
    Cloudflare {
        secret: String,
        client: reqwest::Client,
    },
    /// Accepts every token. Refused in production by the server's settings check.
    AlwaysPass,
    /// Refuses every token (tests).
    AlwaysFail,
}

#[derive(serde::Deserialize)]
struct Verdict {
    success: bool,
}

impl Turnstile {
    pub fn cloudflare(secret: String) -> Result<Self, reqwest::Error> {
        // Only ever talks to Cloudflare's fixed address: HTTPS only, and never
        // follows a redirect somewhere else (SSRF guard, design U9).
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self::Cloudflare { secret, client })
    }

    pub async fn verify(&self, token: &str, ip: IpAddr) -> Result<(), AppError> {
        const FAILED: AppError =
            AppError::Forbidden("The bot check didn't pass. Please try again.");
        if token.is_empty() || token.len() > 2048 {
            return Err(FAILED);
        }
        match self {
            Turnstile::AlwaysPass => Ok(()),
            Turnstile::AlwaysFail => Err(FAILED),
            Turnstile::Cloudflare { secret, client } => {
                let ip = ip.to_string();
                let form = [
                    ("secret", secret.as_str()),
                    ("response", token),
                    ("remoteip", ip.as_str()),
                ];
                let verdict: Verdict = client
                    .post("https://challenges.cloudflare.com/turnstile/v0/siteverify")
                    .form(&form)
                    .send()
                    .await
                    .and_then(reqwest::Response::error_for_status)
                    .map_err(|_| AppError::Busy)?
                    .json()
                    .await
                    .map_err(|_| AppError::Busy)?;
                if verdict.success { Ok(()) } else { Err(FAILED) }
            }
        }
    }
}
