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
//! Each change writes its own outbox event (`change_request_updated`) in the same transaction.
//! Handling is idempotent: a revision records the push event that made it, so a push handled
//! twice (after a restart before the acknowledgement) makes one revision.

use lorx_core::{Event, Repo};
use lorx_db::{ChangeRequest, NewEvent, NewRevision};

use crate::{code, state::AppState};

/// The consumer's durable name in `event_consumers`.
pub const CONSUMER: &str = "change_requests";

const ZERO: &str = "0000000000000000000000000000000000000000";

fn is_zero(sha: &str) -> bool {
    !sha.is_empty() && sha.bytes().all(|b| b == b'0')
}

/// The outbox event for a change to a request.
pub fn updated_event(repo: &Repo, cr: &ChangeRequest) -> NewEvent {
    let event = Event::ChangeRequestUpdated {
        repo: repo.slug(),
        number: cr.number as u64,
        head: cr.head_ref.clone(),
        base: cr.base_ref.clone(),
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

/// Reads pushes from the outbox until the server stops.
pub fn spawn(state: AppState) {
    tokio::spawn(async move {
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
                    // Not acknowledged: delivered again once the subscription is renewed.
                    tracing::error!(error = %e, event = %delivered.id, "updating change requests after a push failed");
                    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    break;
                }
                if let Err(e) = sub.ack(delivered.seq).await {
                    tracing::error!(error = %e, "acknowledging an event failed");
                    break;
                }
            }
        }
    });
}

async fn handle(
    state: &AppState,
    delivered: &crate::events::Delivered,
) -> Result<(), anyhow::Error> {
    let Event::Push {
        r#ref,
        after,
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
    for cr in open {
        if cr.head_ref == branch {
            on_head_push(
                state,
                &repo,
                &cr,
                after,
                *forced,
                pusher_id.as_deref(),
                &delivered.id,
            )
            .await?;
        }
        if cr.base_ref == branch && !is_zero(after) {
            on_base_push(state, &repo, &cr, after, pusher_id.as_deref()).await?;
        }
    }
    Ok(())
}

async fn on_head_push(
    state: &AppState,
    repo: &Repo,
    cr: &ChangeRequest,
    after: &str,
    forced: bool,
    pusher_id: Option<&str>,
    source: &str,
) -> Result<(), anyhow::Error> {
    if is_zero(after) {
        let marked = state
            .store
            .set_head_deleted(&cr.id, true, pusher_id, vec![updated_event(repo, cr)])
            .await?;
        if marked {
            state.events.notify();
        }
        return Ok(());
    }
    // The branch as it stands now (a later push may have moved it again; that push makes its
    // own revision).
    let base_ref = cr.base_ref.clone();
    let head_ref = cr.head_ref.clone();
    let tips = git(state, repo, move |r| {
        let head = code::branch_tip(r, &head_ref)?;
        let base = code::branch_tip(r, &base_ref)?;
        let merge_base = match (head, base) {
            (Some(h), Some(b)) => code::merge_base_of(r, b, h)?,
            _ => None,
        };
        Ok((head, base, merge_base))
    })
    .await?;
    let (Some(head), Some(base)) = (tips.0, tips.1) else {
        return Ok(());
    };
    let head = head.to_string();
    if head == cr.head_sha && !cr.head_deleted {
        return Ok(());
    }
    let base = base.to_string();
    let merge_base = tips
        .2
        .map(|m| m.to_string())
        .unwrap_or_else(|| ZERO.to_owned());
    let added = state
        .store
        .add_revision(
            &cr.id,
            NewRevision {
                head_sha: &head,
                base_sha: &base,
                merge_base_sha: &merge_base,
                pusher_id,
                forced,
                source,
            },
            vec![updated_event(repo, cr)],
        )
        .await?;
    if added.is_some() {
        state.events.notify();
    }
    Ok(())
}

async fn on_base_push(
    state: &AppState,
    repo: &Repo,
    cr: &ChangeRequest,
    after: &str,
    pusher_id: Option<&str>,
) -> Result<(), anyhow::Error> {
    let head_sha = cr.head_sha.clone();
    let base_now = after.to_owned();
    let (merged, merge_base) = git(state, repo, move |r| {
        let (Ok(head), Ok(base)) = (
            gix::ObjectId::from_hex(head_sha.as_bytes()),
            gix::ObjectId::from_hex(base_now.as_bytes()),
        ) else {
            return Ok((false, None));
        };
        if !r.has_object(head) || !r.has_object(base) {
            return Ok((false, None));
        }
        Ok((
            code::is_ancestor(r, head, base)?,
            code::merge_base_of(r, base, head)?,
        ))
    })
    .await?;
    if merged {
        // The head reached the base: merged, by whoever pushed it there.
        if state
            .store
            .mark_merged(&cr.id, after, pusher_id, vec![updated_event(repo, cr)])
            .await?
        {
            state.events.notify();
        }
        return Ok(());
    }
    let merge_base = merge_base
        .map(|m| m.to_string())
        .unwrap_or_else(|| ZERO.to_owned());
    state
        .store
        .move_base(&cr.id, after, &merge_base, vec![updated_event(repo, cr)])
        .await?;
    state.events.notify();
    Ok(())
}
