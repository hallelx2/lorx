//! Auto-merge (HAL-1499): a change request armed to merge itself once everything required of it
//! passes, done on the server, so it happens with every client closed.
//!
//! What is required: open (not a draft), merging cleanly into its base for the head and base as
//! they stand, and the merge gate the base's rules set (HAL-1504: CI passed on the head, the
//! review finds nothing at the rule's severity). It is looked at whenever that can have changed:
//! when mergeability is worked out (after every push to either branch), when it is marked ready,
//! when it is armed, when a CI run on its head finishes, and when the server starts.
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

/// Marks request `id` as being looked at. A look that ends normally clears the mark itself, in
/// the same critical section as its last check for another look asked meanwhile (so none is
/// lost); this clears it only when the look is abandoned or panics.
struct Flight {
    id: String,
    done: bool,
}

impl Drop for Flight {
    fn drop(&mut self) {
        if !self.done {
            RUNNING.lock().expect("auto-merge flights").remove(&self.id);
        }
    }
}

/// A request's retries: how many are left in a row, and the token of the one waiting, if any.
struct Retries {
    left: u32,
    pending: Option<u64>,
}

/// Armed requests waiting to be looked at again, by `<repo id>#<number>`: one pending retry
/// per request, however many things ask for one.
static RETRIES: LazyLock<Mutex<HashMap<String, Retries>>> = LazyLock::new(Default::default);
/// Tokens telling one pending retry from the next.
static RETRY_TOKENS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
/// How long before an armed request whose mergeability or merge failed is tried again.
pub const RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(61);
/// How many times in a row, before it is left to the next push or restart.
const RETRIES_IN_A_ROW: u32 = 10;

fn retry_key(repo_id: &str, number: i64) -> String {
    format!("{repo_id}#{number}")
}

/// Tries armed request `number` again after [`RETRY_AFTER`]: its mergeability could not be
/// worked out or its merge failed on the server, and nothing else would prompt another try with
/// every client closed. One pending retry per request; ten at most in a row (a success refills
/// them, see [`retries_done`]).
pub fn retry_later(state: &AppState, repo: &Repo, number: i64) {
    let key = retry_key(&repo.id, number);
    let token = RETRY_TOKENS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    {
        let mut retries = RETRIES.lock().expect("auto-merge retries");
        let r = retries.entry(key.clone()).or_insert(Retries {
            left: RETRIES_IN_A_ROW,
            pending: None,
        });
        if r.pending.is_some() {
            // One is already waiting.
            return;
        }
        if r.left == 0 {
            tracing::warn!(repo = %repo.id, number, "an armed change request keeps failing; left to the next push");
            return;
        }
        r.left -= 1;
        r.pending = Some(token);
    }
    let (state, repo) = (state.clone(), repo.clone());
    tokio::spawn(async move {
        tokio::time::sleep(RETRY_AFTER).await;
        {
            let mut retries = RETRIES.lock().expect("auto-merge retries");
            match retries.get_mut(&key) {
                // Still this retry's turn (not reset or replaced meanwhile).
                Some(r) if r.pending == Some(token) => r.pending = None,
                _ => return,
            }
        }
        crate::change_requests::schedule_mergeability(&state, &repo, number);
    });
}

/// Forgets a request's retries: it merged, its arming changed, or its mergeability was worked
/// out, which refills them. A retry still sleeping finds itself replaced and does nothing.
pub(crate) fn retries_done(repo_id: &str, number: i64) {
    RETRIES
        .lock()
        .expect("auto-merge retries")
        .remove(&retry_key(repo_id, number));
}

/// Looks at request `number` in the background.
pub fn schedule(state: &AppState, repo: &Repo, number: i64) {
    let (state, repo) = (state.clone(), repo.clone());
    tokio::spawn(async move { look(&state, &repo, number).await });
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
                Ok(Some(repo)) if repo.deleted_at.is_none() => look(&state, &repo, number).await,
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "loading a repository to auto-merge failed"),
            }
        }
    });
}

/// Merges request `number` if it is armed and everything required of it passes. One look at a
/// time per request; a call while one runs makes it look again after. The look runs in its own
/// task: a caller that goes away (a request cancelled mid-merge) does not stop it halfway.
/// Code already in a task of its own calls [`look`] instead.
pub async fn consider(state: &AppState, repo: &Repo, number: i64) {
    let (state, repo) = (state.clone(), repo.clone());
    let task = tokio::spawn(async move { look(&state, &repo, number).await });
    if let Err(e) = task.await {
        tracing::warn!(error = %e, number, "an auto-merge look ended abnormally");
    }
}

/// [`consider`], in the calling task.
pub(crate) async fn look(state: &AppState, repo: &Repo, number: i64) {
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
    let mut flight = Flight {
        id: cr.id.clone(),
        done: false,
    };
    loop {
        attempt(state, &repo.id, &cr.id, number).await;
        let mut running = RUNNING.lock().expect("auto-merge flights");
        if running.get(&cr.id) == Some(&true) {
            running.insert(cr.id.clone(), false);
            continue;
        }
        // Done, under the same lock as the check: a look asked for from here on starts anew.
        running.remove(&cr.id);
        flight.done = true;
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
            retries_done(&repo.id, number);
            tracing::info!(repo = %repo.id, number, sha = %merged.merge_sha, "auto-merged");
        }
        Err(e) if e.status().is_server_error() => {
            tracing::warn!(repo = %repo.id, number, code = e.code(), "auto-merge failed; it stays armed and is tried again");
            retry_later(state, repo, number);
        }
        Err(e) if e.code() == "checks" => {
            // CI can still pass, be re-run or be fixed by a push, and findings by a push: wait,
            // saying why once per arming.
            note_waiting(state, repo, &cr, &arm, e.message()).await;
        }
        Err(e) if e.code() == "branch_missing" => {
            // It may come back (restored, or pushed again); meanwhile the timeline says why it
            // has not merged, once per arming.
            note_waiting(state, repo, &cr, &arm, e.message()).await;
        }
        Err(e) if WAITS_ON.contains(&e.code()) => {}
        Err(e) => {
            let why = e.message().to_owned();
            disarm(state, repo, &cr, &arm, &why).await;
        }
    }
}

/// Says on the timeline, once per arming, why an armed request is waiting.
async fn note_waiting(
    state: &AppState,
    repo: &Repo,
    cr: &lorx_db::ChangeRequest,
    arm: &lorx_db::AutoMerge,
    reason: &str,
) {
    let already = match state.store.cr_timeline(&cr.id).await {
        Ok(t) => t
            .iter()
            .any(|e| e.kind == "auto_merge_waiting" && e.created_at >= arm.at),
        Err(e) => {
            tracing::warn!(error = %e, "reading a timeline failed");
            return;
        }
    };
    if already {
        return;
    }
    match state
        .store
        .note_cr_event(
            &cr.id,
            "auto_merge_waiting",
            None,
            serde_json::json!({ "reason": reason }),
            vec![updated_event(repo, cr)],
        )
        .await
    {
        Ok(()) => state.events.notify(),
        Err(e) => tracing::warn!(error = %e, "noting why auto-merge waits failed"),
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
