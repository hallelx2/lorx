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

/// Records an event after the change it describes has already happened: a failure is logged
/// rather than turned into an error response for a change that did take place.
pub async fn record_after(
    state: &AppState,
    ctx: &RequestContext,
    actor: Actor,
    action: &str,
    subject_user_id: Option<&str>,
    details: Value,
) {
    if let Err(e) = record(state, ctx, actor, action, subject_user_id, details).await {
        tracing::error!(error = ?e, action, "could not record an audit event for a completed change");
    }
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
    // Read-only lookups that never refuse anyone are not auth events.
    if !recorded && !endpoint.is_empty() && !matches!(endpoint.as_str(), "csrf" | "providers") {
        let code = res
            .extensions()
            .get::<crate::error::ErrorCode>()
            .map(|c| c.0.clone());
        // A flood of refused requests must not become a flood of rows: at most one fallback
        // event per endpoint, source and error code per minute. The first of a burst is kept,
        // which is what an investigation needs.
        let dedupe = format!(
            "audit:fallback:{endpoint}:{}:{}",
            crate::auth::context::limit_key_for_ip(ctx.ip.as_deref()),
            code.as_deref().unwrap_or("-")
        );
        if state
            .limits
            .hit(&dedupe, 1, std::time::Duration::from_secs(60))
            .is_err()
        {
            return res;
        }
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
        // Hourly: pending sign-ups live 15 minutes at a time, the audit window is a year.
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            tokio::select! {
                () = state.shutdown.cancelled() => break,
                _ = tick.tick() => {}
            }
            let cutoff =
                chrono::Utc::now() - chrono::Duration::days(state.config.auth.audit_retention_days);
            match state.store.delete_audit_before(cutoff).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(deleted = n, "audit retention"),
                Err(e) => tracing::error!(error = %e, "audit retention failed"),
            }
            match crate::repos::purge_due(&state).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(purged = n, "purged deleted repositories"),
                Err(e) => tracing::error!(error = %e, "repository purge failed"),
            }
            match crate::repos::sweep_orphans(&state).await {
                Ok(0) => {}
                Ok(n) => tracing::warn!(swept = n, "removed orphaned repository directories"),
                Err(e) => tracing::error!(error = %e, "orphan sweep failed"),
            }
            // Code cache entries are keyed by commit and never stale, only unused.
            match state
                .store
                .code_cache_sweep(chrono::Utc::now() - chrono::Duration::days(30))
                .await
            {
                Ok(0) => {}
                Ok(n) => tracing::info!(removed = n, "code cache sweep"),
                Err(e) => tracing::error!(error = %e, "code cache sweep failed"),
            }
            if let Err(e) = state.store.delete_old_oauth_flows().await {
                tracing::error!(error = %e, "OAuth flow cleanup failed");
            }
            if let Err(e) = state.store.delete_dead_device_tokens().await {
                tracing::error!(error = %e, "device token cleanup failed");
            }
            if let Err(e) = state.store.delete_old_device_authorizations().await {
                tracing::error!(error = %e, "device authorization cleanup failed");
            }
            if let Err(e) = state.store.delete_expired_step_ups().await {
                tracing::error!(error = %e, "step-up cleanup failed");
            }
            match state.store.delete_stale_pending_signups().await {
                Ok(0) => {}
                Ok(n) => tracing::info!(deleted = n, "removed expired or used pending sign-ups"),
                Err(e) => tracing::error!(error = %e, "pending sign-up cleanup failed"),
            }
        }
    });
}
