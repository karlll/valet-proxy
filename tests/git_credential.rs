//! M6 T3 (#51): git hosts' tokens held by valet (D53–D56). The relay sends the chosen
//! credential's login, never the client's own for a client named in a credential, and
//! turns the host's 401 for such a client into a 502. The fake host is `git.test:<port>`
//! on loopback, reached by `http:`; its behaviour is chosen by the repository's owner:
//! `open/…` answers 200, `auth/…` 401 with `WWW-Authenticate`, `deny/…` 403 as GitHub
//! does for a deleted token.

mod common;

use std::net::IpAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::Request;
use axum::response::Response;
use common::*;
use tokio::net::TcpListener;
use valet_proxy::upstream::Timeouts;

/// The held token; `x-access-token:` + this, in base64, is what the host must see.
const HELD: &str = "held-token-for-tests-0001";
const HELD_BASIC: &str = "Basic eC1hY2Nlc3MtdG9rZW46aGVsZC10b2tlbi1mb3ItdGVzdHMtMDAwMQ==";
/// What a client sends as its own login.
const CLIENT_LOGIN: &str = "Basic Y2xpZW50OmxvZ2lu";

/// Each request's path and `Authorization`, if any.
type Seen = Arc<Mutex<Vec<(String, Option<String>)>>>;

struct Host {
    port: u16,
    seen: Seen,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Host {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn spawn_host() -> Host {
    let seen: Seen = Arc::default();
    let record = seen.clone();
    let handler = move |req: Request| {
        let record = record.clone();
        async move {
            let path = req.uri().path().to_owned();
            let auth = req
                .headers()
                .get("authorization")
                .map(|v| v.to_str().unwrap().to_owned());
            record.lock().unwrap().push((path.clone(), auth));
            match path.split('/').nth(1) {
                Some("open") => Response::builder()
                    .status(200)
                    .header(
                        "content-type",
                        "application/x-git-upload-pack-advertisement",
                    )
                    .body(Body::from("refs"))
                    .unwrap(),
                Some("auth") => Response::builder()
                    .status(401)
                    .header("www-authenticate", "Basic realm=\"GitHub\"")
                    .body(Body::from("login, please"))
                    .unwrap(),
                Some("deny") => Response::builder()
                    .status(403)
                    .header("content-type", "text/plain")
                    .body(Body::from("Write access to repository not granted.\n"))
                    .unwrap(),
                _ => Response::builder().status(404).body(Body::empty()).unwrap(),
            }
        }
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = axum::Router::new().fallback(handler);
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Host { port, seen, task }
}

struct Setup {
    v: TestValet,
    host: Host,
    name: String,
    dir: PathBuf,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Setup {
    /// The `Authorization` the host saw on its last request.
    fn last_login(&self) -> Option<String> {
        self.host.seen.lock().unwrap().last().unwrap().1.clone()
    }
}

/// `test` (local, no origin) may read all of the host and is named in credential
/// `held`, which covers `open/mine` and `auth/mine`. `browser` may read all of it too
/// and is named in no credential.
async fn setup(test: &str) -> Setup {
    let host = spawn_host().await;
    let name = format!("git.test:{}", host.port);
    let dir = std::env::temp_dir().join(format!("valet-git-cred-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let token_file = dir.join("held.token");
    std::fs::write(&token_file, format!("{HELD}\n")).unwrap();
    std::fs::set_permissions(&token_file, std::fs::Permissions::from_mode(0o600)).unwrap();

    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    let lookup = move |n: &str| match n {
        "git.test" => Ok(vec![loopback]),
        _ => Err(std::io::Error::other("unknown")),
    };
    let git = valet_proxy::git::connect::test_client(
        Timeouts::default().connect,
        Arc::new(lookup),
        vec![loopback],
    );
    let builder = ConfigBuilder {
        git_hosts: vec![name.clone()],
        client: format!("models = [\"*\"]\ngit_read = [\"{name}/*\"]"),
        browser_client: format!(
            "origins = [{WAOS:?}]\nmodels = [\"*\"]\ngit_read = [\"{name}/*\"]"
        ),
        extra: format!(
            "\n[[git.credential]]\nname = \"held\"\nrepos = [\"{name}/open/mine\", \"{name}/auth/mine\", \"{name}/deny/mine\"]\n\
             clients = [\"test\"]\ntoken_file = \"{}\"\n",
            token_file.display()
        ),
        ..ConfigBuilder::default()
    };
    let v = spawn_valet_git(&builder, Timeouts::default(), git).await;
    Setup { v, host, name, dir }
}

fn refs(host: &str, repo: &str) -> String {
    format!("/git/{host}/{repo}.git/info/refs?service=git-upload-pack")
}

/// `test`'s request, with its own login.
fn as_test(path: &str) -> Req {
    Req::get(path)
        .header("X-Valet-Token", TOKEN)
        .header("Authorization", CLIENT_LOGIN)
}

/// `browser`'s request from waos, with its own login.
fn as_browser(path: &str) -> Req {
    Req::get(path)
        .header("X-Valet-Token", BROWSER_TOKEN)
        .header("Authorization", CLIENT_LOGIN)
        .origin(WAOS)
}

#[tokio::test]
async fn the_held_login_replaces_the_clients() {
    let s = setup("held").await;
    let r = s.v.send(as_test(&refs(&s.name, "open/mine"))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(s.last_login().as_deref(), Some(HELD_BASIC));
}

/// D54, D55: `test` may read every repository on the host, but the token covers only
/// `open/mine`; elsewhere the host gets no login at all, not even the client's own.
#[tokio::test]
async fn a_broad_read_right_does_not_widen_the_token() {
    let s = setup("broad").await;
    let r = s.v.send(as_test(&refs(&s.name, "open/other"))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(s.last_login(), None);
}

/// A client named in no credential keeps M5's pass-through (D47).
#[tokio::test]
async fn a_client_in_no_credential_sends_its_own_login() {
    let s = setup("own").await;
    let r = s.v.send(as_browser(&refs(&s.name, "open/mine"))).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(s.last_login().as_deref(), Some(CLIENT_LOGIN));
}

/// D56: the host refuses the held login: 502, naming the credential, and no
/// `WWW-Authenticate`, so git does not ask for a login.
#[tokio::test]
async fn a_refused_held_login_is_502() {
    let logs = capture_logs();
    let s = setup("refused").await;
    let r = s.v.send(as_test(&refs(&s.name, "auth/mine"))).await;
    assert_eq!(r.status, 502, "{}", r.text());
    assert_eq!(
        r.text(),
        format!(
            "valet: {} refused the login of credential held; check its token_file\n",
            s.name
        )
    );
    assert!(r.header("www-authenticate").is_none());
    assert_eq!(s.last_login().as_deref(), Some(HELD_BASIC));
    let text = logs.text();
    assert!(!text.contains(HELD), "the token in the log:\n{text}");
    assert!(
        !text.contains(&HELD_BASIC[6..]),
        "the login in the log:\n{text}"
    );
}

/// D55, D56: no credential covers the repository for a named client, and the host wants
/// a login.
#[tokio::test]
async fn no_covering_credential_and_a_401_is_502() {
    let s = setup("nologin").await;
    let r = s.v.send(as_test(&refs(&s.name, "auth/other"))).await;
    assert_eq!(r.status, 502, "{}", r.text());
    assert_eq!(
        r.text(),
        format!(
            "valet: {} wants a login for auth/other.git, and no [[git.credential]] covers it for this client\n",
            s.name
        )
    );
    assert!(r.header("www-authenticate").is_none());
    assert_eq!(s.last_login(), None);
}

/// For a client named in no credential, the host's 401 passes as in M5 (D48).
#[tokio::test]
async fn a_401_for_a_client_in_no_credential_passes() {
    let s = setup("pass401").await;
    let r = s.v.send(as_browser(&refs(&s.name, "auth/mine"))).await;
    assert_eq!(r.status, 401, "{}", r.text());
    assert_eq!(r.header("www-authenticate"), Some("Basic realm=\"GitHub\""));
}

/// The access log names the credential whose login was sent, and `-` otherwise.
#[tokio::test(flavor = "current_thread")]
async fn the_access_log_names_the_credential() {
    let logs = capture_logs();
    let s = setup("log").await;
    let held = refs(&s.name, "open/mine");
    let other = refs(&s.name, "open/other");
    assert_eq!(s.v.send(as_test(&held)).await.status, 200);
    assert_eq!(s.v.send(as_test(&other)).await.status, 200);
    let text = logs.text();
    let line = |repo: &str| {
        text.lines()
            .find(|l| l.contains("pipeline: request ") && l.contains(repo))
            .unwrap_or_else(|| panic!("no access line for {repo} in:\n{text}"))
            .to_owned()
    };
    assert!(
        line("open/mine").contains("credential=\"held\""),
        "{}",
        line("open/mine")
    );
    assert!(
        line("open/other").contains("credential=\"-\""),
        "{}",
        line("open/other")
    );
}

/// #55: GitHub answers a deleted token with 403, which passes unchanged (D56 is for 401);
/// the log names the credential, and only for a held login.
#[tokio::test(flavor = "current_thread")]
async fn a_403_for_a_held_login_passes_and_is_logged() {
    let logs = capture_logs();
    let s = setup("deny").await;
    let r = s.v.send(as_test(&refs(&s.name, "deny/mine"))).await;
    assert_eq!(r.status, 403, "{}", r.text());
    assert_eq!(r.text(), "Write access to repository not granted.\n");
    assert_eq!(s.last_login().as_deref(), Some(HELD_BASIC));
    let r = s.v.send(as_browser(&refs(&s.name, "deny/mine"))).await;
    assert_eq!(r.status, 403, "{}", r.text());
    let text = logs.text();
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("forbade a request with the held login"))
        .collect();
    assert_eq!(lines.len(), 1, "{text}");
    assert!(lines[0].contains("credential=\"held\""), "{}", lines[0]);
    assert!(
        !text.contains(HELD) && !text.contains(&HELD_BASIC[6..]),
        "{text}"
    );
}
