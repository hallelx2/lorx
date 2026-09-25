//! Auto-merge (HAL-1499): a change request armed to merge itself once everything required of it
//! passes, done on the server, so it happens with every client closed.
//!
//! What is required today: open (not a draft), and merging cleanly into its base for the head
//! and base as they stand. Checks (Steps 4 and 5) join here. It is looked at whenever that can
//! have changed: when mergeability is worked out (after every push to either branch), when it
//! is marked ready, when it is armed, and when the server starts.
//!
//! It merges as the one who armed it, with their access as it stands when it fires
//! ([`Principal::OnBehalf`]), and only the head that was found to merge cleanly. What cannot
//! clear up by itself (access lost, a branch rule, a rebase that cannot replay) disarms it, with
//! the reason on the timeline; what can (conflicts resolved, a push that raced it) waits.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use lorx_core::Repo;
use lorx_db::CrState;

use crate::{
    api::cr_merge::{self, MergeRequest},
    auth::context::RequestContext,
    authz::Principal,
    change_requests::updated_event,
    state::AppState,
};

/// Requests being looked at, by id, and whether to look again once done: a mergeability result
/// arriving while a merge attempt runs is not lost.
static RUNNING: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Default::default);

/// One lock per request, held by a merge attempt from reading the arming to the end of the
/// merge, and by arming or disarming: a cancel either lands before a merge starts or finds it
/// merged, and a merge always uses the arming as it stands. (One server; several would need a
/// lock in the database.)
static LOCKS: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(Default::default);

/// Refusals that can clear up without anyone touching the arming: it waits for them.
const WAITS_ON: &[&str] = &["conflicts", "moved", "draft", "branch_missing"];

/// Holds request `cr_id`'s arming still: see [`LOCKS`].
pub async fn lock(cr_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
    let m = {
        let mut locks = LOCKS.lock().expect("auto-merge locks");
        // Locks nobody holds or waits for go, so the map stays as small as what is in flight.
        locks.retain(|_, m| Arc::strong_count(m) > 1);
        locks.entry(cr_id.to_owned()).or_default().clone()
    };
    m.lock_owned().await
}

/// Marks request `id` as being looked at while it lives, whatever ends the look: done,
/// abandoned or a panic.
struct Flight(String);

impl Drop for Flight {
    fn drop(&mut self) {
        RUNNING.lock().expect("auto-merge flights").remove(&self.0);
    }
}

/// Looks at request `number` in the background.
pub fn schedule(state: &AppState, repo: &Repo, number: i64) {
    let (state, repo) = (state.clone(), repo.clone());
    tokio::spawn(async move { consider(&state, &repo, number).await });
}

/// At startup: every armed request, in case what it waited for happened while the server was
/// down.
pub fn resume(state: &AppState) {
    let state = state.clone();
    tokio::spawn(async move {
        let armed = match state.store.armed_change_requests().await {
            Ok(a) => a,
            Err(e) => {
                tracing::warn!(error = %e, "listing armed change requests failed");
                return;
            }
        };
        for (repo_id, number) in armed {
            match state.store.repo_by_id(&repo_id).await {
                Ok(Some(repo)) if repo.deleted_at.is_none() => {
                    consider(&state, &repo, number).await
                }
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "loading a repository to auto-merge failed"),
            }
        }
    });
}

/// Merges request `number` if it is armed and everything required of it passes. One look at a
/// time per request; a call while one runs makes it look again after. The look runs in its own
/// task: a caller that goes away (a request cancelled mid-merge) does not stop it halfway.
pub async fn consider(state: &AppState, repo: &Repo, number: i64) {
    let (state, repo) = (state.clone(), repo.clone());
    let task = tokio::spawn(async move { look(&state, &repo, number).await });
    if let Err(e) = task.await {
        tracing::warn!(error = %e, number, "an auto-merge look ended abnormally");
    }
}

async fn look(state: &AppState, repo: &Repo, number: i64) {
    let cr = match state.store.change_request(&repo.id, number).await {
        Ok(Some(cr)) if cr.auto_merge.is_some() => cr,
        Ok(_) => return,
        Err(e) => {
            tracing::warn!(error = %e, "loading a change request to auto-merge failed");
            return;
        }
    };
    {
        let mut running = RUNNING.lock().expect("auto-merge flights");
        if let Some(again) = running.get_mut(&cr.id) {
            *again = true;
            return;
        }
        running.insert(cr.id.clone(), false);
    }
    let _flight = Flight(cr.id.clone());
    loop {
        attempt(state, &repo.id, &cr.id, number).await;
        let mut running = RUNNING.lock().expect("auto-merge flights");
        if running.get(&cr.id) == Some(&true) {
            running.insert(cr.id.clone(), false);
            continue;
        }
        break;
    }
}

async fn attempt(state: &AppState, repo_id: &str, cr_id: &str, number: i64) {
    let _held = lock(cr_id).await;
    // The repository as it is now: moved to another owner or deleted since this was
    // scheduled, access is judged on that.
    let repo = match state.store.repo_by_id(repo_id).await {
        Ok(Some(r)) if r.deleted_at.is_none() => r,
        Ok(_) => return,
        Err(e) => {
            tracing::warn!(error = %e, "loading a repository to auto-merge failed");
            return;
        }
    };
    let repo = &repo;
    let cr = match state.store.change_request(&repo.id, number).await {
        Ok(Some(cr)) => cr,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(error = %e, "loading a change request to auto-merge failed");
            return;
        }
    };
    let Some(arm) = cr.auto_merge.clone() else {
        return;
    };
    // A draft waits to be marked ready; anything closed or merged is done with.
    if cr.state != CrState::Open {
        return;
    }
    match cr.mergeability.state.as_str() {
        "clean" => {}
        // Not worked out for this head and base yet (that ends in another look), or conflicts
        // that a push may resolve.
        "unknown" | "conflicts" => return,
        _ => {
            disarm(
                state,
                repo,
                &cr,
                &arm,
                "The head and base share no history.",
            )
            .await;
            return;
        }
    }
    let user = match state.store.user_by_id(&arm.by_id).await {
        Ok(Some(u)) if u.disabled_at.is_none() => u,
        Ok(_) => {
            disarm(
                state,
                repo,
                &cr,
                &arm,
                "The account that enabled auto-merge is gone.",
            )
            .await;
            return;
        }
        Err(e) => {
            tracing::warn!(error = %e, "loading who armed an auto-merge failed");
            return;
        }
    };
    let principal = Principal::OnBehalf { user };
    let ctx = RequestContext {
        ip: None,
        user_agent: Some("lorx auto-merge".into()),
        request_id: format!("auto_merge_{}", lorx_db::new_id()),
    };
    let req = MergeRequest {
        method: arm.method.clone(),
        // Only the head found to merge cleanly: a push since then is looked at again.
        head_sha: Some(cr.head_sha.clone()),
        commit_title: arm.commit_title.clone(),
        commit_message: arm.commit_message.clone(),
        delete_branch: arm.delete_branch,
    };
    match cr_merge::perform(state, &ctx, &principal, repo, number, req, true).await {
        Ok(merged) => {
            tracing::info!(repo = %repo.id, number, sha = %merged.merge_sha, "auto-merged");
        }
        Err(e) if e.status().is_server_error() => {
            tracing::warn!(repo = %repo.id, number, code = e.code(), "auto-merge failed; it stays armed");
        }
        Err(e) if WAITS_ON.contains(&e.code()) => {}
        Err(e) => {
            let why = e.message().to_owned();
            disarm(state, repo, &cr, &arm, &why).await;
        }
    }
}

async fn disarm(
    state: &AppState,
    repo: &Repo,
    cr: &lorx_db::ChangeRequest,
    arm: &lorx_db::AutoMerge,
    reason: &str,
) {
    // Only this arming: one replaced meanwhile is left alone.
    match state
        .store
        .disarm_auto_merge(
            &cr.id,
            Some((&arm.by_id, arm.at)),
            None,
            reason,
            vec![updated_event(repo, cr)],
        )
        .await
    {
        Ok(true) => {
            state.events.notify();
            tracing::info!(repo = %repo.id, number = cr.number, reason, "auto-merge disarmed");
        }
        Ok(false) => {}
        Err(e) => tracing::warn!(error = %e, "disarming an auto-merge failed"),
    }
}
