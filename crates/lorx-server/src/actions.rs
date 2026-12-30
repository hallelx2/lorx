//! CI on the server (HAL-1611): each push to a branch runs `.lorx/ci.yml` as it is in the
//! pushed commit, planned by `lorx-actions` (only jobs whose `paths` the push changed); a run
//! can also be started by hand. Jobs are queued as what they need passes, leased to runners
//! (HAL-1612) and put back in the queue when a runner stops answering.

use std::{path::Path, time::Duration};

use lorx_actions::{
    Severity, Trigger,
    spec::JobSpec,
    workflows::{self, Set},
};
use lorx_core::{Event, Repo};
use lorx_db::{CrState, NewRun, NewRunJob, Run, RunFilter};
use serde_json::json;

use crate::{git, state::AppState};

const CONSUMER: &str = "actions";

/// How many times an event is handled before it is skipped.
const ATTEMPTS: u32 = 5;

/// Starts CI's background work: the push consumer and the lease reaper.
pub fn spawn(state: AppState) {
    tokio::spawn(reap(state.clone()));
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
                        tracing::warn!(error = %e, event = %delivered.id, attempt = tries, "starting CI for an event failed; retrying");
                        failing = Some((delivered.seq, tries));
                        tokio::select! {
                            () = state.shutdown.cancelled() => return,
                            () = tokio::time::sleep(Duration::from_secs(u64::from(tries))) => {}
                        }
                        break;
                    }
                    tracing::error!(error = %e, event = %delivered.id, "giving up starting CI for an event");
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
    match &delivered.event {
        Event::Push { .. } => handle_push(state, delivered).await,
        Event::ChangeRequestOpened {
            number, head_sha, ..
        }
        | Event::ChangeRequestUpdated {
            number, head_sha, ..
        } => handle_change_request(state, delivered, *number, head_sha.as_deref()).await,
        _ => Ok(()),
    }
}

/// A change request opened, or moved on (a new head, a new base, back from closed): its
/// workflows run at its head, judged against its whole change (HAL-1737). What already runs at
/// that commit is not run again:
/// - a run this request started at this head against this merge base (the event delivered
///   twice, or a retitle; a new base plans again);
/// - a push run of the head branch at this commit, compared in review against the same merge
///   base, that has every job the request needs (a request into `release` gets its own run, so
///   its review compares against `release`);
/// - a push run there that found the workflow broken (a run for the request would only say so
///   again).
///
/// An event written for an older head is skipped: the push that moved the head is still ahead in
/// the outbox, and that push's own event follows it. A run for the request compares, in review,
/// against where the request left its base.
async fn handle_change_request(
    state: &AppState,
    delivered: &crate::events::Delivered,
    number: u64,
    event_head: Option<&str>,
) -> anyhow::Result<()> {
    let Some(repo_id) = &delivered.repo_id else {
        return Ok(());
    };
    let Some(repo) = state.store.repo_by_id(repo_id).await? else {
        return Ok(());
    };
    if repo.deleted_at.is_some() {
        return Ok(());
    }
    let Some(cr) = state.store.change_request(&repo.id, number as i64).await? else {
        return Ok(());
    };
    if !matches!(cr.state, CrState::Open | CrState::Draft) || cr.head_deleted {
        return Ok(());
    }
    if event_head.is_some_and(|h| h != cr.head_sha) {
        return Ok(());
    }
    let head = cr.head_sha.clone();
    let dir = state.data.repo(&repo.id);
    let set = workflows_at(&dir, &head).await?;
    if set.is_empty() {
        return Ok(());
    }
    // Everything the request changes, against where it left its base: `None` (everything) when
    // that cannot be read.
    let changed = git::changed_paths(&dir, &cr.merge_base_sha, &head)
        .await
        .ok();
    let trigger = Trigger::ChangeRequest {
        branch: cr.head_ref.clone(),
        changed,
    };
    let at_head = state
        .store
        .runs_of_repo(
            &repo.id,
            &RunFilter {
                commit: Some(head.clone()),
                ..Default::default()
            },
            200,
        )
        .await?;
    let mut covered = Vec::new();
    for w in &set.workflows {
        let wanted: std::collections::BTreeSet<String> =
            lorx_actions::plan(&w.parsed.workflow, &trigger)
                .instances()
                .map(|i| i.id.clone())
                .collect();
        for r in &at_head {
            let name = workflows::workflow_name(&r.workflow).unwrap_or_else(|| r.workflow.clone());
            if name != w.name {
                continue;
            }
            let detail: serde_json::Value =
                serde_json::from_str(&r.trigger_detail).unwrap_or_default();
            let this_request = r.trigger == "change_request"
                && detail["change_request"].as_u64() == Some(number)
                && detail["base"].as_str() == Some(cr.merge_base_sha.as_str());
            // The same review base too: a push run compares against where the branch left the
            // default branch, which is not the request's when it targets another branch.
            let push_covers = r.trigger == "push"
                && r.branch.as_deref() == Some(cr.head_ref.as_str())
                && detail["base"].as_str() == Some(cr.merge_base_sha.as_str())
                && (r.problems != "[]" || {
                    let jobs: std::collections::BTreeSet<String> = state
                        .store
                        .run_jobs(&r.id)
                        .await?
                        .into_iter()
                        .map(|j| j.key)
                        .collect();
                    wanted.is_subset(&jobs)
                });
            if this_request || push_covers {
                covered.push(w.name.clone());
                break;
            }
        }
    }
    let detail = json!({
        "event": delivered.id,
        "change_request": number,
        "head_ref": cr.head_ref,
        "base_ref": cr.base_ref,
        "base": cr.merge_base_sha,
    });
    start(
        state,
        &repo,
        &head,
        Some(&cr.head_ref),
        "change_request",
        detail,
        None,
        |_| Some(trigger.clone()),
        &covered,
    )
    .await?;
    Ok(())
}

async fn handle_push(state: &AppState, delivered: &crate::events::Delivered) -> anyhow::Result<()> {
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
    // Delivered at least once: the workflows this push already started are not run twice.
    let already: Vec<String> = state
        .store
        .runs_for_event(&repo.id, &delivered.id)
        .await?
        .into_iter()
        // Runs recorded before workflows had names stored the old file's path.
        .map(|r| workflows::workflow_name(&r.workflow).unwrap_or(r.workflow))
        .collect();
    let dir = state.data.repo(&repo.id);
    let changed = if is_zero(before) {
        // A new branch: everything it holds counts as changed.
        None
    } else {
        // `before` gone (a force push after gc): everything counts as changed.
        git::changed_paths(&dir, before, after).await.ok()
    };
    // What a review of this push compares against (HAL-2212, HAL-2338).
    // - Another branch: where it left the default branch, as when it is merged. Against its own
    //   previous push, undoing an unmerged change would read as a breaking one.
    // - The default branch: its previous head, so each push is reviewed for what it adds.
    // - The default branch's first push (or a previous head that is gone): nothing.
    let base = if branch != repo.default_branch {
        git::merge_base(&dir, &format!("refs/heads/{}", repo.default_branch), after)
            .await
            .ok()
            .flatten()
    } else if !is_zero(before) && resolve_commit(&dir, before).await.is_some() {
        Some(before.clone())
    } else {
        None
    };
    let detail = json!({
        "event": delivered.id,
        "ref": r#ref,
        "before": before,
        "after": after,
        "base": base,
    });
    start(
        state,
        &repo,
        after,
        Some(branch),
        "push",
        detail,
        pusher.clone(),
        |_| {
            Some(Trigger::Push {
                branch: branch.to_owned(),
                changed: changed.clone(),
            })
        },
        &already,
    )
    .await?;
    Ok(())
}

/// What starting runs came to.
pub enum Started {
    /// One run per workflow that had something to run (or could not be planned).
    Runs(Vec<Run>),
    /// The commit has no workflow.
    NoWorkflow,
    /// Nothing in the workflows runs for this trigger (every job left out).
    NothingToRun,
}

/// The workflows at `commit`: every `.lorx/actions/*.yml`, and the old `.lorx/ci.yml`.
pub async fn workflows_at(dir: &Path, commit: &str) -> anyhow::Result<Set> {
    let mut files = Vec::new();
    for name in git::list_dir(dir, commit, workflows::DIR).await? {
        let path = format!("{}/{name}", workflows::DIR);
        if workflows::workflow_name(&path).is_some()
            && let Some(text) = git::file_at(dir, commit, &path).await?
        {
            files.push((path, text));
        }
    }
    if let Some(text) = git::file_at(dir, commit, workflows::LEGACY).await? {
        files.push((workflows::LEGACY.to_owned(), text));
    }
    Ok(Set::read(files))
}

/// Plans the workflows at `commit` for `trigger` and records a run for each that has jobs to
/// run (or errors to show). `trigger_for` makes each workflow's own trigger (`None`: leave that
/// workflow out); `skip` says a workflow already has its run for this trigger.
#[allow(clippy::too_many_arguments)]
pub async fn start(
    state: &AppState,
    repo: &Repo,
    commit: &str,
    branch: Option<&str>,
    trigger_kind: &str,
    detail: serde_json::Value,
    actor: Option<String>,
    trigger_for: impl Fn(&workflows::Named) -> Option<Trigger>,
    skip: &[String],
) -> anyhow::Result<Started> {
    let dir = state.data.repo(&repo.id);
    let set = workflows_at(&dir, commit).await?;
    if set.is_empty() {
        return Ok(Started::NoWorkflow);
    }
    let mut runs = Vec::new();
    for w in &set.workflows {
        if skip.contains(&w.name) {
            continue;
        }
        let Some(trigger) = trigger_for(w) else {
            continue;
        };
        let plan = lorx_actions::plan(&w.parsed.workflow, &trigger);
        let problems: Vec<_> = w
            .parsed
            .problems
            .iter()
            .chain(&plan.problems)
            .filter(|p| p.severity == Severity::Error)
            .map(|p| json!({ "file": w.path, "line": p.line, "column": p.column, "message": p.message, "severity": p.severity }))
            .collect();
        // What this trigger left out, and why, kept with the run: the plan is not stored, and
        // the workflow or the branch may have moved by the time someone asks.
        let mut detail = detail.clone();
        if !plan.skipped.is_empty()
            && let Some(o) = detail.as_object_mut()
        {
            o.insert("left_out".to_owned(), json!(plan.skipped));
        }
        let mut new = NewRun {
            repo_id: repo.id.clone(),
            workflow: w.name.clone(),
            trigger: trigger_kind.to_owned(),
            trigger_detail: detail.to_string(),
            actor_id: actor.clone(),
            commit_sha: commit.to_owned(),
            branch: branch.map(str::to_owned),
            problems: "[]".to_owned(),
            keep_going: w.parsed.workflow.keep_going,
            jobs: Vec::new(),
        };
        if !problems.is_empty() {
            new.problems = serde_json::to_string(&problems)?;
            runs.push(state.store.create_run(new).await?);
            continue;
        }
        for (level, instances) in plan.levels.iter().enumerate() {
            for inst in instances {
                let job = &w.parsed.workflow.jobs[&inst.job];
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
        if !new.jobs.is_empty() {
            runs.push(state.store.create_run(new).await?);
        }
    }
    Ok(if runs.is_empty() {
        Started::NothingToRun
    } else {
        Started::Runs(runs)
    })
}

/// The commit a branch, tag or sha names in `dir`.
pub async fn resolve_commit(dir: &Path, r: &str) -> Option<String> {
    git::rev_parse(dir, &format!("{r}^{{commit}}")).await.ok()
}

/// Puts back in the queue the jobs whose runner stopped answering (HAL-2180). It sleeps until
/// the next lease runs out, and a job starting wakes it to look again, since that lease may now
/// be the next. Every `actions.reap_backstop_secs` it sweeps anyway, in case it missed a start.
async fn reap(state: AppState) {
    // Subscribed before the first look, so a job started meanwhile still wakes it.
    let mut events = state.live.subscribe();
    let backstop = Duration::from_secs(state.config.actions.reap_backstop_secs.max(1));
    let mut next_sweep = tokio::time::Instant::now() + backstop;
    // Consecutive sweeps that failed: each waits twice as long as the last, up to the backstop,
    // so one job that cannot be moved never has the reaper hammering the database.
    let mut failures: u32 = 0;
    loop {
        let lease_end = match state.store.next_lease_end().await {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!(error = %e, "reading when the next lease runs out failed");
                None
            }
        };
        let now = chrono::Utc::now();
        if lease_end.is_some_and(|t| t < now) || tokio::time::Instant::now() >= next_sweep {
            next_sweep = tokio::time::Instant::now() + backstop;
            if sweep(&state).await {
                failures = 0;
            } else {
                // An expired lease it could not move: not straight back to it.
                let wait = Duration::from_millis(250)
                    .saturating_mul(1 << failures.min(16))
                    .min(backstop);
                failures += 1;
                tokio::select! {
                    () = state.shutdown.cancelled() => return,
                    () = tokio::time::sleep(wait) => {}
                }
            }
            continue;
        }
        // Just past the lease's end, since a lease runs out once `lease_until` is behind now.
        let until = lease_end
            .map(|t| {
                tokio::time::Instant::now()
                    + (t - now).to_std().unwrap_or_default()
                    + Duration::from_millis(5)
            })
            .map_or(next_sweep, |at| at.min(next_sweep));
        loop {
            tokio::select! {
                () = state.shutdown.cancelled() => return,
                () = tokio::time::sleep_until(until) => break,
                e = events.recv() => match e {
                    Ok(live) if matches!(live.event, Event::JobStarted { .. }) => break,
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => break,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        tokio::time::sleep_until(until).await;
                        break;
                    }
                },
            }
        }
    }
}

/// Requeues every job whose lease ran out. Whether it went through.
async fn sweep(state: &AppState) -> bool {
    // Maskers of jobs that stopped without finishing (HAL-2343) go with them.
    crate::secrets::forget_finished(state).await;
    state
        .reaper_sweeps
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    match state.store.requeue_expired(chrono::Utc::now()).await {
        Ok(runs) => {
            if !runs.is_empty() {
                tracing::info!(
                    runs = runs.len(),
                    "requeued jobs whose runner stopped answering"
                );
            }
            true
        }
        Err(e) => {
            tracing::warn!(error = %e, "requeueing lost jobs failed");
            false
        }
    }
}
