//! The HTTP API, mounted at `/api/v1`, and the top-level router.

mod health;
mod me;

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
}

/// The whole app. Layer order, outermost first: request id, tracing, panic catcher, routes.
/// Everything under `/api/v1` also has the request timeout; routes outside it do not.
pub fn router(
    state: AppState,
    extra_api: Option<Router<AppState>>,
    extra: Option<Router<AppState>>,
) -> Router {
    let (api, doc) = OpenApiRouter::new()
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
    let api = api.layer(from_fn_with_state(limit, timeout));

    let mut app = Router::new().merge(api);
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
}
