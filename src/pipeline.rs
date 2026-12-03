//! The request pipeline (`docs/architecture.md` § 2), in S12 order: [`front`] runs
//! `Host`, `Origin` and preflight in one function, so the order is visible in one
//! place; the router then matches the path (404 otherwise); [`auth`] checks the token
//! on matched routes only.

use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::header::{AUTHORIZATION, HOST, ORIGIN};
use axum::http::{HeaderValue, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::AppState;
use crate::cors;
use crate::error::ApiError;

/// Host and Origin checks, then the rest of the router; CORS headers on the response
/// when the origin was allowed.
pub async fn front(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let config = state.config();

    // 1. Host (F11): defends loopback against DNS rebinding. HTTP/2 carries it in the
    //    URI's authority instead of a header.
    let host = req
        .headers()
        .get(HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .or_else(|| req.uri().authority().map(|a| a.to_string()))
        .map(|h| h.to_ascii_lowercase());
    let hosts = &config.listen[0].hosts;
    if !host.as_ref().is_some_and(|h| hosts.contains(h)) {
        tracing::info!(
            host = host.as_deref().unwrap_or("-"),
            method = %req.method(),
            path = req.uri().path(),
            "refused: Host not accepted",
        );
        return ApiError::misdirected_host(&hosts[0]).into_response();
    }

    // 2. Origin: absent means a non-browser client; present must be listed exactly.
    let origin: Option<HeaderValue> = match req.headers().get(ORIGIN) {
        None => None,
        Some(value) => {
            let allowed = value
                .to_str()
                .is_ok_and(|o| config.cors.origins.iter().any(|a| a == o));
            if !allowed {
                tracing::info!(
                    origin = value.to_str().unwrap_or("<not text>"),
                    method = %req.method(),
                    path = req.uri().path(),
                    "refused: Origin not allowed",
                );
                return ApiError::origin_not_allowed().into_response();
            }
            Some(value.clone())
        }
    };

    // 3. Preflight: answered here, without a token (D6: any refusal is a bare 403).
    if req.method() == Method::OPTIONS {
        return cors::preflight(
            req.headers(),
            req.uri().path(),
            origin.as_ref(),
            &config.cors,
        );
    }

    // 4. onwards: routing, then the handler.
    let mut resp = next.run(req).await;
    if let Some(origin) = &origin {
        cors::decorate(&mut resp, origin, &config.cors);
    }
    resp
}

/// One log line per request: method, path, origin, status, latency. Header values
/// other than `Origin` and bodies are never logged (S3, S9, D15).
pub async fn access_log(req: Request, next: Next) -> Response {
    let start = Instant::now();
    let method = req.method().clone();
    let path = req.uri().path().to_owned();
    let origin = req
        .headers()
        .get(ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let resp = next.run(req).await;
    let client = resp.extensions().get::<ClientName>().map(|c| c.0.as_str());
    tracing::info!(
        %method,
        path,
        origin = origin.as_deref().unwrap_or("-"),
        client = client.unwrap_or("-"),
        status = resp.status().as_u16(),
        latency_ms = start.elapsed().as_secs_f64() * 1000.0,
        "request",
    );
    resp
}

/// The name of the `[[client]]` whose token a request carried. Set by [`auth`] on the
/// request (for handlers) and on the response (for the access log).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientName(pub String);

/// Pipeline step 5 (F4, S2): `Authorization: Bearer <token>` must hash to one of the
/// configured clients' `token_sha256`. Runs only for matched routes, after `front`.
pub async fn auth(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let Some(name) = authenticate(req.headers().get(AUTHORIZATION), state.config()) else {
        return ApiError::invalid_api_key().into_response();
    };
    let client = ClientName(name.to_owned());
    req.extensions_mut().insert(client.clone());
    let mut resp = next.run(req).await;
    resp.extensions_mut().insert(client);
    resp
}

/// The matching client's name, or `None`. The token is hashed first, so comparison
/// time does not depend on how much of a guessed token is right; the hash is compared
/// against every client in constant time, without stopping at a match.
fn authenticate<'c>(
    header: Option<&HeaderValue>,
    config: &'c crate::config::Config,
) -> Option<&'c str> {
    let value = header?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    let digest = Sha256::digest(token.as_bytes());
    let mut hex = [0u8; 64];
    for (i, b) in digest.iter().enumerate() {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        hex[2 * i] = HEX[(b >> 4) as usize];
        hex[2 * i + 1] = HEX[(b & 0x0f) as usize];
    }
    let mut found = None;
    for client in &config.client {
        if bool::from(hex.ct_eq(client.token_sha256.as_bytes())) {
            found = Some(client.name.as_str());
        }
    }
    found
}
