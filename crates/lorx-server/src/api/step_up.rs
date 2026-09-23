//! `POST /auth/step-up`: re-enter your password before a risky action.

use std::time::Duration;

use axum::{Json, extract::State};
use chrono::{DateTime, Utc};
use lorx_core::Actor;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::{
    audit,
    auth::{context::RequestContext, password, session::CurrentUser},
    error::{ApiError, ApiResult, ErrorBody},
    state::AppState,
};

/// Wrong passwords per account per 15 minutes before step-up is refused for a while.
const ATTEMPTS: u32 = 5;

#[derive(Deserialize, ToSchema)]
pub struct StepUpRequest {
    pub password: String,
}

#[derive(Serialize, ToSchema)]
pub struct StepUp {
    /// Send this in the `x-lorx-step-up` header when retrying the risky action.
    pub step_up_id: String,
    pub expires_at: DateTime<Utc>,
}

/// Confirms it's you before a risky action (deleting a repository, creating a token, …).
/// Valid for 5 minutes, for this session only.
#[utoipa::path(
    post,
    path = "/auth/step-up",
    tag = "auth",
    request_body = StepUpRequest,
    responses(
        (status = 200, body = StepUp),
        (status = 401, description = "Not signed in, or `invalid_credentials`", body = ErrorBody),
        (status = 409, description = "`no_password`: the account has no password to confirm with", body = ErrorBody),
        (status = 429, body = ErrorBody),
    )
)]
pub async fn step_up(
    State(state): State<AppState>,
    ctx: RequestContext,
    current: CurrentUser,
    Json(req): Json<StepUpRequest>,
) -> ApiResult<Json<StepUp>> {
    let user = &current.user;
    // Each attempt reserves a hit on two counters before the password is checked, so a
    // parallel burst cannot outrun the limit: this endpoint's, and the account's sign-in
    // lockout, so a stolen session has no separate budget for guessing. A correct password
    // gives both back: only failures count.
    let window = Duration::from_secs(900);
    let fail_key = format!("stepup:user:{}", user.id);
    let login_key = format!("signin:login:{}", lorx_db::normalise_key(&user.username));
    let reserved = state
        .limits
        .hit(&fail_key, ATTEMPTS, window)
        .and_then(|()| {
            state
                .limits
                .hit(&login_key, 10, window)
                .inspect_err(|_| state.limits.refund(&fail_key))
        });
    if let Err(wait) = reserved {
        // Audited once a minute, so a flood of refused attempts cannot bury the owner's log.
        if state
            .limits
            .hit(
                &format!("audit:stepup:{}", user.id),
                1,
                Duration::from_secs(60),
            )
            .is_ok()
        {
            audit::record(
                &state,
                &ctx,
                Actor::User {
                    id: user.id.clone(),
                },
                "auth.step_up_failed",
                Some(&user.id),
                json!({ "reason": "rate_limited" }),
            )
            .await?;
        }
        return Err(ApiError::rate_limited(wait));
    }
    let refund = || {
        state.limits.refund(&fail_key);
        state.limits.refund(&login_key);
    };
    let Some(hash) = state.store.password_hash(&user.id).await? else {
        refund();
        audit::record(
            &state,
            &ctx,
            Actor::User {
                id: user.id.clone(),
            },
            "auth.step_up_failed",
            Some(&user.id),
            json!({ "reason": "no_password" }),
        )
        .await?;
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "no_password",
            "Your account has no password to confirm with.",
        ));
    };
    if !password::verify(&req.password, &hash).await {
        audit::record(
            &state,
            &ctx,
            Actor::User {
                id: user.id.clone(),
            },
            "auth.step_up_failed",
            Some(&user.id),
            json!({ "reason": "wrong_password" }),
        )
        .await?;
        return Err(ApiError::new(
            axum::http::StatusCode::UNAUTHORIZED,
            "invalid_credentials",
            "That password isn't right.",
        ));
    }
    refund();
    let ttl = chrono::Duration::seconds(state.config.auth.step_up_ttl_secs);
    let (step_up_id, expires_at) = state.store.create_step_up(&current.session.id, ttl).await?;
    audit::record(
        &state,
        &ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "auth.step_up",
        Some(&user.id),
        json!({ "session": current.session.id }),
    )
    .await?;
    Ok(Json(StepUp {
        step_up_id,
        expires_at,
    }))
}
