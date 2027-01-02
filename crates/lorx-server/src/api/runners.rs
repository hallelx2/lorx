//! Runners (HAL-1612). Two sides:
//!
//! - **People** issue a one-time registration token (for their account, or for one repository
//!   they administer), list their runners and remove them. Issuing a token needs a fresh
//!   password confirmation: a runner receives their code.
//! - **Runners** trade the registration token for their own credential, then lease jobs, keep
//!   the lease with heartbeats, send log lines and report how each job went. A runner only
//!   ever leases jobs from the repositories it serves, and each job comes with a token that
//!   reads that one repository's code while the job runs.

use std::time::Duration as StdDuration;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode, header},
};
use chrono::{DateTime, Duration, Utc};
use lorx_core::{Actor, Event};
use lorx_db::{JobStatus, NewRunner, Runner, RunnerScope};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use utoipa::ToSchema;

use super::repos::load;
use crate::{
    audit,
    auth::{
        context::RequestContext,
        step_up,
        tokens::{SecretKind, new_secret, parse_secret, sha256_hex},
    },
    authz::{Action, Principal},
    error::{ApiError, ApiResult, ErrorBody},
    live::Live,
    state::AppState,
};

/// How long a registration token can be used.
pub const REGISTRATION_TTL: Duration = Duration::hours(1);
// How long a lease lasts, and how often to heartbeat: `actions.lease_secs` (HAL-2180).
/// The longest a lease request waits for a job.
pub const MAX_WAIT_SECS: u64 = 30;
/// Most log lines one request may send.
pub const MAX_LINES_PER_CALL: usize = 2_000;
/// Most characters kept of one log line.
pub const MAX_LINE_CHARS: usize = 8_192;
/// What one attempt of a job keeps of its log, in lines and bytes. Past either, the runner's
/// lines are dropped (a line says so).
pub const MAX_LOG_LINES: i64 = 100_000;
pub const MAX_LOG_BYTES: i64 = 16_000_000;
/// A runner not heard from for this long is offline.
pub const OFFLINE_AFTER: Duration = Duration::seconds(60);

// ---- people --------------------------------------------------------------------------------

#[derive(Serialize, ToSchema)]
pub struct RegistrationToken {
    /// `lorx_rr_…`: shown once. Give it to `bit runner register` within the hour.
    pub token: String,
    pub expires_at: DateTime<Utc>,
    /// The command that registers a runner with it.
    pub command: String,
}

#[derive(Serialize, ToSchema)]
pub struct RunnerOut {
    pub id: String,
    pub name: String,
    pub labels: Vec<String>,
    /// `account`, or `repo` for one repository's runner.
    pub scope: String,
    /// The repository a repo runner serves.
    pub repo_id: Option<String>,
    pub os: String,
    pub arch: String,
    pub version: String,
    /// `busy`, `idle`, `draining` or `offline`.
    pub state: String,
    /// Finishing what it holds and taking nothing new, whether online or not.
    pub draining: bool,
    /// The job it is running.
    pub job_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_seen_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, ToSchema)]
pub struct RunnerList {
    pub items: Vec<RunnerOut>,
}

fn runner_out(r: Runner) -> RunnerOut {
    let offline = r
        .last_seen_at
        .is_none_or(|t| Utc::now() - t > OFFLINE_AFTER);
    let state = if offline {
        "offline"
    } else if r.draining {
        "draining"
    } else if r.job_id.is_some() {
        "busy"
    } else {
        "idle"
    };
    RunnerOut {
        state: state.to_owned(),
        draining: r.draining,
        scope: match r.scope {
            RunnerScope::Account { .. } => "account",
            RunnerScope::Repo { .. } => "repo",
        }
        .to_owned(),
        repo_id: r.scope.repo_id().map(str::to_owned),
        id: r.id,
        name: r.name,
        labels: r.labels,
        os: r.os,
        arch: r.arch,
        version: r.version,
        job_id: r.job_id,
        created_at: r.created_at,
        last_seen_at: r.last_seen_at,
    }
}

async fn issue(
    state: &AppState,
    ctx: &RequestContext,
    principal: &Principal,
    scope: RunnerScope,
) -> ApiResult<(StatusCode, Json<RegistrationToken>)> {
    let user = principal.user().ok_or_else(ApiError::unauthenticated)?;
    let token = new_secret(SecretKind::RunnerRegistration);
    let expires_at = Utc::now() + REGISTRATION_TTL;
    state
        .store
        .create_runner_registration(&scope, &user.id, &sha256_hex(&token), expires_at)
        .await?;
    audit::record_after(
        state,
        ctx,
        Actor::User {
            id: user.id.clone(),
        },
        "runner.registration_token",
        Some(scope.owner_id()),
        serde_json::json!({ "repo": scope.repo_id() }),
    )
    .await;
    let command = format!(
        "bit runner register {} --token {token}",
        state.config.public_base()
    );
    Ok((
        StatusCode::CREATED,
        Json(RegistrationToken {
            token,
            expires_at,
            command,
        }),
    ))
}

/// A one-time token that registers a runner for every repository you own. Needs step-up.
#[utoipa::path(
    post,
    path = "/user/runners/registration-token",
    operation_id = "runners_account_registration_token",
    tag = "runners",
    responses(
        (status = 201, body = RegistrationToken),
        (status = 401, body = ErrorBody),
        (status = 403, description = "`step_up_required`, or a token rather than a session", body = ErrorBody),
    )
)]
pub async fn account_registration_token(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    headers: HeaderMap,
) -> ApiResult<(StatusCode, Json<RegistrationToken>)> {
    let user = person(&principal)?;
    step_up::require(&state, &principal, &headers).await?;
    let scope = RunnerScope::Account {
        owner_id: user.id.clone(),
    };
    issue(&state, &ctx, &principal, scope).await
}

/// A one-time token that registers a runner for this repository only. Needs admin and step-up.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/runners/registration-token",
    operation_id = "runners_repo_registration_token",
    tag = "runners",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses(
        (status = 201, body = RegistrationToken),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
    )
)]
pub async fn repo_registration_token(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    headers: HeaderMap,
    Path((owner, name)): Path<(String, String)>,
) -> ApiResult<(StatusCode, Json<RegistrationToken>)> {
    person(&principal)?;
    let repo = load(&state, &principal, &owner, &name, Action::Admin).await?;
    step_up::require(&state, &principal, &headers).await?;
    let scope = RunnerScope::Repo {
        owner_id: repo.owner_id.clone(),
        repo_id: repo.id.clone(),
    };
    issue(&state, &ctx, &principal, scope).await
}

/// Your runners: your account's, and your repositories'. Newest first.
#[utoipa::path(
    get,
    path = "/user/runners",
    operation_id = "runners_list_mine",
    tag = "runners",
    responses((status = 200, body = RunnerList), (status = 401, body = ErrorBody))
)]
pub async fn list_mine(
    State(state): State<AppState>,
    principal: Principal,
) -> ApiResult<Json<RunnerList>> {
    let user = person(&principal)?;
    let items = state
        .store
        .runners_of_owner(&user.id)
        .await?
        .into_iter()
        .map(runner_out)
        .collect();
    Ok(Json(RunnerList { items }))
}

/// The runners that can take this repository's jobs: its own and its owner's account runners.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/runners",
    operation_id = "runners_list_for_repo",
    tag = "runners",
    params(("owner" = String, Path), ("repo" = String, Path)),
    responses((status = 200, body = RunnerList), (status = 404, body = ErrorBody))
)]
pub async fn list_for_repo(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
) -> ApiResult<Json<RunnerList>> {
    person(&principal)?;
    let repo = load(&state, &principal, &owner, &name, Action::Admin).await?;
    let items = state
        .store
        .runners_for_repo(&repo.id, &repo.owner_id)
        .await?
        .into_iter()
        .map(runner_out)
        .collect();
    Ok(Json(RunnerList { items }))
}

/// Runners are managed from a browser session, like keys and tokens: a personal access token or
/// a device's, however scoped, could otherwise list, drain or remove every runner the account
/// has and stop its CI.
fn person(principal: &Principal) -> ApiResult<&lorx_core::User> {
    match principal {
        Principal::Session { user, .. } => Ok(user),
        Principal::Anonymous => Err(ApiError::unauthenticated()),
        _ => Err(crate::auth::session::session_required()),
    }
}

async fn my_runner(state: &AppState, principal: &Principal, id: &str) -> ApiResult<Runner> {
    let user = person(principal)?;
    state
        .store
        .runner_by_id(id)
        .await?
        .filter(|r| r.scope.owner_id() == user.id)
        .ok_or_else(|| ApiError::not_found("Runner not found."))
}

/// Removes a runner: its credential stops working at once, and a job it holds goes back in the
/// queue for another runner.
#[utoipa::path(
    delete,
    path = "/user/runners/{id}",
    operation_id = "runners_remove",
    tag = "runners",
    params(("id" = String, Path)),
    responses((status = 204), (status = 404, body = ErrorBody))
)]
pub async fn remove(
    State(state): State<AppState>,
    ctx: RequestContext,
    principal: Principal,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let r = my_runner(&state, &principal, &id).await?;
    state.store.delete_runner(&r.id).await?;
    // A lease it is waiting on ends now. Nobody waiting is fine.
    let _ = state.runner_changes.send(r.id.clone());
    audit::record_after(
        &state,
        &ctx,
        Actor::User {
            id: r.scope.owner_id().to_owned(),
        },
        "runner.remove",
        Some(r.scope.owner_id()),
        serde_json::json!({ "runner": r.id, "name": r.name }),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct DrainRequest {
    /// True: finish the job it holds and take no more. False: take jobs again.
    pub draining: bool,
}

/// Drains a runner (it finishes its job and takes no more), or undrains it.
#[utoipa::path(
    post,
    path = "/user/runners/{id}/drain",
    operation_id = "runners_drain",
    tag = "runners",
    params(("id" = String, Path)),
    request_body = DrainRequest,
    responses((status = 200, body = RunnerOut), (status = 404, body = ErrorBody))
)]
pub async fn drain(
    State(state): State<AppState>,
    principal: Principal,
    Path(id): Path<String>,
    Json(req): Json<DrainRequest>,
) -> ApiResult<Json<RunnerOut>> {
    let r = my_runner(&state, &principal, &id).await?;
    state.store.set_runner_draining(&r.id, req.draining).await?;
    let _ = state.runner_changes.send(r.id.clone());
    let r = my_runner(&state, &principal, &id).await?;
    Ok(Json(runner_out(r)))
}

// ---- runners -------------------------------------------------------------------------------

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
}

fn bad_credential() -> ApiError {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "invalid_runner_credential",
        "This runner isn't registered (or was removed): register it again with a new token.",
    )
}

/// The runner a request comes from, by its credential.
async fn runner_from(state: &AppState, headers: &HeaderMap) -> ApiResult<Runner> {
    let secret = bearer(headers).ok_or_else(bad_credential)?;
    if parse_secret(secret) != Some(SecretKind::Runner) {
        return Err(bad_credential());
    }
    state
        .store
        .runner_by_credential_hash(&sha256_hex(secret))
        .await?
        .ok_or_else(bad_credential)
}

fn clean_labels(labels: &[String]) -> ApiResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for l in labels {
        let l = l.trim().to_lowercase();
        if l.is_empty() {
            continue;
        }
        if l.len() > 64
            || !l
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err(ApiError::field(
                "labels",
                &format!("{l:?}: a label is letters, digits, -, _ and ., up to 64."),
            ));
        }
        if !out.contains(&l) {
            out.push(l);
        }
    }
    if out.len() > 32 {
        return Err(ApiError::field("labels", "At most 32 labels."));
    }
    Ok(out)
}

fn short(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

#[derive(Deserialize, ToSchema)]
pub struct RegisterRequest {
    /// The `lorx_rr_…` registration token.
    pub token: String,
    /// What to call it: the machine's name, say.
    pub name: String,
    /// Labels it offers, besides its os and arch (added for it).
    #[serde(default)]
    pub labels: Vec<String>,
    pub os: String,
    pub arch: String,
    pub version: String,
}

#[derive(Serialize, ToSchema)]
pub struct Registered {
    pub id: String,
    /// `lorx_rc_…`: the runner's own credential, shown once. Keep it private (0600).
    pub credential: String,
    pub runner: RunnerOut,
}

/// Registers a runner: trades a registration token (once, within the hour) for its credential.
#[utoipa::path(
    post,
    path = "/runner/register",
    operation_id = "runners_register",
    tag = "runners",
    request_body = RegisterRequest,
    responses(
        (status = 201, body = Registered),
        (status = 401, description = "`invalid_registration_token`: unknown, used or expired", body = ErrorBody),
        (status = 422, body = ErrorBody),
    )
)]
pub async fn register(
    State(state): State<AppState>,
    ctx: RequestContext,
    Json(req): Json<RegisterRequest>,
) -> ApiResult<(StatusCode, Json<Registered>)> {
    let invalid = || {
        ApiError::new(
            StatusCode::UNAUTHORIZED,
            "invalid_registration_token",
            "That registration token is unknown, already used or expired: make a new one.",
        )
    };
    if parse_secret(req.token.trim()) != Some(SecretKind::RunnerRegistration) {
        return Err(invalid());
    }
    let name = short(req.name.trim(), 100);
    if name.is_empty() {
        return Err(ApiError::field("name", "Name the runner."));
    }
    let os = short(req.os.trim(), 32).to_lowercase();
    let arch = short(req.arch.trim(), 32).to_lowercase();
    let mut labels = clean_labels(&req.labels)?;
    for implied in [&os, &arch] {
        if !implied.is_empty() && !labels.contains(implied) {
            labels.push(implied.clone());
        }
    }
    let credential = new_secret(SecretKind::Runner);
    let runner = state
        .store
        .redeem_runner_registration(
            &sha256_hex(req.token.trim()),
            NewRunner {
                name,
                labels,
                os,
                arch,
                version: short(req.version.trim(), 64),
                credential_hash: sha256_hex(&credential),
            },
        )
        .await?
        .ok_or_else(invalid)?;
    audit::record_after(
        &state,
        &ctx,
        Actor::System,
        "runner.register",
        Some(runner.scope.owner_id()),
        serde_json::json!({ "runner": runner.id, "name": runner.name, "repo": runner.scope.repo_id() }),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(Registered {
            id: runner.id.clone(),
            credential,
            runner: runner_out(runner),
        }),
    ))
}

#[derive(Deserialize, ToSchema)]
pub struct LeaseRequest {
    /// Its labels now (its os and arch are always among them).
    #[serde(default)]
    pub labels: Vec<String>,
    pub os: String,
    pub arch: String,
    pub version: String,
    /// How long to wait for a job, up to 30 seconds (0: answer at once).
    #[serde(default)]
    pub wait_secs: u64,
    /// Whether this runner puts a lease's `secrets` in the job's steps. Older runners
    /// omit it: they are given no secret values, and a job that names secrets fails
    /// rather than running with an empty environment.
    #[serde(default)]
    pub secrets: bool,
}

#[derive(Serialize, ToSchema)]
pub struct LeasedRun {
    pub id: String,
    pub number: i64,
    pub workflow: String,
    /// `owner/name`.
    pub repo: String,
    pub commit: String,
    pub branch: Option<String>,
    pub trigger: String,
    /// What a review of this run compares against: for a branch, where it left the default
    /// branch (HAL-2338); for the default branch, its previous head. Fetch it beside `commit`; it
    /// reaches steps as
    /// `LORX_BASE`. None for runs with nothing to compare against (started by hand, or the
    /// default branch's first push).
    pub base: Option<String>,
}

/// The `base` a run was started with, from its trigger detail.
pub(crate) fn run_base(detail: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(detail)
        .ok()
        .and_then(|d| d["base"].as_str().map(str::to_owned))
        .filter(|b| b.len() >= 7 && b.bytes().all(|c| c.is_ascii_hexdigit()))
}

#[derive(Serialize, ToSchema)]
pub struct CloneAccess {
    /// Fetch the commit from here, over HTTPS.
    pub url: String,
    /// `lorx_jt_…`: read access to this repository's code while the job runs. Send it as
    /// `Authorization: Bearer`, never in the URL.
    pub token: String,
}

#[derive(Serialize, ToSchema)]
pub struct LeasedJob {
    pub id: String,
    /// Which attempt this is (a job whose runner stopped answering is tried again).
    pub attempt: i32,
    /// The job instance: `test (os=linux)`.
    pub key: String,
    /// What to run: steps, env, image, timeout (lorx-actions' `JobSpec`).
    #[schema(value_type = Object)]
    pub spec: serde_json::Value,
    pub run: LeasedRun,
    pub clone: CloneAccess,
    pub lease_until: DateTime<Utc>,
    pub heartbeat_every_secs: u64,
    /// The secrets the job's spec names, by name (HAL-2343): only those, only to the runner
    /// holding the job. Put them in its steps' environment, mask them in its log, and keep them
    /// nowhere else.
    pub secrets: std::collections::BTreeMap<String, String>,
}

/// Asks for a job: the oldest queued one it can take (its labels include the job's) from the
/// repositories it serves. Waits up to `wait_secs` for one. 204 when there is none.
#[utoipa::path(
    post,
    path = "/runner/lease",
    operation_id = "runners_lease",
    tag = "runners",
    request_body = LeaseRequest,
    responses(
        (status = 200, body = LeasedJob),
        (status = 204, description = "No job for it (or it is draining)"),
        (status = 401, body = ErrorBody),
    )
)]
pub async fn lease(
    State(state): State<AppState>,
    ctx: RequestContext,
    headers: HeaderMap,
    Json(req): Json<LeaseRequest>,
) -> ApiResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let runner = runner_from(&state, &headers).await?;
    let os = short(req.os.trim(), 32).to_lowercase();
    let arch = short(req.arch.trim(), 32).to_lowercase();
    let mut labels = clean_labels(&req.labels)?;
    for implied in [&os, &arch] {
        if !implied.is_empty() && !labels.contains(implied) {
            labels.push(implied.clone());
        }
    }
    state
        .store
        .touch_runner(
            &runner.id,
            &labels,
            &os,
            &arch,
            &short(req.version.trim(), 64),
        )
        .await?;
    // A draining runner, or a server that has begun to stop, hands out nothing new.
    if runner.draining || state.draining.is_cancelled() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    // End well before the request timeout, whatever that limit is. A wait of the same
    // length as the timeout races it and the cancel often wins with 504.
    let limit_ms = state.config.request_timeout_ms.max(1);
    let max_wait =
        StdDuration::from_millis(limit_ms.saturating_sub((limit_ms / 5).max(200)).max(1));
    let asked = StdDuration::from_secs(req.wait_secs.min(MAX_WAIT_SECS));
    let deadline = tokio::time::Instant::now() + asked.min(max_wait);
    let backstop = StdDuration::from_secs(state.config.actions.lease_backstop_secs.max(1));
    // Subscribed before the first look, so a job queued between that look and the wait still
    // wakes it (HAL-2179).
    let mut events = state.live.subscribe();
    let mut changes = state.runner_changes.subscribe();
    // Whose repositories an account runner serves, to tell its jobs apart from others' without
    // asking the database on every event.
    let owner = match &runner.scope {
        RunnerScope::Account { owner_id } => {
            state.store.user_by_id(owner_id).await?.map(|u| u.username)
        }
        RunnerScope::Repo { .. } => None,
    };
    loop {
        // Asked afresh each time: a runner removed or drained while it waits gets no job, and a
        // repository created or deleted meanwhile counts. (The lease checks the runner again as
        // it commits.)
        let runner = state
            .store
            .runner_by_id(&runner.id)
            .await?
            .ok_or_else(bad_credential)?;
        if runner.draining {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        let repos = state.store.runner_repos(&runner.scope).await?;
        let token = new_secret(SecretKind::Job);
        state
            .lease_queries
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Some(l) = state
            .store
            .lease_job(
                &runner.id,
                &labels,
                &repos,
                state.config.actions.lease(),
                &sha256_hex(&token),
            )
            .await?
        {
            let repo = state
                .store
                .repo_by_id(&l.run.repo_id)
                .await?
                .ok_or_else(|| {
                    ApiError::internal(anyhow::anyhow!("a leased job's repository is gone"))
                })?;
            let full_name = format!("{}/{}", repo.owner_username, repo.name);
            // The secrets it names (HAL-2343). One that is not set, or a server with no key,
            // fails the job here with a line saying which: it never starts without them.
            let names = serde_json::from_str::<lorx_actions::spec::JobSpec>(&l.job.spec)
                .map(|s| s.secrets)
                .unwrap_or_default();
            // Published bit 0.1.7 ignores the lease's secrets map, so a job that named
            // them ran with empty variables. A runner that does not take secrets is
            // given none, and the job fails here.
            if !names.is_empty() && !req.secrets {
                let why = "This runner cannot take secrets. Upgrade it to a release that puts a job's secrets in its steps.";
                audit::record_after(
                    &state,
                    &ctx,
                    Actor::System,
                    "secret.withheld",
                    Some(&repo.owner_id),
                    serde_json::json!({
                        "repo": repo.id,
                        "job": l.job.id,
                        "runner": runner.id,
                        "names": names,
                        "why": why,
                    }),
                )
                .await;
                state
                    .store
                    .append_runner_log(
                        &l.job.id,
                        &[format!("(lorx: {why})")],
                        MAX_LOG_LINES,
                        MAX_LOG_BYTES,
                    )
                    .await?;
                state
                    .store
                    .finish_job(
                        &l.job.id,
                        &runner.id,
                        JobStatus::Failed,
                        &serde_json::json!({ "steps": [], "error": why }).to_string(),
                    )
                    .await?;
                let _ = state.log_signals.send(l.job.id.clone());
                continue;
            }
            let found = crate::secrets::for_job(
                &state,
                &repo,
                &names,
                crate::secrets::Use::Deliver {
                    commit: &l.run.commit_sha,
                },
            )
            .await
            .map_err(ApiError::internal)?;
            if let Some(why) = found.unavailable {
                // Withheld, by name and why, beside every delivery (HAL-2364).
                audit::record_after(
                    &state,
                    &ctx,
                    Actor::System,
                    "secret.withheld",
                    Some(&repo.owner_id),
                    serde_json::json!({
                        "repo": repo.id,
                        "job": l.job.id,
                        "runner": runner.id,
                        "names": names,
                        "why": why,
                    }),
                )
                .await;
                state
                    .store
                    .append_runner_log(
                        &l.job.id,
                        &[format!("(lorx: {why})")],
                        MAX_LOG_LINES,
                        MAX_LOG_BYTES,
                    )
                    .await?;
                state
                    .store
                    .finish_job(
                        &l.job.id,
                        &runner.id,
                        JobStatus::Failed,
                        &serde_json::json!({ "steps": [], "error": why }).to_string(),
                    )
                    .await?;
                let _ = state.log_signals.send(l.job.id.clone());
                // Look for another job for this runner.
                continue;
            }
            let secrets = found.values;
            if !secrets.is_empty() {
                state.job_masks.set(
                    &l.job.id,
                    lorx_actions::secrets::Masker::new(secrets.values().map(|v| v.as_str())),
                );
                audit::record_after(
                    &state,
                    &ctx,
                    Actor::System,
                    "secret.deliver",
                    Some(&repo.owner_id),
                    serde_json::json!({
                        "repo": repo.id,
                        "job": l.job.id,
                        "runner": runner.id,
                        "names": secrets.keys().collect::<Vec<_>>(),
                    }),
                )
                .await;
            }
            let spec: serde_json::Value =
                serde_json::from_str(&l.job.spec).unwrap_or(serde_json::Value::Null);
            let base = run_base(&l.run.trigger_detail);
            return Ok(Json(LeasedJob {
                id: l.job.id,
                attempt: l.job.attempt,
                key: l.job.key,
                spec,
                run: LeasedRun {
                    id: l.run.id,
                    number: l.run.number,
                    workflow: l.run.workflow,
                    repo: full_name.clone(),
                    commit: l.run.commit_sha,
                    branch: l.run.branch,
                    trigger: l.run.trigger,
                    base,
                },
                clone: CloneAccess {
                    url: format!("{}/{full_name}.git", state.config.public_base()),
                    token,
                },
                lease_until: l
                    .job
                    .lease_until
                    .unwrap_or_else(|| Utc::now() + state.config.actions.lease()),
                heartbeat_every_secs: state.config.actions.heartbeat_every_secs(),
                secrets: secrets
                    .iter()
                    .map(|(k, v)| (k.clone(), v.as_str().to_owned()))
                    .collect(),
            })
            .into_response());
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        // Nothing for it now: wait for a job it could take, a change to the runner, or the
        // backstop, whichever comes first. Reaching the deadline instead ends the wait: no job.
        let look_again = tokio::time::Instant::now() + backstop;
        let wait = Wake {
            runner: &runner,
            owner: owner.as_deref(),
            repos: &repos,
            labels: &labels,
        };
        loop {
            tokio::select! {
                () = tokio::time::sleep_until(deadline) => {
                    return Ok(StatusCode::NO_CONTENT.into_response());
                }
                () = tokio::time::sleep_until(look_again) => break,
                () = state.draining.cancelled() => {
                    return Ok(StatusCode::NO_CONTENT.into_response());
                }
                e = events.recv() => match e {
                    Ok(live) if wait.by(&live) => break,
                    Ok(_) => {}
                    // Fell behind: what it missed may have been its job. Look once, carry on.
                    Err(broadcast::error::RecvError::Lagged(_)) => break,
                    // The fan-out is gone (the server is stopping): only the backstop is left.
                    Err(broadcast::error::RecvError::Closed) => {
                        tokio::time::sleep_until(look_again.min(deadline)).await;
                        break;
                    }
                },
                c = changes.recv() => match c {
                    Ok(id) if id == runner.id => break,
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(_)) => break,
                    Err(broadcast::error::RecvError::Closed) => {
                        tokio::time::sleep_until(look_again.min(deadline)).await;
                        break;
                    }
                },
            }
        }
    }
}

/// What a waiting lease wakes for: a `job_queued` it could take.
struct Wake<'a> {
    runner: &'a Runner,
    /// The username whose repositories an account runner serves.
    owner: Option<&'a str>,
    /// The repositories it served when it last looked.
    repos: &'a [String],
    labels: &'a [String],
}

impl Wake<'_> {
    fn by(&self, live: &Live) -> bool {
        let Event::JobQueued { repo, labels, .. } = &live.event else {
            return false;
        };
        // Every label the job asks for, the runner has (what `lease_job` requires too).
        if !labels.iter().all(|l| self.labels.contains(l)) {
            return false;
        }
        let known = live
            .repo_id
            .as_ref()
            .is_some_and(|id| self.repos.contains(id));
        match &self.runner.scope {
            RunnerScope::Repo { .. } => known,
            // Or a repository of the account's made since it looked: the next look finds it.
            RunnerScope::Account { .. } => known || self.owner == Some(repo.owner.as_str()),
        }
    }
}

/// How often a runner's stream checks that the runner still exists, for a removal made through
/// another server (one made through this one ends it at once).
const STREAM_RECHECK: StdDuration = StdDuration::from_secs(60);

/// Why a runner should stop a job it holds.
#[derive(Serialize, ToSchema)]
pub struct CancelOut {
    /// The job to stop.
    pub job: String,
    /// `cancelled` (its run was cancelled, or failed fast), `given_away` (its lease ran out and
    /// it is queued for another runner), `finished` (it ended on the server some other way: its
    /// last attempt's lease ran out), or `gone` (it stopped being this runner's while the stream
    /// was behind). A runner ignores one about a job it has already reported.
    pub reason: String,
}

/// Tells a runner, as it happens, to stop a job it holds (HAL-2181): the first event is `ready`,
/// then `cancel` (a `CancelOut`) whenever one of its jobs is cancelled or given away. The stream
/// ends if the runner is removed. A runner that never opens it, or loses it, still hears at its
/// next heartbeat.
#[utoipa::path(
    get,
    path = "/runner/stream",
    operation_id = "runners_stream",
    tag = "runners",
    responses(
        (status = 200, description = "`text/event-stream`: `ready`, then `cancel` events.", content_type = "text/event-stream", body = CancelOut),
        (status = 401, body = ErrorBody),
        (status = 404, description = "This server does not offer it (`actions.runner_stream` is off)", body = ErrorBody),
    )
)]
pub async fn stream(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<
    axum::response::sse::Sse<
        impl futures_util::Stream<Item = Result<axum::response::sse::Event, std::convert::Infallible>>,
    >,
> {
    use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
    if !state.config.actions.runner_stream {
        return Err(ApiError::not_found(
            "This server does not stream to runners.",
        ));
    }
    let runner = runner_from(&state, &headers).await?;
    // Subscribed before reading what it holds, so a job it starts or loses in between is seen.
    let mut events = state.live.subscribe();
    let mut changes = state.runner_changes.subscribe();
    let mut held: std::collections::HashSet<String> = state
        .store
        .jobs_held_by(&runner.id)
        .await?
        .into_iter()
        .collect();
    let (tx, rx) = tokio::sync::mpsc::channel::<SseEvent>(16);
    let _ = tx.send(SseEvent::default().event("ready").data("{}")).await;
    tokio::spawn(async move {
        let mut recheck_at = tokio::time::Instant::now() + STREAM_RECHECK;
        loop {
            let cancel = tokio::select! {
                () = state.draining.cancelled() => return,
                () = state.shutdown.cancelled() => return,
                () = tx.closed() => return,
                () = tokio::time::sleep_until(recheck_at) => {
                    // Removed through another server: its stream ends.
                    if matches!(state.store.runner_by_id(&runner.id).await, Ok(None)) {
                        return;
                    }
                    recheck_at = tokio::time::Instant::now() + STREAM_RECHECK;
                    continue;
                }
                c = changes.recv() => match c {
                    Ok(id) if id == runner.id => {
                        if matches!(state.store.runner_by_id(&runner.id).await, Ok(None)) {
                            return;
                        }
                        continue;
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => return,
                },
                e = events.recv() => match e {
                    Ok(live) => match &live.event {
                        Event::JobStarted { job, runner: by, .. } => {
                            if *by == runner.id {
                                held.insert(job.clone());
                            } else {
                                held.remove(job);
                            }
                            continue;
                        }
                        Event::JobFinished { job, status, .. } if held.remove(job) => {
                            // Said whoever ended it: a runner reporting a job has already let
                            // it go, and takes no notice.
                            let reason = if status == "cancelled" { "cancelled" } else { "finished" };
                            CancelOut { job: job.clone(), reason: reason.into() }
                        }
                        Event::JobQueued { job, .. } if held.remove(job) => {
                            CancelOut { job: job.clone(), reason: "given_away".into() }
                        }
                        _ => continue,
                    },
                    // Fell behind: what it holds is read again, and anything it lost meanwhile
                    // reaches it at its next heartbeat.
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let Ok(now) = state.store.jobs_held_by(&runner.id).await else {
                            continue;
                        };
                        let now: std::collections::HashSet<String> = now.into_iter().collect();
                        // What it lost meanwhile, it is told about now.
                        let gone: Vec<String> = held.difference(&now).cloned().collect();
                        held = now;
                        for job in gone {
                            let Ok(ev) = SseEvent::default()
                                .event("cancel")
                                .json_data(CancelOut { job, reason: "gone".into() })
                            else {
                                continue;
                            };
                            if tx.send(ev).await.is_err() {
                                return;
                            }
                        }
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => return,
                },
            };
            let Ok(ev) = SseEvent::default().event("cancel").json_data(&cancel) else {
                continue;
            };
            if tx.send(ev).await.is_err() {
                return;
            }
        }
    });
    let out = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv()
            .await
            .map(|ev| (Ok::<_, std::convert::Infallible>(ev), rx))
    });
    Ok(Sse::new(out).keep_alive(KeepAlive::new().interval(StdDuration::from_secs(15))))
}

/// The job, if this runner holds it.
async fn held_job(state: &AppState, runner: &Runner, job_id: &str) -> ApiResult<lorx_db::RunJob> {
    state
        .store
        .run_job(job_id)
        .await?
        .filter(|j| j.runner_id.as_deref() == Some(runner.id.as_str()))
        .ok_or_else(|| ApiError::not_found("This runner doesn't hold that job."))
}

#[derive(Serialize, ToSchema)]
pub struct Heartbeat {
    /// False: the job was cancelled or given to another runner. Stop it now.
    #[serde(rename = "continue")]
    pub keep_going: bool,
    pub lease_until: Option<DateTime<Utc>>,
}

/// Keeps the lease on a job. `continue: false` means stop: it was cancelled, or given away.
#[utoipa::path(
    post,
    path = "/runner/jobs/{id}/heartbeat",
    operation_id = "runners_heartbeat",
    tag = "runners",
    params(("id" = String, Path)),
    responses((status = 200, body = Heartbeat), (status = 401, body = ErrorBody))
)]
pub async fn heartbeat(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> ApiResult<Json<Heartbeat>> {
    let runner = runner_from(&state, &headers).await?;
    let keep_going = state
        .store
        .heartbeat_job(&id, &runner.id, state.config.actions.lease())
        .await?;
    let lease_until = if keep_going {
        state.store.run_job(&id).await?.and_then(|j| j.lease_until)
    } else {
        None
    };
    Ok(Json(Heartbeat {
        keep_going,
        lease_until,
    }))
}

#[derive(Deserialize, ToSchema)]
pub struct LogLines {
    pub lines: Vec<String>,
}

/// Adds lines to a job's log, in order.
#[utoipa::path(
    post,
    path = "/runner/jobs/{id}/logs",
    operation_id = "runners_logs",
    tag = "runners",
    params(("id" = String, Path)),
    request_body = LogLines,
    responses((status = 204), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub async fn logs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<LogLines>,
) -> ApiResult<StatusCode> {
    let runner = runner_from(&state, &headers).await?;
    let job = held_job(&state, &runner, &id).await?;
    if job.status != JobStatus::Running {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "job_not_running",
            "That job isn't running any more.",
        ));
    }
    if req.lines.len() > MAX_LINES_PER_CALL {
        return Err(ApiError::field(
            "lines",
            &format!("At most {MAX_LINES_PER_CALL} lines a call."),
        ));
    }
    // Masked again here (HAL-2343), whatever the runner did: a line is stored without the
    // job's secrets in it.
    let masker = crate::secrets::masker_for(&state, &job)
        .await
        .map_err(ApiError::internal)?;
    let lines: Vec<String> = req
        .lines
        .iter()
        .map(|l| masker.mask(&l.chars().take(MAX_LINE_CHARS).collect::<String>()))
        .collect();
    state
        .store
        .append_runner_log(&id, &lines, MAX_LOG_LINES, MAX_LOG_BYTES)
        .await?;
    // Open log streams read the new lines now (HAL-2182). Nobody watching is fine.
    let _ = state.log_signals.send(id);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
pub struct FinishRequest {
    /// `passed`, `cached`, `failed` or `cancelled`.
    pub outcome: String,
    /// The steps' outcomes and any error (lorx-actions' `JobResult`), stored as it is.
    #[schema(value_type = Object)]
    pub result: serde_json::Value,
}

/// Reports how a job went. 409 when the job is no longer this runner's to finish.
#[utoipa::path(
    post,
    path = "/runner/jobs/{id}/finish",
    operation_id = "runners_finish",
    tag = "runners",
    params(("id" = String, Path)),
    request_body = FinishRequest,
    responses((status = 204), (status = 409, description = "`job_not_held`", body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub async fn finish(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<FinishRequest>,
) -> ApiResult<StatusCode> {
    let runner = runner_from(&state, &headers).await?;
    let status = match req.outcome.as_str() {
        "passed" => JobStatus::Passed,
        "cached" => JobStatus::Cached,
        "failed" => JobStatus::Failed,
        "cancelled" => JobStatus::Cancelled,
        _ => {
            return Err(ApiError::field(
                "outcome",
                "passed, cached, failed or cancelled",
            ));
        }
    };
    // Its errors and step names are stored, and shown: masked too (HAL-2343), string by string
    // before it is serialised, so an escaped secret is still found.
    let mut value = req.result.clone();
    if let Ok(job) = held_job(&state, &runner, &id).await {
        let masker = crate::secrets::masker_for(&state, &job)
            .await
            .map_err(ApiError::internal)?;
        crate::secrets::mask_json(&masker, &mut value);
    }
    let result = serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_owned());
    if result.len() > 1_000_000 {
        return Err(ApiError::field("result", "The result is too large."));
    }
    if !state
        .store
        .finish_job(&id, &runner.id, status, &result)
        .await?
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "job_not_held",
            "That job isn't this runner's any more (cancelled, or given to another runner).",
        ));
    }
    // Only now, finished by the runner that held it: a stray finish from anyone else never lets
    // go of a running job's masker.
    state.job_masks.forget(&id);
    let _ = state.log_signals.send(id);
    Ok(StatusCode::NO_CONTENT)
}
