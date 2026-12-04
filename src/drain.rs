//! Reading and discarding a request body that valet refused without reading (#15).
//!
//! A refusal before the body check (421, 403, 404, 401) answers without reading the
//! body. If valet then closes the connection while body bytes are still unread, or
//! arrive after it closed, the kernel sends a TCP reset instead of a normal close, and
//! the client can lose the response already on its way: a browser or SDK sees a network
//! error instead of a readable 401. hyper drains only what has already arrived.
//!
//! [`drain_unread`] wraps every request body so it can tell whether anything read it.
//! When the response is ready and nothing did, it reads and discards up to
//! [`DRAIN_LIMIT`] bytes for at most [`DRAIN_TIME`] before answering. The bytes are
//! dropped: never parsed, forwarded or logged. A body declared larger than the limit is
//! not drained at all; that connection may still end in a reset.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;
use http_body::{Body as HttpBody, Frame, SizeHint};
use http_body_util::BodyExt;

/// The most body bytes read and discarded after a refusal.
pub const DRAIN_LIMIT: u64 = 64 * 1024;
/// The longest a refusal waits for the body to arrive.
pub const DRAIN_TIME: Duration = Duration::from_secs(1);

/// The request body, shared between the request (which the handler may read) and
/// [`drain_unread`] (which gets it back if the handler did not).
struct Shared {
    body: Mutex<Option<Body>>,
    read: AtomicBool,
}

/// The body handed down the pipeline. Reading it marks it read.
struct Tracked(Arc<Shared>);

impl HttpBody for Tracked {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        self.0.read.store(true, Ordering::Relaxed);
        match self.0.body.lock().unwrap().as_mut() {
            Some(body) => Pin::new(body).poll_frame(cx),
            None => Poll::Ready(None),
        }
    }

    fn is_end_stream(&self) -> bool {
        self.0
            .body
            .lock()
            .unwrap()
            .as_ref()
            .is_none_or(HttpBody::is_end_stream)
    }

    fn size_hint(&self) -> SizeHint {
        self.0
            .body
            .lock()
            .unwrap()
            .as_ref()
            .map_or_else(|| SizeHint::with_exact(0), HttpBody::size_hint)
    }
}

/// Layer: pass the request on with a [`Tracked`] body; if the response came back and
/// nothing read the body, drain it (bounded) before answering.
pub async fn drain_unread(req: Request, next: Next) -> Response {
    let (parts, body) = req.into_parts();
    if body.is_end_stream() {
        return next.run(Request::from_parts(parts, body)).await;
    }
    let shared = Arc::new(Shared {
        body: Mutex::new(Some(body)),
        read: AtomicBool::new(false),
    });
    let req = Request::from_parts(parts, Body::new(Tracked(shared.clone())));
    let resp = next.run(req).await;
    if !shared.read.load(Ordering::Relaxed) {
        let body = shared.body.lock().unwrap().take();
        if let Some(body) = body {
            drain(body).await;
        }
    }
    resp
}

/// Read and drop up to [`DRAIN_LIMIT`] bytes within [`DRAIN_TIME`]. Returns the number
/// of bytes read.
async fn drain(mut body: Body) -> u64 {
    if body.size_hint().lower() > DRAIN_LIMIT {
        return 0;
    }
    let mut seen = 0u64;
    let _ = tokio::time::timeout(DRAIN_TIME, async {
        while let Some(Ok(frame)) = body.frame().await {
            if let Some(data) = frame.data_ref() {
                seen += data.len() as u64;
                if seen >= DRAIN_LIMIT {
                    break;
                }
            }
        }
    })
    .await;
    tracing::debug!(bytes = seen, "drained an unread request body");
    seen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn drains_a_small_body() {
        assert_eq!(drain(Body::from(vec![b'a'; 1000])).await, 1000);
    }

    #[tokio::test]
    async fn stops_at_the_limit() {
        let chunks = (0..100).map(|_| Ok::<_, std::io::Error>(Bytes::from(vec![b'a'; 4096])));
        let body = Body::from_stream(futures_util::stream::iter(chunks));
        let n = drain(body).await;
        assert!((DRAIN_LIMIT..DRAIN_LIMIT + 4096).contains(&n), "{n}");
    }

    #[tokio::test]
    async fn skips_a_body_declared_too_large() {
        assert_eq!(drain(Body::from(vec![b'a'; 100 * 1024])).await, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn gives_up_after_the_time_limit() {
        let body =
            Body::from_stream(futures_util::stream::pending::<Result<Bytes, std::io::Error>>());
        assert_eq!(drain(body).await, 0);
    }
}
