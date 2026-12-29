//! Forwarding a checked git request to its host, and the answer back (F24, D47).
//!
//! Both bodies are streamed: neither is held in memory, and each side waits for the
//! other, so a slow reader slows the writer (backpressure). Only listed headers pass, in
//! each direction. [`forward`] is given the relay's HTTP client and what it needs from
//! the request; never `Live`, so the OpenRouter key is out of its reach (S15).
//!
//! Waiting is bounded by D24's limits. While the request body is sent, the gap between
//! two pieces of it may not pass `stream_idle`, whichever side stalls (D47). The wait
//! for the response headers, `headers`, starts when the body has been sent, so a large
//! push over a slow line is not cut while it is still sending (plan choice 4). Once the
//! answer streams, `stream_idle` applies to it as to inference.
//!
//! A redirect is never followed here (S14). One that moves an `info/refs` request
//! within its host goes back to the client as a valet URL, which the client follows and
//! valet checks again like any request; every other redirect is a 502 ([`redirect`]).

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::header::{
    ACCEPT, ACCEPT_LANGUAGE, AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE, LOCATION, RETRY_AFTER,
    USER_AGENT, WWW_AUTHENTICATE,
};
use axum::http::{HeaderMap, HeaderName, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use http_body::{Body as HttpBody, Frame, SizeHint};
use tokio::time::Instant;
use url::Url;

use crate::git::connect::not_public;
use crate::git::credential::Login;
use crate::git::error::GitError;
use crate::git::request::{self, Endpoint, GitRequest};
use crate::upstream::{Timeouts, idle_limited};

/// git's protocol version header, sent on to the host.
pub const GIT_PROTOCOL: HeaderName = HeaderName::from_static("git-protocol");

/// The headers passed from the client to the host (D47). Everything else is dropped:
/// `X-Valet-Token`, `Origin`, `Cookie`, `Pragma`, hop-by-hop headers. `Authorization`
/// is not among them: [`forward`] sets it from the [`Login`] alone (D55, plan choice 2).
pub const TO_HOST: [HeaderName; 5] = [
    ACCEPT,
    ACCEPT_LANGUAGE,
    CONTENT_TYPE,
    CONTENT_ENCODING,
    GIT_PROTOCOL,
];

/// The headers passed from the host back to the client (D47). `Location` comes back
/// only on a redirect, and rewritten ([`redirect`]).
pub const FROM_HOST: [HeaderName; 4] = [
    CONTENT_TYPE,
    CONTENT_ENCODING,
    WWW_AUTHENTICATE,
    RETRY_AFTER,
];

/// valet's `User-Agent` to the host. Hosts such as GitHub serve smart HTTP only to a
/// user agent that begins with `git/`.
pub const USER_AGENT_VALUE: &str = concat!("git/2 (valet/", env!("CARGO_PKG_VERSION"), ")");

/// Which scheme the host is reached by: always `https:` (D43), except in tests, whose
/// fake host is `http:` on loopback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Https,
    /// Tests only: set by `AppState::with_git_test_client`.
    Http,
}

/// Send `r` to its host with `headers`' listed headers, `login` and `body`, and stream
/// the answer back. `valet_host` is the request's `Host`, which a rewritten redirect
/// points to. Refusals and failures are [`GitError`]s. When `login` is not the
/// client's own, a 401 from the host is a 502 without `WWW-Authenticate`, so git does not
/// ask for a login (D56).
#[allow(clippy::too_many_arguments)]
pub async fn forward(
    http: &reqwest::Client,
    scheme: Scheme,
    timeouts: &Timeouts,
    r: &GitRequest<'_>,
    method: &Method,
    headers: &HeaderMap,
    body: Body,
    valet_host: &str,
    login: &Login<'_>,
) -> Response {
    let url = upstream_url(r, scheme);

    let mut outgoing = http
        .request(method.clone(), url.clone())
        .header(USER_AGENT, USER_AGENT_VALUE);
    for name in TO_HOST {
        for value in headers.get_all(&name) {
            outgoing = outgoing.header(&name, value);
        }
    }
    // The one place a login is added (D55).
    match login {
        Login::PassThrough => {
            for value in headers.get_all(AUTHORIZATION) {
                outgoing = outgoing.header(AUTHORIZATION, value);
            }
        }
        Login::Held { header, .. } => outgoing = outgoing.header(AUTHORIZATION, header.clone()),
        Login::None => {}
    }

    let progress = Arc::new(Mutex::new(Progress {
        last: Instant::now(),
        sent: None,
    }));
    if *method == Method::POST {
        let body = Sending::new(body, progress.clone());
        outgoing = outgoing.body(reqwest::Body::wrap(body));
    } else {
        progress.lock().unwrap().sent = Some(Instant::now());
    }

    let sent = {
        let send = outgoing.send();
        tokio::pin!(send);
        loop {
            let deadline = {
                let p = progress.lock().unwrap();
                match p.sent {
                    None => p.last + timeouts.stream_idle,
                    Some(at) => at + timeouts.headers,
                }
            };
            tokio::select! {
                res = &mut send => break Ok(res),
                () = tokio::time::sleep_until(deadline) => {
                    let p = progress.lock().unwrap();
                    let now = Instant::now();
                    match p.sent {
                        None if now >= p.last + timeouts.stream_idle => break Err(Stall::Sending),
                        Some(at) if now >= at + timeouts.headers => break Err(Stall::Headers),
                        // Progress since the deadline was computed: wait again.
                        _ => {}
                    }
                }
            }
        }
        // Leaving this block drops `send`, and with it the connection to the host.
    };

    let upstream = match sent {
        Ok(Ok(upstream)) => upstream,
        Ok(Err(e)) => {
            if let Some(np) = not_public(&e) {
                tracing::warn!(host = r.host, "git host has no public address");
                return GitError::no_public_address(&np.host).into_response();
            }
            // The HTTP client's text, not valet's: redacted like config text, and the
            // login it was given by value (D57).
            let error = login.redact(&e.to_string());
            tracing::warn!(host = r.host, %error, "git host request failed");
            return GitError::unreachable(r.host).into_response();
        }
        Err(stall) => {
            let limit = match stall {
                Stall::Sending => timeouts.stream_idle,
                Stall::Headers => timeouts.headers,
            };
            tracing::warn!(
                host = r.host,
                ?stall,
                limit_s = limit.as_secs_f64(),
                "git host request cut"
            );
            return GitError::timeout(r.host).into_response();
        }
    };

    let status = upstream.status();
    if status.is_redirection() && status != StatusCode::NOT_MODIFIED {
        let location = upstream
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok());
        return match redirect(r, &url, method, status, location, valet_host) {
            Ok(to) => {
                tracing::info!(
                    host = r.host,
                    status = status.as_u16(),
                    "git host moves the repository"
                );
                Response::builder()
                    .status(status)
                    .header(LOCATION, to)
                    .body(Body::empty())
                    .expect("the location is built from a valid URL")
            }
            Err(e) => {
                tracing::warn!(
                    host = r.host,
                    status = status.as_u16(),
                    "git host redirect refused"
                );
                e.into_response()
            }
        };
    }

    if status == StatusCode::UNAUTHORIZED && !login.passes_client_login() {
        tracing::warn!(
            host = r.host,
            credential = login.credential().unwrap_or("-"),
            "git host refused the login"
        );
        return match login.credential() {
            Some(name) => GitError::login_refused(r.host, name),
            None => GitError::no_login(r.host, r.repo),
        }
        .into_response();
    }

    // GitHub answers a revoked or deleted token's push with 403, not 401, so the rule
    // above does not catch it; the 403 passes, and the log names the credential (#55).
    if status == StatusCode::FORBIDDEN
        && let Some(name) = login.credential()
    {
        tracing::warn!(
            host = r.host,
            credential = name,
            "git host forbade a request with the held login; its token may be revoked or lack access"
        );
    }

    let mut resp = Response::builder().status(status);
    for name in FROM_HOST {
        for value in upstream.headers().get_all(&name) {
            resp = resp.header(&name, value);
        }
    }
    let body = idle_limited(upstream.bytes_stream(), timeouts.stream_idle);
    resp.body(Body::from_stream(body))
        .expect("status and headers come from a valid response")
}

/// The URL `r` is sent to: [`GitRequest::upstream_url`], by `http:` in tests.
fn upstream_url(r: &GitRequest<'_>, scheme: Scheme) -> Url {
    let mut url = r.upstream_url();
    if scheme == Scheme::Http {
        url.set_scheme("http")
            .expect("https and http are both special");
    }
    url
}

/// The redirect rule (S14). The host answered `url` with `status` and `location`, which
/// may be relative. It goes back to the client only if `status` is 301, 302, 303, 307 or
/// 308, the request was a `GET` (git follows the first `info/refs` only), and the target
/// has `url`'s scheme, host and port and is an `info/refs` request for the same service.
/// It then points to valet: `http://<valet_host>/git/<host>/<path>?<query>`, and the
/// client's next request goes through every check again.
///
/// A refusal names the host, and another host if the target is there, but never the
/// target's path or query, which may hold more than the client asked for.
pub fn redirect(
    r: &GitRequest<'_>,
    url: &Url,
    method: &Method,
    status: StatusCode,
    location: Option<&str>,
    valet_host: &str,
) -> Result<String, GitError> {
    let followable = matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308);
    let Some(target) = location
        .filter(|_| followable)
        .and_then(|l| url.join(l).ok())
    else {
        return Err(GitError::redirect_unusable(r.host));
    };

    // Host first, then scheme, then port, so that `http:` on the host is named as such.
    let elsewhere = || match (target.host_str(), target.port()) {
        (Some(h), Some(p)) => GitError::redirect_elsewhere(r.host, &format!("{h}:{p}")),
        (Some(h), None) => GitError::redirect_elsewhere(r.host, h),
        (None, _) => GitError::redirect_unusable(r.host),
    };
    if target.host_str() != url.host_str() {
        return Err(elsewhere());
    }
    if target.scheme() != url.scheme() {
        return Err(GitError::redirect_scheme(r.host, target.scheme()));
    }
    if target.port_or_known_default() != url.port_or_known_default() {
        return Err(elsewhere());
    }
    if *method != Method::GET {
        return Err(GitError::redirect_post(r.host));
    }

    let path = format!("{}{}{}", request::PREFIX, r.host, target.path());
    let moved = request::parse(&Method::GET, &path, target.query());
    match moved {
        Some(m) if m.service == r.service && m.endpoint == Endpoint::InfoRefs => {
            let query = target.query().map(|q| format!("?{q}")).unwrap_or_default();
            Ok(format!("http://{valet_host}{path}{query}"))
        }
        _ => Err(GitError::redirect_not_git(r.host)),
    }
}

/// Why the wait for the host ended before its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stall {
    /// No piece of the request body went on within `stream_idle`.
    Sending,
    /// The body was sent, and no response headers came within `headers`.
    Headers,
}

/// How far the request body is: when a piece last went on, and when it was all sent.
struct Progress {
    last: Instant,
    sent: Option<Instant>,
}

/// The client's request body on its way to the host, recording [`Progress`]. Its size
/// is passed on, so a body with a `Content-Length` goes with one (plan choice 5).
/// `reqwest` wants a `Sync` body, which axum's is not; the mutex makes it one, and is
/// never contended (only the connection task polls it).
struct Sending {
    body: Mutex<Body>,
    progress: Arc<Mutex<Progress>>,
}

impl Sending {
    fn new(body: Body, progress: Arc<Mutex<Progress>>) -> Sending {
        let s = Sending {
            body: Mutex::new(body),
            progress,
        };
        if s.body.lock().unwrap().is_end_stream() {
            s.mark_sent();
        }
        s
    }

    fn mark_sent(&self) {
        let mut p = self.progress.lock().unwrap();
        if p.sent.is_none() {
            p.sent = Some(Instant::now());
        }
    }
}

impl HttpBody for Sending {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        let this = self.get_mut();
        let body = this.body.get_mut().unwrap_or_else(|e| e.into_inner());
        let polled = Pin::new(&mut *body).poll_frame(cx);
        match &polled {
            Poll::Ready(Some(Ok(_))) => {
                let end = body.is_end_stream();
                this.progress.lock().unwrap().last = Instant::now();
                if end {
                    this.mark_sent();
                }
            }
            Poll::Ready(None) => this.mark_sent(),
            // The client's body failed: hyper aborts the request.
            Poll::Ready(Some(Err(_))) | Poll::Pending => {}
        }
        polled
    }

    fn is_end_stream(&self) -> bool {
        self.body.lock().unwrap().is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.lock().unwrap().size_hint()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFS: &str = "/git/github.com/old/r.git/info/refs";
    const QUERY: &str = "service=git-upload-pack";

    fn req() -> GitRequest<'static> {
        request::parse(&Method::GET, REFS, Some(QUERY)).unwrap()
    }

    fn follow(location: &str) -> Result<String, GitError> {
        follow_as(&Method::GET, StatusCode::MOVED_PERMANENTLY, location)
    }

    fn follow_as(method: &Method, status: StatusCode, location: &str) -> Result<String, GitError> {
        let r = req();
        let url = upstream_url(&r, Scheme::Https);
        redirect(&r, &url, method, status, Some(location), "127.0.0.1:8080")
    }

    fn reason(res: Result<String, GitError>) -> String {
        let e = res.unwrap_err();
        assert_eq!(e.status, StatusCode::BAD_GATEWAY);
        e.reason
    }

    #[test]
    fn a_move_within_the_host_points_to_valet() {
        let want =
            "http://127.0.0.1:8080/git/github.com/new/r.git/info/refs?service=git-upload-pack";
        for location in [
            "https://github.com/new/r.git/info/refs?service=git-upload-pack",
            "https://github.com:443/new/r.git/info/refs?service=git-upload-pack",
            "https://GitHub.com/new/r.git/info/refs?service=git-upload-pack",
            "/new/r.git/info/refs?service=git-upload-pack",
            "../../../new/r.git/info/refs?service=git-upload-pack",
            // As browsers do, `url` reads `\\` as `/` in an https: URL; the result is
            // a git path like any other, and checked again when the client follows it.
            "/new\\r.git/info/refs?service=git-upload-pack",
        ] {
            assert_eq!(follow(location).unwrap(), want, "{location}");
        }
        for status in [301, 302, 303, 307, 308] {
            let status = StatusCode::from_u16(status).unwrap();
            assert!(
                follow_as(
                    &Method::GET,
                    status,
                    "/new/r.git/info/refs?service=git-upload-pack"
                )
                .is_ok()
            );
        }
    }

    #[test]
    fn the_fragment_is_dropped() {
        assert_eq!(
            follow("/new/r.git/info/refs?service=git-upload-pack#x").unwrap(),
            "http://127.0.0.1:8080/git/github.com/new/r.git/info/refs?service=git-upload-pack"
        );
    }

    #[test]
    fn another_host_or_port_is_named() {
        assert_eq!(
            reason(follow(
                "https://gitlab.com/new/r.git/info/refs?service=git-upload-pack"
            )),
            "github.com redirects to another host, gitlab.com; use that URL instead"
        );
        assert_eq!(
            reason(follow(
                "https://github.com:8443/new/r.git/info/refs?service=git-upload-pack"
            )),
            "github.com redirects to another host, github.com:8443; use that URL instead"
        );
        assert_eq!(
            reason(follow("//evil.example/x")),
            "github.com redirects to another host, evil.example; use that URL instead"
        );
    }

    #[test]
    fn http_is_refused() {
        for location in [
            "http://github.com/new/r.git/info/refs?service=git-upload-pack",
            "http://github.com:443/new/r.git/info/refs?service=git-upload-pack",
        ] {
            assert_eq!(
                reason(follow(location)),
                "github.com redirects to http:, which valet does not use",
                "{location}"
            );
        }
    }

    #[test]
    fn only_git_paths_for_the_same_service() {
        for location in [
            "/new/r.git/info/refs?service=git-receive-pack",
            "/new/r.git/info/refs",
            "/new/r.git/info/refs?service=git-upload-pack&x=1",
            "/login?return_to=/old/r.git",
            "/new/r.git/git-upload-pack",
            "/new/r%2e.git/info/refs?service=git-upload-pack",
            "/new/r x.git/info/refs?service=git-upload-pack",
            "/",
        ] {
            let r = reason(follow(location));
            assert_eq!(
                r, "github.com redirects to a URL that is not this git request's",
                "{location}"
            );
        }
    }

    #[test]
    fn a_redirected_post_is_refused() {
        assert_eq!(
            reason(follow_as(
                &Method::POST,
                StatusCode::TEMPORARY_REDIRECT,
                "/new/r.git/info/refs?service=git-upload-pack"
            )),
            "github.com redirects a POST; valet passes on moves of info/refs only"
        );
    }

    #[test]
    fn unusable_redirects() {
        let r = req();
        let url = upstream_url(&r, Scheme::Https);
        let none = redirect(&r, &url, &Method::GET, StatusCode::FOUND, None, "v:1");
        assert_eq!(
            reason(none),
            "github.com answered with a redirect valet cannot pass on"
        );
        for status in [300, 305] {
            let status = StatusCode::from_u16(status).unwrap();
            assert_eq!(
                reason(follow_as(
                    &Method::GET,
                    status,
                    "/new/r.git/info/refs?service=git-upload-pack"
                )),
                "github.com answered with a redirect valet cannot pass on"
            );
        }
        assert_eq!(
            reason(follow("http://[::1")),
            "github.com answered with a redirect valet cannot pass on"
        );
    }
}
