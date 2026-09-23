//! The signed-in account's own settings and history.

use axum::{
    Json,
    extract::{Query, State},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::{
    auth::session::CurrentUser,
    error::{ApiResult, ErrorBody},
    state::AppState,
};

#[derive(Deserialize, IntoParams)]
pub struct Page {
    /// The `next_cursor` of the previous page.
    pub cursor: Option<String>,
    /// Up to 100; 50 by default.
    pub limit: Option<u64>,
}

#[derive(Serialize, ToSchema)]
pub struct SecurityEvent {
    pub id: String,
    pub occurred_at: chrono::DateTime<chrono::Utc>,
    /// `auth.signin`, `auth.password_reset`, …
    pub action: String,
    /// `user` (you), `anonymous` (e.g. a failed sign-in) or `system`.
    pub actor: String,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub request_id: String,
    pub details: serde_json::Value,
}

#[derive(Serialize, ToSchema)]
pub struct SecurityEvents {
    pub items: Vec<SecurityEvent>,
    pub next_cursor: Option<String>,
}

/// Security events on your account, newest first: sign-ins (and failed ones), password resets
/// and, from later steps, tokens, keys and factors.
#[utoipa::path(
    get,
    path = "/user/security-events",
    tag = "account",
    params(Page),
    responses((status = 200, body = SecurityEvents), (status = 401, body = ErrorBody))
)]
pub async fn security_events(
    State(state): State<AppState>,
    current: CurrentUser,
    Query(page): Query<Page>,
) -> ApiResult<Json<SecurityEvents>> {
    let limit = page.limit.unwrap_or(50).clamp(1, 100);
    let mut rows = state
        .store
        .audit_for_user(&current.user.id, page.cursor.as_deref(), limit + 1)
        .await?;
    let next_cursor = (rows.len() as u64 > limit).then(|| {
        rows.truncate(limit as usize);
        rows.last().map(|r| r.id.clone())
    });
    Ok(Json(SecurityEvents {
        items: rows
            .into_iter()
            .map(|e| SecurityEvent {
                id: e.id,
                occurred_at: e.occurred_at,
                action: e.action,
                actor: match e.actor {
                    lorx_core::Actor::User { .. } => "user".into(),
                    lorx_core::Actor::Anonymous => "anonymous".into(),
                    lorx_core::Actor::System => "system".into(),
                },
                ip: e.ip,
                user_agent: e.user_agent,
                request_id: e.request_id,
                details: e.details,
            })
            .collect(),
        next_cursor: next_cursor.flatten(),
    }))
}
