//! CORS for browser clients (F10). Hand-written rather than `tower-http`'s `CorsLayer`
//! (D18), so exact-origin matching (S11) and refusal logging stay in one place.

use axum::http::header::{
    ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN,
    ACCESS_CONTROL_EXPOSE_HEADERS, ACCESS_CONTROL_MAX_AGE, ACCESS_CONTROL_REQUEST_HEADERS,
    ACCESS_CONTROL_REQUEST_METHOD, HeaderMap, HeaderName, HeaderValue, VARY,
};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::ROUTES;
use crate::config::{Config, Cors};

/// Chrome's older Private Network Access scheme; answered for older versions (PRD).
const REQUEST_PRIVATE_NETWORK: HeaderName =
    HeaderName::from_static("access-control-request-private-network");
const ALLOW_PRIVATE_NETWORK: HeaderName =
    HeaderName::from_static("access-control-allow-private-network");

/// Request headers a git preflight may ask for (D47), fixed in code: those sent on to
/// the host, plus git's `Pragma` and valet's token header (D46). Lower case, as
/// browsers send them in `Access-Control-Request-Headers`.
pub const GIT_ALLOW_HEADERS: &[&str] = &[
    "accept",
    "accept-language",
    "authorization",
    "content-encoding",
    "content-type",
    "git-protocol",
    "pragma",
    "x-valet-token",
];

/// Response headers a browser lets git read on git paths (D47).
pub const GIT_EXPOSE_HEADERS: &str = "www-authenticate, retry-after";

/// Add the headers every response to an allowed origin carries, errors included:
/// without them the browser hides the status and body, and the client sees only a
/// network error.
pub fn decorate(resp: &mut Response, origin: &HeaderValue, cors: &Cors) {
    let h = resp.headers_mut();
    h.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
    h.append(VARY, HeaderValue::from_static("origin"));
    if !cors.expose_headers.is_empty() {
        let list = cors.expose_headers.join(", ");
        h.insert(
            ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_str(&list).expect("validated header names"),
        );
    }
}

/// The same for a git path, with git's fixed exposed headers instead of `[cors]`'s.
pub fn decorate_git(resp: &mut Response, origin: &HeaderValue) {
    let h = resp.headers_mut();
    h.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
    h.append(VARY, HeaderValue::from_static("origin"));
    h.insert(
        ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static(GIT_EXPOSE_HEADERS),
    );
}

/// Why a preflight was refused; logged, never sent (the browser gets a bare 403).
#[derive(Debug, PartialEq, Eq)]
pub enum PreflightRefusal {
    /// `OPTIONS` without `Origin`: not a CORS preflight.
    NoOrigin,
    /// No `Access-Control-Request-Method`.
    NoRequestMethod,
    /// The path is not one of valet's routes.
    UnknownPath,
    /// The route exists, but not with the requested method.
    MethodNotAllowed(String),
    /// A requested header is not in `[cors].allow_headers`, or for git in
    /// [`GIT_ALLOW_HEADERS`].
    HeaderNotAllowed(String),
    /// On a git path: no `[git]`, or path, query and requested method are not one of
    /// git's requests.
    NotGit,
}

/// Answer a CORS preflight (pipeline step 3). It runs after the Host and Origin checks,
/// reads no token and no body, and never calls upstream (PRD "Consequences" 1).
/// `origin` is `None` when the request had no `Origin`.
pub fn preflight(
    req_headers: &HeaderMap,
    path: &str,
    origin: Option<&HeaderValue>,
    config: &Config,
) -> Response {
    let cors = &config.cors;
    let checked = check_preflight(req_headers, path, origin, config);
    answer(
        checked,
        req_headers,
        path,
        origin,
        &cors.allow_headers.join(", "),
        cors,
    )
}

/// Answer a preflight on a git path (S5, D47): by its shape only. Host and repository
/// are not looked at, so the answer is the same whether or not they are allowed: a
/// preflight carries no token. The lists are [`GIT_ALLOW_HEADERS`], not `[cors]`'s;
/// `max_age_seconds` is `[cors]`'s.
pub fn git_preflight(
    req_headers: &HeaderMap,
    path: &str,
    query: Option<&str>,
    origin: Option<&HeaderValue>,
    config: &Config,
) -> Response {
    let checked = check_git_preflight(req_headers, path, query, origin, config);
    answer(
        checked,
        req_headers,
        path,
        origin,
        &GIT_ALLOW_HEADERS.join(", "),
        &config.cors,
    )
}

fn answer(
    checked: Result<&HeaderValue, PreflightRefusal>,
    req_headers: &HeaderMap,
    path: &str,
    origin: Option<&HeaderValue>,
    allow_headers: &str,
    cors: &Cors,
) -> Response {
    match checked {
        Ok(origin) => {
            let mut resp = StatusCode::NO_CONTENT.into_response();
            let h = resp.headers_mut();
            h.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
            h.insert(
                ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, POST"),
            );
            h.insert(
                ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_str(allow_headers).expect("validated header names"),
            );
            h.insert(
                ACCESS_CONTROL_MAX_AGE,
                HeaderValue::from(cors.max_age_seconds),
            );
            h.insert(VARY, HeaderValue::from_static("origin"));
            if req_headers
                .get(REQUEST_PRIVATE_NETWORK)
                .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"true"))
            {
                h.insert(ALLOW_PRIVATE_NETWORK, HeaderValue::from_static("true"));
            }
            resp
        }
        Err(reason) => {
            // The log is the only place a refused preflight shows its cause: the client
            // sees a network error (PRD "Consequences" 3).
            tracing::info!(
                origin = origin.and_then(|o| o.to_str().ok()).unwrap_or("-"),
                path,
                requested_method = text(req_headers.get(ACCESS_CONTROL_REQUEST_METHOD)),
                requested_headers = text(req_headers.get(ACCESS_CONTROL_REQUEST_HEADERS)),
                reason = ?reason,
                "refused: preflight",
            );
            StatusCode::FORBIDDEN.into_response()
        }
    }
}

/// `Origin` and `Access-Control-Request-Method`, which every preflight needs.
fn origin_and_method<'a, 'h>(
    req_headers: &'h HeaderMap,
    origin: Option<&'a HeaderValue>,
) -> Result<(&'a HeaderValue, &'h str), PreflightRefusal> {
    let origin = origin.ok_or(PreflightRefusal::NoOrigin)?;
    let method = req_headers
        .get(ACCESS_CONTROL_REQUEST_METHOD)
        .and_then(|v| v.to_str().ok())
        .ok_or(PreflightRefusal::NoRequestMethod)?;
    Ok((origin, method))
}

/// Every name in `Access-Control-Request-Headers` is allowed by `allowed`.
fn check_requested_headers(
    req_headers: &HeaderMap,
    allowed: impl Fn(&str) -> bool,
) -> Result<(), PreflightRefusal> {
    if let Some(requested) = req_headers.get(ACCESS_CONTROL_REQUEST_HEADERS) {
        let requested = requested
            .to_str()
            .map_err(|_| PreflightRefusal::HeaderNotAllowed("<not text>".into()))?;
        for name in requested
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
        {
            let name = name.to_ascii_lowercase();
            if !allowed(&name) {
                return Err(PreflightRefusal::HeaderNotAllowed(name));
            }
        }
    }
    Ok(())
}

fn check_git_preflight<'a>(
    req_headers: &HeaderMap,
    path: &str,
    query: Option<&str>,
    origin: Option<&'a HeaderValue>,
    config: &Config,
) -> Result<&'a HeaderValue, PreflightRefusal> {
    let (origin, method) = origin_and_method(req_headers, origin)?;
    let method = Method::from_bytes(method.as_bytes()).map_err(|_| PreflightRefusal::NotGit)?;
    if config.git.is_none() || crate::git::request::parse(&method, path, query).is_none() {
        return Err(PreflightRefusal::NotGit);
    }
    check_requested_headers(req_headers, |n| GIT_ALLOW_HEADERS.contains(&n))?;
    Ok(origin)
}

fn check_preflight<'a>(
    req_headers: &HeaderMap,
    path: &str,
    origin: Option<&'a HeaderValue>,
    config: &Config,
) -> Result<&'a HeaderValue, PreflightRefusal> {
    let (origin, method) = origin_and_method(req_headers, origin)?;
    let route_methods: Vec<&Method> = ROUTES
        .iter()
        // Without [upstream] there are no such routes (D41).
        .filter(|(p, _)| config.upstream.is_some() && *p == path)
        .map(|(_, m)| m)
        .collect();
    if route_methods.is_empty() {
        return Err(PreflightRefusal::UnknownPath);
    }
    if !route_methods.iter().any(|m| m.as_str() == method) {
        return Err(PreflightRefusal::MethodNotAllowed(method.to_owned()));
    }
    check_requested_headers(req_headers, |n| {
        config.cors.allow_headers.iter().any(|a| a == n)
    })?;
    Ok(origin)
}

fn text(v: Option<&HeaderValue>) -> &str {
    v.and_then(|v| v.to_str().ok()).unwrap_or("-")
}
