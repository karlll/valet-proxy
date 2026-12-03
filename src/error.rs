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

    /// 501: a route that exists in the design but is not built yet.
    pub fn not_implemented() -> Self {
        Self::new(
            StatusCode::NOT_IMPLEMENTED,
            "api_error",
            "not_implemented",
            "not implemented yet".into(),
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
