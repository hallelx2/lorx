//! Repository lifecycle: creating one (row and bare git directory together), and purging
//! deleted ones once their restore window ends.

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

/// Records the repository, then creates its bare git directory. If the directory cannot be
/// created the row is removed again, so the name is not left taken by a repository with no
/// data.
pub async fn create(state: &AppState, c: CreateRepo<'_>) -> Result<Repo, CreateError> {
    let repo = state
        .store
        .create_repo(NewRepo {
            owner_id: &c.owner.id,
            name: c.name,
            description: c.description,
            visibility: c.visibility,
            default_branch: c.default_branch,
        })
        .await
        .map_err(|e| match e {
            DbError::RepoNameTaken => CreateError::NameTaken,
            e => e.into(),
        })?;
    let dir = state.data.repo(&repo.id);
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
        if let Err(de) = state.store.discard_repo_row(&repo.id).await {
            tracing::error!(error = %de, repo = %repo.id, "could not discard the row of a repository whose git data failed");
        }
        return Err(e.into());
    }
    Ok(repo)
}

/// Removes, for good, every deleted repository whose restore window has ended: git data
/// first, then the row, so a crash in between leaves a row the next run retries rather than
/// orphaned data. Returns how many were purged.
pub async fn purge_due(state: &AppState) -> Result<u64, DbError> {
    let mut purged = 0;
    for repo in state.store.repos_due_for_purge(chrono::Utc::now()).await? {
        let dir = state.data.repo(&repo.id);
        match tokio::fs::remove_dir_all(&dir).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::error!(error = %e, repo = %repo.id, "could not remove a purged repository's git data");
                continue;
            }
        }
        if state.store.purge_repo_row(&repo.id).await? {
            purged += 1;
            state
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
                .await?;
        }
    }
    Ok(purged)
}
