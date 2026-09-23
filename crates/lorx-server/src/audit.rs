//! The one way to write the audit log (HAL-1482). Every security-relevant handler calls
//! `audit::record` once; nothing else writes the table.

use std::cell::Cell;

use axum::{
    extract::{Request, State},
    middleware::Next,
    response::Response,
};
use lorx_core::Actor;
use lorx_db::NewAuditEvent;
use serde_json::Value;

use crate::{auth::context::RequestContext, error::ApiError, state::AppState};

tokio::task_local! {
    /// Set while an auth request is handled; `record` marks it so the fallback knows.
    static RECORDED: Cell<bool>;
}

pub async fn record(
    state: &AppState,
    ctx: &RequestContext,
    actor: Actor,
    action: &str,
    subject_user_id: Option<&str>,
    details: Value,
) -> Result<(), ApiError> {
    state
        .store
        .record_audit(NewAuditEvent {
            actor,
            action,
            subject_user_id,
            ip: ctx.ip.as_deref(),
            user_agent: ctx.user_agent.as_deref(),
            request_id: &ctx.request_id,
            details,
        })
        .await?;
    let _ = RECORDED.try_with(|r| r.set(true));
    Ok(())
}

/// Guarantees one audit event per request under `/api/v1/auth/`: when a handler returned
/// without recording one (a rate limit, a CSRF or validation failure, a lost race), this writes
/// `auth.<endpoint>_rejected` with the status and error code.
pub async fn fallback(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let path = req.uri().path().to_owned();
    let Some(endpoint) = path
        .strip_prefix("/api/v1/auth/")
        .map(|e| e.replace('/', "_"))
    else {
        return next.run(req).await;
    };
    let (parts, body) = req.into_parts();
    let ctx = RequestContext::from_parts(&parts, &state);
    let req = Request::from_parts(parts, body);
    let (res, recorded) = RECORDED
        .scope(Cell::new(false), async {
            let res = next.run(req).await;
            (res, RECORDED.with(Cell::get))
        })
        .await;
    if !recorded && !endpoint.is_empty() && endpoint != "csrf" {
        let code = res
            .extensions()
            .get::<crate::error::ErrorCode>()
            .map(|c| c.0.clone());
        let details = serde_json::json!({ "status": res.status().as_u16(), "code": code });
        if let Err(e) = record(
            &state,
            &ctx,
            Actor::Anonymous,
            &format!("auth.{endpoint}_rejected"),
            None,
            details,
        )
        .await
        {
            tracing::error!(error = ?e, "audit fallback failed");
        }
    }
    res
}

/// Deletes events older than the retention window, then again every six hours.
pub fn spawn_retention(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(6 * 3600));
        loop {
            tick.tick().await;
            let cutoff =
                chrono::Utc::now() - chrono::Duration::days(state.config.auth.audit_retention_days);
            match state.store.delete_audit_before(cutoff).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(deleted = n, "audit retention"),
                Err(e) => tracing::error!(error = %e, "audit retention failed"),
            }
        }
    });
}
