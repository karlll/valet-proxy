//! Errors valet itself returns, in OpenAI's error format (decision D21):
//! `{"error": {"message": "...", "type": "...", "code": "..."}}`.
//!
//! Messages are fixed text or name configured values only; they never contain key
//! material or request headers (S4).

use axum::Json;
use axum::http::StatusCode;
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

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = json!({
            "error": { "message": self.message, "type": self.kind, "code": self.code }
        });
        (self.status, Json(body)).into_response()
    }
}
