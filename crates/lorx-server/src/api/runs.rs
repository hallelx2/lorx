//! Runs over the API (HAL-1611): a repository's runs and each run's jobs and logs (`runs:
//! read`), and starting one by hand, cancelling, and running again (`runs: write`).

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use lorx_actions::{Trigger, spec::JobSpec};
use lorx_db::{Run, RunFilter, RunJob};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::repos::load;
use crate::{
    actions::{self, Started},
    authz::{Action, Area, Principal},
    error::{ApiError, ApiResult, ErrorBody},
    state::AppState,
};

#[derive(Serialize, ToSchema)]
pub struct RunOut {
    pub number: i64,
    pub workflow: String,
    /// `push`, `manual`, `schedule` or `change_request`
    pub trigger: String,
    /// Who set it off, when anyone did.
    pub actor: Option<String>,
    pub commit: String,
    pub branch: Option<String>,
    /// `queued`, `running`, `passed`, `failed`, `cancelled` or `error` (the workflow could not
    /// be planned: see `problems`).
    pub status: String,
    /// 1, then 2 after a re-run...
    pub attempt: i32,
    /// For `error`: what is wrong with the workflow, with lines.
    pub problems: Vec<serde_json::Value>,
    pub created_at: DateTime<Utc>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, ToSchema)]
pub struct StepOut {
    pub name: String,
    pub run: String,
    /// The step's outcome once the job has run: `passed`, `cached`, `failed`, `timed_out` or
    /// `not_run`.
    pub outcome: Option<String>,
    pub seconds: Option<f64>,
}

#[derive(Serialize, ToSchema)]
pub struct JobOut {
    pub id: String,
    /// The instance: `test (os=linux)`.
    pub key: String,
    pub job: String,
    pub level: i32,
    pub needs: Vec<String>,
    /// `waiting`, `queued`, `running`, `passed`, `cached`, `failed`, `cancelled` or `not_run`
    pub status: String,
    pub image: Option<String>,
    pub runner: Option<String>,
    pub attempt: i32,
    pub steps: Vec<StepOut>,
    /// Why it failed or did not run.
    pub error: Option<String>,
    pub queued_at: Option<DateTime<Utc>>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, ToSchema)]
pub struct RunDetail {
    #[serde(flatten)]
    pub run: RunOut,
    pub jobs: Vec<JobOut>,
}

#[derive(Serialize, ToSchema)]
pub struct RunList {
    pub items: Vec<RunOut>,
    /// Pass as `before` for the next page.
    pub next_before: Option<i64>,
}

async fn run_out(state: &AppState, r: Run) -> RunOut {
    let actor = match &r.actor_id {
        Some(id) => state
            .store
            .user_by_id(id)
            .await
            .ok()
            .flatten()
            .map(|u| u.username),
        None => None,
    };
    RunOut {
        problems: serde_json::from_str(&r.problems).unwrap_or_default(),
        number: r.number,
        workflow: r.workflow,
        trigger: r.trigger,
        actor,
        commit: r.commit_sha,
        branch: r.branch,
        status: r.status,
        attempt: r.attempt,
        created_at: r.created_at,
        started_at: r.started_at,
        finished_at: r.finished_at,
    }
}

fn job_out(j: RunJob) -> JobOut {
    let spec: Option<JobSpec> = serde_json::from_str(&j.spec).ok();
    let result: serde_json::Value = serde_json::from_str(&j.result).unwrap_or_default();
    let outcomes = result["steps"].as_array().cloned().unwrap_or_default();
    let steps = spec
        .as_ref()
        .map(|s| {
            s.steps
                .iter()
                .enumerate()
                .map(|(i, st)| StepOut {
                    name: st.name.clone(),
                    run: st.run.clone(),
                    outcome: outcomes
                        .get(i)
                        .and_then(|o| o["outcome"].as_str())
                        .map(str::to_owned),
                    seconds: outcomes.get(i).and_then(|o| o["seconds"].as_f64()),
                })
                .collect()
        })
        .unwrap_or_default();
    JobOut {
        id: j.id,
        key: j.key,
        job: j.job,
        level: j.level,
        needs: j.needs,
        status: j.status.as_str().to_owned(),
        image: spec.as_ref().and_then(|s| s.image.clone()),
        runner: spec.and_then(|s| s.runner),
        attempt: j.attempt,
        steps,
        error: result["error"].as_str().map(str::to_owned),
        queued_at: j.queued_at,
        started_at: j.started_at,
        finished_at: j.finished_at,
    }
}

async fn detail(state: &AppState, r: Run) -> ApiResult<RunDetail> {
    let jobs = state.store.run_jobs(&r.id).await?;
    Ok(RunDetail {
        run: run_out(state, r).await,
        jobs: jobs.into_iter().map(job_out).collect(),
    })
}

fn run_not_found() -> ApiError {
    ApiError::not_found("No such run.")
}

#[derive(Deserialize, IntoParams)]
pub struct RunQuery {
    pub status: Option<String>,
    pub branch: Option<String>,
    /// Only runs of this commit (a full sha).
    pub commit: Option<String>,
    /// Runs numbered below this: the previous page's `next_before`.
    pub before: Option<i64>,
    /// Up to 100; 30 by default.
    pub limit: Option<u64>,
}

/// A repository's runs, newest first.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/runs",
    tag = "runs",
    params(("owner" = String, Path), ("repo" = String, Path), RunQuery),
    responses((status = 200, body = RunList), (status = 404, body = ErrorBody))
)]
pub async fn list(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<RunQuery>,
) -> ApiResult<Json<RunList>> {
    let repo = load(&state, &principal, &owner, &name, Action::Read(Area::Runs)).await?;
    let limit = q.limit.unwrap_or(30).clamp(1, 100);
    let runs = state
        .store
        .runs_of_repo(
            &repo.id,
            &RunFilter {
                status: q.status,
                branch: q.branch,
                commit: q.commit,
                before: q.before,
            },
            limit + 1,
        )
        .await?;
    let more = runs.len() as u64 > limit;
    let mut items = Vec::new();
    for r in runs.into_iter().take(limit as usize) {
        items.push(run_out(&state, r).await);
    }
    let next_before = if more {
        items.last().map(|r| r.number)
    } else {
        None
    };
    Ok(Json(RunList { items, next_before }))
}

/// A run, with its jobs and their steps.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/runs/{number}",
    tag = "runs",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    responses((status = 200, body = RunDetail), (status = 404, body = ErrorBody))
)]
pub async fn get(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
) -> ApiResult<Json<RunDetail>> {
    let repo = load(&state, &principal, &owner, &name, Action::Read(Area::Runs)).await?;
    let r = state
        .store
        .run_by_number(&repo.id, number)
        .await?
        .ok_or_else(run_not_found)?;
    Ok(Json(detail(&state, r).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct NewRunRequest {
    /// A branch, tag or commit (default: the default branch).
    #[serde(rename = "ref")]
    pub r#ref: Option<String>,
    /// Jobs to run, with what they need (default: every job a push runs).
    #[serde(default)]
    pub jobs: Vec<String>,
}

/// Runs `.lorx/ci.yml` as it is at a ref, now: every job a push runs, or the jobs named and
/// what they need.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/runs",
    tag = "runs",
    params(("owner" = String, Path), ("repo" = String, Path)),
    request_body = NewRunRequest,
    responses(
        (status = 201, body = RunDetail),
        (status = 404, body = ErrorBody),
        (status = 422, description = "`no_workflow`, or a job that is not in it", body = ErrorBody)
    )
)]
pub async fn create(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Json(req): Json<NewRunRequest>,
) -> ApiResult<(StatusCode, Json<RunDetail>)> {
    let repo = load(&state, &principal, &owner, &name, Action::Write(Area::Runs)).await?;
    let actor = principal.user().map(|u| u.id.clone());
    let dir = state.data.repo(&repo.id);
    let at = req
        .r#ref
        .clone()
        .unwrap_or_else(|| repo.default_branch.clone());
    let commit = actions::resolve_commit(&dir, &at)
        .await
        .ok_or_else(|| ApiError::field("ref", "No such branch, tag or commit."))?;
    // A branch name when the ref is one (conditions and the list use it).
    let branch = crate::git::rev_parse(&dir, &format!("refs/heads/{at}"))
        .await
        .ok()
        .map(|_| at.clone());
    let trigger = if req.jobs.is_empty() {
        Trigger::Push {
            branch: branch.clone().unwrap_or_default(),
            changed: None,
        }
    } else {
        Trigger::Manual {
            jobs: req.jobs.clone(),
            branch: branch.clone().unwrap_or_default(),
        }
    };
    // Named jobs must exist.
    if !req.jobs.is_empty()
        && let Some(text) = crate::git::file_at(&dir, &commit, actions::WORKFLOW_FILE)
            .await
            .map_err(ApiError::internal)?
    {
        let parsed = lorx_actions::parse(&text);
        if let Some(missing) = req
            .jobs
            .iter()
            .find(|j| !parsed.workflow.jobs.contains_key(*j))
        {
            return Err(ApiError::field(
                "jobs",
                &format!(
                    "There is no job “{missing}” in {} at {at}.",
                    actions::WORKFLOW_FILE
                ),
            ));
        }
    }
    let detail_json = serde_json::json!({ "ref": at, "jobs": req.jobs });
    match actions::start(
        &state,
        &repo,
        &commit,
        branch.as_deref(),
        "manual",
        detail_json,
        actor,
        trigger,
    )
    .await
    .map_err(ApiError::internal)?
    {
        Started::Run(r) => Ok((StatusCode::CREATED, Json(detail(&state, *r).await?))),
        Started::NoWorkflow => Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "no_workflow",
            format!("There is no {} at {at}.", actions::WORKFLOW_FILE),
        )),
        Started::NothingToRun => Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "nothing_to_run",
            "Nothing in the workflow runs for that: every job was left out.",
        )),
    }
}

/// Cancels what of a run has not finished.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/runs/{number}/cancel",
    tag = "runs",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    responses((status = 200, body = RunDetail), (status = 404, body = ErrorBody))
)]
pub async fn cancel(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
) -> ApiResult<Json<RunDetail>> {
    let repo = load(&state, &principal, &owner, &name, Action::Write(Area::Runs)).await?;
    let r = state
        .store
        .run_by_number(&repo.id, number)
        .await?
        .ok_or_else(run_not_found)?;
    state.store.cancel_run(&r.id).await?;
    let r = state
        .store
        .run_by_id(&r.id)
        .await?
        .ok_or_else(run_not_found)?;
    Ok(Json(detail(&state, r).await?))
}

#[derive(Deserialize, ToSchema, Default)]
pub struct RerunRequest {
    /// Only the jobs that did not pass, and those that depend on them.
    #[serde(default)]
    pub failed_only: bool,
}

/// Runs a finished run again, as its next attempt.
#[utoipa::path(
    post,
    path = "/repos/{owner}/{repo}/runs/{number}/rerun",
    tag = "runs",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path)),
    request_body = RerunRequest,
    responses(
        (status = 200, body = RunDetail),
        (status = 404, body = ErrorBody),
        (status = 409, description = "`run_in_progress`", body = ErrorBody)
    )
)]
pub async fn rerun(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number)): Path<(String, String, i64)>,
    body: Option<Json<RerunRequest>>,
) -> ApiResult<Json<RunDetail>> {
    let repo = load(&state, &principal, &owner, &name, Action::Write(Area::Runs)).await?;
    let r = state
        .store
        .run_by_number(&repo.id, number)
        .await?
        .ok_or_else(run_not_found)?;
    if r.status == "error" {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "run_not_rerunnable",
            "That run never started: its workflow has errors. Fix them and push.",
        ));
    }
    let failed_only = body.map(|b| b.0.failed_only).unwrap_or(false);
    let r = match state.store.rerun(&r.id, failed_only).await {
        Ok(r) => r,
        Err(lorx_db::Error::RunStillGoing) => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "run_in_progress",
                "The run is still going: cancel it first.",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    Ok(Json(detail(&state, r).await?))
}

#[derive(Deserialize, IntoParams)]
pub struct LogQuery {
    /// Lines after this sequence number (the last one you have); from the start by default.
    pub after: Option<i64>,
    /// Up to 5000; 1000 by default.
    pub limit: Option<u64>,
}

#[derive(Serialize, ToSchema)]
pub struct LogLine {
    pub seq: i64,
    pub line: String,
    pub at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct JobLog {
    pub lines: Vec<LogLine>,
    /// Whether the job has finished (no more lines will come).
    pub finished: bool,
}

/// A job's log, from a point on.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/runs/{number}/jobs/{job}/log",
    tag = "runs",
    params(("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path), ("job" = String, Path), LogQuery),
    responses((status = 200, body = JobLog), (status = 404, body = ErrorBody))
)]
pub async fn log(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, number, job_id)): Path<(String, String, i64, String)>,
    Query(q): Query<LogQuery>,
) -> ApiResult<Json<JobLog>> {
    let repo = load(&state, &principal, &owner, &name, Action::Read(Area::Runs)).await?;
    let r = state
        .store
        .run_by_number(&repo.id, number)
        .await?
        .ok_or_else(run_not_found)?;
    let j = state
        .store
        .run_job(&job_id)
        .await?
        .filter(|j| j.run_id == r.id)
        .ok_or_else(|| ApiError::not_found("No such job in that run."))?;
    let lines = state
        .store
        .log_lines(
            &j.id,
            q.after.unwrap_or(0),
            q.limit.unwrap_or(1000).clamp(1, 5000),
        )
        .await?;
    Ok(Json(JobLog {
        lines: lines
            .into_iter()
            .map(|(seq, line, at)| LogLine { seq, line, at })
            .collect(),
        finished: j.status.finished(),
    }))
}
