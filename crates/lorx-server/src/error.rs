//! One way to fail. Every error the API returns has the same shape:
//!
//! ```json
//! { "error": { "code": "not_found", "message": "No route for GET /api/v1/nope.", "request_id": "req_3f9a1c0b7d2e" } }
//! ```
//!
//! `code` is stable and machine-readable; `message` is for people; `request_id` matches the
//! `x-request-id` header and the server logs.

use std::{borrow::Cow, collections::BTreeMap, time::Duration};

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use utoipa::ToSchema;

tokio::task_local! {
    /// The current request's id, set by [`crate::middleware::request_id`] for the whole request.
    pub static REQUEST_ID: String;
}

/// The id of the request being handled, if any.
pub fn current_request_id() -> String {
    REQUEST_ID.try_with(Clone::clone).unwrap_or_default()
}

/// The error code of an error response, for middleware (the audit fallback reads it).
#[derive(Debug, Clone)]
pub struct ErrorCode(pub String);

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    code: Cow<'static, str>,
    message: String,
    fields: Option<BTreeMap<String, String>>,
    retry_after: Option<u64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorBody {
    pub error: ErrorDetail,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorDetail {
    /// Stable, machine-readable: `not_found`, `unauthenticated`, `internal`, …
    #[schema(example = "not_found")]
    pub code: String,
    /// Human-readable explanation.
    pub message: String,
    /// Matches the `x-request-id` response header and the server logs.
    #[schema(example = "req_3f9a1c0b7d2e")]
    pub request_id: String,
    /// For `validation_failed`: a message per invalid field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<BTreeMap<String, String>>,
    /// For `rate_limited`: seconds until trying again is worthwhile.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u64>,
}

impl ApiError {
    pub fn new(
        status: StatusCode,
        code: impl Into<Cow<'static, str>>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            status,
            code: code.into(),
            message: message.into(),
            fields: None,
            retry_after: None,
        }
    }

    /// 422 with a message per field, for forms.
    pub fn validation(fields: BTreeMap<String, String>) -> Self {
        let mut e = Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
            "Some fields need attention.",
        );
        e.fields = Some(fields);
        e
    }

    /// Adds a message for one field to any error, for a form to show beside it.
    pub fn with_field(mut self, name: &str, message: &str) -> Self {
        self.fields
            .get_or_insert_with(BTreeMap::new)
            .insert(name.to_owned(), message.to_owned());
        self
    }

    pub fn field(name: &str, message: &str) -> Self {
        Self::validation(BTreeMap::from([(name.to_owned(), message.to_owned())]))
    }

    pub fn rate_limited(wait: Duration) -> Self {
        let mut e = Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "Too many attempts. Try again shortly.",
        );
        e.retry_after = Some(wait.as_secs().max(1));
        e
    }

    pub fn forbidden(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, code, message)
    }

    pub fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    pub fn unauthenticated() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthenticated",
            "Sign in to do this.",
        )
    }

    pub fn method_not_allowed() -> Self {
        Self::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            "This route does not accept that method.",
        )
    }

    pub fn timeout() -> Self {
        Self::new(
            StatusCode::GATEWAY_TIMEOUT,
            "request_timeout",
            "The request took too long and was stopped.",
        )
    }

    /// An error on our side. The cause is logged with the request id; the client never sees it.
    pub fn internal(cause: impl std::fmt::Display) -> Self {
        tracing::error!(request_id = %current_request_id(), error = %cause, "internal error");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Something went wrong on our side. Quote the request id if you report it.",
        )
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn fields(&self) -> Option<&BTreeMap<String, String>> {
        self.fields.as_ref()
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let retry_after = self.retry_after;
        let code = ErrorCode(self.code.to_string());
        let body = ErrorBody {
            error: ErrorDetail {
                code: self.code.into_owned(),
                message: self.message,
                request_id: current_request_id(),
                fields: self.fields,
                retry_after,
            },
        };
        let mut res = (self.status, Json(body)).into_response();
        res.extensions_mut().insert(code);
        if let Some(secs) = retry_after
            && let Ok(v) = axum::http::HeaderValue::from_str(&secs.to_string())
        {
            res.headers_mut().insert(axum::http::header::RETRY_AFTER, v);
        }
        res
    }
}

impl From<lorx_db::Error> for ApiError {
    fn from(e: lorx_db::Error) -> Self {
        Self::internal(e)
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
