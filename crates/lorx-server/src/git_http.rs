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
use futures_util::TryStreamExt;
use lorx_core::Repo;
use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio_util::io::{ReaderStream, StreamReader};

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

/// Runs `git http-backend` as a CGI program for one request: streams the body in and the
/// answer out.
async fn run_backend(
    state: &AppState,
    ctx: &RequestContext,
    repo: &Repo,
    principal: &Principal,
    rest: &str,
    query: &str,
    req: Request,
) -> Response {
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

    let max = state.config.git.max_request_bytes;
    let declared = parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > max) {
        return too_large(max);
    }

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
        // Lorx has already decided the caller may push: let receive-pack run for tokens, and
        // allow partial clones.
        .env("GIT_CONFIG_COUNT", "2")
        .env("GIT_CONFIG_KEY_0", "http.receivepack")
        .env("GIT_CONFIG_VALUE_0", "true")
        .env("GIT_CONFIG_KEY_1", "uploadpack.allowFilter")
        .env("GIT_CONFIG_VALUE_1", "true")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(len) = parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
    {
        cmd.env("CONTENT_LENGTH", len);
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

    // Request body → git, with a size cap, in the background. Going over the cap sets
    // `over`, stops git, and makes the answer end in an error, so the connection is aborted and
    // the client stops sending instead of blocking on a server that has stopped reading.
    let mut stdin = child.stdin.take().expect("piped stdin");
    let over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (abort_tx, abort_rx) = tokio::sync::oneshot::channel::<()>();
    let reader = StreamReader::new(body.into_data_stream().map_err(std::io::Error::other));
    let feeder_over = over.clone();
    let feeder = tokio::spawn(async move {
        let mut limited = reader.take(max.saturating_add(1));
        let copied = tokio::io::copy(&mut limited, &mut stdin).await;
        let result = match copied {
            Ok(n) if n > max => {
                feeder_over.store(true, std::sync::atomic::Ordering::SeqCst);
                let _ = abort_tx.send(());
                Err(format!("request larger than {max} bytes"))
            }
            Ok(_) => Ok(()),
            Err(e) => Err(e.to_string()),
        };
        let _ = stdin.shutdown().await;
        result
    });

    let mut stderr = child.stderr.take().expect("piped stderr");
    let mut out = BufReader::new(child.stdout.take().expect("piped stdout"));
    let repo_id = repo.id.clone();
    tokio::spawn(async move {
        let log = tokio::spawn(async move {
            let mut log = String::new();
            let _ = stderr.read_to_string(&mut log).await;
            log
        });
        let status = tokio::select! {
            s = child.wait() => s,
            Ok(()) = abort_rx => {
                let _ = child.kill().await;
                child.wait().await
            }
        };
        let fed = feeder.await;
        let log = log.await.unwrap_or_default();
        let ok = status.as_ref().is_ok_and(|s| s.success());
        if !ok || !matches!(fed, Ok(Ok(()))) {
            tracing::warn!(repo = %repo_id, status = ?status, feed = ?fed, stderr = %log.trim(), "git http-backend did not finish cleanly");
        }
    });

    // CGI headers, then the body as it comes.
    let mut builder = Response::builder().status(StatusCode::OK);
    loop {
        let mut line = String::new();
        match tokio::time::timeout(Duration::from_secs(120), out.read_line(&mut line)).await {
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
    // The answer as git writes it; if the request went over the cap, end in an error so the
    // connection is aborted rather than finished.
    let tail = futures_util::stream::once(async move {
        if over.load(std::sync::atomic::Ordering::SeqCst) {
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
