//! The server's side of git's receive hooks (HAL-1491): what a push may change, and the record
//! of what it did change (HAL-1434).
//!
//! Every push runs `git receive-pack` with `core.hooksPath` set to `<data>/hooks`, where the
//! server writes two tiny scripts at startup that exec `lorx hook pre-receive` and
//! `lorx hook post-receive` ([`crate::hook_client`]). Those call back here over a Unix socket
//! with the push's one-time token, which names a [`PushSession`] the git handler registered
//! just before starting git: the repository, and who is pushing.
//!
//! **pre-receive** runs inside git's quarantine: the pushed objects are not yet in the
//! repository, and if the hook refuses, they never are. The hook works out which updates are
//! fast-forwards (only it can see the quarantined objects) and the server decides for the whole
//! push: all of it, or none of it, with a reason for every ref it refuses. Accepted updates are
//! recorded as `pending`.
//!
//! **post-receive** reports the updates git applied. Their rows become `applied` and their
//! events go into the outbox in the same transaction; old heads that a force-push or deletion
//! left behind are kept at `refs/lorx/history/<id>` first, so garbage collection never drops
//! them and they can be restored. Anything post-receive never reported (the server was down,
//! git failed after pre-receive) is reconciled against the repository's actual refs when git
//! exits, and by a periodic sweep.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use chrono::Utc;
use lorx_core::{BranchRule, Event, Repo, is_zero_oid};
use lorx_db::{NewEvent, NewRefUpdate, RefUpdate, Settlement};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
};

use crate::{
    authz::{Action, Area, Principal, Resource, permit},
    git,
    state::AppState,
};

/// Bumped whenever the messages between `lorx hook` and the server change, so a hook program
/// from another build is refused with a clear message rather than misread.
pub const PROTOCOL: u32 = 1;

/// Environment variables git passes on to the hooks.
pub const ENV_SOCKET: &str = "LORX_HOOK_SOCKET";
pub const ENV_TOKEN: &str = "LORX_HOOK_TOKEN";

/// Where history refs live. Clients may not push here.
pub const HISTORY_PREFIX: &str = "refs/lorx/history/";

/// What the hook says when it runs outside a Lorx push; the startup self-test looks for it.
pub const OUTSIDE_LORX: &str = "This repository accepts pushes only through Lorx.";

/// The most refs one push may change, passed to the hook so it stops reading early.
pub const ENV_MAX_REFS: &str = "LORX_HOOK_MAX_REFS";

/// The largest message a hook may send (a push of `max_ref_updates` refs fits many times).
const MAX_MESSAGE: u64 = 8 << 20;

/// One ref update as git gives it to a hook.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Update {
    pub old: String,
    pub new: String,
    #[serde(rename = "ref")]
    pub ref_name: String,
    /// pre-receive only: whether `old` is an ancestor of `new` (None when either is zero, or
    /// for tags, which are never fast-forwarded).
    #[serde(default)]
    pub ancestor: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct HookRequest {
    pub protocol: u32,
    pub token: String,
    /// `pre-receive` or `post-receive`.
    pub hook: String,
    pub updates: Vec<Update>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HookResponse {
    pub ok: bool,
    /// Shown to the person pushing, one line each (git prefixes them with `remote:`).
    pub messages: Vec<String>,
}

impl HookResponse {
    fn refuse(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            messages: vec![message.into()],
        }
    }
}

/// One push in progress.
pub struct PushSession {
    pub push_id: String,
    pub repo: Repo,
    pub principal: Principal,
    /// Each hook runs once per push; a second call with the same token is refused.
    pre_done: Mutex<bool>,
    post_done: Mutex<bool>,
}

/// The pushes in progress, by token, and where the hooks find the server.
pub struct Hooks {
    pub dir: PathBuf,
    pub socket: PathBuf,
    sessions: Mutex<HashMap<String, Arc<PushSession>>>,
}

/// Unregisters a push when the git request ends, however it ends.
pub struct Registration {
    hooks: Arc<Hooks>,
    pub token: String,
    pub session: Arc<PushSession>,
}

/// After git has finished a push (over HTTPS or SSH): anything its post-receive did not report
/// is settled against the refs as they now stand. Then the push's token stops working.
pub async fn finish_push(state: &AppState, reg: Registration) {
    let repo_id = reg.session.repo.id.clone();
    match state
        .store
        .pending_ref_updates(Some(&reg.session.push_id), None)
        .await
    {
        Ok(left) if !left.is_empty() => {
            if let Err(e) = reconcile(state, left).await {
                tracing::error!(error = %e, repo = %repo_id, "settling a push failed");
            }
        }
        Ok(_) => {}
        Err(e) => {
            tracing::error!(error = %e, repo = %repo_id, "listing a push's updates failed")
        }
    }
    drop(reg);
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.hooks
            .sessions
            .lock()
            .expect("hook sessions")
            .remove(&self.token);
    }
}

/// Makes `dir` (and its parents) and checks it is private to this user: a real directory,
/// not a symlink, owned by us, closed to everyone else. Anything else could let another local
/// user answer for the server on the hook socket.
fn private_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = std::fs::symlink_metadata(dir)?;
    let mine = meta.uid() == nix::unistd::geteuid().as_raw();
    if !meta.file_type().is_dir() || !mine {
        return Err(std::io::Error::other(format!(
            "{} must be a directory owned by this server's user (it is a symlink or someone else's)",
            dir.display()
        )));
    }
    if meta.permissions().mode() & 0o077 != 0 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// `'…'` for sh, with any `'` inside closed, escaped and reopened.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

impl Hooks {
    /// Where the hooks and the socket go for a data directory. A Unix socket path is limited
    /// to about 100 bytes, so a deep data directory gets its socket in the user's runtime
    /// directory (`$XDG_RUNTIME_DIR`) or, failing that, the system's temporary directory,
    /// under a name made of the user id and the data directory. [`Hooks::listen`] refuses a
    /// directory there that is a symlink, belongs to someone else, or is open to others.
    pub fn new(data_root: &Path) -> Self {
        let socket = data_root.join("run").join("hook.sock");
        let socket = if socket.as_os_str().len() <= 100 {
            socket
        } else {
            use sha2::Digest;
            let tag =
                hex::encode(&sha2::Sha256::digest(data_root.as_os_str().as_encoded_bytes())[..8]);
            let base = std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(std::env::temp_dir);
            base.join(format!("lorx-{}-{tag}", nix::unistd::geteuid()))
                .join("hook.sock")
        };
        Self {
            dir: data_root.join("hooks"),
            socket,
            sessions: Mutex::new(HashMap::new()),
        }
    }

    /// Writes the hook scripts, pointing at `program` (the `lorx` binary, made absolute).
    pub async fn install(&self, program: &Path) -> std::io::Result<()> {
        use std::os::unix::fs::OpenOptionsExt;
        let program = tokio::fs::canonicalize(program).await?;
        tokio::fs::create_dir_all(&self.dir).await?;
        let prog = sh_quote(&program.to_string_lossy());
        for name in ["pre-receive", "post-receive"] {
            let path = self.dir.join(name);
            // Unique, and created fresh: two servers starting at once never write into each
            // other's file, so a live hook is never left half-written or empty.
            let tmp = self.dir.join(format!(
                ".{name}.{}.{}.tmp",
                std::process::id(),
                hex::encode(rand::random::<[u8; 8]>())
            ));
            let script = format!(
                "#!/bin/sh\n# Written by lorx at startup. Do not edit.\nexec {prog} hook {name}\n"
            );
            let write = {
                let tmp = tmp.clone();
                tokio::task::spawn_blocking(move || {
                    use std::io::Write;
                    let mut f = std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .mode(0o755)
                        .open(&tmp)?;
                    f.write_all(script.as_bytes())?;
                    f.sync_all()
                })
                .await
                .map_err(std::io::Error::other)?
            };
            if let Err(e) = write {
                let _ = tokio::fs::remove_file(&tmp).await;
                return Err(e);
            }
            tokio::fs::rename(&tmp, &path).await?;
        }
        Ok(())
    }

    /// Whether both hook scripts are in place and executable. git silently skips a hook that
    /// is missing or not executable, and would then accept a push unchecked, so pushes are
    /// refused while this is false.
    pub fn installed(&self) -> bool {
        use std::os::unix::fs::PermissionsExt;
        ["pre-receive", "post-receive"].iter().all(|name| {
            std::fs::metadata(self.dir.join(name))
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    }

    /// Proves git really runs the hooks: runs pre-receive through git, outside any push, and
    /// expects its refusal. git ignores a hook it cannot execute (a `noexec` data volume, a
    /// hook program that is not `lorx`) and would accept every push unchecked; a server that
    /// cannot enforce its rules does not start.
    pub async fn self_test(&self, scratch: &Path) -> anyhow::Result<()> {
        let repo = scratch.join(format!("hook-self-test-{}", std::process::id()));
        let _ = tokio::fs::remove_dir_all(&repo).await;
        let init = git::command(None)
            .args(["init", "--quiet", "--bare", "--template="])
            .arg(&repo)
            .output()
            .await?;
        anyhow::ensure!(
            init.status.success(),
            "git init for the hook self-test failed"
        );
        let out = git::command(Some(&repo))
            .args(["-c"])
            .arg(format!("core.hooksPath={}", self.dir.display()))
            .args(["hook", "run", "pre-receive"])
            .output()
            .await;
        let _ = tokio::fs::remove_dir_all(&repo).await;
        let out = out?;
        let stderr = String::from_utf8_lossy(&out.stderr);
        anyhow::ensure!(
            !out.status.success() && stderr.contains(OUTSIDE_LORX),
            "git does not run Lorx's receive hooks in {} (is the data directory mounted noexec, \
             or git.hook_program not the lorx binary?). Refusing to start: pushes would not be \
             checked. git said: {}",
            self.dir.display(),
            stderr.trim()
        );
        Ok(())
    }

    /// Binds the socket (only this server's user may connect) and serves hooks until the
    /// process ends.
    pub async fn listen(self: &Arc<Self>, state: AppState) -> std::io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = self.socket.parent().expect("socket has a directory");
        private_dir(dir)?;
        // A socket left by a server that stopped: remove it, or binding fails.
        let _ = tokio::fs::remove_file(&self.socket).await;
        let listener = UnixListener::bind(&self.socket)?;
        tokio::fs::set_permissions(&self.socket, std::fs::Permissions::from_mode(0o600)).await?;
        let hooks = self.clone();
        let stop = state.shutdown.clone();
        tokio::spawn(async move {
            loop {
                let accepted = tokio::select! {
                    () = stop.cancelled() => break,
                    a = listener.accept() => a,
                };
                match accepted {
                    Ok((conn, _)) => {
                        let (hooks, state) = (hooks.clone(), state.clone());
                        tokio::spawn(async move {
                            if let Err(e) = hooks.serve(conn, &state).await {
                                tracing::warn!(error = %e, "hook connection failed");
                            }
                        });
                    }
                    Err(e) => {
                        tracing::error!(error = %e, "hook socket accept failed");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                }
            }
        });
        Ok(())
    }

    /// Registers a push about to start: its token goes to git (and so to the hooks).
    pub fn register(self: &Arc<Self>, repo: Repo, principal: Principal) -> Registration {
        let token = hex::encode(rand::random::<[u8; 32]>());
        let session = Arc::new(PushSession {
            push_id: lorx_db::new_id(),
            repo,
            principal,
            pre_done: Mutex::new(false),
            post_done: Mutex::new(false),
        });
        self.sessions
            .lock()
            .expect("hook sessions")
            .insert(token.clone(), session.clone());
        Registration {
            hooks: self.clone(),
            token,
            session,
        }
    }

    async fn serve(&self, conn: UnixStream, state: &AppState) -> std::io::Result<()> {
        let (read, mut write) = conn.into_split();
        let mut line = String::new();
        let mut reader = BufReader::new(tokio::io::AsyncReadExt::take(read, MAX_MESSAGE));
        let response = match tokio::time::timeout(
            Duration::from_secs(30),
            reader.read_line(&mut line),
        )
        .await
        {
            Ok(Ok(_)) => match serde_json::from_str::<HookRequest>(&line) {
                Ok(req) => self.handle(req, state).await,
                Err(_) => HookResponse::refuse("Lorx could not read the hook's message."),
            },
            _ => HookResponse::refuse("Lorx did not receive the hook's message."),
        };
        let mut out = serde_json::to_vec(&response).expect("response serialises");
        out.push(b'\n');
        write.write_all(&out).await?;
        write.shutdown().await
    }

    async fn handle(&self, req: HookRequest, state: &AppState) -> HookResponse {
        if req.protocol != PROTOCOL {
            return HookResponse::refuse(
                "This server's hook program is from a different version of Lorx. Restart the server.",
            );
        }
        let session = self
            .sessions
            .lock()
            .expect("hook sessions")
            .get(&req.token)
            .cloned();
        let Some(session) = session else {
            return HookResponse::refuse("This push is not known to Lorx (it may have timed out).");
        };
        let once = match req.hook.as_str() {
            "pre-receive" => &session.pre_done,
            "post-receive" => &session.post_done,
            _ => return HookResponse::refuse("Unknown hook."),
        };
        {
            let mut done = once.lock().expect("hook flag");
            if *done {
                return HookResponse::refuse("This hook already ran for this push.");
            }
            *done = true;
        }
        let result = if req.hook == "pre-receive" {
            pre_receive(state, &session, &req.updates).await
        } else {
            post_receive(state, &session, &req.updates).await
        };
        result.unwrap_or_else(|e| {
            tracing::error!(error = %e, push = %session.push_id, hook = %req.hook, "hook failed");
            HookResponse::refuse("Lorx could not check this push. Try again.")
        })
    }
}

fn valid_oid(s: &str) -> bool {
    matches!(s.len(), 40 | 64)
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Where imported pull requests' heads are kept (HAL-1594): `refs/imported/pull/<n>/head`.
pub const IMPORTED_PREFIX: &str = "refs/imported/";

/// Why a push to `refs/imported/` may not happen, or None if it may. Only the repository's
/// owner may, and only to create `refs/imported/pull/<n>/head`: an imported pull request's
/// commits, which nothing may move or delete afterwards (the imported change request's diff
/// reads them).
pub fn imported_ref_refusal(u: &Update, owner: bool) -> Option<String> {
    if !owner {
        return Some("Only the repository's owner can import (refs/imported/).".into());
    }
    let n = u
        .ref_name
        .strip_prefix("refs/imported/pull/")
        .and_then(|r| r.strip_suffix("/head"));
    if !n.is_some_and(|n| !n.is_empty() && n.len() <= 12 && n.bytes().all(|b| b.is_ascii_digit())) {
        return Some("Imported refs are refs/imported/pull/<number>/head.".into());
    }
    if !is_zero_oid(&u.old) || is_zero_oid(&u.new) {
        return Some(
            "Imported refs are kept as they were: they can be created, not moved or deleted."
                .into(),
        );
    }
    None
}

/// Why one update may not happen, or None if it may.
pub fn refusal(u: &Update, repo: &Repo, rules: &[BranchRule]) -> Option<String> {
    let creating = is_zero_oid(&u.old);
    let deleting = is_zero_oid(&u.new);
    if u.ref_name.starts_with("refs/lorx/") {
        return Some("refs/lorx/ is kept by Lorx and cannot be pushed to.".into());
    }
    let Some(kind) = ["refs/heads/", "refs/tags/", "refs/notes/"]
        .into_iter()
        .find(|p| u.ref_name.starts_with(p))
    else {
        return Some(
            "Only branches (refs/heads/), tags (refs/tags/) and notes (refs/notes/) can be pushed."
                .into(),
        );
    };
    if kind != "refs/heads/" {
        return None;
    }
    let branch = &u.ref_name["refs/heads/".len()..];
    if deleting && branch == repo.default_branch {
        return Some(format!(
            "{branch} is the default branch and cannot be deleted. Choose another default branch first."
        ));
    }
    if !creating && !deleting && u.ancestor.is_none() {
        // The hook could not tell: refuse rather than let a force-push through unchecked.
        return Some("Lorx could not check whether this is a fast-forward. Try again.".into());
    }
    let forced = !creating && !deleting && u.ancestor == Some(false);
    for rule in rules.iter().filter(|r| r.matches(branch)) {
        let named = if rule.pattern == branch {
            format!("{branch} is protected")
        } else {
            format!("{branch} is protected by the rule {}", rule.pattern)
        };
        // Force-push and change-request rules also stop deletion: otherwise the branch could
        // be deleted and pushed again with any history.
        if deleting && (rule.block_deletion || rule.block_force_push || rule.require_change_request)
        {
            return Some(format!("{named}: it cannot be deleted."));
        }
        if !creating && !deleting && rule.require_change_request {
            return Some(format!(
                "{named}: it changes only through a change request. Push to another branch and open one."
            ));
        }
        if forced && rule.block_force_push {
            return Some(format!(
                "{named}: force-pushes are not allowed. Pull, merge or rebase onto it, and push again."
            ));
        }
    }
    None
}

/// Whether an update rewrites history: a branch or notes update that is not a fast-forward
/// (or could not be checked), or a moved tag.
fn is_forced(u: &Update) -> bool {
    if is_zero_oid(&u.old) || is_zero_oid(&u.new) {
        return false;
    }
    if u.ref_name.starts_with("refs/tags/") {
        u.old != u.new
    } else {
        u.ancestor != Some(true)
    }
}

/// Re-checks the pusher now: a token revoked, an account disabled or a repository deleted
/// while the objects were uploading stops the push here.
async fn still_allowed(
    state: &AppState,
    session: &PushSession,
) -> Result<Result<Repo, String>, lorx_db::Error> {
    let Some(mut repo) = state.store.repo_by_id(&session.repo.id).await? else {
        return Ok(Err("The repository was deleted during the push.".into()));
    };
    state.conceal_unconfirmed(&mut repo);
    if repo.deleted_at.is_some() {
        return Ok(Err("The repository was deleted during the push.".into()));
    }
    let principal = match &session.principal {
        // The same test a token passes when it is presented: live, its device still signed
        // in, its account enabled.
        Principal::Token { token, .. } => {
            let fresh = match state.store.token_by_id(&token.id).await? {
                Some(t) => match Principal::for_token(state, t).await {
                    Ok(p) => p,
                    Err(_) => {
                        return Ok(Err(
                            "Lorx could not check your access token. Try again.".into()
                        ));
                    }
                },
                None => None,
            };
            match fresh {
                Some(p) => p,
                None => {
                    return Ok(Err("Your access token was revoked during the push.".into()));
                }
            }
        }
        // The same test an SSH key passes at login: still on the account and allowed to
        // authenticate, the account enabled.
        Principal::SshKey { key, .. } => {
            match state.store.ssh_key_by_fingerprint(&key.fingerprint).await? {
                Some(k) if k.id == key.id && k.usage.authenticates() => {
                    match state.store.user_by_id(&k.user_id).await? {
                        Some(user) if user.disabled_at.is_none() => {
                            Principal::SshKey { user, key: k }
                        }
                        _ => return Ok(Err("Your account can no longer push.".into())),
                    }
                }
                _ => {
                    return Ok(Err("Your SSH key was removed during the push.".into()));
                }
            }
        }
        // git over HTTPS takes tokens and SSH takes keys; nothing else reaches a push.
        _ => return Ok(Err("Pushing needs an access token or an SSH key.".into())),
    };
    if permit(
        &principal,
        Action::Write(Area::Code),
        &Resource::Repo(&repo),
    )
    .is_err()
    {
        return Ok(Err("You can no longer push to this repository.".into()));
    }
    Ok(Ok(repo))
}

async fn pre_receive(
    state: &AppState,
    session: &PushSession,
    updates: &[Update],
) -> Result<HookResponse, lorx_db::Error> {
    let max = state.config.git.max_ref_updates;
    if updates.len() > max {
        return Ok(HookResponse::refuse(format!(
            "This push changes {} refs; the limit is {max}. Push them in smaller batches.",
            updates.len()
        )));
    }
    if updates
        .iter()
        .any(|u| !valid_oid(&u.old) || !valid_oid(&u.new) || u.ref_name.is_empty())
    {
        return Ok(HookResponse::refuse(
            "Lorx could not read this push's ref updates.",
        ));
    }
    let repo = match still_allowed(state, session).await? {
        Ok(r) => r,
        Err(why) => return Ok(HookResponse::refuse(why)),
    };
    let rules = state.store.branch_rules(&repo.id).await?;
    let owner = session
        .principal
        .user()
        .is_some_and(|u| u.id == repo.owner_id);
    let mut messages = Vec::new();
    for u in updates {
        let why = if u.ref_name.starts_with(IMPORTED_PREFIX) {
            imported_ref_refusal(u, owner)
        } else {
            refusal(u, &repo, &rules)
        };
        if let Some(why) = why {
            messages.push(format!("{}: {why}", u.ref_name));
        }
    }
    if !messages.is_empty() {
        if updates.len() > messages.len() {
            messages.push("Nothing was pushed: a push is accepted whole or not at all.".into());
        }
        return Ok(HookResponse {
            ok: false,
            messages,
        });
    }
    let (pusher, token) = match &session.principal {
        Principal::Token { user, token } => (Some(user.id.as_str()), Some(token.id.as_str())),
        Principal::Session { user, .. }
        | Principal::SshKey { user, .. }
        | Principal::OnBehalf { user } => (Some(user.id.as_str()), None),
        // A job token only reads; permit never lets it this far. Nobody, if it did.
        Principal::Anonymous | Principal::Job { .. } => (None, None),
    };
    let new: Vec<NewRefUpdate<'_>> = updates
        .iter()
        .map(|u| NewRefUpdate {
            ref_name: &u.ref_name,
            before: &u.old,
            after: &u.new,
            forced: is_forced(u),
        })
        .collect();
    state
        .store
        .record_pending_push(&session.push_id, &session.repo.id, pusher, token, &new)
        .await?;
    Ok(HookResponse {
        ok: true,
        messages: Vec::new(),
    })
}

async fn post_receive(
    state: &AppState,
    session: &PushSession,
    updates: &[Update],
) -> Result<HookResponse, lorx_db::Error> {
    let pending = state
        .store
        .pending_ref_updates(Some(&session.push_id), None)
        .await?;
    // git lists exactly the updates it applied; any other pending one of this push failed.
    let outcomes = pending
        .into_iter()
        .map(|p| {
            let applied = updates
                .iter()
                .any(|u| u.ref_name == p.ref_name && u.old == p.before && u.new == p.after);
            (p, applied)
        })
        .collect();
    settle(state, &session.repo, outcomes).await?;
    Ok(HookResponse {
        ok: true,
        messages: Vec::new(),
    })
}

/// Why a server-side branch move did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveRefused {
    /// A branch rule, or what may be pushed at all.
    Rule(String),
    /// The branch moved meanwhile: a concurrent push won.
    Moved(String),
}

/// Moves a branch on the server (a change request merged, a conflict resolved), as a push
/// would: checked against the branch rules, recorded as a ref update of `principal`, applied
/// only if the branch still holds `old` (a push in between wins), and settled with its push
/// event. `via_change_request` is for merging a change request into its base, and nothing
/// else: a base that changes only through change requests accepts that merge. `Ok(Err(why))` when refused or overtaken.
pub async fn server_move_branch(
    state: &AppState,
    repo: &Repo,
    principal: &Principal,
    branch: &str,
    old: &str,
    new: &str,
    via_change_request: bool,
) -> Result<Result<(), MoveRefused>, lorx_db::Error> {
    let ref_name = format!("refs/heads/{branch}");
    let dir = state.data.repo(&repo.id);
    // Creating or deleting the branch: there is no ancestry to check (None, as for a push).
    let ancestor = if is_zero_oid(old) || is_zero_oid(new) {
        None
    } else {
        match git::is_ancestor(&dir, old, new).await {
            Ok(a) => Some(a),
            Err(e) => {
                tracing::warn!(error = %e, "checking a server-side branch move failed");
                None
            }
        }
    };
    let update = Update {
        old: old.to_owned(),
        new: new.to_owned(),
        ref_name: ref_name.clone(),
        ancestor,
    };
    let rules = state.store.branch_rules(&repo.id).await?;
    let rules: Vec<BranchRule> = if via_change_request {
        rules
            .into_iter()
            .map(|mut r| {
                r.require_change_request = false;
                r
            })
            .collect()
    } else {
        rules
    };
    if let Some(why) = refusal(&update, repo, &rules) {
        return Ok(Err(MoveRefused::Rule(why)));
    }
    let (pusher, token) = match principal {
        Principal::Token { user, token } => (Some(user.id.as_str()), Some(token.id.as_str())),
        Principal::Session { user, .. }
        | Principal::SshKey { user, .. }
        | Principal::OnBehalf { user } => (Some(user.id.as_str()), None),
        // A job token only reads; permit never lets it this far. Nobody, if it did.
        Principal::Anonymous | Principal::Job { .. } => (None, None),
    };
    let push_id = lorx_db::new_id();
    state
        .store
        .record_pending_push(
            &push_id,
            &repo.id,
            pusher,
            token,
            &[NewRefUpdate {
                ref_name: &ref_name,
                before: old,
                after: new,
                forced: is_forced(&update),
            }],
        )
        .await?;
    // Only if the branch still holds `old`: git checks and moves it in one step.
    let moved = if is_zero_oid(new) {
        git::delete_ref_if(&dir, &ref_name, old).await
    } else {
        git::update_ref_if(&dir, &ref_name, new, old).await
    };
    let applied = match moved {
        Ok(()) => true,
        Err(e) => {
            tracing::info!(error = %e, repo = %repo.id, branch, "a server-side branch move lost a race");
            false
        }
    };
    let pending = state
        .store
        .pending_ref_updates(Some(&push_id), None)
        .await?;
    settle(
        state,
        repo,
        pending.into_iter().map(|p| (p, applied)).collect(),
    )
    .await?;
    if applied {
        Ok(Ok(()))
    } else {
        Ok(Err(MoveRefused::Moved(format!(
            "{branch} moved in the meantime. Try again with its new state."
        ))))
    }
}

/// Whether an update leaves an old head behind that only history would keep: a force-push,
/// a moved tag, or a deletion.
fn rewrites(u: &RefUpdate) -> bool {
    u.forced || (is_zero_oid(&u.after) && !is_zero_oid(&u.before))
}

/// Keeps the old head of an applied force-push or deletion, then settles the updates and
/// writes their events.
pub async fn settle(
    state: &AppState,
    repo: &Repo,
    outcomes: Vec<(RefUpdate, bool)>,
) -> Result<(), lorx_db::Error> {
    if outcomes.is_empty() {
        return Ok(());
    }
    let dir = state.data.repo(&repo.id);
    // Old heads first, all in one git transaction: an update is settled only once its old
    // head is safe. If git cannot keep them, the updates stay pending and the reconciler tries
    // again, rather than recording a rewrite whose old head garbage collection may drop.
    let keep: Vec<(String, String)> = outcomes
        .iter()
        .filter(|(u, applied)| *applied && rewrites(u))
        .map(|(u, _)| (format!("{HISTORY_PREFIX}{}", u.id), u.before.clone()))
        .collect();
    let kept = match git::update_refs(&dir, &keep).await {
        Ok(()) => true,
        Err(e) => {
            tracing::error!(error = %e, repo = %repo.id, "could not keep the old heads of rewritten refs; leaving them pending");
            false
        }
    };
    let settlements: Vec<Settlement> = outcomes
        .iter()
        .filter(|(u, applied)| kept || !(*applied && rewrites(u)))
        .map(|(u, applied)| Settlement {
            id: u.id.clone(),
            applied: *applied,
            history_kept: *applied && rewrites(u),
        })
        .collect();
    let mut pushers: HashMap<String, Option<String>> = HashMap::new();
    for (u, _) in &outcomes {
        if let Some(id) = &u.pusher_id
            && !pushers.contains_key(id)
        {
            let name = state.store.user_by_id(id).await?.map(|u| u.username);
            pushers.insert(id.clone(), name);
        }
    }
    let slug = repo.slug();
    let applied = state
        .store
        .settle_ref_updates(&settlements, |u| {
            let event = Event::Push {
                repo: slug.clone(),
                r#ref: u.ref_name.clone(),
                before: u.before.clone(),
                after: u.after.clone(),
                forced: u.forced,
                pusher: u
                    .pusher_id
                    .as_ref()
                    .and_then(|id| pushers.get(id).cloned().flatten()),
                ref_update_id: Some(u.id.clone()),
            };
            NewEvent {
                kind: event.kind().to_owned(),
                repo_id: Some(u.repo_id.clone()),
                payload: serde_json::to_string(&event).expect("event serialises"),
            }
        })
        .await?;
    if !applied.is_empty() {
        state.events.notify();
    }
    Ok(())
}

/// Settles pending updates against the repository's actual refs: applied if the ref now
/// holds `after` (or is gone, for a deletion), failed otherwise. For pushes whose
/// post-receive never reported. Another push to the same ref in between can make an applied
/// update look failed; the ref's reflog still has the truth.
pub async fn reconcile(state: &AppState, pending: Vec<RefUpdate>) -> Result<(), lorx_db::Error> {
    let mut by_repo: HashMap<String, Vec<RefUpdate>> = HashMap::new();
    for u in pending {
        by_repo.entry(u.repo_id.clone()).or_default().push(u);
    }
    for (repo_id, list) in by_repo {
        let Some(repo) = state.store.repo_by_id(&repo_id).await? else {
            continue;
        };
        // Only a definite answer settles anything: if git cannot list the refs, the updates
        // stay pending for the next attempt (a failure is not "the ref is gone").
        let refs = match git::list_refs(&state.data.repo(&repo.id)).await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(error = %e, repo = %repo.id, "could not read refs to settle pending updates");
                continue;
            }
        };
        let outcomes = list
            .into_iter()
            .map(|u| {
                let now = refs.get(&u.ref_name);
                let applied = if is_zero_oid(&u.after) {
                    now.is_none()
                } else {
                    now == Some(&u.after)
                };
                (u, applied)
            })
            .collect();
        settle(state, &repo, outcomes).await?;
    }
    Ok(())
}

/// Every few minutes, settles pending updates older than the longest a git request can run:
/// the push that wrote them is over, and its post-receive never came (the server stopped).
pub fn spawn_reconciler(state: AppState) {
    tokio::spawn(async move {
        let grace = chrono::Duration::seconds(
            (state.config.git.max_duration_secs + state.config.git.settle_grace_secs) as i64,
        );
        loop {
            let before = Utc::now() - grace;
            match state.store.pending_ref_updates(None, Some(before)).await {
                Ok(list) if !list.is_empty() => {
                    tracing::info!(
                        count = list.len(),
                        "reconciling ref updates a push never reported"
                    );
                    if let Err(e) = reconcile(&state, list).await {
                        tracing::error!(error = %e, "reconciling ref updates failed");
                    }
                }
                Ok(_) => {}
                Err(e) => tracing::error!(error = %e, "listing pending ref updates failed"),
            }
            tokio::select! {
                () = state.shutdown.cancelled() => break,
                () = tokio::time::sleep(Duration::from_secs(300)) => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use lorx_core::Visibility;

    fn repo() -> Repo {
        Repo {
            id: "r".into(),
            owner_id: "o".into(),
            owner_username: "o".into(),
            name: "n".into(),
            description: String::new(),
            visibility: Visibility::Private,
            default_branch: "main".into(),
            created_at: Utc::now(),
            updated_at: Utc::now(),
            deleted_at: None,
            purge_after: None,
        }
    }

    fn rule(pattern: &str, force: bool, delete: bool, cr: bool) -> BranchRule {
        BranchRule {
            id: "x".into(),
            repo_id: "r".into(),
            pattern: pattern.into(),
            block_force_push: force,
            block_deletion: delete,
            require_change_request: cr,
            require_checks: false,
            review_block_at: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
        }
    }

    const A: &str = "1111111111111111111111111111111111111111";
    const B: &str = "2222222222222222222222222222222222222222";
    const Z: &str = lorx_core::ZERO_OID;

    fn up(old: &str, new: &str, r: &str, ancestor: Option<bool>) -> Update {
        Update {
            old: old.into(),
            new: new.into(),
            ref_name: r.into(),
            ancestor,
        }
    }

    #[test]
    fn refs_outside_branches_tags_and_notes_are_refused() {
        let r = repo();
        assert!(refusal(&up(Z, A, "refs/lorx/history/x", None), &r, &[]).is_some());
        assert!(refusal(&up(Z, A, "refs/pull/1/head", None), &r, &[]).is_some());
        assert!(refusal(&up(Z, A, "refs/tags/v1", None), &r, &[]).is_none());
        assert!(refusal(&up(Z, A, "refs/notes/commits", None), &r, &[]).is_none());
    }

    #[test]
    fn the_default_branch_cannot_be_deleted() {
        assert!(refusal(&up(A, Z, "refs/heads/main", None), &repo(), &[]).is_some());
        assert!(refusal(&up(A, Z, "refs/heads/feat", None), &repo(), &[]).is_none());
    }

    #[test]
    fn branch_rules() {
        let r = repo();
        let rules = [
            rule("release/*", true, true, false),
            rule("main", false, false, true),
        ];
        // force-push
        assert!(refusal(&up(A, B, "refs/heads/release/1", Some(false)), &r, &rules).is_some());
        assert!(refusal(&up(A, B, "refs/heads/release/1", Some(true)), &r, &rules).is_none());
        // deletion
        assert!(refusal(&up(A, Z, "refs/heads/release/1", None), &r, &rules).is_some());
        // change request required: updates refused, creation allowed
        assert!(refusal(&up(A, B, "refs/heads/main", Some(true)), &r, &rules).is_some());
        assert!(refusal(&up(Z, A, "refs/heads/main", None), &r, &rules).is_none());
        // unprotected
        assert!(refusal(&up(A, B, "refs/heads/feat", Some(false)), &r, &rules).is_none());
        // unknown ancestry fails closed
        assert!(refusal(&up(A, B, "refs/heads/feat", None), &r, &[]).is_some());
    }

    #[test]
    fn forced_updates() {
        assert!(is_forced(&up(A, B, "refs/heads/x", Some(false))));
        assert!(!is_forced(&up(A, B, "refs/heads/x", Some(true))));
        assert!(!is_forced(&up(Z, B, "refs/heads/x", None)));
        assert!(is_forced(&up(A, B, "refs/tags/v1", None)));
    }
}
