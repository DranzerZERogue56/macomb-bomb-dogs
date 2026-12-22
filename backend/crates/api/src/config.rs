//! Settings. They come only from environment variables (design S2); the
//! server crate reads them, this crate just holds them.
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Dev,
    Test,
    Production,
}

/// Limits that can be loosened for tests but default to the design's numbers (§10).
#[derive(Debug, Clone)]
pub struct Limits {
    pub per_ip_per_second: u32,
    pub per_ip_burst: u32,
    pub signup_per_email_per_hour: i32,
    pub signup_per_ip_per_hour: i32,
    pub contact_per_email_per_hour: i32,
    pub contact_per_ip_per_hour: i32,
    pub link_per_ip_per_hour: i32,
    pub max_in_flight: usize,
    pub request_timeout: Duration,
    pub body_limit_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            per_ip_per_second: 20,
            per_ip_burst: 40,
            signup_per_email_per_hour: 3,
            signup_per_ip_per_hour: 60,
            contact_per_email_per_hour: 3,
            contact_per_ip_per_hour: 20,
            link_per_ip_per_hour: 60,
            max_in_flight: 512,
            request_timeout: Duration::from_secs(10),
            body_limit_bytes: 32 * 1024,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub environment: Environment,
    /// Name of this server copy, shown in logs (design §15 step 5).
    pub server_name: String,
    /// Only these sites may call the API (design U8).
    pub allowed_origins: Vec<String>,
    /// Where the pages live; used to build email links.
    pub public_site_url: String,
    /// Trust Cloudflare's visitor-IP header. Only true behind Cloudflare (design U10).
    pub trust_cf_connecting_ip: bool,
    pub limits: Limits,
}
