//! Step-up: proof that the person at a session just re-authenticated, required before risky
//! actions (docs/API.md, Conventions: anything that could remove a protection or mint lasting
//! access).
//!
//! Until passkeys land (Step 1b) a step-up is the password, re-entered at `POST
//! /api/v1/auth/step-up`, which answers a `step_up_id` the client sends back in
//! `x-lorx-step-up`. It lasts `auth.step_up_ttl_secs` and only for the session that made it. A
//! session younger than `auth.step_up_grace_secs` counts as stepped up already. Only browser
//! sessions can step up: a token can never perform a risky action.

use axum::http::HeaderMap;

use lorx_core::Session;

use crate::{authz::Principal, error::ApiError, state::AppState};

pub const HEADER: &str = "x-lorx-step-up";

pub fn required() -> ApiError {
    ApiError::forbidden(
        "step_up_required",
        "Confirm it's you: re-enter your password (POST /api/v1/auth/step-up), then retry with the x-lorx-step-up header.",
    )
}

/// Succeeds if the caller has stepped up; otherwise answers `403 step_up_required` (or 401).
pub async fn require(
    state: &AppState,
    principal: &Principal,
    headers: &HeaderMap,
) -> Result<(), ApiError> {
    let Some(session) = principal.session() else {
        return Err(match principal {
            Principal::Anonymous => ApiError::unauthenticated(),
            _ => ApiError::forbidden(
                "session_required",
                "This needs a signed-in browser session, not a token.",
            ),
        });
    };
    require_session(state, session, headers).await
}

/// As [`require`], for a handler that already holds the caller's session.
pub async fn require_session(
    state: &AppState,
    session: &Session,
    headers: &HeaderMap,
) -> Result<(), ApiError> {
    let grace = chrono::Duration::seconds(state.config.auth.step_up_grace_secs);
    if chrono::Utc::now() - session.created_at < grace {
        return Ok(());
    }
    let Some(id) = headers.get(HEADER).and_then(|v| v.to_str().ok()) else {
        return Err(required());
    };
    if state.store.step_up_valid(id.trim(), &session.id).await? {
        Ok(())
    } else {
        Err(required())
    }
}
