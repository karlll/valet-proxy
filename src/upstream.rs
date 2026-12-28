//! Forwarding to OpenRouter (F2, F5, F6, F7, D4).
//!
//! Every endpoint goes through [`forward`]; an [`Endpoint`] says where it goes upstream
//! and whether it has a body. The request body is read in full (up to [`MAX_BODY_BYTES`]), checked to be a JSON
//! object, and forwarded as the original bytes. The outgoing headers are built from
//! scratch (`docs/architecture.md` § 3): nothing from the client is copied except
//! `Content-Type`. The response is streamed back untouched; when the client goes away,
//! the response body is dropped, which closes the upstream connection.
//!
//! Waiting on the upstream is bounded ([`Timeouts`], D24): connecting, the response
//! headers, and each gap between body chunks. There is no limit on total length.
//!
//! The one exception to an untouched response is `GET /v1/models` (D32): a 200 is read
//! whole (up to [`MAX_MODELS_BYTES`]) and its `data` reduced to the models the client
//! may call ([`filter_models`]).

use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HeaderName, HeaderValue, RETRY_AFTER};
use axum::response::{IntoResponse, Response};
use futures_util::{Stream, StreamExt};

use serde_json::{Map, Value};

use crate::error::ApiError;
use crate::pipeline::ClientName;
use crate::ratelimit::{self, Verdict};
use crate::{AppState, Live};

/// Largest request body accepted (plan choice 4); S6 limits are revisited in M4.
pub const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

/// Largest `/v1/models` answer valet reads to filter it (D32).
pub const MAX_MODELS_BYTES: usize = 16 * 1024 * 1024;

/// How long valet waits on the upstream (D24). Constants until M4 makes them
/// configurable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    /// Connecting (TCP and TLS). Exceeded → 502 `upstream_unreachable`.
    pub connect: Duration,
    /// From sending the request to the response headers. Exceeded → 504
    /// `upstream_timeout`.
    pub headers: Duration,
    /// Longest gap between two body chunks (keep-alive comments count as chunks).
    /// Exceeded → the response is cut and the connection closed.
    pub stream_idle: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Timeouts {
            connect: Duration::from_secs(10),
            headers: Duration::from_secs(600),
            stream_idle: Duration::from_secs(120),
        }
    }
}

/// The HTTP client for upstream calls: rustls, no redirects (the upstream is fixed,
/// F6), no proxy from `HTTP(S)_PROXY` (a request carrying the key must go nowhere
/// else), no compression (the body is passed through as sent). Fails, with
/// [`tls_setup_error`]'s message, when TLS cannot be set up (#46).
pub fn client(timeouts: &Timeouts) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(timeouts.connect)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()
        .map_err(|e| tls_setup_error(&e))
}

/// Why an HTTP client could not be built, for the startup error (#46). The only cause
/// seen is a system without CA certificates (D50: valet uses the system's), which gets
/// a message that names the fix; others are passed on with their whole chain.
pub fn tls_setup_error(e: &(dyn std::error::Error + 'static)) -> String {
    let mut chain = Vec::new();
    let mut next = Some(e);
    while let Some(err) = next {
        let text = err.to_string();
        if !chain.contains(&text) {
            chain.push(text);
        }
        next = err.source();
    }
    let chain = chain.join(": ");
    if chain.contains("No CA certificates") {
        "cannot set up TLS: no CA certificates were found on this system; install them \
         (Debian, Ubuntu: apt install ca-certificates)"
            .to_owned()
    } else {
        format!("cannot set up TLS: {chain}")
    }
}

/// Where one of valet's routes goes upstream. The method is the route's own (`ROUTES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    /// Path below the configured `base_url`, without a leading slash.
    pub upstream_path: &'static str,
    /// Whether the request has a body that is read, checked (D4) and forwarded. An
    /// endpoint without a body is a `GET`: its query string is passed through instead,
    /// and no `Content-Type` is sent.
    pub reads_body: bool,
    /// Whether the parsed body goes through the client's [`crate::policy::Policy::check_body`].
    pub checks_policy: bool,
    /// Whether a 200 answer is a model list, filtered by the client's allowlist (D32).
    pub filters_models: bool,
}

/// `POST /v1/chat/completions`.
pub const CHAT: Endpoint = Endpoint {
    upstream_path: "chat/completions",
    reads_body: true,
    checks_policy: true,
    filters_models: false,
};

/// `POST /v1/responses`. OpenRouter's Responses API is stateless; its refusal of
/// `store: true` or `previous_response_id` passes through unchanged.
pub const RESPONSES: Endpoint = Endpoint {
    upstream_path: "responses",
    reads_body: true,
    checks_policy: true,
    filters_models: false,
};

/// `GET /v1/models`: OpenRouter's model list, filtered per client (D32).
pub const MODELS: Endpoint = Endpoint {
    upstream_path: "models",
    reads_body: false,
    checks_policy: false,
    filters_models: true,
};

/// The model a forwarded request asked for, set on the response after the body check
/// passed, for the access log (T6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestedModel(pub String);

/// `POST /v1/chat/completions`: check the body, forward it with the real key, and
/// stream the upstream response back.
pub async fn chat_completions(State(state): State<AppState>, req: Request) -> Response {
    forward(&state, &CHAT, req).await
}

/// `POST /v1/responses`: forwarded exactly like chat completions.
pub async fn responses(State(state): State<AppState>, req: Request) -> Response {
    forward(&state, &RESPONSES, req).await
}

/// `GET /v1/models`: forwarded with the client's query string; a 200 is filtered.
pub async fn models(State(state): State<AppState>, req: Request) -> Response {
    forward(&state, &MODELS, req).await
}

/// Forward `req` to `endpoint` with the real key and stream the response back. Every
/// response after the body was parsed carries the [`RequestedModel`], refusals included.
pub async fn forward(state: &AppState, endpoint: &Endpoint, req: Request) -> Response {
    let mut model = None;
    let resp = forward_inner(state, endpoint, req, &mut model).await;
    with_model(resp, model)
}

async fn forward_inner(
    state: &AppState,
    endpoint: &Endpoint,
    req: Request,
    requested_model: &mut Option<RequestedModel>,
) -> Response {
    let method = req.method().clone();
    // The request's snapshot (plan choice 1): config, key and policy from one reload.
    let live = crate::pipeline::snapshot(state, &req);
    // `auth` has answered 404 without [upstream] (D41).
    let (Some(upstream_config), Some(key)) = (&live.config.upstream, &live.key) else {
        return ApiError::not_found().into_response();
    };
    let base = upstream_config.base_url.as_str().trim_end_matches('/');
    let mut url = format!("{base}/{}", endpoint.upstream_path);
    if !endpoint.reads_body
        && let Some(query) = req.uri().query()
    {
        // Only the query: the path is fixed (F6), and a request-target's query cannot
        // change the host, scheme or port.
        url.push('?');
        url.push_str(query);
    }
    let client = req.extensions().get::<ClientName>().cloned();
    // `auth` ran before every handler, so the client is a configured one.
    let Some((client_name, policy)) = client
        .as_ref()
        .and_then(|c| Some((c.0.as_str(), live.policy(&c.0)?)))
    else {
        return ApiError::invalid_api_key().into_response();
    };
    let mut outgoing = state
        .http()
        .request(method, url)
        .header(AUTHORIZATION, key.bearer());
    // Attribution from config only (D5); the client's own values were never copied.
    for (name, value) in [
        ("http-referer", &upstream_config.referer),
        ("x-title", &upstream_config.title),
    ] {
        if let Some(value) = value.as_deref() {
            // Validated as printable ASCII at startup, so always a valid header value.
            if let Ok(value) = HeaderValue::from_str(value) {
                outgoing = outgoing.header(name, value);
            }
        }
    }

    if endpoint.reads_body {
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
        let Ok(parsed) = serde_json::from_slice::<Map<String, Value>>(&body) else {
            return ApiError::invalid_json().into_response();
        };
        if endpoint.checks_policy {
            // For the access log; clipped like every value echoed from the body.
            *requested_model = parsed
                .get("model")
                .and_then(Value::as_str)
                .map(|m| RequestedModel(crate::policy::clip(m)));
            // Plan choice 2: the parsed copy is checked; the bytes go upstream as sent.
            if let Err(refusal) = policy.check_body(&parsed) {
                let error = ApiError::from(&refusal);
                tracing::info!(
                    client = client_name,
                    code = error.code,
                    refused = refusal.name().as_str(),
                    "refused: request not allowed for client",
                );
                return error.into_response();
            }
        }
        outgoing = outgoing.header(CONTENT_TYPE, content_type).body(body);
    }

    // 8. Rate limit (D30): only a request that passed every other check takes a token.
    let rate = match state.limiter().take(client_name, std::time::Instant::now()) {
        Verdict::Allowed(rate) => rate,
        Verdict::Limited {
            state: rate,
            retry_after_s,
        } => {
            tracing::info!(client = client_name, retry_after_s, "refused: rate limit");
            let mut resp = ApiError::rate_limited(retry_after_s).into_response();
            resp.headers_mut()
                .insert(RETRY_AFTER, HeaderValue::from(retry_after_s));
            set_rate_headers(&mut resp, rate);
            return resp;
        }
    };

    // Dropping the timed-out future drops the upstream request.
    let sent = match tokio::time::timeout(state.timeouts().headers, outgoing.send()).await {
        Ok(sent) => sent,
        Err(_) => {
            tracing::warn!(
                limit_s = state.timeouts().headers.as_secs_f64(),
                "upstream sent no response headers in time"
            );
            return ApiError::upstream_timeout().into_response();
        }
    };
    let upstream = match sent {
        Ok(r) => r,
        Err(e) => {
            // The error names the URL (no credentials: config validation) but no headers.
            tracing::warn!(error = %e, "upstream request failed");
            return ApiError::upstream_unreachable().into_response();
        }
    };

    if endpoint.filters_models && upstream.status() == reqwest::StatusCode::OK {
        let body = idle_limited(upstream.bytes_stream(), state.timeouts().stream_idle);
        let filtered = match read_capped(body, MAX_MODELS_BYTES).await {
            Ok(bytes) => filter_models(&bytes, |id| policy.model_allowed(id).is_ok()),
            Err(e) => Err(e),
        };
        let mut resp = match filtered {
            Ok(json) => ([(CONTENT_TYPE, "application/json")], json).into_response(),
            Err(reason) => {
                // Never the body: it is the upstream's, and may be anything.
                tracing::warn!(reason, "upstream model list not usable");
                ApiError::upstream_invalid_response().into_response()
            }
        };
        set_rate_headers(&mut resp, rate);
        return resp;
    }

    let mut resp = Response::builder().status(upstream.status());
    if let Some(ct) = upstream.headers().get(CONTENT_TYPE) {
        resp = resp.header(CONTENT_TYPE, ct);
    }
    let body = idle_limited(upstream.bytes_stream(), state.timeouts().stream_idle);
    // The stream holds the snapshot it started with until it ends (D36: a removed
    // client's open stream runs to the end).
    let held = live.clone();
    let body = body.inspect(move |_| {
        let _held: &Arc<Live> = &held;
    });
    let mut resp = resp
        .body(Body::from_stream(body))
        .expect("status and content-type come from a valid response");
    set_rate_headers(&mut resp, rate);
    resp
}

/// `resp` with the [`RequestedModel`] extension, if there is one.
fn with_model(mut resp: Response, model: Option<RequestedModel>) -> Response {
    if let Some(model) = model {
        resp.extensions_mut().insert(model);
    }
    resp
}

/// `x-ratelimit-remaining` and `x-ratelimit-reset` from the limiter (D9). Upstream's
/// own are never copied.
pub fn set_rate_headers(resp: &mut Response, rate: ratelimit::State) {
    let headers = resp.headers_mut();
    headers.insert(X_RATELIMIT_REMAINING, HeaderValue::from(rate.remaining));
    headers.insert(X_RATELIMIT_RESET, HeaderValue::from(rate.reset_s));
}

/// The proxy's rate-limit headers (D9).
pub const X_RATELIMIT_REMAINING: HeaderName = HeaderName::from_static("x-ratelimit-remaining");
pub const X_RATELIMIT_RESET: HeaderName = HeaderName::from_static("x-ratelimit-reset");

/// Read `stream` whole, failing once it passes `cap` bytes.
async fn read_capped<S>(stream: S, cap: usize) -> Result<Vec<u8>, &'static str>
where
    S: Stream<Item = Result<Bytes, std::io::Error>>,
{
    let mut stream = std::pin::pin!(stream);
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| "body unreadable or idle too long")?;
        if out.len() + chunk.len() > cap {
            return Err("body over the size limit");
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// The model list in `body` (`{"data": [{"id": …}, …], …}`), with only the entries of
/// `data` whose `id` passes `allowed` (D32). Every other field, at the top and in each
/// kept entry, stays as it was, in its order. An entry without a string `id` is
/// dropped. Not an object with a `data` array → `Err` with the reason, for the log.
pub fn filter_models(body: &[u8], allowed: impl Fn(&str) -> bool) -> Result<Vec<u8>, &'static str> {
    let mut list: Map<String, Value> =
        serde_json::from_slice(body).map_err(|_| "not a JSON object")?;
    let Some(Value::Array(data)) = list.get_mut("data") else {
        return Err("no data array");
    };
    data.retain(|entry| {
        entry
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(&allowed)
    });
    Ok(serde_json::to_vec(&list).expect("a JSON value serializes"))
}

/// `stream`, but each item must arrive within `idle` of the previous one. Otherwise it
/// yields a `TimedOut` error and ends: hyper then aborts the connection, so the client
/// sees a truncated response (plan choice 3), and the upstream stream is dropped.
pub(crate) fn idle_limited<S, E>(
    stream: S,
    idle: Duration,
) -> impl Stream<Item = Result<Bytes, std::io::Error>>
where
    S: Stream<Item = Result<Bytes, E>> + Send + Unpin + 'static,
    E: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    futures_util::stream::unfold(Some(stream), move |state| async move {
        let mut stream = state?;
        match tokio::time::timeout(idle, stream.next()).await {
            Ok(Some(Ok(chunk))) => Some((Ok(chunk), Some(stream))),
            Ok(Some(Err(e))) => Some((Err(std::io::Error::other(e)), None)),
            Ok(None) => None,
            Err(_) => {
                tracing::warn!(limit_s = idle.as_secs_f64(), "upstream stream idle; cut");
                drop(stream);
                Some((
                    Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "upstream stream idle",
                    )),
                    None,
                ))
            }
        }
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    /// An error with a source, as reqwest reports a failed builder.
    #[derive(Debug)]
    struct Chain(&'static str, Option<Box<Chain>>);

    impl std::fmt::Display for Chain {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }

    impl std::error::Error for Chain {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            self.1.as_deref().map(|c| c as _)
        }
    }

    /// #46: what rustls-platform-verifier says on a system without certificates.
    #[test]
    fn no_ca_certificates_names_the_fix() {
        let e = Chain(
            "builder error",
            Some(Box::new(Chain(
                "No CA certificates were loaded from the system",
                None,
            ))),
        );
        assert_eq!(
            tls_setup_error(&e),
            "cannot set up TLS: no CA certificates were found on this system; install them \
             (Debian, Ubuntu: apt install ca-certificates)"
        );
    }

    #[test]
    fn another_tls_error_keeps_its_chain() {
        let e = Chain(
            "builder error",
            Some(Box::new(Chain("something else", None))),
        );
        assert_eq!(
            tls_setup_error(&e),
            "cannot set up TLS: builder error: something else"
        );
    }

    #[test]
    fn the_clients_build_on_this_system() {
        client(&Timeouts::default()).unwrap();
        crate::git::connect::client(Timeouts::default().connect).unwrap();
    }

    #[test]
    fn filter_models_keeps_allowed_entries_and_other_fields_in_order() {
        let body = br#"{"z":1,"data":[{"id":"a/x","name":"X","b":2,"a":1},{"id":"b/y"},{"name":"no id"},{"id":7}],"a":[true]}"#;
        let out = filter_models(body, |id| id.starts_with("a/")).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            r#"{"z":1,"data":[{"id":"a/x","name":"X","b":2,"a":1}],"a":[true]}"#
        );
    }

    #[test]
    fn filter_models_refuses_other_shapes() {
        for body in [&b"not json"[..], b"[]", b"{}", br#"{"data":{}}"#, b""] {
            assert!(filter_models(body, |_| true).is_err(), "{body:?}");
        }
    }

    #[test]
    fn default_timeouts_are_d24() {
        let t = Timeouts::default();
        assert_eq!(t.connect, Duration::from_secs(10));
        assert_eq!(t.headers, Duration::from_secs(600));
        assert_eq!(t.stream_idle, Duration::from_secs(120));
    }
}
