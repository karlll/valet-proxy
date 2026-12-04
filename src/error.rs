//! Errors valet itself returns, in OpenAI's error format (decision D21):
//! `{"error": {"message": "...", "type": "...", "code": "..."}}`.
//!
//! Messages are fixed text or name configured values only; they never contain key
//! material or request headers (S4).

use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: StatusCode,
    /// OpenAI's `type`: `invalid_request_error`, `authentication_error`, …
    pub kind: &'static str,
    /// A stable valet code, such as `origin_not_allowed`.
    pub code: &'static str,
    pub message: String,
}

impl ApiError {
    fn new(status: StatusCode, kind: &'static str, code: &'static str, message: String) -> Self {
        ApiError {
            status,
            kind,
            code,
            message,
        }
    }

    /// 421: the `Host` header is not one of the listener's `hosts` (F11, D11).
    pub fn misdirected_host(expected: &str) -> Self {
        Self::new(
            StatusCode::MISDIRECTED_REQUEST,
            "invalid_request_error",
            "misdirected_host",
            format!("misdirected request: use {expected}"),
        )
    }

    /// 403: the request's `Origin` is not in `[cors].origins`.
    pub fn origin_not_allowed() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "permission_error",
            "origin_not_allowed",
            "this origin is not allowed to use the proxy".into(),
        )
    }

    /// 403: the token is valid, but not with this request's `Origin`, or lack of one
    /// (F15): a browser client's token from another origin or from a local program, or
    /// a local program's token from a browser.
    pub fn client_origin_not_allowed() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "permission_error",
            "origin_not_allowed",
            "this proxy token is not allowed from this origin".into(),
        )
    }

    /// 403: a model outside the client's allowlist, in `model` or `models` (F13, D1).
    pub fn model_not_allowed(id: &str) -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "permission_error",
            "model_not_allowed",
            format!("the model {id:?} is not allowed for this proxy token"),
        )
    }

    /// 403: no `model` in the body; OpenRouter would use the account's default (D34).
    pub fn model_required() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "permission_error",
            "model_not_allowed",
            "the request must name a model".into(),
        )
    }

    /// 403: a paid extra the client's `extras` does not allow (D28, D29). `allow_with`
    /// is the `extras` entry that would allow it, if any.
    pub fn extra_not_allowed(what: &str, allow_with: Option<&str>) -> Self {
        let message = match allow_with {
            Some(entry) => format!(
                "{what} is not allowed for this proxy token; the client's extras would need {entry:?}"
            ),
            None => format!("{what} is not allowed"),
        };
        Self::new(
            StatusCode::FORBIDDEN,
            "permission_error",
            "extra_not_allowed",
            message,
        )
    }

    /// 400: a field valet checks has the wrong JSON shape.
    pub fn invalid_request(message: &str) -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "invalid_request",
            message.into(),
        )
    }

    /// 401: missing, malformed or unknown proxy token (F4).
    pub fn invalid_api_key() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "invalid_api_key",
            "invalid proxy token; send Authorization: Bearer <proxy token>".into(),
        )
    }

    /// 404: no such route.
    pub fn not_found() -> Self {
        Self::new(
            StatusCode::NOT_FOUND,
            "invalid_request_error",
            "not_found",
            "no such endpoint".into(),
        )
    }

    /// 400: the request body is not a JSON object.
    pub fn invalid_json() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "invalid_json",
            "the request body must be a JSON object".into(),
        )
    }

    /// 400: the request body could not be read (broken framing, client gone).
    pub fn unreadable_body() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "invalid_body",
            "the request body could not be read".into(),
        )
    }

    /// 413: the request body is over the limit.
    pub fn body_too_large() -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "invalid_request_error",
            "body_too_large",
            format!(
                "the request body is over {} MiB",
                crate::upstream::MAX_BODY_BYTES / (1024 * 1024)
            ),
        )
    }

    /// 502: the upstream could not be reached, or failed before sending a response.
    pub fn upstream_unreachable() -> Self {
        Self::new(
            StatusCode::BAD_GATEWAY,
            "api_error",
            "upstream_unreachable",
            "the upstream API could not be reached".into(),
        )
    }

    /// 429: the client's rate limit is used up (F14, D30). `retry-after` is added by
    /// the caller.
    pub fn rate_limited(retry_after_s: u64) -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "requests",
            "rate_limit_exceeded",
            format!("rate limit for this proxy token reached; retry in {retry_after_s} s"),
        )
    }

    /// 502: the upstream's `/v1/models` answer could not be filtered: not a JSON object
    /// with a `data` array, unreadable, or over 16 MiB (D32).
    pub fn upstream_invalid_response() -> Self {
        Self::new(
            StatusCode::BAD_GATEWAY,
            "api_error",
            "upstream_invalid_response",
            "the upstream API sent a model list valet could not read".into(),
        )
    }

    /// 504: the upstream sent no response headers within the time limit (D24).
    pub fn upstream_timeout() -> Self {
        Self::new(
            StatusCode::GATEWAY_TIMEOUT,
            "api_error",
            "upstream_timeout",
            "the upstream API did not respond in time".into(),
        )
    }
}

impl From<&crate::policy::Refusal> for ApiError {
    fn from(r: &crate::policy::Refusal) -> Self {
        use crate::policy::Refusal;
        match r {
            Refusal::NoModel => ApiError::model_required(),
            Refusal::Model(id) => ApiError::model_not_allowed(id),
            Refusal::Extra(e) => ApiError::extra_not_allowed(&e.what, e.allow_with.as_deref()),
            Refusal::Shape(m) => ApiError::invalid_request(m),
        }
    }
}

/// The body ends with a newline, so at a shell prompt the next prompt does not overwrite
/// it (JSON parsers ignore the trailing whitespace).
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = serde_json::to_vec(&json!({
            "error": { "message": self.message, "type": self.kind, "code": self.code }
        }))
        .expect("a JSON value of strings serializes");
        body.push(b'\n');
        (self.status, [(CONTENT_TYPE, "application/json")], body).into_response()
    }
}
