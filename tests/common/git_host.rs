//! A fake git host for the M5 tests: `git http-backend` behind an in-process server on
//! loopback, reached by valet's test client by `http:`. No test uses the internet.
//!
//! Repositories live under its root. Paths under `private/` need the host's login
//! (`Authorization: Basic`), else 401 with `WWW-Authenticate`. `old/<path>` answers 301
//! to `/<path>` with the same query: a repository moved within the host; `away/<path>`
//! answers 301 to `https://elsewhere.test/<path>`, another host; `silent/…` never
//! answers. Every request is recorded, head and body, for the leak checks.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::Request;
use axum::http::HeaderMap;
use axum::response::Response;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// One request as the host received it.
#[derive(Debug, Clone)]
pub struct HostRequest {
    pub method: String,
    /// Path and query.
    pub target: String,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl HostRequest {
    /// The head and body as text, for searching.
    pub fn text(&self) -> String {
        let mut s = format!("{} {}\n", self.method, self.target);
        for (n, v) in &self.headers {
            s += &format!("{n}: {}\n", String::from_utf8_lossy(v.as_bytes()));
        }
        s + &String::from_utf8_lossy(&self.body)
    }
}

pub struct GitHost {
    pub port: u16,
    pub root: PathBuf,
    requests: Arc<Mutex<Vec<HostRequest>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for GitHost {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl GitHost {
    pub fn requests(&self) -> Vec<HostRequest> {
        self.requests.lock().unwrap().clone()
    }
}

/// `Basic <base64(user:password)>`.
pub fn basic(user: &str, password: &str) -> String {
    format!("Basic {}", base64(format!("{user}:{password}").as_bytes()))
}

/// Standard base64 with padding.
pub fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Serve the repositories under `root`; `login` is `(user, password)` for `private/`.
pub async fn spawn_git_host(root: &Path, login: (&str, &str)) -> GitHost {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    let expected = basic(login.0, login.1);
    let project_root = root.to_owned();
    let handler = move |req: Request| {
        let seen = seen.clone();
        let expected = expected.clone();
        let root = project_root.clone();
        async move {
            let (parts, body) = req.into_parts();
            let body = axum::body::to_bytes(body, 64 * 1024 * 1024)
                .await
                .unwrap_or_default()
                .to_vec();
            let path = parts.uri.path().to_owned();
            let query = parts.uri.query().unwrap_or_default().to_owned();
            seen.lock().unwrap().push(HostRequest {
                method: parts.method.to_string(),
                target: parts.uri.to_string(),
                headers: parts.headers.clone(),
                body: body.clone(),
            });

            if let Some(rest) = path.strip_prefix("/old/") {
                let q = if query.is_empty() {
                    String::new()
                } else {
                    format!("?{query}")
                };
                return Response::builder()
                    .status(301)
                    .header("location", format!("/{rest}{q}"))
                    .body(Body::from("moved"))
                    .unwrap();
            }
            if let Some(rest) = path.strip_prefix("/away/") {
                return Response::builder()
                    .status(301)
                    .header("location", format!("https://elsewhere.test/{rest}?{query}"))
                    .body(Body::from("moved away"))
                    .unwrap();
            }
            if path.starts_with("/silent/") {
                std::future::pending::<()>().await;
            }
            let auth = parts
                .headers
                .get("authorization")
                .and_then(|v| v.to_str().ok());
            if path.starts_with("/private/") && auth != Some(expected.as_str()) {
                return Response::builder()
                    .status(401)
                    .header("www-authenticate", "Basic realm=\"fake git host\"")
                    .body(Body::from("login, please"))
                    .unwrap();
            }
            http_backend(&root, &parts.method, &path, &query, &parts.headers, body).await
        }
    };
    let app = axum::Router::new().fallback(handler);
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    GitHost {
        port,
        root: root.to_owned(),
        requests,
        task,
    }
}

/// One CGI call of `git http-backend`.
async fn http_backend(
    root: &Path,
    method: &axum::http::Method,
    path: &str,
    query: &str,
    headers: &HeaderMap,
    body: Vec<u8>,
) -> Response {
    let header = |n: &str| {
        headers
            .get(n)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned()
    };
    let mut child = tokio::process::Command::new("git")
        .arg("http-backend")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_PROJECT_ROOT", root)
        .env("GIT_HTTP_EXPORT_ALL", "1")
        // Set, so receive-pack is enabled.
        .env("REMOTE_USER", "u")
        .env("PATH_INFO", path)
        .env("QUERY_STRING", query)
        .env("REQUEST_METHOD", method.as_str())
        .env("CONTENT_TYPE", header("content-type"))
        .env("CONTENT_LENGTH", body.len().to_string())
        .env("HTTP_CONTENT_ENCODING", header("content-encoding"))
        .env("GIT_PROTOCOL", header("git-protocol"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("git http-backend runs");
    let mut stdin = child.stdin.take().unwrap();
    let writer = tokio::spawn(async move {
        let _ = stdin.write_all(&body).await;
    });
    let mut out = Vec::new();
    child
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut out)
        .await
        .unwrap();
    let _ = writer.await;
    let _ = child.wait().await;

    let end = out
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("CGI headers end");
    let head = String::from_utf8_lossy(&out[..end]).into_owned();
    let mut resp = Response::builder();
    let mut status = 200;
    for line in head.split("\r\n") {
        let (n, v) = line.split_once(':').unwrap();
        let v = v.trim();
        if n.eq_ignore_ascii_case("status") {
            status = v[..3].parse().unwrap();
        } else {
            resp = resp.header(n, v);
        }
    }
    resp.status(status)
        .body(Body::from(out[end + 4..].to_vec()))
        .unwrap()
}

/// Run `git` with `args` in `dir`, with `env`; panics unless it succeeds.
pub fn git_ok(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A bare repository at `root/<name>` with one commit on `main`, whose file `README`
/// holds `content`. Made on disk, not through any server.
pub fn bare_repo(root: &Path, name: &str, content: &str) -> PathBuf {
    let bare = root.join(name);
    std::fs::create_dir_all(&bare).unwrap();
    git_ok(&bare, &["init", "-q", "--bare", "-b", "main"]);
    let work = root.join(format!("{}.seed", name.replace('/', "_")));
    std::fs::create_dir_all(&work).unwrap();
    git_ok(&work, &["init", "-q", "-b", "main"]);
    std::fs::write(work.join("README"), content).unwrap();
    git_ok(&work, &["add", "README"]);
    git_ok(&work, &["commit", "-q", "-m", "first"]);
    git_ok(&work, &["push", "-q", bare.to_str().unwrap(), "main"]);
    std::fs::remove_dir_all(&work).unwrap();
    bare
}

/// A fresh, empty directory under the system's temp directory.
pub fn temp_dir(name: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "valet-{name}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
