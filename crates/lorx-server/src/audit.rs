//! The one way to write the audit log (HAL-1482). Every security-relevant handler calls
//! `audit::record` once; nothing else writes the table.

use lorx_core::Actor;
use lorx_db::NewAuditEvent;
use serde_json::Value;

use crate::{auth::context::RequestContext, error::ApiError, state::AppState};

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
    Ok(())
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
