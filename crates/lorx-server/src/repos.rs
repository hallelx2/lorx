//! Repository lifecycle: creating one (git directory, then row), and purging deleted ones once
//! their restore window ends.
//!
//! **The disk and the database are kept so that a crash can only leave garbage, never a lie,
//! and so that nothing is deleted on a guess.**
//! - A repository's directory is created (under its id, via scratch space) carrying a
//!   `lorx-creating` marker, then its row is written, then the marker removed.
//! - A purge claims the row, renames the directory to `<id>.git.purging`, then removes it.
//!
//! [`sweep_orphans`] deletes only what those steps prove abandoned: `.purging` directories, and
//! marked directories with no row. A directory with neither a row nor a marker is reported and
//! left alone: it most likely means the server is pointed at the wrong database, and deleting
//! it would destroy real repositories.

use std::time::{Duration, SystemTime};

use lorx_core::{Actor, Repo, User, Visibility};
use lorx_db::{Error as DbError, NewAuditEvent, NewRepo};

use crate::{git, state::AppState};

#[derive(Debug, thiserror::Error)]
pub enum CreateError {
    #[error("the owner already has a repository with that name")]
    NameTaken,
    #[error(transparent)]
    Db(#[from] DbError),
    #[error(transparent)]
    Git(#[from] git::GitError),
}

pub struct CreateRepo<'a> {
    pub owner: &'a User,
    pub name: &'a str,
    pub description: &'a str,
    pub visibility: Visibility,
    pub default_branch: &'a str,
    /// Commit a README.md so the repository starts with one branch.
    pub init_readme: bool,
}

/// The address commits made by the server on someone's behalf use: never their real email.
pub fn noreply_email(state: &AppState, username: &str) -> String {
    let base = state.config.public_base();
    let host = base
        .split("://")
        .nth(1)
        .unwrap_or(&base)
        .split(['/', ':'])
        .next()
        .unwrap_or("localhost");
    format!("{username}@users.noreply.{host}")
}

/// Creates the git directory under a fresh id, then records the repository. If the name turns
/// out to be taken (a concurrent create), the directory is removed again.
pub async fn create(state: &AppState, c: CreateRepo<'_>) -> Result<Repo, CreateError> {
    // Cheap early answer for the common case; the unique index is what actually decides.
    if state
        .store
        .repo_by_slug(&c.owner.username, c.name)
        .await?
        .is_some()
    {
        return Err(CreateError::NameTaken);
    }
    let id = lorx_db::new_id();
    let dir = state.data.repo(&id);
    let made = async {
        git::init_bare(&dir, &state.data.tmp(), c.default_branch).await?;
        if c.init_readme {
            let mut readme = format!("# {}\n", c.name);
            if !c.description.is_empty() {
                readme.push_str(&format!("\n{}\n", c.description));
            }
            let email = noreply_email(state, &c.owner.username);
            let who = git::Identity {
                name: &c.owner.name,
                email: &email,
            };
            git::initial_commit(
                &dir,
                c.default_branch,
                "README.md",
                readme.as_bytes(),
                "Initial commit",
                &who,
            )
            .await?;
        }
        Ok::<_, git::GitError>(())
    }
    .await;
    if let Err(e) = made {
        let _ = tokio::fs::remove_dir_all(&dir).await;
        return Err(e.into());
    }
    let recorded = state
        .store
        .create_repo(NewRepo {
            id: &id,
            owner_id: &c.owner.id,
            name: c.name,
            description: c.description,
            visibility: c.visibility,
            default_branch: c.default_branch,
        })
        .await;
    match recorded {
        Ok(repo) => {
            if let Err(e) = tokio::fs::remove_file(dir.join(git::CREATING_MARKER)).await {
                // Harmless: the sweep sees the row and removes the marker.
                tracing::warn!(error = %e, repo = %repo.id, "could not remove the creation marker");
            }
            Ok(repo)
        }
        Err(DbError::RepoNameTaken) => {
            let _ = tokio::fs::remove_dir_all(&dir).await;
            Err(CreateError::NameTaken)
        }
        // The row may exist anyway (a commit whose acknowledgement was lost), so the directory
        // stays: the sweep removes it later only if no row appears.
        Err(e) => Err(e.into()),
    }
}

/// Purges every deleted repository whose restore window has ended: claims the row, then
/// removes the git data. Returns how many were purged.
pub async fn purge_due(state: &AppState) -> Result<u64, DbError> {
    let now = chrono::Utc::now();
    let mut purged = 0;
    for repo in state.store.repos_due_for_purge(now).await? {
        if !state.store.claim_repo_purge(&repo.id, now).await? {
            continue; // Restored (or purged by another server) meanwhile.
        }
        purged += 1;
        let dir = state.data.repo(&repo.id);
        let doomed = purging_path(&dir);
        match tokio::fs::rename(&dir, &doomed).await {
            Ok(()) => {
                if let Err(e) = tokio::fs::remove_dir_all(&doomed).await {
                    // Renamed already, so the sweep finishes the job.
                    tracing::error!(error = %e, repo = %repo.id, "could not remove a purged repository's git data");
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::error!(error = %e, repo = %repo.id, "could not move a purged repository's git data aside")
            }
        }
        let recorded = state
            .store
            .record_audit(NewAuditEvent {
                actor: Actor::System,
                action: "repo.purge",
                subject_user_id: Some(&repo.owner_id),
                ip: None,
                user_agent: None,
                request_id: "job:repo-purge",
                details: serde_json::json!({ "repo": repo.id, "full_name": format!("{}/{}", repo.owner_username, repo.name) }),
            })
            .await;
        if let Err(e) = recorded {
            tracing::error!(error = %e, repo = %repo.id, "could not audit a repository purge");
        }
    }
    Ok(purged)
}

fn purging_path(dir: &std::path::Path) -> std::path::PathBuf {
    let mut p = dir.as_os_str().to_owned();
    p.push(".purging");
    p.into()
}

fn is_repo_id(id: &str) -> bool {
    id.len() == 26 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Finishes interrupted purges and removes directories abandoned mid-creation (marked, with no
/// row, older than `repos.orphan_grace_secs`). A directory with no row and no marker is only
/// reported. Returns how many directories were removed.
pub async fn sweep_orphans(state: &AppState) -> Result<u64, DbError> {
    let grace = Duration::from_secs(state.config.repos.orphan_grace_secs);
    let mut entries = match tokio::fs::read_dir(state.data.repos()).await {
        Ok(e) => e,
        Err(e) => {
            tracing::error!(error = %e, "could not list the repositories directory");
            return Ok(0);
        }
    };
    let mut swept = 0;
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if name.strip_suffix(".git.purging").is_some_and(is_repo_id) {
            // Its row was claimed before the rename: this is always garbage.
            match tokio::fs::remove_dir_all(&path).await {
                Ok(()) => swept += 1,
                Err(e) => {
                    tracing::error!(error = %e, dir = %name, "could not finish removing a purged repository")
                }
            }
            continue;
        }
        let Some(id) = name.strip_suffix(".git").filter(|id| is_repo_id(id)) else {
            continue;
        };
        if state.store.repo_by_id(id).await?.is_some() {
            // A live (or restorable) repository. If creation was interrupted after its row was
            // written, only the marker is left to tidy.
            let _ = tokio::fs::remove_file(path.join(git::CREATING_MARKER)).await;
            continue;
        }
        let marked = tokio::fs::try_exists(path.join(git::CREATING_MARKER))
            .await
            .unwrap_or(false);
        if !marked {
            tracing::error!(
                dir = %name,
                "repository directory without a database row and without a creation marker: left in place. Is the server pointed at the right database?"
            );
            continue;
        }
        let old = entry
            .metadata()
            .await
            .and_then(|m| m.modified())
            .map(|t| SystemTime::now().duration_since(t).unwrap_or_default() >= grace)
            .unwrap_or(false);
        if old {
            match tokio::fs::remove_dir_all(&path).await {
                Ok(()) => swept += 1,
                Err(e) => {
                    tracing::error!(error = %e, dir = %name, "could not remove an abandoned repository directory")
                }
            }
        }
    }
    Ok(swept)
}
