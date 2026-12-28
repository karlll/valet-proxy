//! The git relay (architecture § 2b, D41–D52): `/git/<host>/<repository path>/…` to
//! git's smart HTTP endpoints on a listed host.
//!
//! [`handle`] runs steps 4–8 of § 2b in order, as `pipeline::front` runs steps 1–3
//! (plan choice 1); `/git/` does not go through `pipeline::auth`, whose token header and
//! errors differ. [`request`] decides which requests are git's (D43), [`rights`] which
//! repositories a client may use (D44), [`connect`] where git may connect (D45), and
//! [`error`] how valet answers (D48).

pub mod connect;
pub mod credential;
pub mod error;
pub mod relay;
pub mod request;
pub mod rights;

use std::sync::Arc;
use std::time::Instant;

use axum::extract::Request;
use axum::http::header::ORIGIN;
use axum::http::{HeaderName, HeaderValue};
use axum::response::{IntoResponse, Response};

pub use error::GitError;
pub use request::{Endpoint, GitRequest, Service};
pub use rights::Rights;

use crate::pipeline::ClientName;
use crate::ratelimit::Verdict;
use crate::{AppState, Live};

/// The header git sends valet's token in (D46), set with `http.<url>.extraHeader`.
pub const X_VALET_TOKEN: HeaderName = HeaderName::from_static("x-valet-token");

/// The credential whose login a git request was sent with, for the access log's
/// `credential` field. Absent: `-`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCredential(pub String);

/// What a git request asked for, for the access log's `git` field (plan choice 7):
/// `read` or `push`. Set on the response once the request parsed as git's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GitAccess(pub &'static str);

impl GitAccess {
    fn of(service: Service) -> GitAccess {
        match service {
            Service::UploadPack => GitAccess("read"),
            Service::ReceivePack => GitAccess("push"),
        }
    }
}

/// Steps 4–8 for a request under `/git/` that is not a preflight; `front` has checked
/// `Host` (`host`, lower case) and `Origin` and adds the CORS headers. The body is not
/// read here: a refused one is drained by `drain::drain_unread` (D26).
pub async fn handle(state: &AppState, live: Arc<Live>, req: Request, host: &str) -> Response {
    let config = &live.config;
    let (parts, body) = req.into_parts();

    // 4. [git] is configured, and this is one of git's requests (D43).
    let parsed = match &config.git {
        Some(_) => request::parse(&parts.method, parts.uri.path(), parts.uri.query()),
        None => None,
    };
    let Some(r) = parsed else {
        return GitError::not_found().into_response();
    };
    let access = GitAccess::of(r.service);
    let with_access = |mut resp: Response| {
        resp.extensions_mut().insert(access);
        resp
    };

    // 5. X-Valet-Token matches a client (D46). Never `Authorization`: that is the
    //    host's login, passed on to it.
    let token = parts
        .headers
        .get(X_VALET_TOKEN)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .unwrap_or_default();
    let Some(client) = crate::token::find_client(token, config) else {
        tracing::info!(host = r.host, "refused: git token");
        return with_access(GitError::bad_token(&format!("http://{host}/")).into_response());
    };
    let with_client = |resp: Response| {
        let mut resp = with_access(resp);
        resp.extensions_mut()
            .insert(ClientName(client.name.clone()));
        resp
    };

    // 6. The client's origin rule (F15), as on /v1.
    let origin = parts.headers.get(ORIGIN).and_then(|v| v.to_str().ok());
    let origin_ok = match origin {
        None => client.origins.is_empty(),
        Some(o) => client.origins.iter().any(|a| a == o),
    };
    if !origin_ok {
        tracing::info!(
            client = client.name.as_str(),
            origin = origin.unwrap_or("-"),
            "refused: origin not allowed for client",
        );
        return with_client(GitError::client_origin_not_allowed().into_response());
    }

    // 7. The host is listed, and the client's rights cover the repository (D44).
    let hosts = &config.git.as_ref().expect("checked at step 4").hosts;
    if !hosts.iter().any(|h| h == r.host) {
        tracing::info!(
            client = client.name.as_str(),
            host = r.host,
            "refused: git host not listed"
        );
        return with_client(GitError::host_not_listed(r.host).into_response());
    }
    let allowed = live
        .rights(&client.name)
        .is_some_and(|rights| rights.allows(&r));
    if !allowed {
        let push = r.service == Service::ReceivePack;
        tracing::info!(
            client = client.name.as_str(),
            host = r.host,
            repo = r.repo,
            git = access.0,
            "refused: git repository not allowed",
        );
        return with_client(GitError::may_not(&client.name, push, r.host, r.repo).into_response());
    }

    // 8. The client's git bucket (D49), apart from its inference bucket.
    if let Verdict::Limited { retry_after_s, .. } =
        state.git_limiter().take(&client.name, Instant::now())
    {
        tracing::info!(client = client.name.as_str(), "refused: git rate limit");
        return with_client(GitError::rate_limited(retry_after_s).into_response());
    }

    // The login to send (D53–D55): not a check, it refuses nothing (plan choice 1).
    let login = live.credentials().choose(&client.name, &r);

    // 9. To the host and back, streamed (D45, D47). Not given `live`: the relay never
    //    has the OpenRouter key in reach (S15), and of the git tokens only `login`.
    let (http, scheme) = state.git_http();
    let resp = relay::forward(
        http,
        scheme,
        state.timeouts(),
        &r,
        &parts.method,
        &parts.headers,
        body,
        host,
        &login,
    )
    .await;
    let mut resp = with_client(resp);
    if let Some(name) = login.credential() {
        resp.extensions_mut().insert(GitCredential(name.to_owned()));
    }
    resp
}

/// Whether `path` is under `/git/`, and so answered by the git relay with its own CORS
/// lists and text errors (plan choice 6).
pub fn is_git_path(path: &str) -> bool {
    path.starts_with(request::PREFIX)
}

/// Add git's CORS headers to `resp` when the request came from an allowed origin.
pub fn decorate(resp: &mut Response, origin: Option<&HeaderValue>) {
    if let Some(origin) = origin {
        crate::cors::decorate_git(resp, origin);
    }
}
