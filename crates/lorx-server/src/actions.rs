//! CI on the server (HAL-1611): each push to a branch runs `.lorx/ci.yml` as it is in the
//! pushed commit, planned by `lorx-actions` (only jobs whose `paths` the push changed); a run
//! can also be started by hand. Jobs are queued as what they need passes, leased to runners
//! (HAL-1612) and put back in the queue when a runner stops answering.

use std::{path::Path, time::Duration};

use lorx_actions::{Severity, Trigger, spec::JobSpec};
use lorx_core::{Event, Repo};
use lorx_db::{NewRun, NewRunJob, Run};
use serde_json::json;

use crate::{git, state::AppState};

const CONSUMER: &str = "actions";

/// Where the workflow lives in a repository.
pub const WORKFLOW_FILE: &str = ".lorx/ci.yml";

/// How many times an event is handled before it is skipped.
const ATTEMPTS: u32 = 5;

/// How often leases that ran out are looked for.
const REAP_EVERY: Duration = Duration::from_secs(10);

/// Starts CI's background work: the push consumer and the lease reaper.
pub fn spawn(state: AppState) {
    let reaper = state.clone();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                () = reaper.shutdown.cancelled() => return,
                () = tokio::time::sleep(REAP_EVERY) => {}
            }
            match reaper.store.requeue_expired(chrono::Utc::now()).await {
                Ok(runs) if !runs.is_empty() => {
                    tracing::info!(
                        runs = runs.len(),
                        "requeued jobs whose runner stopped answering"
                    );
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "requeueing lost jobs failed"),
            }
        }
    });
    tokio::spawn(async move {
        let mut failing: Option<(i64, u32)> = None;
        loop {
            let mut sub = match state.events.subscribe(CONSUMER).await {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!(error = %e, "subscribing CI to events failed");
                    tokio::select! {
                        () = state.shutdown.cancelled() => return,
                        () = tokio::time::sleep(Duration::from_secs(5)) => continue,
                    }
                }
            };
            loop {
                let next = tokio::select! {
                    () = state.shutdown.cancelled() => return,
                    n = sub.next() => n,
                };
                let delivered = match next {
                    Ok(d) => d,
                    Err(e) => {
                        tracing::error!(error = %e, "reading events for CI failed");
                        break;
                    }
                };
                if let Err(e) = handle(&state, &delivered).await {
                    let tries = match failing {
                        Some((seq, n)) if seq == delivered.seq => n + 1,
                        _ => 1,
                    };
                    if tries < ATTEMPTS {
                        tracing::warn!(error = %e, event = %delivered.id, attempt = tries, "starting CI for a push failed; retrying");
                        failing = Some((delivered.seq, tries));
                        tokio::select! {
                            () = state.shutdown.cancelled() => return,
                            () = tokio::time::sleep(Duration::from_secs(u64::from(tries))) => {}
                        }
                        break;
                    }
                    tracing::error!(error = %e, event = %delivered.id, "giving up starting CI for a push");
                }
                failing = None;
                if let Err(e) = sub.ack(delivered.seq).await {
                    tracing::error!(error = %e, "acknowledging an event failed");
                    break;
                }
            }
        }
    });
}

fn is_zero(sha: &str) -> bool {
    sha.bytes().all(|b| b == b'0')
}

async fn handle(state: &AppState, delivered: &crate::events::Delivered) -> anyhow::Result<()> {
    let Event::Push {
        r#ref,
        before,
        after,
        pusher,
        ..
    } = &delivered.event
    else {
        return Ok(());
    };
    let Some(branch) = r#ref.strip_prefix("refs/heads/") else {
        return Ok(());
    };
    if is_zero(after) {
        return Ok(());
    }
    let Some(repo_id) = &delivered.repo_id else {
        return Ok(());
    };
    let Some(repo) = state.store.repo_by_id(repo_id).await? else {
        return Ok(());
    };
    if repo.deleted_at.is_some() {
        return Ok(());
    }
    // Delivered at least once: a push already turned into a run is not run twice.
    if state
        .store
        .run_for_event(&repo.id, &delivered.id)
        .await?
        .is_some()
    {
        return Ok(());
    }
    let dir = state.data.repo(&repo.id);
    let changed = if is_zero(before) {
        // A new branch: everything it holds counts as changed.
        None
    } else {
        // `before` gone (a force push after gc): everything counts as changed.
        git::changed_paths(&dir, before, after).await.ok()
    };
    let detail = json!({
        "event": delivered.id,
        "ref": r#ref,
        "before": before,
        "after": after,
    });
    start(
        state,
        &repo,
        after,
        Some(branch),
        "push",
        detail,
        pusher.clone(),
        Trigger::Push {
            branch: branch.to_owned(),
            changed,
        },
    )
    .await?;
    Ok(())
}

/// What starting a run came to.
pub enum Started {
    Run(Box<Run>),
    /// The commit has no workflow file.
    NoWorkflow,
    /// Nothing in the workflow runs for this trigger (every job left out).
    NothingToRun,
}

/// Plans `.lorx/ci.yml` at `commit` for `trigger` and records the run. A workflow with errors
/// is recorded as a run that could not start, carrying its problems.
#[allow(clippy::too_many_arguments)]
pub async fn start(
    state: &AppState,
    repo: &Repo,
    commit: &str,
    branch: Option<&str>,
    trigger_kind: &str,
    detail: serde_json::Value,
    actor: Option<String>,
    trigger: Trigger,
) -> anyhow::Result<Started> {
    let dir = state.data.repo(&repo.id);
    let Some(text) = git::file_at(&dir, commit, WORKFLOW_FILE).await? else {
        return Ok(Started::NoWorkflow);
    };
    let parsed = lorx_actions::parse(&text);
    let plan = lorx_actions::plan(&parsed.workflow, &trigger);
    let problems: Vec<_> = parsed
        .problems
        .iter()
        .chain(&plan.problems)
        .filter(|p| p.severity == Severity::Error)
        .collect();
    let mut new = NewRun {
        repo_id: repo.id.clone(),
        workflow: WORKFLOW_FILE.to_owned(),
        trigger: trigger_kind.to_owned(),
        trigger_detail: detail.to_string(),
        actor_id: actor,
        commit_sha: commit.to_owned(),
        branch: branch.map(str::to_owned),
        problems: "[]".to_owned(),
        jobs: Vec::new(),
    };
    if !problems.is_empty() {
        new.problems = serde_json::to_string(&problems)?;
        return Ok(Started::Run(Box::new(state.store.create_run(new).await?)));
    }
    for (level, instances) in plan.levels.iter().enumerate() {
        for inst in instances {
            let job = &parsed.workflow.jobs[&inst.job];
            let spec = JobSpec::new(job, inst);
            new.jobs.push(NewRunJob {
                key: inst.id.clone(),
                job: inst.job.clone(),
                level: level as i32 + 1,
                needs: inst.needs.clone(),
                labels: spec.labels(),
                spec: serde_json::to_string(&spec)?,
            });
        }
    }
    if new.jobs.is_empty() {
        return Ok(Started::NothingToRun);
    }
    Ok(Started::Run(Box::new(state.store.create_run(new).await?)))
}

/// The commit a branch, tag or sha names in `dir`.
pub async fn resolve_commit(dir: &Path, r: &str) -> Option<String> {
    git::rev_parse(dir, &format!("{r}^{{commit}}")).await.ok()
}
