//! Shared test harness: build a config, start valet on an ephemeral port, and send raw
//! HTTP/1.1 requests whose every header (including `Host`) the test controls.

#![allow(dead_code)] // each test file uses a different part

pub mod git_host;

use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use valet_proxy::config::{self, Config};
use valet_proxy::upstream::Timeouts;
use valet_proxy::{AppState, key};

/// The upstream key used in every test. Distinctive, so leak checks can search for it.
pub const TEST_KEY: &str = "sk-or-v1-VALETTESTKEY-0123456789abcdef";

/// The test client's proxy token and its SHA-256 (`printf %s test | shasum -a 256`).
pub const TOKEN: &str = "test";
pub const TOKEN_SHA256: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

/// The browser test client (F15): token, SHA-256, and origins `WAOS` and `DEV`. Tests
/// that send an `Origin` with a valid token use this one; `TOKEN`'s client lists no
/// origins, so it is a local program.
pub const BROWSER_TOKEN: &str = "browser";
pub const BROWSER_TOKEN_SHA256: &str =
    "d4c3e8a11256ab82a4fc72560eb4a2b0e87bad820c290dd9b03616de240aa6db";

/// A request body that passes the default policy (`models = ["*"]`, D34): chat and
/// Responses bodies must name a model.
pub const BODY: &str = r#"{"model":"test/model"}"#;

pub const WAOS: &str = "https://waos.computer";
pub const DEV: &str = "http://localhost:5173";

/// Builds a valid config as TOML text, so it goes through the same parse and
/// validation as a real one.
#[derive(Clone)]
pub struct ConfigBuilder {
    /// `Host` values accepted besides the listen address itself; `{port}` is replaced
    /// by the listener's port (e.g. `host.docker.internal:{port}`).
    pub extra_hosts: Vec<String>,
    pub origins: Vec<String>,
    pub base_url: String,
    /// The key source line in `[upstream]`; `key_env = "VALET_TEST_KEY"` by default,
    /// which [`spawn_valet`] answers with [`TEST_KEY`].
    pub key: String,
    /// Extra raw TOML lines in the `[upstream]` table (e.g. `title = "x"`).
    pub upstream_extra: String,
    /// The test client's lines after its name and hash: `models` (required) and any
    /// of `origins`, `extras`, `requests_per_minute`.
    pub client: String,
    /// The browser client's lines after its name and hash; `origins` and `models` by
    /// default.
    pub browser_client: String,
    /// Whether the config has `[upstream]`. Without it, `client` and `browser_client`
    /// must give git rights instead of models.
    pub inference: bool,
    /// `[git].hosts`; without any there is no `[git]`.
    pub git_hosts: Vec<String>,
    /// Extra raw TOML appended at the end (e.g. more `[[client]]` tables).
    pub extra: String,
}

impl Default for ConfigBuilder {
    fn default() -> Self {
        ConfigBuilder {
            extra_hosts: Vec::new(),
            origins: vec![WAOS.into(), DEV.into()],
            // Nothing listens on the discard port: a request that gets this far ends in
            // a quick 502, and no test ever reaches the real OpenRouter.
            base_url: "http://127.0.0.1:9/api/v1".into(),
            key: r#"key_env = "VALET_TEST_KEY""#.into(),
            upstream_extra: String::new(),
            client: "models = [\"*\"]".into(),
            browser_client: format!("origins = [{WAOS:?}, {DEV:?}]\nmodels = [\"*\"]"),
            inference: true,
            git_hosts: Vec::new(),
            extra: String::new(),
        }
    }
}

impl ConfigBuilder {
    pub fn build(&self, addr: SocketAddr) -> Config {
        let mut c = config::parse(&self.text(addr)).expect("test config parses");
        c.validate().expect("test config is valid");
        c
    }

    /// The config as TOML text, listening on `addr`, e.g. to write to a file.
    pub fn text(&self, addr: SocketAddr) -> String {
        let origins = self
            .origins
            .iter()
            .map(|o| format!("{o:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        let hosts = std::iter::once(addr.to_string())
            .chain(
                self.extra_hosts
                    .iter()
                    .map(|h| h.replace("{port}", &addr.port().to_string())),
            )
            .map(|h| format!("{h:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut services = String::new();
        if self.inference {
            services += &format!(
                "[upstream]\nbase_url = \"{}\"\n{}\n{}\n",
                self.base_url, self.key, self.upstream_extra
            );
        }
        if !self.git_hosts.is_empty() {
            services += &format!("[git]\nhosts = {:?}\n", self.git_hosts);
        }
        let text = format!(
            r#"
[[listen]]
address = "{addr}"
hosts = [{hosts}]

{services}
[cors]
origins = [{origins}]

[[client]]
name = "test"
token_sha256 = "{TOKEN_SHA256}"
{client}

[[client]]
name = "browser"
token_sha256 = "{BROWSER_TOKEN_SHA256}"
{browser_client}
{extra}"#,
            client = self.client,
            browser_client = self.browser_client,
            extra = self.extra,
        );
        text
    }
}

/// A running valet on `127.0.0.1:<ephemeral>`.
pub struct TestValet {
    pub addr: SocketAddr,
    /// The running valet's state, for [`TestValet::reload`].
    pub state: AppState,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for TestValet {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// `key` as the config's key; `None` without `[upstream]`.
fn test_key(config: &Config, key: &str) -> Option<key::UpstreamKey> {
    let upstream = config.upstream.as_ref()?;
    Some(key::load_with_env(upstream, |_| Ok(key.to_owned())).unwrap())
}

/// The config's `[[git.credential]]` tokens, read from their files.
pub fn test_credentials(config: &Config) -> valet_proxy::git::credential::Credentials {
    valet_proxy::git::credential::Credentials::load(config.git.as_ref()).unwrap()
}

pub async fn spawn_valet(builder: &ConfigBuilder) -> TestValet {
    spawn_valet_timeouts(builder, Timeouts::default()).await
}

/// A valet with the given upstream timeouts instead of D24's. Its git relay resolves no
/// name, so a git request that passes the checks ends in a quick 502 and no test ever
/// reaches a real git host.
pub async fn spawn_valet_timeouts(builder: &ConfigBuilder, timeouts: Timeouts) -> TestValet {
    let no_lookup: std::sync::Arc<dyn valet_proxy::git::connect::Lookup> =
        std::sync::Arc::new(|_: &str| Err(std::io::Error::other("no name lookup in tests")));
    let git = valet_proxy::git::connect::test_client(timeouts.connect, no_lookup, vec![]);
    spawn_valet_git(builder, timeouts, git).await
}

/// A valet whose git relay uses `git_client` (from `git::connect::test_client`) and
/// reaches hosts by `http:`.
pub async fn spawn_valet_git(
    builder: &ConfigBuilder,
    timeouts: Timeouts,
    git_client: reqwest::Client,
) -> TestValet {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let config = builder.build(addr);
    let key = test_key(&config, TEST_KEY);
    let credentials = test_credentials(&config);
    let state = AppState::new(config, key, credentials)
        .unwrap()
        .with_timeouts(timeouts)
        .with_git_test_client(git_client);
    let app = valet_proxy::app(state.clone());
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    TestValet { addr, state, task }
}

/// A raw HTTP/1.1 request. `Host` defaults to the valet's address unless the test sets
/// one; `Content-Length` is added for a body.
pub struct Req {
    pub method: &'static str,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Req {
    pub fn new(method: &'static str, path: &str) -> Self {
        Req {
            method,
            path: path.into(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }
    pub fn get(path: &str) -> Self {
        Self::new("GET", path)
    }
    pub fn post(path: &str, body: &str) -> Self {
        Self::new("POST", path).body(body)
    }
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
    pub fn origin(self, origin: &str) -> Self {
        self.header("Origin", origin)
    }
    pub fn bearer(self, token: &str) -> Self {
        self.header("Authorization", &format!("Bearer {token}"))
    }
    pub fn body(mut self, body: &str) -> Self {
        self.body = body.as_bytes().to_vec();
        self
    }
}

/// A parsed response: status, headers with lowercased names, body, and the raw bytes
/// as they came off the wire.
#[derive(Debug)]
pub struct Resp {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub raw: Vec<u8>,
}

impl Resp {
    /// The first value of a header, by case-insensitive name.
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }
    pub fn has_any_cors_header(&self) -> bool {
        self.headers
            .iter()
            .any(|(n, _)| n.starts_with("access-control-"))
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("not JSON ({e}): {}", self.text()))
    }
    /// `error.code` of a D21 error body.
    pub fn error_code(&self) -> String {
        self.json()["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }
}

impl TestValet {
    /// Reload the running valet with `builder`'s config (same address) and `key`, as a
    /// SIGHUP would after loading them.
    pub fn reload(&self, builder: &ConfigBuilder, key: &str) -> valet_proxy::Reloaded {
        let config = builder.build(self.addr);
        let key = test_key(&config, key);
        let credentials = test_credentials(&config);
        self.state.reload(config, key, credentials)
    }

    /// Send `req` on a fresh connection and read the whole response.
    pub async fn send(&self, req: Req) -> Resp {
        self.try_send(req, None).await.unwrap()
    }

    /// Like `send`, but with `body_delay` the body follows the head only after that
    /// pause, as from a slow client, and the response is read only after a second such
    /// pause. I/O errors are returned rather than panicking.
    pub async fn try_send(
        &self,
        req: Req,
        body_delay: Option<std::time::Duration>,
    ) -> std::io::Result<Resp> {
        let mut stream = TcpStream::connect(self.addr).await?;
        let mut head = format!("{} {} HTTP/1.1\r\n", req.method, req.path);
        if !req
            .headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case("host"))
        {
            head.push_str(&format!("Host: {}\r\n", self.addr));
        }
        for (n, v) in &req.headers {
            head.push_str(&format!("{n}: {v}\r\n"));
        }
        if !req.body.is_empty() || req.method == "POST" {
            head.push_str(&format!("Content-Length: {}\r\n", req.body.len()));
        }
        head.push_str("Connection: close\r\n\r\n");
        stream.write_all(head.as_bytes()).await?;
        if let Some(d) = body_delay {
            tokio::time::sleep(d).await;
        }
        // The server may already have answered and closed; the response may still be
        // readable, so a failed body write is not the end.
        let _ = stream.write_all(&req.body).await;
        if let Some(d) = body_delay {
            // Give a reset from the server time to arrive before reading.
            tokio::time::sleep(d).await;
        }
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await?;
        Ok(parse_response(&raw))
    }
}

fn parse_response(raw: &[u8]) -> Resp {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("response has a header block");
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse().ok())
        .expect("status line");
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let mut body = raw[split + 4..].to_vec();
    let chunked = headers
        .iter()
        .any(|(n, v)| n == "transfer-encoding" && v.eq_ignore_ascii_case("chunked"));
    if chunked {
        body = dechunk(&body);
    }
    Resp {
        status,
        headers,
        body,
        raw: raw.to_vec(),
    }
}

fn dechunk(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let Some(eol) = data.windows(2).position(|w| w == b"\r\n") else {
            return out;
        };
        let size_text = String::from_utf8_lossy(&data[..eol]);
        let size = usize::from_str_radix(size_text.split(';').next().unwrap().trim(), 16)
            .expect("chunk size");
        data = &data[eol + 2..];
        if size == 0 {
            return out;
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
}

/// Log lines valet wrote on this thread, captured at every level (`trace` and up).
///
/// One global subscriber is installed per test binary; it appends each line to a
/// buffer belonging to the thread that wrote it. Use with
/// `#[tokio::test(flavor = "current_thread")]`, so valet runs on the test's own thread
/// and the buffer holds exactly this test's lines. (A per-test `set_default`
/// subscriber is flaky when tests run in parallel: `tracing` caches whether a callsite
/// is enabled across threads.)
pub struct Logs(());

thread_local! {
    static THREAD_LOGS: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct ThreadWriter;

impl std::io::Write for ThreadWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        THREAD_LOGS.with(|b| b.borrow_mut().extend_from_slice(buf));
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Logs {
    /// Everything logged on this thread since [`capture_logs`].
    pub fn text(&self) -> String {
        THREAD_LOGS.with(|b| String::from_utf8_lossy(&b.borrow()).into_owned())
    }
}

/// Start capturing this thread's log lines (clearing earlier ones).
pub fn capture_logs() -> Logs {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("trace"))
            .with_ansi(false)
            .with_writer(|| ThreadWriter)
            .init();
    });
    THREAD_LOGS.with(|b| b.borrow_mut().clear());
    Logs(())
}

/// Like [`capture_logs`], but every event is written twice: once as a text line and
/// once as a JSON line, as `valet` writes them with `[log] format = "json"` (D31).
/// A test binary uses either this or [`capture_logs`], never both: the first one
/// called installs the global subscriber.
pub fn capture_logs_text_and_json() -> Logs {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        tracing_subscriber::registry()
            .with(tracing_subscriber::EnvFilter::new("trace"))
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(|| ThreadWriter),
            )
            .with(
                tracing_subscriber::fmt::layer()
                    .json()
                    .flatten_event(true)
                    .with_ansi(false)
                    .with_writer(|| ThreadWriter),
            )
            .init();
    });
    THREAD_LOGS.with(|b| b.borrow_mut().clear());
    Logs(())
}

// ---------------------------------------------------------------------------------
// The fake upstream (D20): an in-process axum server standing in for OpenRouter.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the fake upstream answers to `POST <base>/chat/completions`,
/// `POST <base>/responses` and `GET <base>/models`.
#[derive(Clone)]
pub enum Reply {
    /// A status and a JSON body.
    Json(u16, String),
    /// `n` SSE chunks, `interval` apart, then `data: [DONE]`.
    Sse { n: usize, interval: Duration },
    /// Response headers only after `0`, then a 200 with `{}`.
    Delay(Duration),
    /// `n` SSE chunks at once, then silence for `stall`, then `data: [DONE]`.
    SseStall { n: usize, stall: Duration },
}

/// One request as the fake upstream received it.
#[derive(Clone, Debug)]
pub struct Received {
    pub method: String,
    pub path: String,
    /// The query string, without `?`.
    pub query: Option<String>,
    /// Lowercased names.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Received {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Default)]
pub struct FakeState {
    pub received: Vec<Received>,
    /// When each SSE chunk was handed to the server, in order.
    pub chunk_sent_at: Vec<Instant>,
    /// Set when a stream was dropped before its last chunk: the client went away.
    pub disconnected_at: Option<Instant>,
    pub completed: bool,
}

pub struct FakeUpstream {
    pub addr: SocketAddr,
    pub state: Arc<Mutex<FakeState>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for FakeUpstream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeUpstream {
    /// The `base_url` valet should use: `http://<addr>/api/v1`.
    pub fn base_url(&self) -> String {
        format!("http://{}/api/v1", self.addr)
    }
    pub fn received(&self) -> Vec<Received> {
        self.state.lock().unwrap().received.clone()
    }
    /// Wait up to `limit` for the stream's client to disconnect.
    pub async fn wait_disconnect(&self, limit: Duration) -> Option<Instant> {
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline {
            if let Some(t) = self.state.lock().unwrap().disconnected_at {
                return Some(t);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        None
    }
}

/// Marks the stream as cut short if dropped before it finished.
struct StreamGuard {
    state: Arc<Mutex<FakeState>>,
    finished: bool,
}

impl Drop for StreamGuard {
    fn drop(&mut self) {
        let mut s = self.state.lock().unwrap();
        if self.finished {
            s.completed = true;
        } else {
            s.disconnected_at = Some(Instant::now());
        }
    }
}

pub async fn spawn_upstream(reply: Reply) -> FakeUpstream {
    use axum::body::{Body, Bytes};
    use axum::extract::Request;
    use axum::response::Response;

    let state = Arc::new(Mutex::new(FakeState::default()));
    let handler_state = state.clone();
    let handler = move |req: Request| {
        let state = handler_state.clone();
        let reply = reply.clone();
        async move {
            let (parts, body) = req.into_parts();
            let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            state.lock().unwrap().received.push(Received {
                method: parts.method.to_string(),
                path: parts.uri.path().to_owned(),
                query: parts.uri.query().map(str::to_owned),
                headers: parts
                    .headers
                    .iter()
                    .map(|(n, v)| (n.as_str().to_owned(), v.to_str().unwrap_or("").to_owned()))
                    .collect(),
                body: body.to_vec(),
            });
            match reply {
                Reply::Json(status, json) => Response::builder()
                    .status(status)
                    .header("content-type", "application/json")
                    .header("x-ratelimit-remaining", "0")
                    .header("set-cookie", "upstream=1")
                    .body(Body::from(json))
                    .unwrap(),
                Reply::Delay(d) => {
                    tokio::time::sleep(d).await;
                    Response::builder()
                        .status(200)
                        .header("content-type", "application/json")
                        .body(Body::from("{}"))
                        .unwrap()
                }
                Reply::Sse { .. } | Reply::SseStall { .. } => {
                    let (n, interval, stall) = match reply {
                        Reply::Sse { n, interval } => (n, interval, Duration::ZERO),
                        Reply::SseStall { n, stall } => (n, Duration::ZERO, stall),
                        _ => unreachable!(),
                    };
                    let guard = StreamGuard {
                        state: state.clone(),
                        finished: false,
                    };
                    let stream = futures_util::stream::unfold(
                        (0usize, guard),
                        move |(i, mut guard)| async move {
                            if i > n {
                                return None;
                            }
                            if i > 0 {
                                tokio::time::sleep(interval).await;
                            }
                            if i == n {
                                tokio::time::sleep(stall).await;
                            }
                            let chunk = if i == n {
                                guard.finished = true;
                                "data: [DONE]\n\n".to_owned()
                            } else {
                                format!(
                                    "data: {{\"choices\":[{{\"delta\":{{\"content\":\"chunk {i}\"}}}}]}}\n\n"
                                )
                            };
                            guard
                                .state
                                .lock()
                                .unwrap()
                                .chunk_sent_at
                                .push(Instant::now());
                            Some((Ok::<_, std::io::Error>(Bytes::from(chunk)), (i + 1, guard)))
                        },
                    );
                    Response::builder()
                        .status(200)
                        .header("content-type", "text/event-stream")
                        .body(Body::from_stream(stream))
                        .unwrap()
                }
            }
        }
    };
    let app = axum::Router::new()
        .route(
            "/api/v1/chat/completions",
            axum::routing::post(handler.clone()),
        )
        .route("/api/v1/responses", axum::routing::post(handler.clone()))
        .route("/api/v1/models", axum::routing::get(handler));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    FakeUpstream { addr, state, task }
}

/// A `/v1/models` answer as OpenRouter shapes it, listing `ids`. Each entry carries
/// extra fields (`name`, `pricing`, `context_length`), and the list a top-level field
/// besides `data`, so tests can check the filter leaves them alone. Use it with
/// `Reply::Json(200, …)`; for raw bytes, give `Reply::Json` any text.
pub fn models_list(ids: &[&str]) -> String {
    let data: Vec<serde_json::Value> = ids
        .iter()
        .map(|id| {
            serde_json::json!({
                "id": id,
                "name": format!("Model {id}"),
                "pricing": {"prompt": "0.000001", "completion": "0.000002"},
                "context_length": 200000,
            })
        })
        .collect();
    serde_json::json!({"data": data, "next": null}).to_string()
}

/// A valet whose upstream is `up`.
pub async fn spawn_valet_with(up: &FakeUpstream) -> TestValet {
    spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        ..ConfigBuilder::default()
    })
    .await
}

/// What `valet token new <name>` printed: the token, and the `[[client]]` block.
pub struct NewToken {
    pub token: String,
    pub block: String,
    pub stdout: String,
}

/// Run the real `valet token new <name>` and pick its output apart.
pub fn valet_token_new(name: &str) -> NewToken {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_valet"))
        .args(["token", "new", name])
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(0), "{stdout}");
    let token = stdout
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("valet_"))
        .unwrap_or_else(|| panic!("no token in:\n{stdout}"))
        .to_owned();
    let block = stdout[stdout.find("[[client]]").expect("a [[client]] block")..].to_owned();
    NewToken {
        token,
        block,
        stdout,
    }
}
