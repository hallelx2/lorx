//! The OpenAPI document, generated from the handlers. The committed copy at
//! `crates/lorx-server/openapi.json` feeds the TypeScript client (HAL-1476); a test fails when
//! the two drift (`UPDATE_OPENAPI=1 cargo test -p lorx-server --test openapi` rewrites it).

use utoipa::OpenApi;

use crate::error::{ErrorBody, ErrorDetail};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Lorx API",
        description = "The API behind the Lorx web app, mobile app and the bit CLI.",
        license(name = "Apache-2.0", identifier = "Apache-2.0"),
    ),
    components(schemas(ErrorBody, ErrorDetail)),
    tags(
        (name = "meta", description = "Server health and metadata"),
        (name = "account", description = "The signed-in account"),
        (name = "auth", description = "Sign up, verify, sign in and out, reset a password. Unsafe requests carry `x-csrf-token` (from `GET /auth/csrf`) unless they use a bearer token."),
    )
)]
pub struct ApiDoc;

/// The full document, with every route under `/api/v1`, as pretty JSON with a trailing newline.
pub fn document_json() -> String {
    let (_, doc) = utoipa_axum::router::OpenApiRouter::<crate::AppState>::new()
        .nest("/api/v1", crate::api::api_routes())
        .split_for_parts();
    let mut s = doc.to_pretty_json().expect("openapi serialises");
    s.push('\n');
    s
}
