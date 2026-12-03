//! Forwarding to OpenRouter (F2, F5, F6, F7, D4).
//!
//! The request body is read in full (up to [`MAX_BODY_BYTES`]), checked to be a JSON
//! object, and forwarded as the original bytes. The outgoing headers are built from
//! scratch (`docs/architecture.md` § 3): nothing from the client is copied except
//! `Content-Type`. The response is streamed back untouched; when the client goes away,
//! the response body is dropped, which closes the upstream connection.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue};
use axum::response::{IntoResponse, Response};

use crate::AppState;
use crate::error::ApiError;

/// Largest request body accepted (plan choice 4); configurable from M3.
pub const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

/// The HTTP client for upstream calls: rustls, no redirects (the upstream is fixed,
/// F6), no proxy from `HTTP(S)_PROXY` (a request carrying the key must go nowhere
/// else), no compression (the body is passed through as sent).
pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()
        .expect("TLS backend initializes")
}

/// `POST /v1/chat/completions`: check the body, forward it with the real key, and
/// stream the upstream response back.
pub async fn chat_completions(State(state): State<AppState>, req: Request) -> Response {
    forward(&state, "chat/completions", req).await
}

async fn forward(state: &AppState, endpoint: &str, req: Request) -> Response {
    let content_type = req
        .headers()
        .get(CONTENT_TYPE)
        .cloned()
        .unwrap_or_else(|| HeaderValue::from_static("application/json"));

    // D4: read the whole body, bounded, and check it before anything goes upstream.
    let body = match axum::body::to_bytes(req.into_body(), MAX_BODY_BYTES).await {
        Ok(b) => b,
        Err(e) if is_length_limit(&e) => return ApiError::body_too_large().into_response(),
        Err(_) => return ApiError::unreadable_body().into_response(),
    };
    if serde_json::from_slice::<serde_json::Map<String, serde_json::Value>>(&body).is_err() {
        return ApiError::invalid_json().into_response();
    }

    let base = state
        .config()
        .upstream
        .base_url
        .as_str()
        .trim_end_matches('/');
    let url = format!("{base}/{endpoint}");
    let sent = state
        .http()
        .post(url)
        .header(AUTHORIZATION, state.key().bearer())
        .header(CONTENT_TYPE, content_type)
        .body(body)
        .send()
        .await;
    let upstream = match sent {
        Ok(r) => r,
        Err(e) => {
            // The error names the URL (no credentials: config validation) but no headers.
            tracing::warn!(error = %e, "upstream request failed");
            return ApiError::upstream_unreachable().into_response();
        }
    };

    let mut resp = Response::builder().status(upstream.status());
    if let Some(ct) = upstream.headers().get(CONTENT_TYPE) {
        resp = resp.header(CONTENT_TYPE, ct);
    }
    resp.body(Body::from_stream(upstream.bytes_stream()))
        .expect("status and content-type come from a valid response")
}

fn is_length_limit(e: &axum::Error) -> bool {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(e);
    while let Some(err) = source {
        if err.is::<http_body_util::LengthLimitError>() {
            return true;
        }
        source = err.source();
    }
    false
}
