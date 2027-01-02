//! MCP tools backed by the same store, permission checks and Actions starter as the REST API.

use chrono::Utc;
use lorx_actions::{Trigger, spec::JobSpec};
use lorx_core::Repo;
use lorx_db::{CrFilter, CrState, Run, RunFilter, RunJob, Runner, RunnerScope};
use serde_json::{Value, json};

use super::{
    logs::{self, DEFAULT_TAIL, MAX_BYTES, MAX_TAIL},
    protocol,
};
use crate::{
    actions::{self, Started},
    api::repos::load,
    audit,
    auth::{
        context::RequestContext,
        session::session_required,
        step_up,
        tokens::{SecretKind, new_secret, sha256_hex},
    },
    authz::{Action, Area, Principal, Resource, permit},
    error::ApiError,
    state::AppState,
};

const OFFLINE_AFTER_SECS: i64 = 60;
const REGISTRATION_TTL_HOURS: i64 = 1;

pub fn catalog() -> Value {
    json!({ "tools": tools() })
}

fn tools() -> Vec<Value> {
    vec![
        tool(
            "list_repositories",
            "List repositories the caller can see. Optional owner filter; without it, the caller's own repositories.",
            json!({
                "type": "object",
                "properties": {
                    "owner": { "type": "string", "description": "Account username. Defaults to the authenticated user." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100 },
                    "after": { "type": "string", "description": "Pass next_after from the previous page." }
                }
            }),
        ),
        tool(
            "get_repository",
            "Get details for a repository the caller can see. Private repositories the caller cannot access are reported as not found.",
            repo_schema(&[], &[]),
        ),
        tool(
            "list_runs",
            "List CI runs for a repository, newest first.",
            repo_schema(
                &[
                    ("status", json!({ "type": "string" })),
                    ("branch", json!({ "type": "string" })),
                    (
                        "limit",
                        json!({ "type": "integer", "minimum": 1, "maximum": 100 }),
                    ),
                    (
                        "before",
                        json!({ "type": "integer", "description": "Pass next_before from the previous page." }),
                    ),
                ],
                &[],
            ),
        ),
        tool(
            "get_run",
            "Get a run with its jobs and steps.",
            repo_schema(
                &[(
                    "run",
                    json!({ "type": "integer", "description": "Run number" }),
                )],
                &["run"],
            ),
        ),
        tool(
            "get_run_logs",
            "Fetch job logs for a run. Returns a tail of each job so large logs stay bounded.",
            repo_schema(
                &[
                    ("run", json!({ "type": "integer" })),
                    (
                        "job",
                        json!({ "type": "string", "description": "Job id or key" }),
                    ),
                    (
                        "step",
                        json!({ "type": "string", "description": "Accepted for clients; logs are stored per job." }),
                    ),
                    (
                        "tail",
                        json!({ "type": "integer", "minimum": 1, "maximum": 1000 }),
                    ),
                ],
                &["run"],
            ),
        ),
        tool(
            "trigger_run",
            "Start workflow runs on a ref. Needs runs:write.",
            repo_schema(
                &[
                    ("ref", json!({ "type": "string" })),
                    ("workflow", json!({ "type": "string" })),
                    (
                        "jobs",
                        json!({ "type": "array", "items": { "type": "string" } }),
                    ),
                ],
                &[],
            ),
        ),
        tool(
            "cancel_run",
            "Cancel a queued or running run. Needs runs:write.",
            repo_schema(&[("run", json!({ "type": "integer" }))], &["run"]),
        ),
        tool(
            "rerun_run",
            "Rerun a finished run, optionally only failed jobs. Needs runs:write.",
            repo_schema(
                &[
                    ("run", json!({ "type": "integer" })),
                    ("failed_only", json!({ "type": "boolean" })),
                ],
                &["run"],
            ),
        ),
        tool(
            "list_runners",
            "List registered runners for the caller's account, or for one repository. Same session and admin rules as the REST API.",
            runner_schema(),
        ),
        tool(
            "create_runner_token",
            "Mint a one-hour runner registration token. Needs a browser session, admin on a repository scope, and step-up, matching the REST endpoint.",
            runner_schema(),
        ),
        tool(
            "list_pull_requests",
            "List change requests for a repository.",
            repo_schema(
                &[
                    (
                        "state",
                        json!({ "type": "string", "description": "open, draft, merged, closed or all" }),
                    ),
                    (
                        "limit",
                        json!({ "type": "integer", "minimum": 1, "maximum": 100 }),
                    ),
                    (
                        "offset",
                        json!({ "type": "integer", "minimum": 0, "description": "Pass next_offset from the previous page." }),
                    ),
                ],
                &[],
            ),
        ),
        tool(
            "get_pull_request",
            "Get one change request.",
            repo_schema(&[("number", json!({ "type": "integer" }))], &["number"]),
        ),
    ]
}

fn tool(name: &str, description: &str, schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": schema
    })
}

fn repo_schema(extra: &[(&str, Value)], required: &[&str]) -> Value {
    let mut props = serde_json::Map::new();
    props.insert("owner".into(), json!({ "type": "string" }));
    props.insert("repo".into(), json!({ "type": "string" }));
    props.insert(
        "repository".into(),
        json!({ "type": "string", "description": "owner/name, alternative to owner and repo" }),
    );
    for (k, v) in extra {
        props.insert((*k).to_owned(), v.clone());
    }
    let mut schema = json!({
        "type": "object",
        "properties": props,
        "anyOf": [
            { "required": ["repository"] },
            { "required": ["owner", "repo"] }
        ]
    });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    schema
}

fn runner_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "owner": { "type": "string" },
            "repo": { "type": "string" },
            "repository": { "type": "string", "description": "owner/name, alternative to owner and repo" }
        }
    })
}

pub async fn call(
    state: &AppState,
    ctx: &RequestContext,
    principal: &Principal,
    headers: &axum::http::HeaderMap,
    name: &str,
    args: &Value,
) -> Result<Value, Value> {
    let args = if args.is_null() {
        json!({})
    } else if args.is_object() {
        args.clone()
    } else {
        return Err(protocol::error(
            None,
            protocol::INVALID_PARAMS,
            "tools/call arguments must be an object",
        ));
    };
    let outcome = match name {
        "list_repositories" => list_repositories(state, principal, &args).await,
        "get_repository" => get_repository(state, principal, &args).await,
        "list_runs" => list_runs(state, principal, &args).await,
        "get_run" => get_run(state, principal, &args).await,
        "get_run_logs" => get_run_logs(state, principal, &args).await,
        "trigger_run" => trigger_run(state, principal, &args).await,
        "cancel_run" => cancel_run(state, principal, &args).await,
        "rerun_run" => rerun_run(state, principal, &args).await,
        "list_runners" => list_runners(state, principal, &args).await,
        "create_runner_token" => create_runner_token(state, ctx, principal, headers, &args).await,
        "list_pull_requests" => list_pull_requests(state, principal, &args).await,
        "get_pull_request" => get_pull_request(state, principal, &args).await,
        _ => {
            return Err(protocol::error(
                None,
                protocol::INVALID_PARAMS,
                format!("Unknown tool: {name}"),
            ));
        }
    };
    match outcome {
        Ok(v) => Ok(protocol::tool_text(&v, false)),
        Err(e) if e.code() == "validation_failed" => Err(protocol::error(
            None,
            protocol::INVALID_PARAMS,
            validation_message(&e),
        )),
        Err(e) => Ok(tool_api_error(&e)),
    }
}

fn validation_message(e: &ApiError) -> String {
    let mut message = e.message().to_owned();
    if let Some(fields) = e.fields() {
        for (name, detail) in fields {
            message.push(' ');
            message.push_str(name);
            message.push_str(": ");
            message.push_str(detail);
        }
    }
    message
}

fn tool_api_error(e: &ApiError) -> Value {
    let mut message = e.message().to_owned();
    if let Some(fields) = e.fields() {
        for (name, detail) in fields {
            message.push(' ');
            message.push_str(name);
            message.push_str(": ");
            message.push_str(detail);
        }
    }
    let mut body = json!({ "error": { "code": e.code(), "message": message } });
    if let Some(fields) = e.fields() {
        body["error"]["fields"] = json!(fields);
    }
    protocol::tool_text(&body, true)
}

fn present<'a>(args: &'a Value, key: &str) -> Option<&'a Value> {
    match args.get(key) {
        None | Some(Value::Null) => None,
        Some(v) => Some(v),
    }
}

fn opt_str<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, ApiError> {
    match present(args, key) {
        None => Ok(None),
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() {
                Err(ApiError::field(key, "Use a non-empty string."))
            } else {
                Ok(Some(s))
            }
        }
        Some(_) => Err(ApiError::field(key, "Use a string.")),
    }
}

fn opt_bool(args: &Value, key: &str) -> Result<Option<bool>, ApiError> {
    match present(args, key) {
        None => Ok(None),
        Some(Value::Bool(v)) => Ok(Some(*v)),
        Some(_) => Err(ApiError::field(key, "Use true or false.")),
    }
}

fn opt_strings(args: &Value, key: &str) -> Result<Vec<String>, ApiError> {
    match present(args, key) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| ApiError::field(key, "Use an array of strings."))
            })
            .collect(),
        Some(_) => Err(ApiError::field(key, "Use an array of strings.")),
    }
}

fn repo_scope_requested(args: &Value) -> Result<bool, ApiError> {
    let repo = present(args, "repo").is_some();
    let repository = present(args, "repository").is_some();
    let owner = present(args, "owner").is_some();
    if !(repo || repository || owner) {
        return Ok(false);
    }
    let _ = opt_str(args, "repo")?;
    let _ = opt_str(args, "repository")?;
    let _ = opt_str(args, "owner")?;
    repo_slug(args)?;
    Ok(true)
}

fn arg_i64(args: &Value, key: &str) -> Result<Option<i64>, ApiError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| ApiError::field(key, "Use an integer.")),
        Some(Value::String(s)) => s
            .parse()
            .map(Some)
            .map_err(|_| ApiError::field(key, "Use an integer.")),
        _ => Err(ApiError::field(key, "Use an integer.")),
    }
}

fn arg_u64(args: &Value, key: &str) -> Result<Option<u64>, ApiError> {
    match arg_i64(args, key)? {
        None => Ok(None),
        Some(n) if n >= 0 => Ok(Some(n as u64)),
        Some(_) => Err(ApiError::field(key, "Use a non-negative integer.")),
    }
}

fn repo_slug(args: &Value) -> Result<(String, String), ApiError> {
    if let Some(full) = opt_str(args, "repository")? {
        let (owner, name) = full
            .split_once('/')
            .ok_or_else(|| ApiError::field("repository", "Use owner/name."))?;
        if owner.is_empty() || name.is_empty() || name.contains('/') {
            return Err(ApiError::field("repository", "Use owner/name."));
        }
        return Ok((owner.to_owned(), name.to_owned()));
    }
    let owner = opt_str(args, "owner")?.ok_or_else(|| ApiError::field("owner", "Required."))?;
    let repo = opt_str(args, "repo")?.ok_or_else(|| ApiError::field("repo", "Required."))?;
    Ok((owner.to_owned(), repo.to_owned()))
}

fn need_i64(args: &Value, key: &str) -> Result<i64, ApiError> {
    arg_i64(args, key)?.ok_or_else(|| ApiError::field(key, "Required."))
}

async fn list_repositories(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> Result<Value, ApiError> {
    let user = principal.user().ok_or_else(ApiError::unauthenticated)?;
    let owner_name = opt_str(args, "owner")?.unwrap_or(&user.username);
    let owner = state
        .store
        .user_by_username(owner_name)
        .await?
        .ok_or_else(|| ApiError::not_found("No such user."))?;
    let limit = arg_u64(args, "limit")?.unwrap_or(30).clamp(1, 100);
    let mine = user.id == owner.id;
    let mut shown: Vec<Repo> = Vec::new();
    let mut scan = opt_str(args, "after")?.map(str::to_owned);
    loop {
        let rows = state
            .store
            .repos_of_owner(&owner.id, mine, scan.as_deref(), limit + 1)
            .await?;
        let exhausted = (rows.len() as u64) <= limit;
        scan = rows.last().map(|r| r.id.clone());
        shown.extend(rows.into_iter().filter_map(|mut repo| {
            state.conceal_unconfirmed(&mut repo);
            permit(principal, Action::View, &Resource::Repo(&repo))
                .is_ok()
                .then_some(repo)
        }));
        if shown.len() as u64 > limit || exhausted {
            break;
        }
    }
    let more = shown.len() as u64 > limit;
    shown.truncate(limit as usize);
    let next_after = if more {
        shown.last().map(|r| r.id.clone())
    } else {
        None
    };
    let items: Vec<Value> = shown.into_iter().map(|r| repo_json(principal, r)).collect();
    Ok(json!({ "items": items, "next_after": next_after }))
}

async fn get_repository(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> Result<Value, ApiError> {
    let (owner, name) = repo_slug(args)?;
    let repo = load(state, principal, &owner, &name, Action::View).await?;
    Ok(repo_json(principal, repo))
}

fn repo_json(principal: &Principal, r: Repo) -> Value {
    json!({
        "id": r.id,
        "owner": r.owner_username,
        "name": r.name,
        "full_name": format!("{}/{}", r.owner_username, r.name),
        "description": r.description,
        "visibility": r.visibility.as_str(),
        "default_branch": r.default_branch,
        "created_at": r.created_at,
        "updated_at": r.updated_at,
        "viewer": { "can": crate::authz::capabilities(principal, &r) },
    })
}

async fn list_runs(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> Result<Value, ApiError> {
    let (owner, name) = repo_slug(args)?;
    let repo = load(state, principal, &owner, &name, Action::Read(Area::Runs)).await?;
    let limit = arg_u64(args, "limit")?.unwrap_or(30).clamp(1, 100);
    let runs = state
        .store
        .runs_of_repo(
            &repo.id,
            &RunFilter {
                status: opt_str(args, "status")?.map(str::to_owned),
                branch: opt_str(args, "branch")?.map(str::to_owned),
                commit: None,
                before: arg_i64(args, "before")?,
            },
            limit + 1,
        )
        .await?;
    let more = runs.len() as u64 > limit;
    let page: Vec<Run> = runs.into_iter().take(limit as usize).collect();
    let mut actors = std::collections::HashMap::<String, Option<String>>::new();
    for id in page.iter().filter_map(|r| r.actor_id.as_deref()) {
        if !actors.contains_key(id) {
            let name = state.store.user_by_id(id).await?.map(|u| u.username);
            actors.insert(id.to_owned(), name);
        }
    }
    let mut items = Vec::new();
    for r in page {
        let actor = r
            .actor_id
            .as_ref()
            .and_then(|id| actors.get(id).cloned().flatten());
        items.push(run_value(r, actor));
    }
    let next_before = if more {
        items.last().and_then(|r| r["number"].as_i64())
    } else {
        None
    };
    Ok(json!({ "items": items, "next_before": next_before }))
}

async fn get_run(state: &AppState, principal: &Principal, args: &Value) -> Result<Value, ApiError> {
    let (owner, name) = repo_slug(args)?;
    let number = need_i64(args, "run")?;
    let repo = load(state, principal, &owner, &name, Action::Read(Area::Runs)).await?;
    let run = state
        .store
        .run_by_number(&repo.id, number)
        .await?
        .ok_or_else(|| ApiError::not_found("No such run."))?;
    run_detail(state, run).await
}

async fn get_run_logs(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> Result<Value, ApiError> {
    let (owner, name) = repo_slug(args)?;
    let number = need_i64(args, "run")?;
    let repo = load(state, principal, &owner, &name, Action::Read(Area::Runs)).await?;
    let run = state
        .store
        .run_by_number(&repo.id, number)
        .await?
        .ok_or_else(|| ApiError::not_found("No such run."))?;
    let jobs = state.store.run_jobs(&run.id).await?;
    let want = opt_str(args, "job")?;
    let selected: Vec<RunJob> = if let Some(want) = want {
        let found: Vec<RunJob> = jobs
            .into_iter()
            .filter(|j| j.id == want || j.key == want || j.job == want)
            .collect();
        if found.is_empty() {
            return Err(ApiError::not_found("No such job in that run."));
        }
        found
    } else {
        jobs
    };
    const MAX_LOG_JOBS: usize = 20;
    let selected_total = selected.len();
    let selected: Vec<RunJob> = selected.into_iter().take(MAX_LOG_JOBS).collect();
    let tail = arg_u64(args, "tail")?
        .unwrap_or(DEFAULT_TAIL)
        .clamp(1, MAX_TAIL);
    let mut remaining = MAX_BYTES;
    let mut items = Vec::new();
    for job in selected {
        let budget = remaining.max(1);
        let log = logs::tail_job_log(
            state,
            &job.id,
            &job.key,
            job.status.finished(),
            tail,
            budget,
        )
        .await?;
        let used: usize = log.lines.iter().map(|l| l.line.len()).sum();
        remaining = remaining.saturating_sub(used);
        items.push(log);
        if remaining == 0 {
            break;
        }
    }
    let jobs_truncated = items.len() < selected_total;
    Ok(json!({
        "run": number,
        "step": opt_str(args, "step")?,
        "jobs": items,
        "jobs_truncated": jobs_truncated,
        "note": "Logs are stored per job. A step filter does not split the stream; the job tail is returned."
    }))
}

async fn trigger_run(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> Result<Value, ApiError> {
    let (owner, name) = repo_slug(args)?;
    let repo = load(state, principal, &owner, &name, Action::Write(Area::Runs)).await?;
    let actor = principal.user().map(|u| u.id.clone());
    let dir = state.data.repo(&repo.id);
    let at = opt_str(args, "ref")?
        .map(str::to_owned)
        .unwrap_or_else(|| repo.default_branch.clone());
    let commit = resolve_ref(&dir, &at).await?;
    let branch = match crate::git::rev_parse(&dir, &format!("refs/heads/{at}")).await {
        Ok(_) => Some(at.clone()),
        Err(e) if missing_revision(&e) => None,
        Err(e) => return Err(ApiError::internal(e)),
    };
    let set = actions::workflows_at(&dir, &commit)
        .await
        .map_err(ApiError::internal)?;
    if set.is_empty() {
        return Err(ApiError::new(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            "no_workflow",
            format!(
                "There are no workflows in {}/ at {at}.",
                lorx_actions::workflows::DIR
            ),
        ));
    }
    let workflow = opt_str(args, "workflow")?.map(str::to_owned);
    if let Some(w) = &workflow
        && set.get(w).is_none()
    {
        return Err(ApiError::field(
            "workflow",
            &format!("There is no workflow “{w}” at {at}."),
        ));
    }
    let jobs = opt_strings(args, "jobs")?;
    let mut wanted: std::collections::BTreeMap<String, Vec<String>> = Default::default();
    for asked in &jobs {
        let (wf, job) = match (asked.split_once(lorx_actions::workflows::SEP), &workflow) {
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
    let detail_json = json!({ "ref": at, "workflow": workflow, "jobs": jobs, "via": "mcp" });
    let started = actions::start(
        state,
        &repo,
        &commit,
        branch.as_deref(),
        "manual",
        detail_json,
        actor,
        |w| {
            if jobs.is_empty() {
                match &workflow {
                    Some(name) if name == &w.name => Some(Trigger::Manual {
                        jobs: w.parsed.workflow.jobs.keys().cloned().collect(),
                        branch: branch_name.clone(),
                    }),
                    Some(_) => None,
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
                items.push(run_detail(state, r).await?);
            }
            Ok(json!({ "items": items }))
        }
        Started::NoWorkflow => Err(ApiError::new(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            "no_workflow",
            format!(
                "There are no workflows in {}/ at {at}.",
                lorx_actions::workflows::DIR
            ),
        )),
        Started::NothingToRun => Err(ApiError::new(
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            "nothing_to_run",
            "Nothing in the workflows runs for that: every job was left out.",
        )),
    }
}

async fn cancel_run(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> Result<Value, ApiError> {
    let (owner, name) = repo_slug(args)?;
    let number = need_i64(args, "run")?;
    let repo = load(state, principal, &owner, &name, Action::Write(Area::Runs)).await?;
    let r = state
        .store
        .run_by_number(&repo.id, number)
        .await?
        .ok_or_else(|| ApiError::not_found("No such run."))?;
    state.store.cancel_run(&r.id).await?;
    let r = state
        .store
        .run_by_id(&r.id)
        .await?
        .ok_or_else(|| ApiError::not_found("No such run."))?;
    run_detail(state, r).await
}

async fn rerun_run(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> Result<Value, ApiError> {
    let (owner, name) = repo_slug(args)?;
    let number = need_i64(args, "run")?;
    let failed_only = opt_bool(args, "failed_only")?.unwrap_or(false);
    let repo = load(state, principal, &owner, &name, Action::Write(Area::Runs)).await?;
    let r = state
        .store
        .run_by_number(&repo.id, number)
        .await?
        .ok_or_else(|| ApiError::not_found("No such run."))?;
    if r.status == "error" {
        return Err(ApiError::new(
            axum::http::StatusCode::CONFLICT,
            "run_not_rerunnable",
            "That run never started: its workflow has errors. Fix them and push.",
        ));
    }
    let r = match state.store.rerun(&r.id, failed_only).await {
        Ok(r) => r,
        Err(lorx_db::Error::RunStillGoing) => {
            return Err(ApiError::new(
                axum::http::StatusCode::CONFLICT,
                "run_in_progress",
                "The run is still going: cancel it first.",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    run_detail(state, r).await
}

fn person(principal: &Principal) -> Result<&lorx_core::User, ApiError> {
    match principal {
        Principal::Session { user, .. } => Ok(user),
        Principal::Anonymous => Err(ApiError::unauthenticated()),
        _ => Err(session_required()),
    }
}

async fn list_runners(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> Result<Value, ApiError> {
    let user = person(principal)?;
    let items = if repo_scope_requested(args)? {
        let (owner, name) = repo_slug(args)?;
        let repo = load(state, principal, &owner, &name, Action::Admin).await?;
        state
            .store
            .runners_for_repo(&repo.id, &repo.owner_id)
            .await?
    } else {
        state.store.runners_of_owner(&user.id).await?
    };
    Ok(json!({ "items": items.into_iter().map(runner_json).collect::<Vec<_>>() }))
}

async fn create_runner_token(
    state: &AppState,
    ctx: &RequestContext,
    principal: &Principal,
    headers: &axum::http::HeaderMap,
    args: &Value,
) -> Result<Value, ApiError> {
    let user = person(principal)?;
    let scope = if repo_scope_requested(args)? {
        let (owner, name) = repo_slug(args)?;
        let repo = load(state, principal, &owner, &name, Action::Admin).await?;
        step_up::require(state, principal, headers).await?;
        RunnerScope::Repo {
            owner_id: repo.owner_id,
            repo_id: repo.id,
        }
    } else {
        step_up::require(state, principal, headers).await?;
        RunnerScope::Account {
            owner_id: user.id.clone(),
        }
    };
    let token = new_secret(SecretKind::RunnerRegistration);
    let expires_at = Utc::now() + chrono::Duration::hours(REGISTRATION_TTL_HOURS);
    state
        .store
        .create_runner_registration(&scope, &user.id, &sha256_hex(&token), expires_at)
        .await?;
    audit::record_after(
        state,
        ctx,
        lorx_core::Actor::User {
            id: user.id.clone(),
        },
        "runner.registration_token",
        Some(scope.owner_id()),
        json!({ "repo": scope.repo_id() }),
    )
    .await;
    Ok(json!({
        "token": token,
        "expires_at": expires_at,
        "command": format!("bit runner register {} --token {token}", state.config.public_base()),
    }))
}

fn runner_json(r: Runner) -> Value {
    let offline = r
        .last_seen_at
        .is_none_or(|t| Utc::now() - t > chrono::Duration::seconds(OFFLINE_AFTER_SECS));
    let state = if offline {
        "offline"
    } else if r.draining {
        "draining"
    } else if r.job_id.is_some() {
        "busy"
    } else {
        "idle"
    };
    json!({
        "id": r.id,
        "name": r.name,
        "labels": r.labels,
        "scope": match r.scope {
            RunnerScope::Account { .. } => "account",
            RunnerScope::Repo { .. } => "repo",
        },
        "repo_id": r.scope.repo_id(),
        "os": r.os,
        "arch": r.arch,
        "version": r.version,
        "state": state,
        "online": !offline,
        "draining": r.draining,
        "job_id": r.job_id,
        "created_at": r.created_at,
        "last_seen_at": r.last_seen_at,
    })
}

async fn list_pull_requests(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> Result<Value, ApiError> {
    let (owner, name) = repo_slug(args)?;
    let repo = load(
        state,
        principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let st =
        match opt_str(args, "state")? {
            None | Some("open") => Some(CrState::Open),
            Some("all") => None,
            Some(s) => Some(CrState::parse(s).ok_or_else(|| {
                ApiError::field("state", "Use open, draft, merged, closed or all.")
            })?),
        };
    let limit = arg_u64(args, "limit")?.unwrap_or(30).clamp(1, 100);
    let offset = arg_u64(args, "offset")?.unwrap_or(0);
    let (rows, totals, more) = state
        .store
        .change_requests(
            &repo.id,
            &CrFilter {
                state: st,
                author_id: None,
                q: None,
                sort: None,
                offset,
                limit,
            },
        )
        .await?;
    let mut items = Vec::new();
    for cr in rows {
        items.push(cr_summary(state, &cr).await?);
    }
    let next_offset = if more { Some(offset + limit) } else { None };
    Ok(json!({
        "items": items,
        "totals": { "open": totals.open, "merged": totals.merged, "closed": totals.closed },
        "next_offset": next_offset
    }))
}

async fn get_pull_request(
    state: &AppState,
    principal: &Principal,
    args: &Value,
) -> Result<Value, ApiError> {
    let (owner, name) = repo_slug(args)?;
    let number = need_i64(args, "number")?;
    let repo = load(
        state,
        principal,
        &owner,
        &name,
        Action::Read(Area::ChangeRequests),
    )
    .await?;
    let cr = state
        .store
        .change_request(&repo.id, number)
        .await?
        .ok_or_else(|| ApiError::not_found("Change request not found."))?;
    let mut out = cr_summary(state, &cr).await?;
    if let Some(obj) = out.as_object_mut() {
        obj.insert("body".into(), json!(cr.body));
        obj.insert("merge_base".into(), json!(cr.merge_base_sha));
        obj.insert("mergeable".into(), json!(cr.mergeability.state));
    }
    Ok(out)
}

async fn cr_summary(state: &AppState, cr: &lorx_db::ChangeRequest) -> Result<Value, ApiError> {
    let author = match &cr.author_id {
        Some(id) => state.store.user_by_id(id).await?.map(|u| u.username),
        None => None,
    };
    Ok(json!({
        "number": cr.number,
        "title": cr.title,
        "state": cr.state.as_str(),
        "author": author,
        "base": { "ref": cr.base_ref, "sha": cr.base_sha },
        "head": { "ref": cr.head_ref, "sha": cr.head_sha, "deleted": cr.head_deleted },
        "created_at": cr.created_at,
        "updated_at": cr.updated_at,
        "closed_at": cr.closed_at,
        "merged_at": cr.merged_at,
    }))
}

async fn run_json(state: &AppState, r: Run) -> Result<Value, ApiError> {
    let actor = match &r.actor_id {
        Some(id) => state.store.user_by_id(id).await?.map(|u| u.username),
        None => None,
    };
    Ok(run_value(r, actor))
}

fn run_value(r: Run, actor: Option<String>) -> Value {
    json!({
        "number": r.number,
        "workflow": r.workflow,
        "trigger": r.trigger,
        "actor": actor,
        "base": crate::api::runners::run_base(&r.trigger_detail),
        "commit": r.commit_sha,
        "branch": r.branch,
        "status": r.status,
        "attempt": r.attempt,
        "problems": serde_json::from_str::<Value>(&r.problems).unwrap_or(json!([])),
        "created_at": r.created_at,
        "started_at": r.started_at,
        "finished_at": r.finished_at,
    })
}

async fn resolve_ref(dir: &std::path::Path, at: &str) -> Result<String, ApiError> {
    match crate::git::rev_parse(dir, &format!("{at}^{{commit}}")).await {
        Ok(sha) => Ok(sha),
        Err(e) if missing_revision(&e) => {
            Err(ApiError::field("ref", "No such branch, tag or commit."))
        }
        Err(e) => Err(ApiError::internal(e)),
    }
}

fn missing_revision(err: &crate::git::GitError) -> bool {
    match err {
        crate::git::GitError::Failed { stderr, .. } => {
            let stderr = stderr.to_ascii_lowercase();
            stderr.contains("needed a single revision")
                || stderr.contains("unknown revision")
                || stderr.contains("ambiguous argument")
                || stderr.contains("not a valid object name")
        }
        crate::git::GitError::Spawn(_) | crate::git::GitError::Timeout { .. } => false,
    }
}

async fn run_detail(state: &AppState, r: Run) -> Result<Value, ApiError> {
    let jobs = state.store.run_jobs(&r.id).await?;
    let mut names = std::collections::HashMap::<String, Option<String>>::new();
    for id in jobs.iter().filter_map(|j| j.runner_id.as_deref()) {
        if !names.contains_key(id) {
            let name = state.store.runner_by_id(id).await?.map(|r| r.name);
            names.insert(id.to_owned(), name);
        }
    }
    let mut out = run_json(state, r).await?;
    let jobs_json: Vec<Value> = jobs
        .into_iter()
        .map(|j| {
            let ran_on = j
                .runner_id
                .as_ref()
                .and_then(|id| names.get(id).cloned().flatten());
            job_json(j, ran_on)
        })
        .collect();
    if let Some(obj) = out.as_object_mut() {
        obj.insert("jobs".into(), json!(jobs_json));
    }
    Ok(out)
}

fn job_json(j: RunJob, ran_on: Option<String>) -> Value {
    let spec: Option<JobSpec> = serde_json::from_str(&j.spec).ok();
    let result: Value = serde_json::from_str(&j.result).unwrap_or_default();
    let outcomes = result["steps"].as_array().cloned().unwrap_or_default();
    let steps = spec
        .as_ref()
        .map(|s| {
            s.steps
                .iter()
                .enumerate()
                .map(|(i, st)| {
                    json!({
                        "name": st.name,
                        "run": st.run,
                        "outcome": outcomes.get(i).and_then(|o| o["outcome"].as_str()),
                        "seconds": outcomes.get(i).and_then(|o| o["seconds"].as_f64()),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({
        "id": j.id,
        "key": j.key,
        "job": j.job,
        "level": j.level,
        "needs": j.needs,
        "status": j.status.as_str(),
        "image": spec.as_ref().and_then(|s| s.image.clone()),
        "runner": spec.and_then(|s| s.runner),
        "ran_on": ran_on,
        "attempt": j.attempt,
        "steps": steps,
        "error": result["error"].as_str(),
        "queued_at": j.queued_at,
        "started_at": j.started_at,
        "finished_at": j.finished_at,
    })
}
