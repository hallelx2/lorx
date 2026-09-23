use axum::{Json, extract::State};
use serde::Serialize;
use utoipa::ToSchema;

use crate::{
    authz::Principal,
    error::{ApiError, ApiResult, ErrorBody},
    state::AppState,
};

/// The signed-in account.
#[derive(Debug, Serialize, ToSchema)]
pub struct Me {
    pub id: String,
    #[schema(example = "hallelx2")]
    pub username: String,
    #[schema(example = "Halleluyah Oludele")]
    pub name: String,
    /// The primary email address.
    pub email: String,
    pub emails: Vec<MeEmail>,
    pub has_password: bool,
    /// Second factors turned on: `totp`, `passkey` (Step 1b). Empty until then.
    pub second_factors: Vec<String>,
    /// Connected sign-in identities, e.g. `github`.
    pub identities: Vec<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MeEmail {
    pub address: String,
    pub primary: bool,
    pub verified: bool,
}

pub async fn me_for(state: &AppState, user_id: &str) -> ApiResult<Me> {
    let user = state
        .store
        .user_by_id(user_id)
        .await?
        .ok_or_else(ApiError::unauthenticated)?;
    let emails = state.store.emails_of(user_id).await?;
    let has_password = state.store.password_hash(user_id).await?.is_some();
    Ok(Me {
        id: user.id,
        username: user.username,
        name: user.name,
        email: emails
            .iter()
            .find(|e| e.primary)
            .map(|e| e.address.clone())
            .unwrap_or_default(),
        emails: emails
            .into_iter()
            .map(|e| MeEmail {
                address: e.address,
                primary: e.primary,
                verified: e.verified_at.is_some(),
            })
            .collect(),
        has_password,
        second_factors: Vec::new(),
        identities: Vec::new(),
        created_at: user.created_at,
    })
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
pub async fn me(State(state): State<AppState>, principal: Principal) -> ApiResult<Json<Me>> {
    let user = principal.user().ok_or_else(ApiError::unauthenticated)?;
    Ok(Json(me_for(&state, &user.id).await?))
}
