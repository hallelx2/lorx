//! Keeping the commit index current (HAL-1597): who wrote each commit on every repository's
//! default branch, and when, for contribution calendars, top repositories and activity.
//!
//! A consumer on the event outbox reads pushes. A push that moves the default branch forward
//! from where the index left it adds just the new commits; one the index has already covered
//! (the outbox replayed from the start, as it is the first time this runs) is skipped; anything
//! else (a force push, a new default branch, a first look) reads the whole branch again. So the
//! index backfills itself from history already pushed, imports included.

use gix::ObjectId;
use lorx_core::{Event, Repo};
use lorx_db::IndexedCommit;

use crate::{code, state::AppState};

const CONSUMER: &str = "contributions";

/// How many times an event is handled before it is skipped.
const ATTEMPTS: u32 = 5;

/// More commits than this on one branch are not indexed past the newest this many.
const MAX_COMMITS: usize = 200_000;

/// Reads every repository the index has not (or has only for an old default branch): the
/// outbox is not the only way history arrives (it may be pruned one day; a default branch can
/// change without a push). Runs once at start, alongside the consumer; both are idempotent.
async fn sweep(state: &AppState) {
    let ids = match state.store.repos_needing_index().await {
        Ok(ids) => ids,
        Err(e) => {
            tracing::error!(error = %e, "listing repositories to index failed");
            return;
        }
    };
    if !ids.is_empty() {
        tracing::info!(
            repos = ids.len(),
            "indexing commits of repositories not read yet"
        );
    }
    for id in ids {
        if state.shutdown.is_cancelled() {
            return;
        }
        let repo = match state.store.repo_by_id(&id).await {
            Ok(Some(r)) => r,
            Ok(None) => continue,
            Err(e) => {
                tracing::warn!(error = %e, repo = %id, "reading a repository to index failed");
                continue;
            }
        };
        // No push to go by: read the default branch as it is.
        if let Err(e) = reindex(state, &repo, "", "", true).await {
            tracing::warn!(error = %e, repo = %id, "indexing a repository's commits failed");
        }
    }
}

/// Reads pushes from the outbox until the server stops, after sweeping what is not indexed.
pub fn spawn(state: AppState) {
    let swept = state.clone();
    tokio::spawn(async move { sweep(&swept).await });
    tokio::spawn(async move {
        let mut failing: Option<(i64, u32)> = None;
        loop {
            let mut sub = match state.events.subscribe(CONSUMER).await {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!(error = %e, "subscribing the commit index to events failed");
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
                        tracing::error!(error = %e, "reading events for the commit index failed");
                        break;
                    }
                };
                if let Err(e) = handle(&state, &delivered).await {
                    let tries = match failing {
                        Some((seq, n)) if seq == delivered.seq => n + 1,
                        _ => 1,
                    };
                    if tries < ATTEMPTS {
                        tracing::warn!(error = %e, event = %delivered.id, attempt = tries, "indexing a push's commits failed; retrying");
                        failing = Some((delivered.seq, tries));
                        tokio::select! {
                            () = state.shutdown.cancelled() => return,
                            () = tokio::time::sleep(std::time::Duration::from_secs(u64::from(tries))) => {}
                        }
                        break;
                    }
                    tracing::error!(error = %e, event = %delivered.id, "giving up indexing a push's commits; the next push to the branch reads it again");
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

/// What to read for a push.
#[derive(Debug, PartialEq, Eq)]
enum Plan {
    /// Already covered: the index is at or past this push.
    Skip,
    /// The commits after `from`, up to `to`.
    Add { from: ObjectId, to: ObjectId },
    /// The whole branch as it is now (a force push, a new default branch, a first look).
    Replace,
    /// The branch is gone.
    Forget,
}

async fn handle(
    state: &AppState,
    delivered: &crate::events::Delivered,
) -> Result<(), anyhow::Error> {
    let Event::Push {
        r#ref,
        before,
        after,
        forced,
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
    if branch != repo.default_branch {
        return Ok(());
    }
    reindex(state, &repo, before, after, *forced).await
}

/// One lock per repository: the start-up sweep and the push consumer run side by side, and
/// each reads the index, then the branch, then writes; two at once could write back an older
/// head over a newer one.
fn lock_for(repo_id: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCKS: std::sync::OnceLock<
        std::sync::Mutex<
            std::collections::HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>,
        >,
    > = std::sync::OnceLock::new();
    let mut locks = LOCKS
        .get_or_init(Default::default)
        .lock()
        .expect("the lock table is never poisoned");
    if let Some(l) = locks.get(repo_id).and_then(std::sync::Weak::upgrade) {
        return l;
    }
    // Forget locks nobody holds, so the table stays as small as the work in flight.
    locks.retain(|_, w| w.strong_count() > 0);
    let l = std::sync::Arc::new(tokio::sync::Mutex::new(()));
    locks.insert(repo_id.to_owned(), std::sync::Arc::downgrade(&l));
    l
}

/// Brings `repo`'s index up to a push of its default branch from `before` to `after`.
pub async fn reindex(
    state: &AppState,
    repo: &Repo,
    before: &str,
    after: &str,
    forced: bool,
) -> Result<(), anyhow::Error> {
    let lock = lock_for(&repo.id);
    let _held = lock.lock().await;
    let branch = repo.default_branch.clone();
    let scan = state.store.repo_scan(&repo.id).await?;
    let path = state.data.repo(&repo.id);
    let (before, after) = (before.to_owned(), after.to_owned());
    let scanned = scan.clone();
    let branch2 = branch.clone();
    let work = tokio::task::spawn_blocking(move || -> Result<_, code::CodeError> {
        let r = code::open(&path)?;
        let tip = code::branch_tip(&r, &branch2)?;
        let Some(tip) = tip else {
            return Ok((Plan::Forget, None, Vec::new()));
        };
        // A deleted ref is pushed as all zeros, which parses as an id: it is none.
        let parse = |s: &str| {
            ObjectId::from_hex(s.as_bytes())
                .ok()
                .filter(|id| !id.is_null())
        };
        let (before, after) = (parse(&before), parse(&after));
        let plan = match (&scanned, before, after) {
            // The branch was deleted by this push: the tip read above is a later one.
            (_, _, None) => Plan::Replace,
            (Some(s), Some(b), Some(a))
                if s.branch == branch2 && !forced && parse(&s.head) == Some(b) =>
            {
                Plan::Add { from: b, to: a }
            }
            // A force push can move the branch back to an ancestor, which would look like an
            // old push delivered again: it always reads the branch as it now is.
            _ if forced => Plan::Replace,
            (Some(s), _, Some(a)) if s.branch == branch2 => match parse(&s.head) {
                // An older push delivered again: what it added is already in.
                Some(head) if exists(&r, a) && code::is_ancestor(&r, a, head)? => Plan::Skip,
                _ => Plan::Replace,
            },
            _ => Plan::Replace,
        };
        let (to, commits) = match &plan {
            Plan::Skip | Plan::Forget => (None, Vec::new()),
            Plan::Add { from, to } if exists(&r, *to) => (Some(*to), walk(&r, *to, Some(*from))?),
            // The pushed commit is gone again (moved on and collected): read what is there.
            Plan::Add { .. } | Plan::Replace => (Some(tip), walk(&r, tip, None)?),
        };
        Ok((plan, to, commits))
    })
    .await??;
    match work {
        (Plan::Forget, _, _) => state.store.forget_commit_index(&repo.id).await?,
        (Plan::Skip, _, _) => {}
        (plan, Some(head), commits) => {
            let replace = !matches!(plan, Plan::Add { .. });
            state
                .store
                .index_commits(&repo.id, &branch, &head.to_string(), &commits, replace)
                .await?;
            tracing::debug!(repo = %repo.id, commits = commits.len(), replace, "indexed commits");
        }
        (_, None, _) => {}
    }
    Ok(())
}

fn exists(r: &gix::Repository, id: ObjectId) -> bool {
    r.find_commit(id).is_ok()
}

/// The commits reachable from `tip` and not from `hide`, newest first, with their authors.
fn walk(
    r: &gix::Repository,
    tip: ObjectId,
    hide: Option<ObjectId>,
) -> Result<Vec<IndexedCommit>, code::CodeError> {
    let git = |e: &dyn std::fmt::Display| code::CodeError::Git(e.to_string());
    let mut platform = r.rev_walk([tip]);
    if let Some(h) = hide.filter(|h| exists(r, *h)) {
        platform = platform.with_hidden([h]);
    }
    let walk = platform.all().map_err(|e| git(&e))?;
    let mut out = Vec::new();
    for info in walk {
        let id = info.map_err(|e| git(&e))?.id;
        let commit = r.find_commit(id).map_err(|e| git(&e))?;
        let author = commit.author().map_err(|e| git(&e))?;
        let time = author.time().map_err(|e| git(&e))?;
        let message = commit.message_raw_sloppy().to_string();
        out.push(indexed(
            id,
            &author.name.to_string(),
            &author.email.to_string(),
            time.seconds,
            time.offset,
            &message,
        ));
        if out.len() >= MAX_COMMITS {
            tracing::warn!(
                commits = MAX_COMMITS,
                "stopped indexing a very long history"
            );
            break;
        }
    }
    Ok(out)
}

/// One commit's index entry: the author's email as a key, and the day in the author's own
/// timezone (the day they would say they did it).
fn indexed(
    id: ObjectId,
    name: &str,
    email: &str,
    seconds: i64,
    offset: i32,
    message: &str,
) -> IndexedCommit {
    let at = chrono::DateTime::from_timestamp(seconds, 0).unwrap_or_default();
    let local =
        chrono::DateTime::from_timestamp(seconds + i64::from(offset), 0).unwrap_or_default();
    let summary: String = message
        .trim_start()
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .chars()
        .take(300)
        .collect();
    IndexedCommit {
        sha: id.to_string(),
        author_name: name.chars().take(200).collect(),
        author_email_key: lorx_db::normalise_key(email),
        authored_at: at,
        authored_day: local.format("%Y-%m-%d").to_string(),
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_is_the_authors_own() {
        let id = ObjectId::null(gix::hash::Kind::Sha1);
        // 2026-09-25 23:30 UTC, written in Lagos (+01:00): the 26th there.
        let c = indexed(
            id,
            "Anna",
            "Anna@Example.COM ",
            1_790_379_000,
            3600,
            "Fix it\n\nBody.",
        );
        assert_eq!(c.authored_day, "2026-09-26");
        assert_eq!(c.authored_at.to_rfc3339(), "2026-09-25T23:30:00+00:00");
        assert_eq!(c.author_email_key, "anna@example.com");
        assert_eq!(c.summary, "Fix it");
        // The same moment from San Francisco (-07:00) is still the 25th.
        let c = indexed(
            id,
            "Anna",
            "anna@example.com",
            1_790_379_000,
            -7 * 3600,
            "x",
        );
        assert_eq!(c.authored_day, "2026-09-25");
    }
}
