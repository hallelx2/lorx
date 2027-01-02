//! The HTTP API, mounted at `/api/v1`, and the top-level router.

mod activity;
pub(crate) mod auth;
mod change_requests;
pub(crate) mod code;
mod commit_checks;
mod contents;
mod cr_auto_merge;
mod cr_comments;
mod cr_conflicts;
mod cr_import;
pub(crate) mod cr_merge;
mod cr_revert;
mod device;
mod github;
mod github_app;
mod github_connect;
mod google;
mod health;
mod keys;
pub mod me;
mod pushes;
pub(crate) mod repos;
pub(crate) mod runners;
mod runs;
mod secrets;
mod step_up;
mod tokens;
mod user;

use std::time::Duration;

use axum::{
    Json, Router, middleware::from_fn, middleware::from_fn_with_state, response::IntoResponse,
    routing::get,
};
use tower_http::{catch_panic::CatchPanicLayer, trace::TraceLayer};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    error::ApiError,
    middleware::{RequestId, panic_response, request_id, timeout},
    openapi::ApiDoc,
    state::AppState,
};

/// The `/api/v1` routes together with their OpenAPI description.
pub fn api_routes() -> OpenApiRouter<AppState> {
    use utoipa::OpenApi;
    OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(health::health))
        .routes(routes!(me::me))
        .routes(routes!(auth::csrf_token))
        .routes(routes!(auth::signup))
        .routes(routes!(auth::verify_email))
        .routes(routes!(auth::resend_code))
        .routes(routes!(auth::signin))
        .routes(routes!(auth::signout))
        .routes(routes!(auth::password_forgot))
        .routes(routes!(auth::password_reset))
        .routes(routes!(step_up::step_up))
        .routes(routes!(user::security_events))
        .routes(routes!(tokens::list, tokens::create))
        .routes(routes!(keys::list, keys::create))
        .routes(routes!(crate::live::stream))
        .routes(routes!(change_requests::list, change_requests::create))
        .routes(routes!(change_requests::get, change_requests::update))
        .routes(routes!(change_requests::close))
        .routes(routes!(change_requests::reopen))
        .routes(routes!(change_requests::files))
        .routes(routes!(change_requests::commits))
        .routes(routes!(cr_comments::list, cr_comments::create))
        .routes(routes!(cr_comments::reply))
        .routes(routes!(cr_comments::edit, cr_comments::delete))
        .routes(routes!(cr_comments::resolve))
        .routes(routes!(cr_comments::unresolve))
        .routes(routes!(cr_comments::review, cr_comments::reviews))
        .routes(routes!(cr_conflicts::conflicts))
        .routes(routes!(cr_conflicts::resolve))
        .routes(routes!(cr_merge::merge))
        .routes(routes!(cr_revert::revert))
        .routes(routes!(cr_import::import))
        .routes(routes!(cr_auto_merge::arm, cr_auto_merge::disarm))
        .routes(routes!(keys::update, keys::delete))
        .routes(routes!(secrets::account_list))
        .routes(routes!(secrets::account_set, secrets::account_delete))
        .routes(routes!(secrets::account_set_repositories))
        .routes(routes!(secrets::repo_list))
        .routes(routes!(secrets::repo_set, secrets::repo_delete))
        .routes(routes!(tokens::renew))
        .routes(routes!(tokens::delete))
        .routes(routes!(device::device_code))
        .routes(routes!(device::token))
        .routes(routes!(device::revoke))
        .routes(routes!(device::show))
        .routes(routes!(device::approve))
        .routes(routes!(device::deny))
        .routes(routes!(github::providers))
        .routes(routes!(github::start))
        .routes(routes!(github::callback))
        .routes(routes!(github::complete))
        .routes(routes!(github::identities))
        .routes(routes!(github::unlink))
        .routes(routes!(google::start))
        .routes(routes!(google::callback))
        .routes(routes!(google::complete))
        .routes(routes!(
            github_app::get_link,
            github_app::put_link,
            github_app::delete_link
        ))
        .routes(routes!(github_app::list_failed_deliveries))
        .routes(routes!(github_app::retry_failed_delivery))
        .routes(routes!(github_app::webhook))
        .routes(routes!(github_connect::start))
        .routes(routes!(github_connect::callback))
        .routes(routes!(github_connect::installations))
        .routes(routes!(github_connect::installation_repos))
        .routes(routes!(github_connect::run_on_lorx))
        .routes(routes!(repos::create))
        .routes(routes!(repos::get, repos::delete))
        .routes(routes!(repos::restore))
        .routes(routes!(repos::list_for_user))
        .routes(routes!(pushes::list_rules, pushes::create_rule))
        .routes(routes!(pushes::update_rule, pushes::delete_rule))
        .routes(routes!(pushes::ref_history))
        .routes(routes!(code::refs))
        .routes(routes!(code::tree))
        .routes(routes!(code::blob))
        .routes(routes!(code::raw))
        .routes(routes!(code::commits))
        .routes(routes!(code::commit))
        .routes(routes!(commit_checks::get))
        .routes(routes!(code::compare))
        .routes(routes!(code::review))
        .routes(routes!(code::review_rules))
        .routes(routes!(code::blame))
        .routes(routes!(code::stats))
        .routes(routes!(contents::put, contents::delete))
        .routes(routes!(runners::account_registration_token))
        .routes(routes!(runners::repo_registration_token))
        .routes(routes!(runners::list_mine))
        .routes(routes!(runners::list_for_repo))
        .routes(routes!(runners::remove))
        .routes(routes!(runners::drain))
        .routes(routes!(runners::register))
        .routes(routes!(runners::lease))
        .routes(routes!(runners::heartbeat))
        .routes(routes!(runners::stream))
        .routes(routes!(runners::logs))
        .routes(routes!(runners::finish))
        .routes(routes!(runs::list, runs::create))
        .routes(routes!(runs::get))
        .routes(routes!(runs::cancel))
        .routes(routes!(runs::rerun))
        .routes(routes!(runs::log))
        .routes(routes!(runs::log_stream))
        .routes(routes!(code::community))
        .routes(routes!(activity::contributions))
        .routes(routes!(activity::activity))
}

/// The whole app. Layer order, outermost first: request id, tracing, panic catcher, routes.
/// `/api/v1` and `/mcp` also have the request timeout; git routes do not.
pub fn router(
    state: AppState,
    extra_api: Option<Router<AppState>>,
    extra: Option<Router<AppState>>,
) -> Router {
    use utoipa::OpenApi;
    // The document's info comes from ApiDoc: an empty outer router would keep utoipa-axum's own.
    let (api, doc) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .nest("/api/v1", api_routes())
        .split_for_parts();
    let spec = serde_json::to_value(&doc).expect("openapi serialises");
    let limit = Duration::from_millis(state.config.request_timeout_ms);

    let mut api = api.route(
        "/api/v1/openapi.json",
        get(move || async move { Json(spec) }),
    );
    if let Some(extra_api) = extra_api {
        api = api.nest("/api/v1", extra_api);
    }
    let api = api
        .layer(from_fn_with_state(
            state.clone(),
            crate::auth::csrf::enforce,
        ))
        .layer(from_fn_with_state(state.clone(), crate::audit::fallback))
        .layer(from_fn_with_state(limit, timeout));

    let state_for_cors = state.clone();
    let mut app = Router::new()
        .merge(api)
        .merge(crate::git_http::routes())
        .merge(crate::mcp::routes().layer(from_fn_with_state(limit, timeout)));
    if let Some(extra) = extra {
        app = app.merge(extra);
    }
    app.fallback(|req: axum::extract::Request| async move {
        ApiError::not_found(format!("No route for {} {}.", req.method(), req.uri().path())).into_response()
    })
    .method_not_allowed_fallback(|| async { ApiError::method_not_allowed().into_response() })
    .with_state(state)
    .layer(CatchPanicLayer::custom(panic_response))
    .layer(TraceLayer::new_for_http().make_span_with(|req: &axum::extract::Request| {
        let id = req.extensions().get::<RequestId>().map(|r| r.0.as_str()).unwrap_or("");
        tracing::info_span!("request", method = %req.method(), path = %req.uri().path(), request_id = %id)
    }))
    .layer(from_fn(request_id))
    .layer(cors(&state_for_cors))
}

/// CORS for a web app on a different origin than the API: exact origins only, credentials
/// allowed. With no configured origins the layer answers nothing and browsers keep the
/// same-origin rule.
fn cors(state: &AppState) -> tower_http::cors::CorsLayer {
    use axum::http::{HeaderName, HeaderValue, Method, header};
    use tower_http::cors::{AllowOrigin, CorsLayer};
    let origins: Vec<HeaderValue> = state
        .config
        .cors_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o.trim_end_matches('/')).ok())
        .collect();
    if origins.is_empty() {
        return CorsLayer::new();
    }
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            HeaderName::from_static(crate::auth::csrf::HEADER),
            HeaderName::from_static("idempotency-key"),
            HeaderName::from_static(crate::mcp::protocol::PROTOCOL_HEADER),
            HeaderName::from_static(crate::auth::step_up::HEADER),
        ])
        .expose_headers([
            HeaderName::from_static(crate::middleware::REQUEST_ID_HEADER),
            HeaderName::from_static(crate::mcp::protocol::PROTOCOL_HEADER),
        ])
        .max_age(Duration::from_secs(600))
}
