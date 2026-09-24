//! Git over HTTPS: clone, fetch and push with a stock git client (HAL-1429), authenticated by
//! access tokens (HAL-1431).
//!
//! `https://<host>/{owner}/{repo}.git` speaks git's smart HTTP protocol, v0 and v2. Lorx decides
//! who may do what; `git http-backend` does the protocol. The request body is streamed into
//! git and git's answer streamed back, so a large push or clone is never held in memory.
//!
//! **Credentials** are an access token, sent as the Basic password (any username, or the token
//! as the username with an empty password) or as a Bearer token. Browser sessions are never
//! used here: git does not send cookies, and ignoring them means no web page can drive a push.
//!
//! **Answers** follow `permit`: clone and fetch need `code: read`, push needs `code: write`.
//! - Anonymous callers who cannot see a repository get a 401 challenge, and so does a
//!   repository that does not exist, so the challenge reveals nothing.
//! - A signed-in caller who cannot see it gets 404, exactly as for a missing one.
//! - A caller who can see it but may not push gets 403.

use std::{process::Stdio, time::Duration};

use axum::{
    Router,
    body::Body,
    extract::{Path, Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::Engine as _;
use lorx_core::Repo;
use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio_util::io::ReaderStream;

use crate::{
    auth::context::RequestContext,
    authz::{Action, Area, Denied, Principal, Resource, permit},
    git,
    repos::noreply_email,
    state::AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/{owner}/{repo}/info/refs", get(info_refs))
        .route("/{owner}/{repo}/git-upload-pack", post(upload_pack))
        .route("/{owner}/{repo}/git-receive-pack", post(receive_pack))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Service {
    UploadPack,
    ReceivePack,
}

impl Service {
    fn name(self) -> &'static str {
        match self {
            Service::UploadPack => "git-upload-pack",
            Service::ReceivePack => "git-receive-pack",
        }
    }

    fn action(self) -> Action {
        match self {
            Service::UploadPack => Action::Read(Area::Code),
            Service::ReceivePack => Action::Write(Area::Code),
        }
    }
}

fn plain(status: StatusCode, message: &str) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        format!("{message}\n"),
    )
        .into_response()
}

/// Asks git for credentials (git prompts, or uses its credential helper, on a 401).
fn challenge() -> Response {
    let mut res = plain(
        StatusCode::UNAUTHORIZED,
        "Authentication required: use an access token as the password.",
    );
    res.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Basic realm=\"Lorx\""),
    );
    res
}

fn too_large(max: u64) -> Response {
    let mut res = plain(
        StatusCode::PAYLOAD_TOO_LARGE,
        &format!("This push is larger than the server accepts ({max} bytes)."),
    );
    res.headers_mut()
        .insert(header::CONNECTION, HeaderValue::from_static("close"));
    res
}

fn not_found() -> Response {
    plain(StatusCode::NOT_FOUND, "Repository not found.")
}

/// The secret in the request's credentials, if any: the Basic password (or the username when
/// the password is empty), or a Bearer token.
fn presented_secret(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, rest) = value.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") {
        return Some(rest.trim().to_owned());
    }
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(rest.trim())
        .ok()?;
    let decoded = String::from_utf8(decoded).ok()?;
    let (user, pass) = decoded.split_once(':').unwrap_or((&decoded, ""));
    Some(if pass.is_empty() { user } else { pass }.to_owned())
}

/// Who is calling, and whether they may use `service` on `owner/name`.
#[allow(
    clippy::result_large_err,
    reason = "the error is the response itself, built once per request"
)]
async fn authorize(
    state: &AppState,
    headers: &HeaderMap,
    ctx: &RequestContext,
    owner: &str,
    name: &str,
    service: Service,
) -> Result<(Repo, Principal), Response> {
    let principal = if headers.contains_key(header::AUTHORIZATION) {
        let Some(secret) = presented_secret(headers) else {
            return Err(challenge());
        };
        match Principal::from_secret(state, &secret, ctx.ip.as_deref()).await {
            Ok(Some(p)) => p,
            Ok(None) => return Err(challenge()),
            Err(e) => return Err(e.into_response()),
        }
    } else {
        Principal::Anonymous
    };
    let anonymous = matches!(principal, Principal::Anonymous);
    let repo = match state.store.repo_by_slug(owner, name).await {
        Ok(Some(r)) => r,
        Ok(None) => return Err(if anonymous { challenge() } else { not_found() }),
        Err(e) => return Err(crate::error::ApiError::from(e).into_response()),
    };
    match permit(&principal, service.action(), &Resource::Repo(&repo)) {
        Ok(()) => Ok((repo, principal)),
        Err(Denied::NotFound | Denied::Unauthenticated) if anonymous => Err(challenge()),
        Err(Denied::NotFound | Denied::Unauthenticated) => Err(not_found()),
        Err(Denied::Forbidden) => Err(plain(
            StatusCode::FORBIDDEN,
            match service {
                Service::ReceivePack => "You can read this repository but not push to it.",
                Service::UploadPack => "You cannot read this repository's code.",
            },
        )),
    }
}

#[derive(Deserialize)]
struct InfoRefsQuery {
    service: Option<String>,
}

async fn info_refs(
    State(state): State<AppState>,
    ctx: RequestContext,
    Path((owner, name)): Path<(String, String)>,
    Query(q): Query<InfoRefsQuery>,
    req: Request,
) -> Response {
    let service = match q.service.as_deref() {
        Some("git-upload-pack") => Service::UploadPack,
        Some("git-receive-pack") => Service::ReceivePack,
        // The dumb protocol would serve files directly, around every permission check.
        _ => {
            return plain(
                StatusCode::FORBIDDEN,
                "Only git's smart HTTP protocol is served here.",
            );
        }
    };
    let (repo, principal) =
        match authorize(&state, req.headers(), &ctx, &owner, &name, service).await {
            Ok(v) => v,
            Err(res) => return res,
        };
    run_backend(
        &state,
        &ctx,
        &repo,
        &principal,
        "info/refs",
        &format!("service={}", service.name()),
        req,
    )
    .await
}

async fn upload_pack(
    State(state): State<AppState>,
    ctx: RequestContext,
    Path((owner, name)): Path<(String, String)>,
    req: Request,
) -> Response {
    rpc(state, ctx, owner, name, Service::UploadPack, req).await
}

async fn receive_pack(
    State(state): State<AppState>,
    ctx: RequestContext,
    Path((owner, name)): Path<(String, String)>,
    req: Request,
) -> Response {
    rpc(state, ctx, owner, name, Service::ReceivePack, req).await
}

async fn rpc(
    state: AppState,
    ctx: RequestContext,
    owner: String,
    name: String,
    service: Service,
    req: Request,
) -> Response {
    let (repo, principal) =
        match authorize(&state, req.headers(), &ctx, &owner, &name, service).await {
            Ok(v) => v,
            Err(res) => return res,
        };
    run_backend(&state, &ctx, &repo, &principal, service.name(), "", req).await
}

/// Limits on git requests running at once: a server-wide pool of process slots, and a cap per
/// client (an account, or an address for anonymous callers), so one client cannot take them all.
pub struct GitSlots {
    global: std::sync::Arc<tokio::sync::Semaphore>,
    per_client: std::sync::Mutex<std::collections::HashMap<String, usize>>,
}

/// One running git request's hold on the limits; released when dropped.
pub struct GitSlot {
    _global: tokio::sync::OwnedSemaphorePermit,
    key: String,
    slots: std::sync::Arc<GitSlots>,
}

impl Drop for GitSlot {
    fn drop(&mut self) {
        let mut map = self.slots.per_client.lock().expect("git slots lock");
        if let Some(n) = map.get_mut(&self.key) {
            *n -= 1;
            if *n == 0 {
                map.remove(&self.key);
            }
        }
    }
}

impl GitSlots {
    pub fn new(max: usize) -> Self {
        Self {
            global: std::sync::Arc::new(tokio::sync::Semaphore::new(max.max(1))),
            per_client: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// A slot for `key`, if both limits allow one now.
    fn take(self: &std::sync::Arc<Self>, key: &str, per_client: usize) -> Option<GitSlot> {
        let global = self.global.clone().try_acquire_owned().ok()?;
        let mut map = self.per_client.lock().expect("git slots lock");
        let n = map.entry(key.to_owned()).or_insert(0);
        if *n >= per_client.max(1) {
            return None;
        }
        *n += 1;
        Some(GitSlot {
            _global: global,
            key: key.to_owned(),
            slots: self.clone(),
        })
    }
}

fn busy() -> Response {
    let mut res = plain(
        StatusCode::SERVICE_UNAVAILABLE,
        "Too many git requests at once; try again shortly.",
    );
    res.headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("5"));
    res
}

/// Stops a git request's whole process tree: `git` runs the backend, which runs upload-pack
/// or receive-pack, and each is put in its own process group so none is left behind.
fn kill_group(pid: Option<u32>) {
    if let Some(pid) = pid.and_then(|p| i32::try_from(p).ok()) {
        let _ = nix::sys::signal::killpg(
            nix::unistd::Pid::from_raw(pid),
            nix::sys::signal::Signal::SIGKILL,
        );
    }
}

/// Runs `git http-backend` as a CGI program for one request: streams the body in and the
/// answer out, within the size, idle-time and duration limits.
async fn run_backend(
    state: &AppState,
    ctx: &RequestContext,
    repo: &Repo,
    principal: &Principal,
    rest: &str,
    query: &str,
    req: Request,
) -> Response {
    let limits = &state.config.git;
    let client_key = match principal.user() {
        Some(u) => format!("user:{}", u.id),
        None => format!(
            "ip:{}",
            crate::auth::context::limit_key_for_ip(ctx.ip.as_deref())
        ),
    };
    let Some(slot) = state.git_slots.take(&client_key, limits.max_per_client) else {
        return busy();
    };
    let (parts, body) = req.into_parts();
    let header = |name: &str| {
        parts
            .headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned()
    };
    let user = principal.user();
    let username = user.map(|u| u.username.clone()).unwrap_or_default();
    let email = user
        .map(|u| noreply_email(state, &u.username))
        .unwrap_or_default();

    let max = limits.max_request_bytes;
    let declared = parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > max) {
        return too_large(max);
    }

    // Settings for this request only. Lorx has already decided the caller may push; git then
    // enforces the size limit on the decompressed pack (so gzip cannot inflate past it),
    // checks every object, and refuses the costly sparse filters.
    let max_s = max.to_string();
    let hooks_dir = state.hooks.dir.to_string_lossy().into_owned();
    let settings: [(&str, &str); 7] = [
        ("http.receivepack", "true"),
        ("receive.maxInputSize", &max_s),
        ("receive.fsckObjects", "true"),
        ("uploadpack.allowFilter", "true"),
        ("uploadpackfilter.sparse:oid.allow", "false"),
        // Lorx's own hooks, never the repository's: they check each push and record it.
        ("core.hooksPath", &hooks_dir),
        // History Lorx keeps is its own: never advertised, fetched or pushed over git.
        ("transfer.hideRefs", "refs/lorx"),
    ];
    // A push (not the ref advertisement before it) runs the receive hooks, which call back to
    // the server with this token to learn who is pushing where.
    let receiving = rest == "git-receive-pack";
    if receiving && !state.hooks.installed() {
        // git would skip a missing hook and accept the push unchecked.
        tracing::error!(dir = %state.hooks.dir.display(), "receive hooks are missing; refusing pushes");
        return plain(
            StatusCode::SERVICE_UNAVAILABLE,
            "Pushes are unavailable: the server cannot check them right now.",
        );
    }
    let push = receiving.then(|| state.hooks.register(repo.clone(), principal.clone()));
    let mut cmd = git::command(None);
    cmd.arg("http-backend")
        .env("GIT_PROJECT_ROOT", state.data.repos())
        .env("PATH_INFO", format!("/{}.git/{rest}", repo.id))
        .env("REQUEST_METHOD", parts.method.as_str())
        .env("QUERY_STRING", query)
        .env("CONTENT_TYPE", header("content-type"))
        .env("HTTP_CONTENT_ENCODING", header("content-encoding"))
        .env("HTTP_GIT_PROTOCOL", header("git-protocol"))
        .env("REMOTE_ADDR", ctx.ip.as_deref().unwrap_or(""))
        .env("GIT_HTTP_EXPORT_ALL", "1")
        // Who pushed, for the reflog.
        .env("REMOTE_USER", &username)
        .env("GIT_COMMITTER_NAME", &username)
        .env("GIT_COMMITTER_EMAIL", &email)
        .env("GIT_CONFIG_COUNT", settings.len().to_string())
        .process_group(0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (i, (k, v)) in settings.iter().enumerate() {
        cmd.env(format!("GIT_CONFIG_KEY_{i}"), k)
            .env(format!("GIT_CONFIG_VALUE_{i}"), v);
    }
    if let Some(len) = declared {
        cmd.env("CONTENT_LENGTH", len.to_string());
    }
    if let Some(reg) = &push {
        cmd.env(crate::hooks::ENV_SOCKET, &state.hooks.socket)
            .env(crate::hooks::ENV_TOKEN, &reg.token)
            .env(
                crate::hooks::ENV_MAX_REFS,
                state.config.git.max_ref_updates.to_string(),
            );
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "could not start git http-backend");
            return plain(
                StatusCode::INTERNAL_SERVER_ERROR,
                "The git service is unavailable.",
            );
        }
    };
    let pid = child.id();

    // Request body → git. Over the size limit, or silent for the idle timeout, the request is
    // stopped: `stop` kills git, and the answer ends in an error so the connection is aborted
    // rather than finished.
    let mut stdin = child.stdin.take().expect("piped stdin");
    let over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<&'static str>();
    let idle = Duration::from_secs(limits.idle_timeout_secs.max(1));
    let feeder_over = over.clone();
    let feeder = tokio::spawn(async move {
        use futures_util::StreamExt;
        let mut stream = body.into_data_stream();
        let mut sent: u64 = 0;
        let result = loop {
            match tokio::time::timeout(idle, stream.next()).await {
                Err(_) => break Err("the client stopped sending"),
                Ok(None) => break Ok(()),
                Ok(Some(Err(_))) => break Err("the request body failed"),
                Ok(Some(Ok(chunk))) => {
                    sent += chunk.len() as u64;
                    if sent > max {
                        break Err("the request is too large");
                    }
                    if stdin.write_all(&chunk).await.is_err() {
                        // git stopped reading: it has its answer (or failed); let it finish.
                        break Ok(());
                    }
                }
            }
        };
        let _ = stdin.shutdown().await;
        if let Err(why) = result {
            if why == "the request is too large" {
                feeder_over.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            let _ = stop_tx.send(why);
        }
        result
    });

    // Supervision: reap git, stop it on request, and never let it outlive the deadline.
    let mut stderr = child.stderr.take().expect("piped stderr");
    let mut out = BufReader::new(child.stdout.take().expect("piped stdout"));
    let repo_id = repo.id.clone();
    let deadline = Duration::from_secs(limits.max_duration_secs.max(1));
    let over_in_output = over.clone();
    let settle_state = state.clone();
    tokio::spawn(async move {
        let _slot = slot;
        let log = tokio::spawn(async move {
            // Bounded: git's diagnostics, not a place to store a flood.
            let mut buf = Vec::new();
            let _ = (&mut stderr).take(64 * 1024).read_to_end(&mut buf).await;
            let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
            String::from_utf8_lossy(&buf).into_owned()
        });
        let stopped = tokio::select! {
            s = child.wait() => Ok(s),
            Ok(why) = stop_rx => Err(why),
            () = tokio::time::sleep(deadline) => Err("the request ran too long"),
        };
        let status = match stopped {
            Ok(s) => s,
            Err(why) => {
                tracing::warn!(repo = %repo_id, reason = why, "stopping git http-backend");
                kill_group(pid);
                child.wait().await
            }
        };
        let fed = feeder.await;
        let log = log.await.unwrap_or_default();
        let ok = status.as_ref().is_ok_and(|s| s.success());
        if !ok || !matches!(fed, Ok(Ok(()))) {
            tracing::warn!(repo = %repo_id, status = ?status, feed = ?fed, stderr = %log.trim(), "git http-backend did not finish cleanly");
        }
        // git has finished: anything its post-receive did not report is settled against the
        // refs as they now stand. Then the push's token stops working.
        if let Some(reg) = push {
            match settle_state
                .store
                .pending_ref_updates(Some(&reg.session.push_id), None)
                .await
            {
                Ok(left) if !left.is_empty() => {
                    if let Err(e) = crate::hooks::reconcile(&settle_state, left).await {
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
    });

    // CGI headers, then the body as it comes.
    let mut builder = Response::builder().status(StatusCode::OK);
    loop {
        let mut line = String::new();
        match tokio::time::timeout(idle, out.read_line(&mut line)).await {
            Ok(Ok(0)) if over.load(std::sync::atomic::Ordering::SeqCst) => return too_large(max),
            Ok(Ok(0)) => {
                return plain(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "The git service ended early.",
                );
            }
            Ok(Ok(_)) => {}
            Ok(Err(e)) => {
                tracing::error!(error = %e, "reading git http-backend headers");
                return plain(StatusCode::INTERNAL_SERVER_ERROR, "The git service failed.");
            }
            Err(_) => {
                return plain(
                    StatusCode::GATEWAY_TIMEOUT,
                    "The git service did not answer.",
                );
            }
        }
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("status") {
            let code = value
                .split_whitespace()
                .next()
                .and_then(|c| c.parse::<u16>().ok())
                .unwrap_or(500);
            builder = builder
                .status(StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR));
        } else if let (Ok(n), Ok(v)) = (
            header::HeaderName::try_from(name.trim()),
            HeaderValue::from_str(value),
        ) {
            builder = builder.header(n, v);
        }
    }
    // The answer as git writes it; if the request was stopped for size, end in an error so the
    // connection is aborted rather than finished.
    let tail = futures_util::stream::once(async move {
        if over_in_output.load(std::sync::atomic::Ordering::SeqCst) {
            Err(std::io::Error::other("request too large"))
        } else {
            Ok(axum::body::Bytes::new())
        }
    });
    let stream = futures_util::StreamExt::chain(ReaderStream::new(out), tail);
    builder
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| plain(StatusCode::INTERNAL_SERVER_ERROR, "The git service failed."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(auth: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(header::AUTHORIZATION, HeaderValue::from_str(auth).unwrap());
        h
    }

    #[test]
    fn credentials_are_read_from_basic_or_bearer() {
        let b64 = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
        assert_eq!(
            presented_secret(&with(&format!("Basic {}", b64("anna:lorx_pat_x")))).as_deref(),
            Some("lorx_pat_x")
        );
        assert_eq!(
            presented_secret(&with(&format!("Basic {}", b64("lorx_pat_x:")))).as_deref(),
            Some("lorx_pat_x")
        );
        assert_eq!(
            presented_secret(&with(&format!("basic {}", b64("x-token:lorx_pat_y")))).as_deref(),
            Some("lorx_pat_y")
        );
        assert_eq!(
            presented_secret(&with("Bearer lorx_pat_z")).as_deref(),
            Some("lorx_pat_z")
        );
        assert_eq!(presented_secret(&with("Digest abc")), None);
        assert_eq!(presented_secret(&HeaderMap::new()), None);
    }
}
