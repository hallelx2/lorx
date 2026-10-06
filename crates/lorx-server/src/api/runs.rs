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
    /// What a review of this run compares against, as its runner's `LORX_BASE`: for a branch,
    /// where it left the default branch (HAL-2338); for the default branch, its previous head.
    /// None for runs with nothing to compare against.
    pub base: Option<String>,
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
    /// The `runner:` labels the job asks for.
    pub runner: Option<String>,
    /// The name of the runner that took it (its last attempt's), while that runner exists.
    pub ran_on: Option<String>,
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
        base: super::runners::run_base(&r.trigger_detail),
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

fn job_out(j: RunJob, ran_on: Option<String>) -> JobOut {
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
        ran_on,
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
    // Each runner's name, once: a run's jobs mostly share a few.
    let mut names = std::collections::HashMap::<String, Option<String>>::new();
    for id in jobs.iter().filter_map(|j| j.runner_id.as_deref()) {
        if !names.contains_key(id) {
            let name = state.store.runner_by_id(id).await?.map(|r| r.name);
            names.insert(id.to_owned(), name);
        }
    }
    Ok(RunDetail {
        run: run_out(state, r).await,
        jobs: jobs
            .into_iter()
            .map(|j| {
                let ran_on = j
                    .runner_id
                    .as_ref()
                    .and_then(|id| names.get(id).cloned().flatten());
                job_out(j, ran_on)
            })
            .collect(),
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
    operation_id = "runs_list",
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
    operation_id = "runs_get",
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
    /// Only this workflow (`.lorx/actions/<name>.yml`).
    pub workflow: Option<String>,
    /// Jobs to run, with what they need: `job`, or `workflow:job` (default: every job a push
    /// runs).
    #[serde(default)]
    pub jobs: Vec<String>,
}

#[derive(Serialize, ToSchema)]
pub struct StartedRuns {
    /// One run per workflow started.
    pub items: Vec<RunDetail>,
}

/// Runs the workflows as they are at a ref, now: every job a push runs, in every workflow (or
/// the one named), or the jobs named and what they need. One run per workflow.
#[utoipa::path(
    operation_id = "runs_create",
    post,
    path = "/repos/{owner}/{repo}/runs",
    tag = "runs",
    params(("owner" = String, Path), ("repo" = String, Path)),
    request_body = NewRunRequest,
    responses(
        (status = 201, body = StartedRuns),
        (status = 404, body = ErrorBody),
        (status = 422, description = "`no_workflow`, `nothing_to_run`, or a job or workflow that is not there", body = ErrorBody)
    )
)]
pub async fn create(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name)): Path<(String, String)>,
    Json(req): Json<NewRunRequest>,
) -> ApiResult<(StatusCode, Json<StartedRuns>)> {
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
    let set = actions::workflows_at(&dir, &commit)
        .await
        .map_err(ApiError::internal)?;
    if set.is_empty() {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "no_workflow",
            format!(
                "There are no workflows in {}/ at {at}.",
                lorx_actions::workflows::DIR
            ),
        ));
    }
    if let Some(w) = &req.workflow
        && set.get(w).is_none()
    {
        return Err(ApiError::field(
            "workflow",
            &format!("There is no workflow “{w}” at {at}."),
        ));
    }
    // Each named job, as (workflow, job): `workflow:job`, or a job only one workflow has.
    let mut wanted: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for asked in &req.jobs {
        let (wf, job) = match (
            asked.split_once(lorx_actions::workflows::SEP),
            &req.workflow,
        ) {
            (Some((wf, _)), Some(only)) if wf != only => {
                return Err(ApiError::field(
                    "jobs",
                    &format!("“{asked}” is not in the workflow “{only}” that was asked for."),
                ));
            }
            (Some((wf, job)), _) => (wf.to_owned(), job.to_owned()),
            (None, Some(wf)) => (wf.clone(), asked.clone()),
            (None, None) => {
                let having: Vec<&str> = set
                    .workflows
                    .iter()
                    .filter(|w| w.parsed.workflow.jobs.contains_key(asked))
                    .map(|w| w.name.as_str())
                    .collect();
                match having.as_slice() {
                    [one] => ((*one).to_owned(), asked.clone()),
                    [] => {
                        return Err(ApiError::field(
                            "jobs",
                            &format!("There is no job “{asked}” in any workflow at {at}."),
                        ));
                    }
                    many => {
                        return Err(ApiError::field(
                            "jobs",
                            &format!(
                                "“{asked}” is a job in {}: say which, like {}:{asked}.",
                                many.join(" and "),
                                many[0]
                            ),
                        ));
                    }
                }
            }
        };
        match set.get(&wf) {
            Some(w) if w.parsed.workflow.jobs.contains_key(&job) => {
                wanted.entry(wf).or_default().push(job)
            }
            Some(w) => {
                return Err(ApiError::field(
                    "jobs",
                    &format!("There is no job “{job}” in {}.", w.path),
                ));
            }
            None => {
                return Err(ApiError::field(
                    "jobs",
                    &format!("There is no workflow “{wf}” at {at}."),
                ));
            }
        }
    }
    let branch_name = branch.clone().unwrap_or_default();
    let detail_json = serde_json::json!({ "ref": at, "workflow": req.workflow, "jobs": req.jobs });
    let started = actions::start(
        &state,
        &repo,
        &commit,
        branch.as_deref(),
        "manual",
        detail_json,
        actor,
        |w| {
            if req.jobs.is_empty() {
                match &req.workflow {
                    // A workflow asked for by name runs whole, scheduled jobs included.
                    Some(name) if name == &w.name => Some(Trigger::Manual {
                        jobs: w.parsed.workflow.jobs.keys().cloned().collect(),
                        branch: branch_name.clone(),
                    }),
                    Some(_) => None,
                    // Everything: what a push that changed everything would run.
                    None => Some(Trigger::Push {
                        branch: branch_name.clone(),
                        changed: None,
                    }),
                }
            } else {
                wanted.get(&w.name).map(|jobs| Trigger::Manual {
                    jobs: jobs.clone(),
                    branch: branch_name.clone(),
                })
            }
        },
        &[],
    )
    .await
    .map_err(ApiError::internal)?;
    match started {
        Started::Runs(runs) => {
            let mut items = Vec::new();
            for r in runs {
                items.push(detail(&state, r).await?);
            }
            Ok((StatusCode::CREATED, Json(StartedRuns { items })))
        }
        Started::NoWorkflow => Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "no_workflow",
            format!(
                "There are no workflows in {}/ at {at}.",
                lorx_actions::workflows::DIR
            ),
        )),
        Started::NothingToRun => Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "nothing_to_run",
            "Nothing in the workflows runs for that: every job was left out.",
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

/// How often an open log stream reads its job again with no signal: lines written through
/// another server, and the job finishing there.
const LOG_STREAM_LOOK: std::time::Duration = std::time::Duration::from_secs(5);
/// Most lines in one `lines` event.
const LOG_STREAM_PAGE: u64 = 1000;

/// New lines of a job's log, as its stream sends them (named apart from the runner's
/// `LogLines`, the plain strings a runner posts).
#[derive(Serialize, ToSchema)]
pub struct JobLogLines {
    pub lines: Vec<LogLine>,
}

/// A job's log as it is written (HAL-2182): Server-Sent Events. `lines` carries new lines in
/// order, its id the last line's `seq`; `finished` says the job is done and nothing more will
/// come, and ends the stream. It starts after `after`, or after `Last-Event-ID` when the browser
/// reconnects, so a dropped connection loses nothing and repeats nothing.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/runs/{number}/jobs/{job}/log/stream",
    tag = "runs",
    params(
        ("owner" = String, Path), ("repo" = String, Path), ("number" = i64, Path), ("job" = String, Path),
        LogQuery,
        ("Last-Event-ID" = Option<String>, Header, description = "Resume after this line's seq (EventSource sends it on reconnecting).")
    ),
    responses(
        (status = 200, description = "`text/event-stream`: `lines` events, then `finished`.", content_type = "text/event-stream", body = JobLogLines),
        (status = 404, body = ErrorBody),
        (status = 429, description = "Too many streams open at once", body = ErrorBody)
    )
)]
pub async fn log_stream(
    State(state): State<AppState>,
    ctx: crate::auth::context::RequestContext,
    principal: Principal,
    headers: axum::http::HeaderMap,
    Path((owner, name, number, job_id)): Path<(String, String, i64, String)>,
    Query(q): Query<LogQuery>,
) -> ApiResult<
    axum::response::sse::Sse<
        impl futures_util::Stream<Item = Result<axum::response::sse::Event, std::convert::Infallible>>,
    >,
> {
    use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
    let repo = load(&state, &principal, &owner, &name, Action::Read(Area::Runs)).await?;
    let run_id = state
        .store
        .run_by_number(&repo.id, number)
        .await?
        .ok_or_else(run_not_found)?
        .id;
    let job = state
        .store
        .run_job(&job_id)
        .await?
        .filter(|j| j.run_id == run_id)
        .ok_or_else(|| ApiError::not_found("No such job in that run."))?;
    let resume = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<i64>().ok());
    let mut cursor = resume.or(q.after).unwrap_or(0).max(0);
    // Counted with the caller's other live streams, against the same limits.
    let slot = state
        .live
        .take(&crate::live::client_key(&principal, &ctx))
        .ok_or_else(|| ApiError::rate_limited(std::time::Duration::from_secs(5)))?;
    let mut principal = principal;
    // Subscribed before the first read, so lines written in between still wake it.
    let mut signals = state.log_signals.subscribe();
    let mut events = state.live.subscribe();
    let (tx, rx) = tokio::sync::mpsc::channel::<SseEvent>(8);
    let job_id = job.id;
    tokio::spawn(async move {
        let _slot = slot;
        // As often as live event streams check theirs (`live.recheck_secs`).
        let recheck_every = std::time::Duration::from_secs(state.config.live.recheck_secs.max(1));
        let mut recheck_at = tokio::time::Instant::now() + recheck_every;
        // Set once the job is seen finished: one more read, then `finished`, so lines posted
        // just before the finish are never left behind.
        let mut last_read = false;
        loop {
            // Everything after the cursor, a page at a time; then, if the job has finished, say
            // so and end.
            loop {
                let lines = match state
                    .store
                    .log_lines(&job_id, cursor, LOG_STREAM_PAGE)
                    .await
                {
                    Ok(l) => l,
                    Err(e) => {
                        tracing::warn!(error = %e, "reading a job's log for its stream failed");
                        return;
                    }
                };
                let Some((last, _, _)) = lines.last() else {
                    break;
                };
                let last = *last;
                let full = lines.len() as u64 == LOG_STREAM_PAGE;
                let body = JobLogLines {
                    lines: lines
                        .into_iter()
                        .map(|(seq, line, at)| LogLine { seq, line, at })
                        .collect(),
                };
                let Ok(ev) = SseEvent::default()
                    .id(last.to_string())
                    .event("lines")
                    .json_data(&body)
                else {
                    return;
                };
                if tx.send(ev).await.is_err() {
                    return;
                }
                cursor = last;
                if !full {
                    break;
                }
            }
            if last_read {
                let _ = tx
                    .send(SseEvent::default().event("finished").data("{}"))
                    .await;
                return;
            }
            match state.store.run_job(&job_id).await {
                Ok(Some(j)) if !j.status.finished() => {}
                // Finished (or gone): read once more, for lines written before it finished.
                Ok(_) => {
                    last_read = true;
                    continue;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "reading a job for its log stream failed");
                    return;
                }
            }
            let look = tokio::time::Instant::now() + LOG_STREAM_LOOK;
            loop {
                tokio::select! {
                    () = state.draining.cancelled() => return,
                    () = state.shutdown.cancelled() => return,
                    () = tx.closed() => return,
                    () = tokio::time::sleep_until(look) => break,
                    () = tokio::time::sleep_until(recheck_at) => {
                        // The reader's session or token checked afresh, then their access: a
                        // stream never outlives the access that opened it, as with live events.
                        match crate::authz::revalidate(&state, &principal).await {
                            Ok(Some(fresh)) => principal = fresh,
                            Ok(None) => return,
                            Err(e) => {
                                tracing::warn!(error = %e, "rechecking a log stream's reader failed; keeping it");
                            }
                        }
                        if load(&state, &principal, &owner, &name, Action::Read(Area::Runs)).await.is_err() {
                            return;
                        }
                        recheck_at = tokio::time::Instant::now() + recheck_every;
                    }
                    s = signals.recv() => match s {
                        Ok(id) if id == job_id => break,
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => break,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                    },
                    e = events.recv() => match e {
                        // Finished through another server.
                        Ok(live) if matches!(&live.event, lorx_core::Event::JobFinished { job, .. } if *job == job_id) => break,
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => break,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                    },
                }
            }
        }
    });
    let out = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv()
            .await
            .map(|ev| (Ok::<_, std::convert::Infallible>(ev), rx))
    });
    Ok(Sse::new(out).keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(15))))
}
