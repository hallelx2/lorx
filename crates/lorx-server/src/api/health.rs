use std::time::Instant;

use axum::{Json, extract::State, http::StatusCode};
use serde::Serialize;
use utoipa::ToSchema;

use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct Health {
    /// `ok` when every check passes, `degraded` otherwise.
    #[schema(example = "ok")]
    pub status: &'static str,
    /// Server version.
    #[schema(example = "0.0.1")]
    pub version: &'static str,
    /// This installation's id, created on first start.
    pub instance_id: Option<String>,
    pub uptime_seconds: u64,
    pub database: Check,
    pub storage: Check,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Check {
    /// `ok` or `failing`. Causes are logged, not returned.
    pub status: &'static str,
    /// For the database: `sqlite` or `postgres`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend: Option<&'static str>,
    pub latency_ms: u64,
}

/// Liveness and readiness: the database answers and the schema is present, and the data
/// directory is writable.
#[utoipa::path(
    get,
    path = "/health",
    tag = "meta",
    responses(
        (status = 200, description = "Every check passed", body = Health),
        (status = 503, description = "At least one check failed", body = Health),
    )
)]
pub async fn health(State(state): State<AppState>) -> (StatusCode, Json<Health>) {
    let t = Instant::now();
    let instance = match state.store.ping().await {
        Ok(()) => state.store.instance().await,
        Err(e) => Err(e),
    };
    let db_ms = t.elapsed().as_millis() as u64;
    if let Err(e) = &instance {
        tracing::error!(error = %e, "health: database check failed");
    }

    let t = Instant::now();
    let storage = state.data.check_writable().await;
    let storage_ms = t.elapsed().as_millis() as u64;
    if let Err(e) = &storage {
        tracing::error!(error = %e, "health: storage check failed");
    }

    let ok = instance.is_ok() && storage.is_ok();
    let body = Health {
        status: if ok { "ok" } else { "degraded" },
        version: env!("CARGO_PKG_VERSION"),
        instance_id: instance.as_ref().ok().map(|i| i.id.clone()),
        uptime_seconds: state.started.elapsed().as_secs(),
        database: Check {
            status: if instance.is_ok() { "ok" } else { "failing" },
            backend: Some(state.store.backend().as_str()),
            latency_ms: db_ms,
        },
        storage: Check {
            status: if storage.is_ok() { "ok" } else { "failing" },
            backend: None,
            latency_ms: storage_ms,
        },
    };
    (
        if ok {
            StatusCode::OK
        } else {
            StatusCode::SERVICE_UNAVAILABLE
        },
        Json(body),
    )
}
