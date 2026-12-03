//! Shared test harness: build a config, start valet on an ephemeral port, and send raw
//! HTTP/1.1 requests whose every header (including `Host`) the test controls.

#![allow(dead_code)] // each test file uses a different part

use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use valet_proxy::config::{self, Config};
use valet_proxy::{AppState, key};

/// The upstream key used in every test. Distinctive, so leak checks can search for it.
pub const TEST_KEY: &str = "sk-or-v1-VALETTESTKEY-0123456789abcdef";

/// The test client's proxy token and its SHA-256 (`printf %s test | shasum -a 256`).
pub const TOKEN: &str = "test";
pub const TOKEN_SHA256: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

pub const WAOS: &str = "https://waos.computer";
pub const DEV: &str = "http://localhost:5173";

/// Builds a valid config as TOML text, so it goes through the same parse and
/// validation as a real one.
#[derive(Clone)]
pub struct ConfigBuilder {
    pub origins: Vec<String>,
    pub base_url: String,
    /// Extra raw TOML appended at the end (e.g. more `[[client]]` tables).
    pub extra: String,
}

impl Default for ConfigBuilder {
    fn default() -> Self {
        ConfigBuilder {
            origins: vec![WAOS.into(), DEV.into()],
            base_url: "https://openrouter.ai/api/v1".into(),
            extra: String::new(),
        }
    }
}

impl ConfigBuilder {
    pub fn build(&self, addr: SocketAddr) -> Config {
        let origins = self
            .origins
            .iter()
            .map(|o| format!("{o:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        let text = format!(
            r#"
[[listen]]
address = "{addr}"
hosts = ["{addr}"]

[upstream]
base_url = "{base_url}"
key_env = "VALET_TEST_KEY"

[cors]
origins = [{origins}]

[[client]]
name = "test"
token_sha256 = "{TOKEN_SHA256}"
{extra}"#,
            base_url = self.base_url,
            extra = self.extra,
        );
        let mut c = config::parse(&text).expect("test config parses");
        c.validate().expect("test config is valid");
        c
    }
}

/// A running valet on `127.0.0.1:<ephemeral>`.
pub struct TestValet {
    pub addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for TestValet {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub async fn spawn_valet(builder: &ConfigBuilder) -> TestValet {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let config = builder.build(addr);
    let key = key::load_with_env(&config.upstream, |_| Ok(TEST_KEY.to_owned())).unwrap();
    let app = valet_proxy::app(AppState::new(config, key));
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    TestValet { addr, task }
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

/// A parsed response: status, headers with lowercased names, raw body.
#[derive(Debug)]
pub struct Resp {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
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
    /// Send `req` on a fresh connection and read the whole response.
    pub async fn send(&self, req: Req) -> Resp {
        let mut stream = TcpStream::connect(self.addr).await.unwrap();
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
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.write_all(&req.body).await.unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.unwrap();
        parse_response(&raw)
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
