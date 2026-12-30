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
    /// The primary email address. Absent for a personal access token (see `limited`).
    pub email: Option<String>,
    /// Empty for a personal access token.
    pub emails: Vec<MeEmail>,
    /// Absent for a personal access token.
    pub has_password: Option<bool>,
    /// Second factors turned on: `totp`, `passkey` (Step 1b). Empty until then.
    pub second_factors: Vec<String>,
    /// Connected sign-in identities, e.g. `github` or `google`.
    pub identities: Vec<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    /// `free` or `pro`. Absent for a personal access token.
    #[schema(example = "free")]
    pub plan: Option<String>,
    /// True when called with a personal access token: only the public profile is shown. A
    /// token is scoped to repositories, never to the account, so it does not see email
    /// addresses or sign-in methods.
    pub limited: bool,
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
        email: emails.iter().find(|e| e.primary).map(|e| e.address.clone()),
        emails: emails
            .into_iter()
            .map(|e| MeEmail {
                address: e.address,
                primary: e.primary,
                verified: e.verified_at.is_some(),
            })
            .collect(),
        has_password: Some(has_password),
        second_factors: Vec::new(),
        identities: state
            .store
            .identities_of(user_id)
            .await?
            .into_iter()
            .map(|i| i.provider)
            .collect(),
        created_at: user.created_at,
        plan: Some(user.plan),
        limited: false,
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
    match &principal {
        // An SSH key only ever reaches git, never this API.
        // Nor does the server acting for someone, or a CI job's token: it is no one.
        Principal::Anonymous
        | Principal::SshKey { .. }
        | Principal::OnBehalf { .. }
        | Principal::Job { .. } => Err(ApiError::unauthenticated()),
        Principal::Session { user, .. } => Ok(Json(me_for(&state, &user.id).await?)),
        // A device signed in through the device flow is the person at that device: it sees
        // the whole profile, like a browser session.
        Principal::Token { user, token } if token.kind == lorx_core::TokenKind::Access => {
            Ok(Json(me_for(&state, &user.id).await?))
        }
        Principal::Token { user, .. } => Ok(Json(Me {
            id: user.id.clone(),
            username: user.username.clone(),
            name: user.name.clone(),
            email: None,
            emails: Vec::new(),
            has_password: None,
            second_factors: Vec::new(),
            identities: Vec::new(),
            created_at: user.created_at,
            plan: None,
            limited: true,
        })),
    }
}
