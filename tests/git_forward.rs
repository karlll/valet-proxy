//! M5 T5 (#40): git requests forwarded to a fake host and back, streamed both ways, with
//! D47's header lists and D24's limits. The fake host is `git.test:<port>` on loopback,
//! reached by `http:` through `git::connect::test_client`.

mod common;

use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::http::HeaderMap;
use axum::response::Response;
use common::*;
use futures_util::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use valet_proxy::upstream::Timeouts;

const MIB: u64 = 1024 * 1024;

/// What the fake host saw.
#[derive(Default)]
struct Seen {
    /// Each request's headers and body length, if the body was read.
    requests: Mutex<Vec<(String, HeaderMap, Option<u64>)>>,
    /// Bytes of the 256 MiB answer handed to hyper so far.
    produced: AtomicU64,
    /// Bytes of a request body read so far.
    consumed: AtomicU64,
    /// When a streamed answer was dropped, or a request body failed: the connection
    /// from valet was closed.
    closed: Mutex<Option<Instant>>,
}

struct FakeHost {
    port: u16,
    seen: Arc<Seen>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Sets `closed` when dropped: the stream it lives in went away.
struct OnDrop(Arc<Seen>);

impl Drop for OnDrop {
    fn drop(&mut self) {
        self.0.closed.lock().unwrap().get_or_insert(Instant::now());
    }
}

/// The fake host. Its behaviour is chosen by the first path segment:
/// `echo` reads the body and answers 200 with extra headers that must not pass back;
/// `auth` answers 401 with `WWW-Authenticate`; `big` streams 256 MiB; `sink` never reads
/// the body nor answers; `slow` streams a chunk every 100 ms forever; `stall` sends one
/// chunk and then nothing; `silent` never sends headers; `redirect` answers 302.
async fn spawn_host() -> FakeHost {
    let seen = Arc::new(Seen::default());
    let state = seen.clone();
    let handler = move |req: Request| {
        let seen = state.clone();
        async move {
            let (parts, body) = req.into_parts();
            let path = parts.uri.path().to_owned();
            let kind = path.split('/').nth(1).unwrap_or_default().to_owned();
            let record = |len| {
                seen.requests
                    .lock()
                    .unwrap()
                    .push((path.clone(), parts.headers.clone(), len));
            };
            let resp = Response::builder();
            match kind.as_str() {
                "echo" => {
                    let len = read_all(body, &seen).await;
                    record(len);
                    resp.status(200)
                        .header("content-type", "application/x-git-upload-pack-result")
                        .header("content-encoding", "identity")
                        .header("retry-after", "5")
                        .header("set-cookie", "session=1")
                        .header("x-github-request-id", "abc")
                        .header("cache-control", "no-cache")
                        .body(Body::from(format!("read {}", len.unwrap_or(0))))
                        .unwrap()
                }
                "auth" => {
                    record(None);
                    resp.status(401)
                        .header("www-authenticate", "Basic realm=\"GitHub\"")
                        .body(Body::from("login, please"))
                        .unwrap()
                }
                "big" => {
                    record(None);
                    let seen = seen.clone();
                    let chunk = Bytes::from(vec![b'x'; 64 * 1024]);
                    let stream =
                        futures_util::stream::iter(0..(256 * MIB / (64 * 1024))).map(move |_| {
                            seen.produced.fetch_add(64 * 1024, Ordering::Relaxed);
                            Ok::<_, std::io::Error>(chunk.clone())
                        });
                    resp.status(200).body(Body::from_stream(stream)).unwrap()
                }
                "sink" => {
                    record(None);
                    let _keep = body;
                    std::future::pending::<()>().await;
                    unreachable!()
                }
                "slow" | "slowread" => {
                    if kind == "slowread" {
                        let len = read_all(body, &seen).await;
                        record(len);
                    } else {
                        record(None);
                    }
                    let guard = OnDrop(seen.clone());
                    let stream = futures_util::stream::unfold(guard, |g| async move {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        Some((Ok::<_, std::io::Error>(Bytes::from_static(b"tick\n")), g))
                    });
                    resp.status(200).body(Body::from_stream(stream)).unwrap()
                }
                "stall" => {
                    record(None);
                    let first = futures_util::stream::once(async {
                        Ok::<_, std::io::Error>(Bytes::from_static(b"first"))
                    });
                    let stream = first.chain(futures_util::stream::pending());
                    resp.status(200).body(Body::from_stream(stream)).unwrap()
                }
                "silent" => {
                    record(None);
                    std::future::pending::<()>().await;
                    unreachable!()
                }
                "redirect" => {
                    record(None);
                    resp.status(302)
                        .header("location", "https://elsewhere.example/x")
                        .body(Body::empty())
                        .unwrap()
                }
                _ => resp.status(404).body(Body::empty()).unwrap(),
            }
        }
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = axum::Router::new().fallback(handler);
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    FakeHost { port, seen, task }
}

/// Read `body` to its end, counting it in `seen`; `None` if it failed (the connection
/// from valet closed), which is recorded too.
async fn read_all(body: Body, seen: &Seen) -> Option<u64> {
    let mut body = body.into_data_stream();
    let mut n = 0u64;
    while let Some(chunk) = body.next().await {
        match chunk {
            Ok(c) => {
                n += c.len() as u64;
                seen.consumed.fetch_add(c.len() as u64, Ordering::Relaxed);
            }
            Err(_) => {
                seen.closed.lock().unwrap().get_or_insert(Instant::now());
                return None;
            }
        }
    }
    Some(n)
}

/// A port with nothing listening on it.
async fn closed_port() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    l.local_addr().unwrap().port()
}

struct Setup {
    v: TestValet,
    host: FakeHost,
    /// `git.test:<port>`, as in the path and `[git].hosts`.
    name: String,
    /// `git.test:<closed port>`: listed, nothing listening.
    dead: String,
}

const SHORT: Timeouts = Timeouts {
    connect: Duration::from_secs(1),
    headers: Duration::from_secs(1),
    stream_idle: Duration::from_secs(1),
};

/// valet with the fake host listed, `test` allowed to push to all of it, and
/// `private.test` listed but resolving to 10.0.0.1.
async fn setup(timeouts: Timeouts) -> Setup {
    let host = spawn_host().await;
    let name = format!("git.test:{}", host.port);
    let dead = format!("git.test:{}", closed_port().await);
    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    let lookup = move |n: &str| match n {
        "git.test" => Ok(vec![loopback]),
        "private.test" => Ok(vec!["10.0.0.1".parse().unwrap()]),
        _ => Err(std::io::Error::other("unknown")),
    };
    let git =
        valet_proxy::git::connect::test_client(timeouts.connect, Arc::new(lookup), vec![loopback]);
    let builder = ConfigBuilder {
        git_hosts: vec![name.clone(), dead.clone(), "private.test".into()],
        client: format!(
            "models = [\"*\"]\ngit_push = [\"{name}/*\", \"{dead}/*\", \"private.test/*\"]"
        ),
        ..ConfigBuilder::default()
    };
    let v = spawn_valet_git(&builder, timeouts, git).await;
    Setup {
        v,
        host,
        name,
        dead,
    }
}

fn refs(host: &str, kind: &str) -> String {
    format!("/git/{host}/{kind}/r.git/info/refs?service=git-upload-pack")
}

fn rpc(host: &str, kind: &str, service: &str) -> String {
    format!("/git/{host}/{kind}/r.git/{service}")
}

fn git(req: Req) -> Req {
    req.header("X-Valet-Token", TOKEN)
}

#[tokio::test]
async fn exactly_the_listed_headers_go_to_the_host() {
    let s = setup(Timeouts::default()).await;
    let r =
        s.v.send(
            git(Req::post(
                &rpc(&s.name, "echo", "git-upload-pack"),
                "0032want\n0000",
            ))
            .header("Accept", "application/x-git-upload-pack-result")
            .header("Accept-Language", "en")
            .header("Authorization", "Basic dXNlcjp0b2tlbg==")
            .header("Content-Type", "application/x-git-upload-pack-request")
            .header("Content-Encoding", "identity")
            .header("Git-Protocol", "version=2")
            .header("User-Agent", "git/2.47.0")
            .header("Pragma", "no-cache")
            .header("Cookie", "a=b")
            .header("Referer", "https://waos.computer/")
            .header("X-Forwarded-For", "1.2.3.4")
            .header("X-Other", "x"),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.text(), "read 13");

    let seen = s.host.seen.requests.lock().unwrap();
    let (path, headers, len) = &seen[0];
    assert_eq!(path, "/echo/r.git/git-upload-pack");
    assert_eq!(*len, Some(13));
    let mut names: Vec<&str> = headers.keys().map(|n| n.as_str()).collect();
    names.sort();
    // No accept-encoding: valet asks for no compression, so bodies pass as sent.
    assert_eq!(
        names,
        [
            "accept",
            "accept-language",
            "authorization",
            "content-encoding",
            "content-length",
            "content-type",
            "git-protocol",
            "host",
            "user-agent"
        ],
        "{headers:?}"
    );
    assert_eq!(headers["authorization"], "Basic dXNlcjp0b2tlbg==");
    assert_eq!(headers["git-protocol"], "version=2");
    assert_eq!(headers["host"].to_str().unwrap(), s.name);
    let ua = headers["user-agent"].to_str().unwrap();
    assert!(ua.starts_with("git/") && ua.contains("valet/"), "{ua}");
    // A known length arrives as one (plan choice 5).
    assert_eq!(headers["content-length"], "13");
    for gone in ["x-valet-token", "origin", "cookie", "pragma", "referer"] {
        assert!(!headers.contains_key(gone), "{gone} reached the host");
    }
    drop(seen);

    // Back: only the listed headers.
    assert_eq!(
        r.header("content-type"),
        Some("application/x-git-upload-pack-result")
    );
    assert_eq!(r.header("content-encoding"), Some("identity"));
    assert_eq!(r.header("retry-after"), Some("5"));
    for gone in ["set-cookie", "x-github-request-id", "cache-control"] {
        assert!(r.header(gone).is_none(), "{gone} came back");
    }
}

#[tokio::test]
async fn a_body_without_a_length_goes_chunked() {
    let s = setup(Timeouts::default()).await;
    let path = rpc(&s.name, "echo", "git-receive-pack");
    let mut c = TcpStream::connect(s.v.addr).await.unwrap();
    c.write_all(
        format!(
            "POST {path} HTTP/1.1\r\nHost: {}\r\nX-Valet-Token: {TOKEN}\r\n\
             Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n0\r\n\r\n",
            s.v.addr
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    let mut out = Vec::new();
    c.read_to_end(&mut out).await.unwrap();
    let out = String::from_utf8_lossy(&out);
    assert!(out.starts_with("HTTP/1.1 200"), "{out}");
    let seen = s.host.seen.requests.lock().unwrap();
    let (_, headers, len) = &seen[0];
    assert_eq!(*len, Some(5));
    assert!(!headers.contains_key("content-length"), "{headers:?}");
    assert_eq!(headers["transfer-encoding"], "chunked");
}

#[tokio::test]
async fn the_hosts_401_comes_back_with_www_authenticate() {
    let s = setup(Timeouts::default()).await;
    let r =
        s.v.send(git(Req::get(&refs(&s.name, "auth"))).origin(WAOS))
            .await;
    // `test` is a local client; from WAOS it would be refused, so ask without Origin.
    assert_eq!(r.status, 403);
    let r = s.v.send(git(Req::get(&refs(&s.name, "auth")))).await;
    assert_eq!(r.status, 401, "{}", r.text());
    assert_eq!(r.header("www-authenticate"), Some("Basic realm=\"GitHub\""));
    assert_eq!(r.text(), "login, please");
}

/// Send `head` to valet and return the open connection.
async fn open(addr: SocketAddr, head: &str) -> TcpStream {
    let mut c = TcpStream::connect(addr).await.unwrap();
    c.write_all(head.as_bytes()).await.unwrap();
    c
}

fn get_head(v: &TestValet, path: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\nHost: {}\r\nX-Valet-Token: {TOKEN}\r\nConnection: close\r\n\r\n",
        v.addr
    )
}

fn post_head(v: &TestValet, path: &str, len: u64) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {}\r\nX-Valet-Token: {TOKEN}\r\n\
         Content-Type: application/x-git-receive-pack-request\r\n\
         Content-Length: {len}\r\nConnection: close\r\n\r\n",
        v.addr
    )
}

#[tokio::test]
async fn a_client_that_stops_reading_holds_back_the_host() {
    let s = setup(Timeouts::default()).await;
    let c = open(s.v.addr, &get_head(&s.v, &refs(&s.name, "big"))).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let produced = s.host.seen.produced.load(Ordering::Relaxed);
    assert!(produced > 0, "the answer never started");
    assert!(produced < 16 * MIB, "{} MiB written", produced / MIB);
    drop(c);
}

#[tokio::test]
async fn a_host_that_stops_reading_holds_back_the_client() {
    let s = setup(Timeouts::default()).await;
    let mut c = open(
        s.v.addr,
        &post_head(&s.v, &rpc(&s.name, "sink", "git-receive-pack"), 256 * MIB),
    )
    .await;
    let chunk = vec![b'0'; 64 * 1024];
    let mut written = 0u64;
    let until = tokio::time::Instant::now() + Duration::from_secs(2);
    while written < 256 * MIB {
        match tokio::time::timeout_at(until, c.write_all(&chunk)).await {
            Ok(Ok(())) => written += chunk.len() as u64,
            Ok(Err(e)) => panic!("{e}"),
            Err(_) => break,
        }
    }
    assert!(
        !s.host.seen.requests.lock().unwrap().is_empty(),
        "never reached the host"
    );
    assert!(written < 16 * MIB, "{} MiB accepted", written / MIB);
}

#[tokio::test]
async fn the_host_sees_the_close_when_the_client_leaves_during_the_answer() {
    let s = setup(Timeouts::default()).await;
    let mut c = open(s.v.addr, &get_head(&s.v, &refs(&s.name, "slow"))).await;
    let mut buf = [0u8; 1024];
    let n = c.read(&mut buf).await.unwrap();
    assert!(String::from_utf8_lossy(&buf[..n]).starts_with("HTTP/1.1 200"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(c);
    let left = Instant::now();
    closed_within(&s.host.seen, left, Duration::from_secs(1)).await;
}

#[tokio::test]
async fn the_host_sees_the_close_when_the_client_leaves_while_sending() {
    let s = setup(Timeouts::default()).await;
    let mut c = open(
        s.v.addr,
        &post_head(&s.v, &rpc(&s.name, "slowread", "git-receive-pack"), MIB),
    )
    .await;
    c.write_all(&[b'0'; 4096]).await.unwrap();
    // Wait until the host is reading the body, then leave half-way.
    let until = Instant::now() + Duration::from_secs(2);
    while s.host.seen.consumed.load(Ordering::Relaxed) == 0 {
        assert!(Instant::now() < until, "the body never reached the host");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    drop(c);
    let left = Instant::now();
    closed_within(&s.host.seen, left, Duration::from_secs(1)).await;
}

async fn closed_within(seen: &Seen, left: Instant, limit: Duration) {
    while Instant::now() < left + limit + Duration::from_millis(100) {
        if let Some(at) = *seen.closed.lock().unwrap() {
            let after = at.saturating_duration_since(left);
            assert!(after < limit, "closed {after:?} after the client left");
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the host never saw the connection close");
}

#[tokio::test]
async fn a_dead_host_is_502() {
    let s = setup(SHORT).await;
    let r = s.v.send(git(Req::get(&refs(&s.dead, "echo")))).await;
    assert_eq!(r.status, 502, "{}", r.text());
    assert_eq!(r.text(), format!("valet: cannot reach {}\n", s.dead));
    assert_eq!(r.header("content-type"), Some("text/plain; charset=utf-8"));
}

#[tokio::test]
async fn a_private_address_is_403() {
    let s = setup(SHORT).await;
    let r = s.v.send(git(Req::get(&refs("private.test", "echo")))).await;
    assert_eq!(r.status, 403, "{}", r.text());
    assert_eq!(r.text(), "valet: private.test has no public address\n");
}

#[tokio::test]
async fn no_headers_in_time_is_504() {
    let s = setup(SHORT).await;
    let started = Instant::now();
    let r = s.v.send(git(Req::get(&refs(&s.name, "silent")))).await;
    assert_eq!(r.status, 504, "{}", r.text());
    assert_eq!(
        r.text(),
        format!("valet: {} did not answer in time\n", s.name)
    );
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[tokio::test]
async fn an_idle_answer_is_cut() {
    let s = setup(SHORT).await;
    let mut c = open(s.v.addr, &get_head(&s.v, &refs(&s.name, "stall"))).await;
    let started = Instant::now();
    let mut out = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), c.read_to_end(&mut out)).await;
    assert!(read.is_ok(), "the answer was not cut");
    let out = String::from_utf8_lossy(&out);
    assert!(out.starts_with("HTTP/1.1 200"), "{out}");
    assert!(out.contains("first"), "{out}");
    // Cut, not ended: no last chunk.
    assert!(!out.ends_with("0\r\n\r\n"), "{out:?}");
    let took = started.elapsed();
    assert!(
        took >= Duration::from_millis(900) && took < Duration::from_secs(3),
        "{took:?}"
    );
}

#[tokio::test]
async fn an_idle_request_body_is_cut() {
    let s = setup(SHORT).await;
    let mut c = open(
        s.v.addr,
        &post_head(&s.v, &rpc(&s.name, "slowread", "git-receive-pack"), MIB),
    )
    .await;
    c.write_all(&[b'0'; 4096]).await.unwrap();
    let started = Instant::now();
    let mut out = Vec::new();
    let read = tokio::time::timeout(Duration::from_secs(5), c.read_to_end(&mut out)).await;
    assert!(read.is_ok(), "the request was not cut");
    let out = String::from_utf8_lossy(&out);
    assert!(out.starts_with("HTTP/1.1 504"), "{out}");
    assert!(
        out.ends_with(&format!("valet: {} did not answer in time\n", s.name)),
        "{out}"
    );
    assert!(started.elapsed() < Duration::from_secs(3));
    // And the host saw its request end.
    closed_within(&s.host.seen, started, Duration::from_secs(3)).await;
}

/// The header limit counts from the end of the body (plan choice 4).
#[tokio::test]
async fn a_body_slower_than_the_header_limit_is_not_cut() {
    let s = setup(SHORT).await;
    let pieces = 10u64;
    let mut c = open(
        s.v.addr,
        &post_head(
            &s.v,
            &rpc(&s.name, "echo", "git-receive-pack"),
            pieces * 100,
        ),
    )
    .await;
    let started = Instant::now();
    for _ in 0..pieces {
        c.write_all(&[b'0'; 100]).await.unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert!(started.elapsed() > SHORT.headers * 2);
    let mut out = Vec::new();
    c.read_to_end(&mut out).await.unwrap();
    let out = String::from_utf8_lossy(&out);
    assert!(out.starts_with("HTTP/1.1 200"), "{out}");
    // Streamed back, so chunked.
    assert!(out.contains("\r\nread 1000\r\n"), "{out}");
}

#[tokio::test]
async fn a_redirect_is_502_for_now() {
    let s = setup(SHORT).await;
    let r = s.v.send(git(Req::get(&refs(&s.name, "redirect")))).await;
    assert_eq!(r.status, 502, "{}", r.text());
    assert!(r.header("location").is_none());
}
