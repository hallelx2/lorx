//! Who is calling, and what they may do: one extractor ([`Principal`]) and one decision
//! ([`permit`]) that every endpoint and the git transport go through.
//!
//! Step 1a knows accounts and the repositories they own. Tokens (HAL-1481) narrow what a
//! principal may do; organisations, teams and roles (Step 1c) widen who may do it. Both land
//! inside [`permit`], so no handler grows its own rules.
//!
//! **A resource you may not see answers 404, never 403**, so its existence does not leak. 403
//! means "you can see this, but not do that"; 401 means "sign in and try again".

use axum::{extract::FromRequestParts, http::request::Parts};
use lorx_core::{Repo, Session, User, Visibility};

use crate::{
    auth::session::{CurrentUser, MaybeUser},
    error::ApiError,
    state::AppState,
};

/// The caller.
#[allow(
    clippy::large_enum_variant,
    reason = "built once per request, never stored in bulk"
)]
pub enum Principal {
    Anonymous,
    /// Signed in with a browser session.
    Session {
        user: User,
        session: Session,
    },
}

impl Principal {
    pub fn user(&self) -> Option<&User> {
        match self {
            Principal::Anonymous => None,
            Principal::Session { user, .. } => Some(user),
        }
    }

    pub fn session(&self) -> Option<&Session> {
        match self {
            Principal::Session { session, .. } => Some(session),
            Principal::Anonymous => None,
        }
    }
}

impl FromRequestParts<AppState> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(match MaybeUser::from_request_parts(parts, state).await?.0 {
            Some(CurrentUser { user, session }) => Principal::Session { user, session },
            None => Principal::Anonymous,
        })
    }
}

/// The parts of a repository that permissions are about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Code,
    ChangeRequests,
    Issues,
    Runs,
    Releases,
}

/// Something a principal wants to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Know the repository exists and read its metadata (name, visibility, default branch).
    View,
    /// Read a repository's `Area` (code: clone, fetch, browse).
    Read(Area),
    /// Change a repository's `Area` (code: push).
    Write(Area),
    /// Change a repository's settings, delete or transfer it. Never on a deleted repository.
    Admin,
    /// Bring back a deleted repository (its owner, within the restore window).
    Restore,
    /// Create a repository under an account.
    CreateRepo,
}

/// What an action is about.
pub enum Resource<'a> {
    Repo(&'a Repo),
    /// An account, by user id (e.g. creating a repository under it).
    Account(&'a str),
}

/// Why an action was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denied {
    /// Sign in and try again (401): an anonymous caller asked to change something they can
    /// already see.
    Unauthenticated,
    /// You may not know this exists (404).
    NotFound,
    /// You can see it but may not do this (403).
    Forbidden,
}

impl Denied {
    pub fn into_error(self, what: &str) -> ApiError {
        match self {
            Denied::Unauthenticated => ApiError::unauthenticated(),
            Denied::NotFound => ApiError::not_found(format!("{what} not found.")),
            Denied::Forbidden => ApiError::forbidden(
                "forbidden",
                format!("You do not have permission to do that to {what}."),
            ),
        }
    }
}

/// Whether `principal` may do `action` to `resource`.
pub fn permit(
    principal: &Principal,
    action: Action,
    resource: &Resource<'_>,
) -> Result<(), Denied> {
    let user = principal.user();
    match resource {
        Resource::Account(owner_id) => match (action, user) {
            (Action::CreateRepo, Some(u)) if u.id == *owner_id => Ok(()),
            (_, None) => Err(Denied::Unauthenticated),
            _ => Err(Denied::Forbidden),
        },
        Resource::Repo(repo) => {
            let owner = user.is_some_and(|u| u.id == repo.owner_id);
            // A deleted repository is visible only to whoever can restore it.
            let visible =
                owner || (repo.deleted_at.is_none() && repo.visibility == Visibility::Public);
            if !visible {
                // Even for anonymous callers: 401 here would confirm the repository exists.
                // The git transport answers anonymous 404s with a credentials challenge, and
                // does so for repositories that do not exist too, so nothing leaks there either.
                return Err(Denied::NotFound);
            }
            // A deleted repository can be read and restored by its owner, never changed: no
            // pushes and no settings, whatever a future handler forgets to check.
            let deleted = repo.deleted_at.is_some();
            match action {
                Action::View | Action::Read(_) => Ok(()),
                Action::Restore if owner && deleted => Ok(()),
                Action::Admin | Action::Write(_) | Action::CreateRepo if owner && !deleted => {
                    Ok(())
                }
                _ if user.is_none() => Err(Denied::Unauthenticated),
                _ => Err(Denied::Forbidden),
            }
        }
    }
}

/// The "can" list for a repository, as the clients show it (`viewer.can`).
pub fn capabilities(principal: &Principal, repo: &Repo) -> Vec<&'static str> {
    let r = Resource::Repo(repo);
    let mut can = Vec::new();
    if permit(principal, Action::Read(Area::Code), &r).is_ok() {
        can.push("read");
    }
    if permit(principal, Action::Write(Area::Code), &r).is_ok() {
        can.push("push");
    }
    if permit(principal, Action::Admin, &r).is_ok() {
        can.push("admin");
    }
    if permit(principal, Action::Restore, &r).is_ok() {
        can.push("restore");
    }
    can
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use lorx_core::SignInMethod;

    fn user(id: &str) -> User {
        User {
            id: id.into(),
            username: id.into(),
            name: id.into(),
            created_at: Utc::now(),
            verified_at: Some(Utc::now()),
            disabled_at: None,
            security_stamp: String::new(),
        }
    }

    fn signed_in(id: &str) -> Principal {
        Principal::Session {
            user: user(id),
            session: Session {
                id: "s".into(),
                user_id: id.into(),
                method: SignInMethod::Password,
                name: String::new(),
                ip: None,
                created_at: Utc::now(),
                last_used_at: Utc::now(),
                expires_at: Utc::now(),
                remember: false,
            },
        }
    }

    fn repo(owner: &str, visibility: Visibility, deleted: bool) -> Repo {
        Repo {
            id: "r".into(),
            owner_id: owner.into(),
            owner_username: owner.into(),
            name: "x".into(),
            description: String::new(),
            visibility,
            default_branch: "main".into(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
            deleted_at: deleted.then(Utc::now),
            purge_after: None,
        }
    }

    #[test]
    fn the_rules_table() {
        use Denied::*;
        let read = Action::Read(Area::Code);
        let push = Action::Write(Area::Code);
        let anna = signed_in("anna");
        let tomi = signed_in("tomi");
        let anon = Principal::Anonymous;
        let cases: &[(&Principal, Action, Repo, Result<(), Denied>)] = &[
            // Public: everyone reads; only the owner writes; anonymous is asked to sign in.
            (&anon, read, repo("anna", Visibility::Public, false), Ok(())),
            (&tomi, read, repo("anna", Visibility::Public, false), Ok(())),
            (
                &anon,
                push,
                repo("anna", Visibility::Public, false),
                Err(Unauthenticated),
            ),
            (
                &tomi,
                push,
                repo("anna", Visibility::Public, false),
                Err(Forbidden),
            ),
            (
                &tomi,
                Action::Admin,
                repo("anna", Visibility::Public, false),
                Err(Forbidden),
            ),
            (&anna, push, repo("anna", Visibility::Public, false), Ok(())),
            // Private: invisible to others, whatever they try.
            (
                &anon,
                read,
                repo("anna", Visibility::Private, false),
                Err(NotFound),
            ),
            (
                &tomi,
                read,
                repo("anna", Visibility::Private, false),
                Err(NotFound),
            ),
            (
                &tomi,
                push,
                repo("anna", Visibility::Private, false),
                Err(NotFound),
            ),
            (
                &anna,
                Action::Admin,
                repo("anna", Visibility::Private, false),
                Ok(()),
            ),
            // Deleted: only the owner (who can restore it) sees it.
            (
                &tomi,
                read,
                repo("anna", Visibility::Public, true),
                Err(NotFound),
            ),
            (
                &anna,
                Action::Restore,
                repo("anna", Visibility::Public, true),
                Ok(()),
            ),
            (
                &anna,
                Action::Admin,
                repo("anna", Visibility::Public, true),
                Err(Forbidden),
            ),
            (
                &anna,
                Action::Restore,
                repo("anna", Visibility::Public, false),
                Err(Forbidden),
            ),
            (
                &tomi,
                Action::Restore,
                repo("anna", Visibility::Public, true),
                Err(NotFound),
            ),
            (
                &anna,
                push,
                repo("anna", Visibility::Public, true),
                Err(Forbidden),
            ),
        ];
        for (p, action, r, want) in cases {
            assert_eq!(
                permit(p, *action, &Resource::Repo(r)),
                *want,
                "{action:?} on {:?} {:?}",
                r.visibility,
                r.deleted_at.is_some()
            );
        }
        assert_eq!(
            permit(&anna, Action::CreateRepo, &Resource::Account("anna")),
            Ok(())
        );
        assert_eq!(
            permit(&anna, Action::CreateRepo, &Resource::Account("tomi")),
            Err(Forbidden)
        );
        assert_eq!(
            permit(&anon, Action::CreateRepo, &Resource::Account("tomi")),
            Err(Unauthenticated)
        );
    }
}
