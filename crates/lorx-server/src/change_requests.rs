//! Change requests follow their branches (HAL-1435).
//!
//! A consumer of the event outbox reads every push and brings the open requests on that
//! branch up to date:
//! - a push to a request's **head** makes its next revision (what reviewers see and comment
//!   on), with the merge base worked out again;
//! - a push to its **base** moves the base it is compared against, and when the head is now in
//!   the base's history, the request is merged: whoever pushed merged it, as on other hosts;
//! - deleting the head marks the request (it stays open, and a push restores it).
//!
//! The same step, [`sync`], runs when a request is opened, reopened or moved to another base,
//! so a push that lands in between is never missed.
//!
//! Each change writes its own outbox event (`change_request_updated`) in the same transaction.
//! Handling is idempotent: a revision records the push event that made it, so a push handled
//! twice (after a restart before the acknowledgement) makes one revision. One request's
//! failure does not hold up the others; an event that keeps failing is retried five times,
//! then skipped with an error in the log, so it cannot stall every repository behind it.

use lorx_core::{Event, Repo};
use lorx_db::{ChangeRequest, NewEvent, NewRevision};

use crate::{code, git, state::AppState};

/// The consumer's durable name in `event_consumers`.
pub const CONSUMER: &str = "change_requests";

const ZERO: &str = "0000000000000000000000000000000000000000";

/// The outbox event for a change to a request.
pub fn updated_event(repo: &Repo, cr: &ChangeRequest) -> NewEvent {
    let event = Event::ChangeRequestUpdated {
        repo: repo.slug(),
        number: cr.number as u64,
        head: cr.head_ref.clone(),
        base: cr.base_ref.clone(),
        head_sha: Some(cr.head_sha.clone()),
    };
    NewEvent {
        kind: event.kind().to_owned(),
        repo_id: Some(repo.id.clone()),
        payload: serde_json::to_string(&event).expect("event serialises"),
    }
}

/// Where a branch's tip is, and the merge base of two commits, read on a blocking thread.
async fn git<T: Send + 'static>(
    state: &AppState,
    repo: &Repo,
    f: impl FnOnce(&gix::Repository) -> Result<T, code::CodeError> + Send + 'static,
) -> Result<T, code::CodeError> {
    let path = state.data.repo(&repo.id);
    tokio::task::spawn_blocking(move || {
        let r = code::open(&path)?;
        f(&r)
    })
    .await
    .map_err(|e| code::CodeError::Git(e.to_string()))?
}

/// How many times an event is handled before it is skipped.
const ATTEMPTS: u32 = 5;

/// Reads pushes from the outbox until the server stops.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        // The event that failed last, and how often.
        let mut failing: Option<(i64, u32)> = None;
        loop {
            let mut sub = match state.events.subscribe(CONSUMER).await {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!(error = %e, "subscribing change requests to events failed");
                    tokio::select! {
                        () = state.shutdown.cancelled() => return,
                        () = tokio::time::sleep(std::time::Duration::from_secs(5)) => continue,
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
                        tracing::error!(error = %e, "reading events for change requests failed");
                        break;
                    }
                };
                if let Err(e) = handle(&state, &delivered).await {
                    let tries = match failing {
                        Some((seq, n)) if seq == delivered.seq => n + 1,
                        _ => 1,
                    };
                    if tries < ATTEMPTS {
                        // Not acknowledged: delivered again once the subscription is renewed.
                        tracing::warn!(error = %e, event = %delivered.id, attempt = tries, "updating change requests after a push failed; retrying");
                        failing = Some((delivered.seq, tries));
                        tokio::select! {
                            () = state.shutdown.cancelled() => return,
                            () = tokio::time::sleep(std::time::Duration::from_secs(u64::from(tries))) => {}
                        }
                        break;
                    }
                    tracing::error!(error = %e, event = %delivered.id, "giving up updating change requests after a push; the next push brings them up to date");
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

/// A CI run finished (HAL-1504): the open requests whose head is its commit say so live, as
/// their merge gate may have opened or closed, and an armed one looks at merging again.
async fn run_finished(state: &AppState, run_id: &str) -> Result<(), anyhow::Error> {
    let Some(run) = state.store.run_by_id(run_id).await? else {
        return Ok(());
    };
    let Some(branch) = run.branch.as_deref() else {
        return Ok(());
    };
    let Some(repo) = state.store.repo_by_id(&run.repo_id).await? else {
        return Ok(());
    };
    let heads: Vec<ChangeRequest> = state
        .store
        .open_change_requests_on(&repo.id, branch)
        .await?
        .into_iter()
        .filter(|cr| cr.head_ref == branch && cr.head_sha == run.commit_sha)
        .collect();
    if heads.is_empty() {
        return Ok(());
    }
    state
        .store
        .append_events(heads.iter().map(|cr| updated_event(&repo, cr)).collect())
        .await?;
    state.events.notify();
    for cr in heads.iter().filter(|cr| cr.auto_merge.is_some()) {
        crate::auto_merge::schedule(state, &repo, cr.number);
    }
    Ok(())
}

async fn handle(
    state: &AppState,
    delivered: &crate::events::Delivered,
) -> Result<(), anyhow::Error> {
    if let Event::RunUpdated { run, status, .. } = &delivered.event {
        if matches!(status.as_str(), "passed" | "failed" | "cancelled" | "error") {
            return run_finished(state, run).await;
        }
        return Ok(());
    }
    let Event::Push {
        r#ref,
        before,
        forced,
        pusher,
        ..
    } = &delivered.event
    else {
        return Ok(());
    };
    let Some(branch) = r#ref.strip_prefix("refs/heads/") else {
        return Ok(());
    };
    let Some(repo_id) = &delivered.repo_id else {
        return Ok(());
    };
    let Some(repo) = state.store.repo_by_id(repo_id).await? else {
        return Ok(());
    };
    let open = state
        .store
        .open_change_requests_on(&repo.id, branch)
        .await?;
    if open.is_empty() {
        return Ok(());
    }
    let pusher_id = match pusher {
        Some(name) => state.store.user_by_username(name).await?.map(|u| u.id),
        None => None,
    };
    // Each request on its own: one that cannot be brought up to date (its repository damaged,
    // say) does not hold up the others.
    let mut failed = None;
    for cr in open {
        let cause = Cause::Push {
            source: &delivered.id,
            pusher_id: pusher_id.as_deref(),
            forced: *forced && cr.head_ref == branch,
            to_base: cr.base_ref == branch,
            base_before: (cr.base_ref == branch && !lorx_core::is_zero_oid(before))
                .then_some(before.as_str()),
        };
        if let Err(e) = sync(state, &repo, &cr, cause).await {
            tracing::warn!(error = %e, repo = %repo.id, number = cr.number, "bringing a change request up to date failed");
            failed = Some(e);
        }
    }
    match failed {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Why a request is being brought up to date.
#[derive(Debug, Clone, Copy)]
pub enum Cause<'a> {
    /// A push to one of its branches (the outbox event's id makes the revision idempotent).
    Push {
        source: &'a str,
        pusher_id: Option<&'a str>,
        forced: bool,
        /// The push was to the base: if it brought the head in, the pusher merged it.
        to_base: bool,
        /// Where the base stood before this push, when it was to the base.
        base_before: Option<&'a str>,
    },
    /// Opened, reopened or moved to another base: catch up with anything pushed meanwhile.
    Catch { actor_id: Option<&'a str> },
}

/// What the branches look like now.
struct Tips {
    head: Option<gix::ObjectId>,
    base: Option<gix::ObjectId>,
    /// Of the head (or its last known state) and the base (or its last known state).
    merge_base: Option<gix::ObjectId>,
    /// The head (or its last known state) is in the base's history.
    head_in_base: bool,
}

/// Brings an open request up to date with its branches as they stand now: a new revision if
/// the head moved, the head marked deleted or restored, the base moved, or the request merged
/// if its head reached its base.
pub async fn sync(
    state: &AppState,
    repo: &Repo,
    cr: &ChangeRequest,
    cause: Cause<'_>,
) -> Result<(), anyhow::Error> {
    let (head_ref, base_ref) = (cr.head_ref.clone(), cr.base_ref.clone());
    let (known_head, known_base) = (cr.head_sha.clone(), cr.base_sha.clone());
    let tips = git(state, repo, move |r| {
        let head = code::branch_tip(r, &head_ref)?;
        let base = code::branch_tip(r, &base_ref)?;
        let known = |s: &str| {
            gix::ObjectId::from_hex(s.as_bytes())
                .ok()
                .filter(|id| r.has_object(*id))
        };
        let h = head.or_else(|| known(&known_head));
        let b = base.or_else(|| known(&known_base));
        let (merge_base, head_in_base) = match (h, b) {
            (Some(h), Some(b)) => (code::merge_base_of(r, b, h)?, code::is_ancestor(r, h, b)?),
            _ => (None, false),
        };
        Ok(Tips {
            head,
            base,
            merge_base,
            head_in_base,
        })
    })
    .await?;
    let merge_base = tips
        .merge_base
        .map(|m| m.to_string())
        .unwrap_or_else(|| ZERO.to_owned());
    let base_now = tips
        .base
        .map(|b| b.to_string())
        .unwrap_or_else(|| cr.base_sha.clone());
    let (pusher, forced, to_base, base_before) = match cause {
        Cause::Push {
            pusher_id,
            forced,
            to_base,
            base_before,
            ..
        } => (pusher_id, forced, to_base, base_before),
        Cause::Catch { actor_id } => (actor_id, false, false, None),
    };
    let mut changed = false;
    match tips.head {
        None => {
            if !cr.head_deleted {
                changed |= state
                    .store
                    .set_head_deleted(&cr.id, true, pusher, vec![updated_event(repo, cr)])
                    .await?;
            }
        }
        Some(head) => {
            let head = head.to_string();
            if head == cr.head_sha {
                if cr.head_deleted {
                    changed |= state
                        .store
                        .set_head_deleted(&cr.id, false, pusher, vec![updated_event(repo, cr)])
                        .await?;
                }
            } else {
                let source = match cause {
                    Cause::Push { source, .. } => source.to_owned(),
                    Cause::Catch { .. } => format!("catch:{}", lorx_db::new_id()),
                };
                changed |= state
                    .store
                    .add_revision(
                        &cr.id,
                        NewRevision {
                            head_sha: &head,
                            base_sha: &base_now,
                            merge_base_sha: &merge_base,
                            pusher_id: pusher,
                            forced,
                            source: &source,
                        },
                        vec![updated_event(repo, cr)],
                    )
                    .await?
                    .is_some();
            }
        }
    }
    if let Some(base) = tips.base {
        let base = base.to_string();
        if tips.head_in_base && base != cr.base_sha {
            // The head reached the base: merged, by whoever pushed it there. What it brought in
            // is the request's own change: from where the head left the base as it stood
            // before (the push's own before, else as last seen), to the head. Whatever else
            // the same push carried is not part of it.
            let head_now = tips
                .head
                .map(|h| h.to_string())
                .unwrap_or_else(|| cr.head_sha.clone());
            let before = base_before.unwrap_or(&cr.base_sha);
            let dir = state.data.repo(&repo.id);
            let from = match crate::git::merge_base(&dir, &head_now, before).await {
                Ok(from) => from,
                Err(e) => {
                    tracing::warn!(error = %e, "working out what a merge by push brought in failed");
                    None
                }
            };
            changed |= state
                .store
                .mark_merged(
                    &cr.id,
                    from.as_deref().map(|f| (f, head_now.as_str())),
                    &base,
                    if to_base { pusher } else { None },
                    vec![updated_event(repo, cr)],
                )
                .await?;
        } else {
            changed |= state
                .store
                .move_base(&cr.id, &base, &merge_base, vec![updated_event(repo, cr)])
                .await?;
        }
    }
    if changed {
        state.events.notify();
    }
    // Whatever moved, whether it still merges cleanly is worked out for the branches as they
    // are now, in the background: a push touching many requests does not wait on them.
    schedule_mergeability(state, repo, cr.number);
    Ok(())
}

/// Mergeability work in progress, and pairs that failed lately, by `<request>:<head>:<base>`.
#[derive(Default)]
struct Flights {
    running: std::collections::HashSet<String>,
    failed: std::collections::HashMap<String, std::time::Instant>,
}

static FLIGHTS: std::sync::LazyLock<std::sync::Mutex<Flights>> =
    std::sync::LazyLock::new(Default::default);
/// `git merge-tree` runs at once, server-wide.
static MERGE_SLOTS: std::sync::LazyLock<tokio::sync::Semaphore> =
    std::sync::LazyLock::new(|| tokio::sync::Semaphore::new(4));
/// How long a pair that failed is left before it is tried again.
const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

/// Works out whether a request merges cleanly, in the background: once per head and base
/// however many ask, a few at a time server-wide, and a pair that failed not again for a
/// minute.
pub fn schedule_mergeability(state: &AppState, repo: &Repo, number: i64) {
    let (state, repo) = (state.clone(), repo.clone());
    tokio::spawn(async move {
        let outcome = refresh_mergeability(&state, &repo, number).await;
        if let Err(e) = &outcome {
            tracing::warn!(error = %e, repo = %repo.id, number, "working out mergeability failed");
        }
        // Failed, or skipped while backing off from a failure: a request armed to merge itself
        // has nothing else to prompt another try, so it gets one later.
        if matches!(outcome, Err(_) | Ok(Refreshed::BackingOff))
            && let Ok(Some(cr)) = state.store.change_request(&repo.id, number).await
            && cr.auto_merge.is_some()
            && cr.state.is_open()
        {
            crate::auto_merge::retry_later(&state, &repo, number);
        }
        // Worked out: a later failure starts a fresh run of retries.
        if matches!(outcome, Ok(Refreshed::Done)) {
            crate::auto_merge::retries_done(&repo.id, number);
        }
        // Merging cleanly may be the last thing an armed request waited for.
        crate::auto_merge::look(&state, &repo, number).await;
    });
}

/// What [`refresh_mergeability`] did.
#[derive(Debug, PartialEq, Eq)]
pub enum Refreshed {
    /// Worked out and recorded, or nothing to do (not open, already known).
    Done,
    /// Being worked out by another call right now.
    InFlight,
    /// Skipped: it failed less than [`RETRY_AFTER`] ago.
    BackingOff,
}

/// Works out whether an open request merges cleanly into its base (as `git merge` would, with
/// no working tree) for its head and base as they stand, and records it with its live event.
/// A result already recorded for this head and base is kept.
pub async fn refresh_mergeability(
    state: &AppState,
    repo: &Repo,
    number: i64,
) -> Result<Refreshed, anyhow::Error> {
    let Some(cr) = state.store.change_request(&repo.id, number).await? else {
        return Ok(Refreshed::Done);
    };
    if !cr.state.is_open() || cr.mergeability.state != "unknown" {
        return Ok(Refreshed::Done);
    }
    let key = format!("{}:{}:{}", cr.id, cr.head_sha, cr.base_sha);
    {
        let mut f = FLIGHTS.lock().expect("mergeability flights");
        if f.running.contains(&key) {
            return Ok(Refreshed::InFlight);
        }
        if f.failed
            .get(&key)
            .is_some_and(|at| at.elapsed() < RETRY_AFTER)
        {
            return Ok(Refreshed::BackingOff);
        }
        f.failed.retain(|_, at| at.elapsed() < RETRY_AFTER);
        f.running.insert(key.clone());
    }
    let result = merge_and_record(state, repo, &cr).await;
    let mut f = FLIGHTS.lock().expect("mergeability flights");
    f.running.remove(&key);
    if result.is_err() {
        f.failed.insert(key, std::time::Instant::now());
    }
    result.map(|()| Refreshed::Done)
}

async fn merge_and_record(
    state: &AppState,
    repo: &Repo,
    cr: &lorx_db::ChangeRequest,
) -> Result<(), anyhow::Error> {
    let _slot = MERGE_SLOTS.acquire().await?;
    let dir = state.data.repo(&repo.id);
    // Only looking: whatever git writes to work it out goes, with the quarantine.
    let quarantine = git::Quarantine::new(&dir, &state.data.tmp())?;
    let merged = git::merge_tree(&dir, &cr.base_sha, &cr.head_sha, Some(&quarantine)).await;
    let (outcome, conflicts) = match merged {
        Ok(m) if m.conflicts.is_empty() => ("clean", Vec::new()),
        Ok(m) => (
            "conflicts",
            m.conflicts.into_iter().map(|c| c.path).collect(),
        ),
        Err(git::GitError::Failed { stderr, .. }) if stderr.contains("unrelated histories") => {
            ("unrelated", Vec::new())
        }
        Err(e) => return Err(e.into()),
    };
    let event = Event::ChangeRequestMergeability {
        repo: repo.slug(),
        number: cr.number as u64,
        state: outcome.to_owned(),
        conflicts: conflicts.clone(),
    };
    let recorded = state
        .store
        .set_mergeability(
            &cr.id,
            &cr.head_sha,
            &cr.base_sha,
            outcome,
            &conflicts,
            vec![NewEvent {
                kind: event.kind().to_owned(),
                repo_id: Some(repo.id.clone()),
                payload: serde_json::to_string(&event).expect("event serialises"),
            }],
        )
        .await?;
    if recorded {
        state.events.notify();
    }
    Ok(())
}
