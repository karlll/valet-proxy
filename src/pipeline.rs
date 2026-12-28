//! The request pipeline (`docs/architecture.md` § 2), in S12 order: [`front`] runs
//! `Host`, `Origin` and preflight in one function, so the order is visible in one
//! place; the router then matches the path (404 otherwise); [`auth`] checks the token
//! on matched routes only.

use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::header::{AUTHORIZATION, HOST, ORIGIN};
use axum::http::{HeaderValue, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::cors;
use crate::error::ApiError;
use crate::git::{self, GitAccess, GitCredential, GitError};
use crate::upstream::{RequestedModel, X_RATELIMIT_REMAINING, set_rate_headers};
use crate::{AppState, Live};

/// Host and Origin checks, then the rest of the router; CORS headers on the response
/// when the origin was allowed.
pub async fn front(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    // One snapshot for the whole request (plan choice 1): later steps read it from the
    // request's extensions, and a reload meanwhile does not change what this one sees.
    let live = state.live();
    let config = &live.config;

    // Git paths answer with text and git's own CORS lists (D47, D48, plan choice 6).
    let is_git = git::is_git_path(req.uri().path());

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
        if is_git {
            return GitError::misdirected_host(&hosts[0]).into_response();
        }
        return ApiError::misdirected_host(&hosts[0]).into_response();
    }
    let host = host.expect("checked above");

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
                if is_git {
                    return GitError::origin_not_allowed().into_response();
                }
                return ApiError::origin_not_allowed().into_response();
            }
            Some(value.clone())
        }
    };

    // 3. Preflight: answered here, without a token (D6: any refusal is a bare 403).
    if req.method() == Method::OPTIONS {
        let (headers, uri) = (req.headers(), req.uri());
        if is_git {
            return cors::git_preflight(headers, uri.path(), uri.query(), origin.as_ref(), config);
        }
        return cors::preflight(headers, uri.path(), origin.as_ref(), config);
    }

    // 4.–8. for git, in one function (plan choice 1); never the router or `auth`.
    if is_git {
        let mut resp = git::handle(&state, live.clone(), req, &host).await;
        git::decorate(&mut resp, origin.as_ref());
        return resp;
    }

    // 4. onwards: routing, then the handler.
    req.extensions_mut().insert(live.clone());
    let mut resp = next.run(req).await;
    if let Some(origin) = &origin {
        cors::decorate(&mut resp, origin, &config.cors);
    }
    resp
}

/// One log line per request: method, path, origin, client, model, git, credential,
/// status, latency. `git` is `read` or `push` for a request that parsed as git's, `-`
/// otherwise (plan choice 7); the query, which names the service, is not logged.
/// `credential` names the `[[git.credential]]` whose login went to the host, or `-`.
/// Header values other than `Origin` and bodies are never logged (S3, S9, D15); the
/// model is the body's `model` string, clipped, set by `forward` as [`RequestedModel`].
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
    let model = resp
        .extensions()
        .get::<RequestedModel>()
        .map(|m| m.0.as_str());
    let git = resp.extensions().get::<GitAccess>().map(|g| g.0);
    let credential = resp
        .extensions()
        .get::<GitCredential>()
        .map(|c| c.0.as_str());
    tracing::info!(
        %method,
        path,
        origin = origin.as_deref().unwrap_or("-"),
        client = client.unwrap_or("-"),
        model = model.unwrap_or("-"),
        git = git.unwrap_or("-"),
        credential = credential.unwrap_or("-"),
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

/// Pipeline steps 5 and 6, and the rate-limit headers on every response to an
/// authenticated client (D9): from `forward`'s token if it took one, otherwise from the
/// bucket as it stands (a refusal at step 6 or 7 takes no token). Step 5 (F4, S2): `Authorization: Bearer <token>` must hash
/// to one of the configured clients' `token_sha256`. Step 6 (F15, D34): the client's
/// origin rule: a client without `origins` is a local program and is refused with any
/// `Origin`; a browser client must send one of its own origins. Runs only for matched
/// routes, after `front`, which has already required any `Origin` to be in
/// `[cors].origins` and adds CORS headers to the refusal (plan choice 3).
pub async fn auth(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let live = snapshot(&state, &req);
    // Without [upstream] these routes do not exist (D41); like any unknown path that is
    // decided before the token (S12).
    if live.config.upstream.is_none() {
        return ApiError::not_found().into_response();
    }
    let Some(found) = authenticate(req.headers().get(AUTHORIZATION), &live.config) else {
        return ApiError::invalid_api_key().into_response();
    };
    let origin = req.headers().get(ORIGIN).and_then(|v| v.to_str().ok());
    let origin_ok = match origin {
        None => found.origins.is_empty(),
        Some(o) => found.origins.iter().any(|a| a == o),
    };
    if !origin_ok {
        tracing::info!(
            client = found.name.as_str(),
            origin = origin.unwrap_or("-"),
            "refused: origin not allowed for client",
        );
        let mut resp = ApiError::client_origin_not_allowed().into_response();
        resp.extensions_mut().insert(ClientName(found.name.clone()));
        add_rate_headers(&state, &found.name, &mut resp);
        return resp;
    }
    let client = ClientName(found.name.clone());
    req.extensions_mut().insert(client.clone());
    let mut resp = next.run(req).await;
    add_rate_headers(&state, &found.name, &mut resp);
    resp.extensions_mut().insert(client);
    resp
}

/// The request's [`Live`] snapshot, set by [`front`]. A request that somehow lacks one
/// (only possible if a route bypassed `front`) gets the current one.
pub fn snapshot(state: &AppState, req: &Request) -> Arc<Live> {
    req.extensions()
        .get::<Arc<Live>>()
        .cloned()
        .unwrap_or_else(|| state.live())
}

/// The bucket's state as rate-limit headers, unless `forward` already set them.
fn add_rate_headers(state: &AppState, client: &str, resp: &mut Response) {
    if resp.headers().contains_key(X_RATELIMIT_REMAINING) {
        return;
    }
    if let Some(rate) = state.limiter().peek(client, Instant::now()) {
        set_rate_headers(resp, rate);
    }
}

/// The client whose token is in `Authorization: Bearer <token>`, or `None`.
fn authenticate<'c>(
    header: Option<&HeaderValue>,
    config: &'c crate::config::Config,
) -> Option<&'c crate::config::Client> {
    let value = header?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    crate::token::find_client(token.trim(), config)
}
