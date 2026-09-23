use axum::Json;
use serde::Serialize;
use utoipa::ToSchema;

use crate::error::{ApiError, ApiResult, ErrorBody};

/// The signed-in account. Filled in by Step 1a (HAL-1478); until accounts exist every caller
/// is anonymous and gets 401.
#[derive(Debug, Serialize, ToSchema)]
pub struct Me {
    pub id: String,
    #[schema(example = "hallelx2")]
    pub username: String,
    #[schema(example = "Halleluyah Oludele")]
    pub name: String,
}

/// Who the caller is.
#[utoipa::path(
    get,
    path = "/me",
    tag = "account",
    responses(
        (status = 200, description = "The signed-in account", body = Me),
        (status = 401, description = "Not signed in", body = ErrorBody),
    )
)]
pub async fn me() -> ApiResult<Json<Me>> {
    Err(ApiError::unauthenticated())
}
