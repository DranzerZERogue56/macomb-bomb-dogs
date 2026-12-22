//! The fixed list of routes (design U1) and the middleware stack (design §2).
use crate::middleware as mw;
use crate::{AppError, AppState};
use axum::error_handling::HandleErrorLayer;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderName, HeaderValue, Method, header};
use axum::routing::{get, post};
use axum::{Router, middleware};
use tower::ServiceBuilder;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

mod contact;
mod guardian;
mod health;
mod public;
mod registrations;
mod shared;

pub fn router(state: AppState) -> Router {
    let limits = state.config.limits.clone();

    let api = Router::new()
        .route("/teams", get(public::teams))
        .route("/games", get(public::games))
        .route("/games/next", get(public::next_game))
        .route("/programs", get(public::programs))
        .route("/programs/{id}/documents", get(public::program_documents))
        .route("/registrations", post(registrations::create))
        .route("/registrations/confirm", post(registrations::confirm))
        .route("/guardian/view", post(guardian::view))
        .route("/guardian/consent", post(guardian::consent))
        .route("/contact", post(contact::create))
        .fallback(|| async { AppError::NotFound("Not found.") })
        .layer(middleware::from_fn_with_state(state.clone(), mw::ip_limit))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            mw::same_site_json,
        ));

    let origins: Vec<HeaderValue> = state
        .config
        .allowed_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([Method::GET, Method::POST])
        .allow_headers([
            header::CONTENT_TYPE,
            HeaderName::from_static("idempotency-key"),
        ])
        .expose_headers([HeaderName::from_static("x-request-id")])
        .max_age(std::time::Duration::from_secs(600));

    let overload = ServiceBuilder::new()
        .layer(HandleErrorLayer::new(|_: tower::BoxError| async {
            AppError::Busy
        }))
        .load_shed()
        .concurrency_limit(limits.max_in_flight)
        .timeout(limits.request_timeout);

    let headers = ServiceBuilder::new()
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ));

    Router::new()
        .route("/healthz", get(health::alive))
        .route("/readyz", get(health::ready))
        .nest("/api/v1", api)
        .fallback(|| async { AppError::NotFound("Not found.") })
        .layer(DefaultBodyLimit::max(limits.body_limit_bytes))
        .layer(RequestBodyLimitLayer::new(limits.body_limit_bytes))
        .layer(middleware::from_fn(mw::json_errors))
        .layer(cors)
        .layer(headers)
        .layer(overload)
        .layer(TraceLayer::new_for_http())
        .layer(middleware::from_fn(mw::request_id))
        .with_state(state)
}

/// Cache rule for public information (design §1: Cloudflare may copy it for a minute).
pub(crate) const PUBLIC_CACHE: (header::HeaderName, &str) =
    (header::CACHE_CONTROL, "public, max-age=60, s-maxage=60");
