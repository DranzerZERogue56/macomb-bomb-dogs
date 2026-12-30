//! The fixed list of routes (design U1) and the middleware stack (design §2).
use crate::middleware as mw;
use crate::{AppError, AppState};
use axum::error_handling::HandleErrorLayer;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderName, HeaderValue, Method, header};
use axum::routing::{delete, get, post, put};
use axum::{Router, middleware};
use tower::ServiceBuilder;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

mod accounts;
mod admin;
mod announcements;
mod calendar;
mod checkout;
mod coach_requests;
mod contact;
mod game_day;
mod guardian;
mod health;
mod moves;
mod offers;
mod players;
mod public;
mod registrations;
mod reminders;
mod schedule;
mod shared;
mod standings;
mod uploads;
mod videos;

pub fn router(state: AppState) -> Router {
    let limits = state.config.limits.clone();

    // Public pages anyone may share: served from the Redis cache when it's
    // on (design §17). Only add routes whose answer is the same for everyone.
    let cached_routes = Router::new()
        .route("/teams", get(public::teams))
        .route("/teams/{slug}/photos", get(admin::team_photos))
        .route("/games", get(public::games))
        .route("/games/next", get(public::next_game))
        .route("/standings", get(standings::standings))
        .route("/leaders", get(players::leaders))
        .route("/announcements", get(announcements::list))
        .route("/players/{id}", get(players::card))
        .route("/photos", get(public::gallery))
        .route("/videos", get(videos::list))
        .route("/files", get(uploads::list))
        .route("/calendar/league.ics", get(calendar::league))
        .route("/calendar/teams/{file}", get(calendar::team))
        .route("/games/{id}", get(game_day::game_page))
        .route("/games/{id}/plays", get(game_day::plays))
        .route("/teams/{slug}", get(game_day::team_page))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            crate::cache::layer,
        ));

    // JSON routes: 32 KB bodies at most.
    let json_routes = Router::new()
        .merge(cached_routes)
        .route("/calendar/me/{file}", get(calendar::mine))
        .route("/me/calendar", post(calendar::new_link))
        .route("/teams/{slug}/inside", get(game_day::team_inside))
        .route("/games/{id}/availability", put(game_day::set_availability))
        .route("/games/{id}/scorebook", get(game_day::scorebook))
        .route("/games/{id}/baskets", post(game_day::add_basket))
        .route(
            "/games/{id}/baskets/{basket}/undo",
            post(game_day::undo_basket),
        )
        .route("/games/{id}/clock", post(game_day::clock))
        .route("/games/{id}/checkin", post(game_day::check_in))
        .route("/me/next-game", get(game_day::next_game))
        .route("/me/game-day", get(game_day::my_game_day))
        .route("/answer", post(reminders::answer))
        .route("/unsubscribe", post(reminders::unsubscribe))
        .route(
            "/me/email-prefs",
            get(reminders::get_prefs).put(reminders::set_prefs),
        )
        .route("/programs", get(public::programs))
        .route("/programs/{id}/documents", get(public::program_documents))
        .route("/registrations", post(registrations::create))
        .route("/registrations/confirm", post(registrations::confirm))
        .route("/guardian/view", post(guardian::view))
        .route("/guardian/consent", post(guardian::consent))
        .route("/contact", post(contact::create))
        // paying (design §7)
        .route("/shop", get(checkout::shop))
        .route("/tickets", get(checkout::tickets))
        .route("/checkout", post(checkout::create))
        .route("/orders", get(checkout::my_orders))
        .route("/orders/{id}", get(checkout::get_order))
        .route("/orders/{id}/cancel", post(checkout::cancel))
        .route("/me/fees", get(checkout::fees_due))
        .route("/dev/test-pay", post(checkout::test_pay))
        .route("/admin/orders", get(checkout::admin_orders))
        // accounts and logins
        .route("/accounts", post(accounts::create))
        .route("/accounts/verify", post(accounts::verify))
        .route("/accounts/password-reset", post(accounts::reset_request))
        .route(
            "/accounts/password-reset/confirm",
            post(accounts::reset_confirm),
        )
        .route("/session", post(accounts::login))
        .route("/session/end", post(accounts::logout))
        .route("/session/two-step", post(accounts::two_step))
        .route("/me", get(accounts::me))
        .route("/me/offers", get(offers::my_offers))
        .route("/me/offers/{id}", post(offers::answer))
        .route("/me/guardian-offers", get(offers::guardian_offers))
        .route("/me/guardian-offers/{id}", post(offers::guardian_answer))
        .route("/me/body", get(offers::my_body).put(offers::set_my_body))
        .route("/me/moves", get(moves::my_moves).post(moves::request))
        .route("/me/moves/{id}/cancel", post(moves::cancel))
        .route("/me/guardian-moves", get(moves::guardian_moves))
        .route("/me/guardian-moves/{id}", post(moves::guardian_answer))
        .route("/me/two-step/setup", post(accounts::setup))
        .route("/me/two-step/enable", post(accounts::enable))
        .route(
            "/me/two-step/recovery-codes",
            post(accounts::new_recovery_codes),
        )
        // admin area
        .route("/admin/overview", get(admin::overview))
        .route("/admin/teams", post(admin::create_team))
        .route("/admin/teams/{id}", put(admin::update_team))
        .route("/admin/teams/{id}/roster", get(admin::roster))
        .route("/admin/teams/{id}/free-agents", get(offers::free_agents))
        .route("/admin/teams/{id}/players", post(offers::add_player))
        .route("/admin/teams/{id}/walk-ons", post(offers::add_walk_on))
        .route("/admin/teams/{id}/moves", get(moves::team_moves))
        .route(
            "/admin/teams/{id}/moves/{move_id}",
            post(moves::manager_answer),
        )
        .route(
            "/admin/teams/{id}/offers",
            get(offers::team_offers).post(offers::add_offer),
        )
        .route("/admin/offers/{id}/withdraw", post(offers::withdraw))
        .route(
            "/admin/roster/{id}",
            delete(admin::remove_player).put(game_day::update_roster_entry),
        )
        .route(
            "/admin/roster/{id}/highlight",
            put(players::set_highlight).delete(players::remove_highlight),
        )
        .route(
            "/admin/games/{id}/scorekeepers",
            get(game_day::scorekeepers).post(game_day::add_scorekeeper),
        )
        .route(
            "/admin/games/{id}/scorekeepers/{account}",
            delete(game_day::remove_scorekeeper),
        )
        .route("/admin/teams/{id}/notes", post(game_day::add_note))
        .route("/admin/notes/{id}", delete(game_day::delete_note))
        .route("/admin/games", get(admin::games).post(admin::create_game))
        .route("/admin/games/{id}", put(admin::update_game))
        .route("/admin/games/{id}/tickets", put(admin::set_tickets))
        .route("/admin/games/{id}/requests", post(schedule::add_request))
        .route("/admin/games/{id}/history", get(schedule::history))
        .route("/admin/games/{id}/corrections", post(schedule::correct))
        .route(
            "/admin/games/{id}/fix-requests",
            post(coach_requests::ask_fix),
        )
        .route(
            "/admin/teams/{id}/game-proposals",
            post(coach_requests::propose),
        )
        .route("/admin/teams/{id}/videos", post(videos::add))
        .route("/admin/videos/{id}", delete(videos::remove))
        .route("/admin/schedule/proposals", get(coach_requests::proposals))
        .route(
            "/admin/schedule/proposals/{id}",
            post(coach_requests::answer_proposal),
        )
        .route(
            "/admin/scores/fix-requests",
            get(coach_requests::fix_requests),
        )
        .route(
            "/admin/scores/fix-requests/{id}",
            post(coach_requests::answer_fix),
        )
        .route("/admin/calendar", get(schedule::calendar))
        .route("/admin/schedule/preview", post(schedule::preview))
        .route("/admin/schedule/games", post(schedule::create_many))
        .route("/admin/schedule/check", post(schedule::check))
        .route("/admin/schedule/postpone", post(schedule::postpone_night))
        .route("/admin/schedule/requests", get(schedule::requests))
        .route(
            "/admin/schedule/requests/{id}",
            post(schedule::answer_request),
        )
        .route(
            "/admin/products",
            get(admin::products).post(admin::create_product),
        )
        .route("/admin/products/{id}", put(admin::update_product))
        .route(
            "/admin/programs",
            get(admin::programs).post(admin::create_program),
        )
        .route("/admin/programs/{id}", put(admin::update_program))
        .route(
            "/admin/programs/{id}/documents",
            put(admin::set_required_documents),
        )
        .route(
            "/admin/documents",
            get(admin::documents).post(admin::publish_document),
        )
        .route(
            "/admin/announcements",
            get(announcements::manageable).post(announcements::add),
        )
        .route(
            "/admin/announcements/{id}",
            delete(announcements::take_down),
        )
        .route("/admin/uploads", get(uploads::recent))
        .route("/admin/uploads/{id}", get(uploads::status))
        .route("/admin/files", get(uploads::manageable))
        .route("/admin/files/{id}", delete(uploads::delete_file))
        .route("/admin/admins", get(admin::admins).post(admin::grant))
        .route("/admin/admins/{id}", delete(admin::revoke))
        .route("/admin/photos/{id}", delete(admin::delete_photo))
        .layer(middleware::from_fn_with_state(
            state.save_slots.clone(),
            mw::finish_saves,
        ))
        .layer(DefaultBodyLimit::max(limits.body_limit_bytes))
        .layer(RequestBodyLimitLayer::new(limits.body_limit_bytes));

    // The photo upload: the only route with a large body.
    let photo_limit = limits.photo_max_bytes;
    let upload_routes = Router::new()
        .route("/admin/teams/{id}/photos", post(admin::upload_photo))
        .route("/admin/files", post(uploads::upload_file))
        .layer(middleware::from_fn_with_state(
            state.save_slots.clone(),
            mw::finish_saves,
        ))
        .layer(DefaultBodyLimit::max(photo_limit))
        .layer(RequestBodyLimitLayer::new(photo_limit));

    let api = json_routes
        .merge(upload_routes)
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
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([
            header::CONTENT_TYPE,
            HeaderName::from_static("idempotency-key"),
            HeaderName::from_static("x-csrf-token"),
        ])
        // Lets our own pages send the login cookie (only to the listed sites).
        .allow_credentials(true)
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

    // Stripe's messages: no Origin, CSRF token or JSON check; the signature is
    // the proof (design I8). Bodies up to 256 KB.
    let stripe = Router::new()
        .route("/api/v1/stripe/webhook", post(checkout::webhook))
        .layer(middleware::from_fn_with_state(
            state.save_slots.clone(),
            mw::finish_saves,
        ))
        .layer(DefaultBodyLimit::max(STRIPE_BODY_LIMIT))
        .layer(RequestBodyLimitLayer::new(STRIPE_BODY_LIMIT));

    Router::new()
        .merge(stripe)
        .route("/healthz", get(health::alive))
        .route("/readyz", get(health::ready))
        .route("/media/{key}", get(admin::media_file))
        .nest("/api/v1", api)
        .fallback(|| async { AppError::NotFound("Not found.") })
        .layer(DefaultBodyLimit::max(limits.body_limit_bytes))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            crate::cache::after_admin_write,
        ))
        .layer(middleware::from_fn(mw::json_errors))
        .layer(cors)
        .layer(headers)
        .layer(overload)
        .layer(TraceLayer::new_for_http())
        .layer(middleware::from_fn(mw::request_id))
        .with_state(state)
}

const STRIPE_BODY_LIMIT: usize = 256 * 1024;

/// Cache rule for public information (design §1: Cloudflare may copy it for a minute).
pub(crate) const PUBLIC_CACHE: (header::HeaderName, &str) =
    (header::CACHE_CONTROL, "public, max-age=60, s-maxage=60");
