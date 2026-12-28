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

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::header::{
    ACCEPT, ACCEPT_LANGUAGE, AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE, RETRY_AFTER,
    USER_AGENT, WWW_AUTHENTICATE,
};
use axum::http::{HeaderMap, HeaderName, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use http_body::{Body as HttpBody, Frame, SizeHint};
use tokio::time::Instant;

use crate::git::connect::not_public;
use crate::git::error::GitError;
use crate::git::request::GitRequest;
use crate::upstream::{Timeouts, idle_limited};

/// git's protocol version header, sent on to the host.
pub const GIT_PROTOCOL: HeaderName = HeaderName::from_static("git-protocol");

/// The headers passed from the client to the host (D47). Everything else is dropped:
/// `X-Valet-Token`, `Origin`, `Cookie`, `Pragma`, hop-by-hop headers.
pub const TO_HOST: [HeaderName; 6] = [
    ACCEPT,
    ACCEPT_LANGUAGE,
    AUTHORIZATION,
    CONTENT_TYPE,
    CONTENT_ENCODING,
    GIT_PROTOCOL,
];

/// The headers passed from the host back to the client (D47); `Location` is #41's.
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

/// Send `r` to its host with `headers`' listed headers and `body`, and stream the answer
/// back. Refusals and failures are [`GitError`]s.
pub async fn forward(
    http: &reqwest::Client,
    scheme: Scheme,
    timeouts: &Timeouts,
    r: &GitRequest<'_>,
    method: &Method,
    headers: &HeaderMap,
    body: Body,
) -> Response {
    let mut url = r.upstream_url();
    if scheme == Scheme::Http {
        url.set_scheme("http")
            .expect("https and http are both special");
    }

    let mut outgoing = http
        .request(method.clone(), url)
        .header(USER_AGENT, USER_AGENT_VALUE);
    for name in TO_HOST {
        for value in headers.get_all(&name) {
            outgoing = outgoing.header(&name, value);
        }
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
            tracing::warn!(host = r.host, error = %e, "git host request failed");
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
        // #41 rewrites a redirect within the host; until then none is followed.
        tracing::warn!(
            host = r.host,
            status = status.as_u16(),
            "git host redirects"
        );
        return GitError::redirect_not_followed(r.host).into_response();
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
