//! Hosted MCP Streamable HTTP endpoint at `/mcp`.
//!
//! JSON-RPC 2.0 over POST. Authentication reuses the server's Bearer tokens and browser
//! sessions; every tool call goes through the same `permit` / `load` checks as REST.

mod logs;
pub mod protocol;
mod tools;

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::any,
};
use serde_json::Value;

use crate::{
    auth::{
        context::RequestContext,
        csrf,
        session::{CurrentUser, bearer_token, from_cookie},
    },
    authz::Principal,
    state::AppState,
};

pub fn routes() -> Router<AppState> {
    Router::new().route("/mcp", any(handle))
}

async fn handle(
    State(state): State<AppState>,
    ctx: RequestContext,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let principal = match authenticate(&state, &headers, ctx.ip.as_deref()).await {
        Ok(p) => p,
        Err(res) => return *res,
    };
    if method != Method::POST {
        return method_not_allowed();
    }
    if let Err(res) = check_csrf(&state, &headers, &principal) {
        return *res;
    }
    if !json_content_type(&headers) {
        return (
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            [(header::CONTENT_TYPE, "application/json")],
            protocol::error(
                None,
                protocol::INVALID_REQUEST,
                "Content-Type must be application/json",
            )
            .to_string(),
        )
            .into_response();
    }
    let protocol_version = match request_protocol(&headers) {
        Ok(v) => v,
        Err(res) => return *res,
    };
    dispatch(state, ctx, principal, headers, body, protocol_version).await
}

async fn authenticate(
    state: &AppState,
    headers: &HeaderMap,
    ip: Option<&str>,
) -> Result<Principal, Box<Response>> {
    if headers.contains_key(header::AUTHORIZATION) {
        let Some(secret) = bearer_token(headers) else {
            return Err(Box::new(unauthorized(
                "Send a token as `Authorization: Bearer <token>`.",
            )));
        };
        return match Principal::from_secret(state, secret, ip).await {
            Ok(Some(p)) if p.user().is_some() => Ok(p),
            Ok(_) => Err(Box::new(unauthorized(
                "That token is not valid: it may be mistyped, expired or revoked.",
            ))),
            Err(e) => Err(Box::new(e.into_response())),
        };
    }
    // Cookie sessions are accepted so runner tools can match the REST session rules.
    match cookie_principal(state, headers).await {
        Ok(Some(p)) => Ok(p),
        Ok(None) => Err(Box::new(unauthorized("Sign in to do this."))),
        Err(e) => Err(Box::new(e.into_response())),
    }
}

async fn cookie_principal(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<Option<Principal>, crate::error::ApiError> {
    // from_cookie needs request Parts; rebuild a tiny request.
    let req = axum::http::Request::builder().uri("/mcp").body(()).unwrap();
    let (mut parts, _) = req.into_parts();
    parts.headers = headers.clone();
    Ok(from_cookie(&mut parts, state)
        .await?
        .map(|CurrentUser { user, session }| Principal::Session { user, session }))
}

fn check_csrf(
    state: &AppState,
    headers: &HeaderMap,
    principal: &Principal,
) -> Result<(), Box<Response>> {
    if bearer_token(headers).is_some() {
        return Ok(());
    }
    if !matches!(principal, Principal::Session { .. }) {
        return Ok(());
    }
    let jar = axum_extra::extract::cookie::CookieJar::from_headers(headers);
    let cookie = csrf::token_from(&jar, state);
    let header = headers
        .get(csrf::HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let ok = matches!((&cookie, &header), (Some(c), Some(h)) if crate::auth::tokens::constant_time_eq(c, h));
    if ok {
        Ok(())
    } else {
        Err(Box::new(
            (
                StatusCode::FORBIDDEN,
                [(header::CONTENT_TYPE, "application/json")],
                protocol::error(
                    None,
                    protocol::INVALID_REQUEST,
                    "Missing or wrong x-csrf-token header.",
                )
                .to_string(),
            )
                .into_response(),
        ))
    }
}

async fn dispatch(
    state: AppState,
    ctx: RequestContext,
    principal: Principal,
    headers: HeaderMap,
    body: Bytes,
    protocol_version: &'static str,
) -> Response {
    let parsed: Result<Value, _> = serde_json::from_slice(&body);
    let value = match parsed {
        Ok(v) => v,
        Err(_) => {
            return json_rpc(
                StatusCode::BAD_REQUEST,
                protocol::error(None, protocol::PARSE_ERROR, "Parse error"),
                protocol_version,
            );
        }
    };
    if let Some(batch) = value.as_array() {
        if batch.is_empty() {
            return json_rpc(
                StatusCode::OK,
                protocol::error(None, protocol::INVALID_REQUEST, "Invalid Request"),
                protocol_version,
            );
        }
        let mut replies = Vec::new();
        for item in batch {
            if let Some(reply) = handle_one(&state, &ctx, &principal, &headers, item.clone()).await
            {
                replies.push(reply);
            }
        }
        if replies.is_empty() {
            return accepted(protocol_version);
        }
        return json_rpc(StatusCode::OK, Value::Array(replies), protocol_version);
    }
    match handle_one(&state, &ctx, &principal, &headers, value).await {
        Some(reply) => {
            let version = reply_protocol(protocol_version, &reply);
            json_rpc(StatusCode::OK, reply, version)
        }
        None => accepted(protocol_version),
    }
}

async fn handle_one(
    state: &AppState,
    ctx: &RequestContext,
    principal: &Principal,
    headers: &HeaderMap,
    value: Value,
) -> Option<Value> {
    let req = match protocol::parse_request(&value) {
        Ok(r) => r,
        Err(id) => {
            return Some(protocol::error(
                id,
                protocol::INVALID_REQUEST,
                "Invalid Request",
            ));
        }
    };
    if req.jsonrpc.as_deref() != Some("2.0") || req.method.as_deref().is_none_or(str::is_empty) {
        return Some(protocol::error(
            req.id.clone(),
            protocol::INVALID_REQUEST,
            "Invalid Request",
        ));
    }
    let method = req.method.clone().unwrap_or_default();
    if req.is_notification() {
        return None;
    }
    let id = req.id.clone().unwrap_or(Value::Null);
    let params = req.params.clone().unwrap_or(Value::Null);
    Some(match method.as_str() {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(Value::as_str);
            protocol::result(
                id,
                protocol::initialize_result(protocol::negotiate(requested)),
            )
        }
        "ping" => protocol::result(id, json_empty()),
        "tools/list" => protocol::result(id, tools::catalog()),
        "tools/call" => {
            match tools_call(state, ctx, principal, headers, id.clone(), &params).await {
                Ok(v) => v,
                Err(v) => v,
            }
        }
        other => protocol::error(
            Some(id),
            protocol::METHOD_NOT_FOUND,
            format!("Method not found: {other}"),
        ),
    })
}

async fn tools_call(
    state: &AppState,
    ctx: &RequestContext,
    principal: &Principal,
    headers: &HeaderMap,
    id: Value,
    params: &Value,
) -> Result<Value, Value> {
    let name = params.get("name").and_then(Value::as_str).ok_or_else(|| {
        protocol::error(
            Some(id.clone()),
            protocol::INVALID_PARAMS,
            "tools/call needs a tool name",
        )
    })?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or(Value::Object(Default::default()));
    match tools::call(state, ctx, principal, headers, name, &args).await {
        Ok(result) => Ok(protocol::result(id, result)),
        Err(mut e) => {
            if e.get("id").is_none() || e["id"].is_null() {
                e["id"] = id;
            }
            Err(e)
        }
    }
}

fn json_empty() -> Value {
    Value::Object(Default::default())
}

fn json_content_type(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            let mime = v.split(';').next().unwrap_or("").trim();
            mime.eq_ignore_ascii_case("application/json")
        })
}

fn request_protocol(headers: &HeaderMap) -> Result<&'static str, Box<Response>> {
    let Some(raw) = headers.get(protocol::PROTOCOL_HEADER) else {
        return Ok(protocol::LATEST_PROTOCOL);
    };
    let version = raw.to_str().unwrap_or("");
    protocol::supported_protocol(version).ok_or_else(|| {
        Box::new(json_rpc(
            StatusCode::BAD_REQUEST,
            protocol::error(
                None,
                protocol::INVALID_REQUEST,
                "Unsupported MCP-Protocol-Version",
            ),
            protocol::LATEST_PROTOCOL,
        ))
    })
}

fn reply_protocol(fallback: &'static str, reply: &Value) -> &'static str {
    reply
        .get("result")
        .and_then(|r| r.get("protocolVersion"))
        .and_then(Value::as_str)
        .and_then(protocol::supported_protocol)
        .unwrap_or(fallback)
}

fn json_rpc(status: StatusCode, body: Value, protocol_version: &'static str) -> Response {
    match serde_json::to_string(&body) {
        Ok(s) => (
            status,
            [
                (header::CONTENT_TYPE, "application/json"),
                (
                    HeaderName::from_static(protocol::PROTOCOL_HEADER),
                    protocol_version,
                ),
            ],
            s,
        )
            .into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            [
                (header::CONTENT_TYPE, "application/json"),
                (
                    HeaderName::from_static(protocol::PROTOCOL_HEADER),
                    protocol::LATEST_PROTOCOL,
                ),
            ],
            protocol::error(None, protocol::INTERNAL_ERROR, "Internal error").to_string(),
        )
            .into_response(),
    }
}

fn accepted(protocol_version: &'static str) -> Response {
    let mut res = StatusCode::ACCEPTED.into_response();
    if let Ok(value) = HeaderValue::from_str(protocol_version) {
        res.headers_mut()
            .insert(HeaderName::from_static(protocol::PROTOCOL_HEADER), value);
    }
    res
}

fn unauthorized(message: &str) -> Response {
    let mut res = (
        StatusCode::UNAUTHORIZED,
        [(header::CONTENT_TYPE, "application/json")],
        serde_json::json!({
            "error": { "code": "unauthenticated", "message": message }
        })
        .to_string(),
    )
        .into_response();
    res.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static("Bearer realm=\"lorx\""),
    );
    res
}

fn method_not_allowed() -> Response {
    let mut res = (
        StatusCode::METHOD_NOT_ALLOWED,
        [(header::CONTENT_TYPE, "application/json")],
        serde_json::json!({
            "error": { "code": "method_not_allowed", "message": "POST JSON-RPC to /mcp." }
        })
        .to_string(),
    )
        .into_response();
    res.headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("POST"));
    res
}
