//! Who is calling, and what they may do: one extractor ([`Principal`]) and one decision
//! ([`permit`]) that every endpoint and the git transport go through.
//!
//! Step 1a knows accounts and the repositories they own. Tokens (HAL-1481) narrow what a
//! principal may do; organisations, teams and roles (Step 1c) widen who may do it. Both land
//! inside [`permit`], so no handler grows its own rules.
//!
//! **A resource you may not see answers 404, never 403**, so its existence does not leak. 403
//! means "you can see this, but not do that"; 401 means "sign in and try again".

use axum::{
    extract::FromRequestParts,
    http::{StatusCode, request::Parts},
};
use lorx_core::{Level, Repo, RepoScope, Session, Token, TokenKind, User, Visibility};

use crate::{
    auth::{
        context::RequestContext,
        session::{CurrentUser, bearer_token, from_cookie, has_authorization},
        tokens::{SecretKind, parse_secret, sha256_hex},
    },
    error::ApiError,
    state::AppState,
};

/// The caller.
#[derive(Clone)]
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
    /// A personal access token: at most what its user may do, narrowed by the token.
    Token {
        user: User,
        token: Token,
    },
    /// git over SSH with a registered key: its user's access to code, and nothing else.
    SshKey {
        user: User,
        key: lorx_db::SshKey,
    },
    /// Something the user asked the server to do later, done now with nobody connected (an
    /// armed auto-merge firing): their account's own access, checked as it runs, never more
    /// than that. Only ever built by the server, from an account re-read just before.
    OnBehalf {
        user: User,
    },
    /// A leased job's token (HAL-1612): read access to its one repository's code while the
    /// job runs, so a runner can fetch the commit. No account, no writes, nothing else.
    Job {
        job_id: String,
        repo_id: String,
        /// SHA-256 of the token: each lease has its own, so one attempt's token dies when the
        /// job is leased again.
        token_hash: String,
    },
}

impl Principal {
    pub fn user(&self) -> Option<&User> {
        match self {
            Principal::Anonymous => None,
            Principal::Session { user, .. }
            | Principal::Token { user, .. }
            | Principal::SshKey { user, .. }
            | Principal::OnBehalf { user } => Some(user),
            Principal::Job { .. } => None,
        }
    }

    pub fn session(&self) -> Option<&Session> {
        match self {
            Principal::Session { session, .. } => Some(session),
            _ => None,
        }
    }

    /// The caller a stored token stands for, if it still stands for anyone: live, its device
    /// session (for a device's access token) still signed in, its account enabled. The one
    /// definition, used when a token is presented and again when a long request (a push)
    /// reaches the point of no return.
    pub async fn for_token(
        state: &AppState,
        token: lorx_core::Token,
    ) -> Result<Option<Principal>, ApiError> {
        if !token.live_at(chrono::Utc::now()) {
            return Ok(None);
        }
        // A device's access token lives only as long as its session: signing the device out
        // (or a password reset) stops it at once.
        if token.kind == TokenKind::Access {
            let Some(session_id) = token.session_id.as_deref() else {
                return Ok(None);
            };
            if state.store.live_session(session_id).await?.is_none() {
                return Ok(None);
            }
        }
        let Some(user) = state
            .store
            .user_by_id(&token.user_id)
            .await?
            .filter(|u| u.disabled_at.is_none())
        else {
            return Ok(None);
        };
        Ok(Some(Principal::Token { user, token }))
    }

    /// Authenticates a secret presented as a bearer token (or, from HAL-1431, as a git
    /// password). Anything but a live token of a known kind, belonging to an enabled account,
    /// is `None`.
    pub async fn from_secret(
        state: &AppState,
        secret: &str,
        ip: Option<&str>,
    ) -> Result<Option<Principal>, ApiError> {
        let kind = match parse_secret(secret) {
            Some(SecretKind::Pat) => TokenKind::Pat,
            Some(SecretKind::Access) => TokenKind::Access,
            Some(SecretKind::Job) => {
                let token_hash = sha256_hex(secret);
                return Ok(state.store.job_by_token_hash(&token_hash).await?.map(|l| {
                    Principal::Job {
                        job_id: l.job.id,
                        repo_id: l.run.repo_id,
                        token_hash,
                    }
                }));
            }
            // Refresh tokens only ever go to the token endpoint.
            _ => return Ok(None),
        };
        let Some(token) = state.store.token_by_hash(&sha256_hex(secret)).await? else {
            return Ok(None);
        };
        if token.kind != kind {
            return Ok(None);
        }
        let Some(Principal::Token { user, token }) = Self::for_token(state, token).await? else {
            return Ok(None);
        };
        // Recorded at most once a minute, and never at the cost of the request: the in-memory
        // check skips the write for a token used moments ago.
        let stale = token
            .last_used_at
            .is_none_or(|t| chrono::Utc::now() - t >= chrono::Duration::seconds(60));
        if stale && let Err(e) = state.store.touch_token(&token.id, ip).await {
            tracing::warn!(error = %e, token = %token.id, "could not record a token's last use");
        }
        Ok(Some(Principal::Token { user, token }))
    }
}

/// The same caller, checked afresh: a token still live (its device still signed in), a
/// session not revoked or expired, a key still registered, the account still enabled. `None`
/// once that access has gone. For anything long-lived (a live event stream) that must not
/// outlive the access that opened it.
pub async fn revalidate(
    state: &AppState,
    principal: &Principal,
) -> Result<Option<Principal>, lorx_db::Error> {
    Ok(match principal {
        Principal::Anonymous => Some(Principal::Anonymous),
        Principal::Token { token, .. } => match state.store.token_by_id(&token.id).await? {
            Some(t) => Principal::for_token(state, t).await.ok().flatten(),
            None => None,
        },
        Principal::Session { session, .. } => match state.store.live_session(&session.id).await? {
            Some(session) => match state.store.user_by_id(&session.user_id).await? {
                Some(user) if user.disabled_at.is_none() => {
                    Some(Principal::Session { user, session })
                }
                _ => None,
            },
            None => None,
        },
        Principal::OnBehalf { user } => match state.store.user_by_id(&user.id).await? {
            Some(user) if user.disabled_at.is_none() => Some(Principal::OnBehalf { user }),
            _ => None,
        },
        Principal::SshKey { key, .. } => {
            match state.store.ssh_key_by_fingerprint(&key.fingerprint).await? {
                Some(k) if k.id == key.id && k.usage.authenticates() => {
                    match state.store.user_by_id(&k.user_id).await? {
                        Some(user) if user.disabled_at.is_none() => {
                            Some(Principal::SshKey { user, key: k })
                        }
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        // Good only while its job still runs: finished, cancelled or requeued, it is dead.
        // Good only while its job still runs under this very lease: finished, cancelled,
        // requeued or leased again (a new token), it is dead.
        Principal::Job {
            job_id,
            repo_id,
            token_hash,
        } => match state.store.job_by_token_hash(token_hash).await? {
            Some(l) if l.job.id == *job_id => Some(Principal::Job {
                job_id: job_id.clone(),
                repo_id: repo_id.clone(),
                token_hash: token_hash.clone(),
            }),
            _ => None,
        },
    })
}

/// 401 for a bad token.
pub fn invalid_token() -> ApiError {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "invalid_token",
        "That token is not valid: it may be mistyped, expired or revoked.",
    )
}

impl FromRequestParts<AppState> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        if has_authorization(parts) {
            let Some(secret) = bearer_token(&parts.headers) else {
                return Err(ApiError::new(
                    StatusCode::UNAUTHORIZED,
                    "unauthenticated",
                    "Send a token as `Authorization: Bearer <token>`.",
                ));
            };
            let ip = RequestContext::from_parts(parts, state).ip;
            return Principal::from_secret(state, secret, ip.as_deref())
                .await?
                .ok_or_else(invalid_token);
        }
        Ok(match from_cookie(parts, state).await? {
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

fn level(token: &Token, area: Area) -> Level {
    let p = &token.permissions;
    match area {
        Area::Code => p.code,
        Area::ChangeRequests => p.change_requests,
        Area::Issues => p.issues,
        Area::Runs => p.runs,
        Area::Releases => p.releases,
    }
}

/// Whether `principal` may do `action` to `resource`.
pub fn permit(
    principal: &Principal,
    action: Action,
    resource: &Resource<'_>,
) -> Result<(), Denied> {
    if let Principal::Token { user, token } = principal {
        return permit_token(user, token, action, resource);
    }
    // A job token reads its own repository's code, and that is all it ever does.
    if let Principal::Job { repo_id, .. } = principal {
        return match resource {
            Resource::Repo(repo) if repo.id == *repo_id && repo.deleted_at.is_none() => {
                match action {
                    Action::View | Action::Read(Area::Code) => Ok(()),
                    _ => Err(Denied::Forbidden),
                }
            }
            _ => Err(Denied::NotFound),
        };
    }
    // An SSH key reaches code as its user does, and nothing else: no settings, no accounts,
    // and (as for tokens) nothing of a deleted repository, which only the web app restores.
    if matches!(principal, Principal::SshKey { .. }) {
        match resource {
            Resource::Repo(repo) if repo.deleted_at.is_some() => return Err(Denied::NotFound),
            Resource::Repo(_)
                if matches!(
                    action,
                    Action::View | Action::Read(Area::Code) | Action::Write(Area::Code)
                ) => {}
            _ => return Err(Denied::Forbidden),
        }
    }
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

/// A token may do at most what its user may, and only within its scope and permissions.
/// Outside its scope it is no better than an anonymous caller; it never administers anything.
fn permit_token(
    user: &User,
    token: &Token,
    action: Action,
    resource: &Resource<'_>,
) -> Result<(), Denied> {
    let repo = match resource {
        Resource::Repo(repo) => repo,
        // A token granted it, and reaching all its user's repositories, may create repositories
        // under its own account (one scoped to a single repository may not: creating is not
        // inside that scope); no token acts on an account otherwise.
        Resource::Account(owner_id) => {
            return if matches!(action, Action::CreateRepo)
                && token.permissions.create_repos
                && matches!(token.repo_scope, RepoScope::AllMine)
                && *owner_id == user.id
            {
                Ok(())
            } else {
                Err(Denied::Forbidden)
            };
        }
    };
    let public = repo.deleted_at.is_none() && repo.visibility == Visibility::Public;
    let owner = repo.owner_id == user.id && repo.deleted_at.is_none();
    let in_scope = match &token.repo_scope {
        RepoScope::AllMine => repo.owner_id == user.id,
        RepoScope::Repo(id) => repo.id == *id,
        RepoScope::Org(id) => repo.owner_id == *id,
    };
    let granted = |area| {
        if in_scope {
            level(token, area)
        } else {
            Level::None
        }
    };
    // What this token can see: public repositories, and in-scope ones its user owns when it
    // may read something there.
    let sees = public
        || (owner
            && in_scope
            && [
                Area::Code,
                Area::ChangeRequests,
                Area::Issues,
                Area::Runs,
                Area::Releases,
            ]
            .into_iter()
            .any(|a| granted(a) >= Level::Read));
    if !sees {
        return Err(Denied::NotFound);
    }
    match action {
        Action::View => Ok(()),
        Action::Read(area) if public || granted(area) >= Level::Read => Ok(()),
        Action::Write(area) if owner && granted(area) == Level::Write => Ok(()),
        _ => Err(Denied::Forbidden),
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
    use lorx_core::{Permissions, SignInMethod};

    fn user(id: &str) -> User {
        User {
            id: id.into(),
            username: id.into(),
            name: id.into(),
            created_at: Utc::now(),
            verified_at: Some(Utc::now()),
            disabled_at: None,
            security_stamp: String::new(),
            plan: "free".into(),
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

    fn token(owner: &str, scope: RepoScope, permissions: Permissions) -> Principal {
        Principal::Token {
            user: user(owner),
            token: Token {
                id: "t".into(),
                user_id: owner.into(),
                kind: lorx_core::TokenKind::Pat,
                name: String::new(),
                last4: String::new(),
                repo_scope: scope,
                permissions,
                created_at: Utc::now(),
                expires_at: Utc::now(),
                max_expires_at: Utc::now(),
                last_used_at: None,
                last_used_ip: None,
                revoked_at: None,
                session_id: None,
            },
        }
    }

    #[test]
    fn tokens_only_narrow() {
        use Denied::*;
        let read = Action::Read(Area::Code);
        let push = Action::Write(Area::Code);
        let code_read = Permissions {
            code: Level::Read,
            ..Default::default()
        };
        let code_write = Permissions {
            code: Level::Write,
            ..Default::default()
        };
        let issues_only = Permissions {
            issues: Level::Write,
            ..Default::default()
        };
        let mine_private = repo("anna", Visibility::Private, false);
        let mut other_private = repo("anna", Visibility::Private, false);
        other_private.id = "other".into();
        let tomis = repo("tomi", Visibility::Public, false);
        let deleted = repo("anna", Visibility::Private, true);
        let cases: Vec<(Principal, Action, &Repo, Result<(), Denied>)> = vec![
            // Read-only code: clone yes, push no.
            (
                token("anna", RepoScope::AllMine, code_read),
                read,
                &mine_private,
                Ok(()),
            ),
            (
                token("anna", RepoScope::AllMine, code_read),
                push,
                &mine_private,
                Err(Forbidden),
            ),
            (
                token("anna", RepoScope::AllMine, code_write),
                push,
                &mine_private,
                Ok(()),
            ),
            // Scoped to one repository: another private one does not exist for it.
            (
                token("anna", RepoScope::Repo("r".into()), code_write),
                push,
                &mine_private,
                Ok(()),
            ),
            (
                token("anna", RepoScope::Repo("r".into()), code_write),
                read,
                &other_private,
                Err(NotFound),
            ),
            (
                token("anna", RepoScope::Repo("r".into()), code_write),
                push,
                &other_private,
                Err(NotFound),
            ),
            // No code permission: the repository is visible (issues) but its code is not.
            (
                token("anna", RepoScope::AllMine, issues_only),
                read,
                &mine_private,
                Err(Forbidden),
            ),
            (
                token("anna", RepoScope::AllMine, Permissions::default()),
                read,
                &mine_private,
                Err(NotFound),
            ),
            // Never more than the user: write on someone else's public repository is refused.
            (
                token("anna", RepoScope::AllMine, code_write),
                read,
                &tomis,
                Ok(()),
            ),
            (
                token("anna", RepoScope::AllMine, code_write),
                push,
                &tomis,
                Err(Forbidden),
            ),
            // Never administration, even with every permission.
            (
                token("anna", RepoScope::AllMine, code_write),
                Action::Admin,
                &mine_private,
                Err(Forbidden),
            ),
            // A deleted repository is gone for tokens.
            (
                token("anna", RepoScope::AllMine, code_write),
                read,
                &deleted,
                Err(NotFound),
            ),
        ];
        for (i, (p, action, r, want)) in cases.iter().enumerate() {
            assert_eq!(
                permit(p, *action, &Resource::Repo(r)),
                *want,
                "case {i}: {action:?}"
            );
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
            permit(
                &token(
                    "anna",
                    RepoScope::AllMine,
                    Permissions {
                        code: Level::Write,
                        ..Default::default()
                    }
                ),
                Action::CreateRepo,
                &Resource::Account("anna")
            ),
            Err(Forbidden)
        );
        // Granted, a token may create repositories under its own account, and only there.
        let creator = token(
            "anna",
            RepoScope::AllMine,
            Permissions {
                create_repos: true,
                ..Default::default()
            },
        );
        assert_eq!(
            permit(&creator, Action::CreateRepo, &Resource::Account("anna")),
            Ok(())
        );
        assert_eq!(
            permit(&creator, Action::CreateRepo, &Resource::Account("bob")),
            Err(Forbidden)
        );
        assert_eq!(
            permit(&creator, Action::Admin, &Resource::Account("anna")),
            Err(Forbidden)
        );
        // Scoped to one repository, the grant does not reach the account.
        let scoped = token(
            "anna",
            RepoScope::Repo("r".into()),
            Permissions {
                create_repos: true,
                ..Default::default()
            },
        );
        assert_eq!(
            permit(&scoped, Action::CreateRepo, &Resource::Account("anna")),
            Err(Forbidden)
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
