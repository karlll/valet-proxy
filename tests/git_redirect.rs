//! M5 T6 (#41): redirects from a git host (S14). A move of `info/refs` within the host
//! goes back to the client as a valet URL, which passes every check again when the client
//! follows it; any other redirect is a 502 that names the host but not the target's path
//! or query. The fake host is `git.test:<port>` on loopback, reached by `http:`.

mod common;

use std::net::IpAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::response::Response;
use common::*;
use tokio::net::TcpListener;
use valet_proxy::upstream::Timeouts;

struct FakeHost {
    port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The fake host. The first path segment picks the answer: `new` is the repository's
/// new place and answers 200; every other kind redirects, to the `Location` in
/// [`location`].
async fn spawn_host() -> FakeHost {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handler = move |req: Request| async move {
        let path = req.uri().path().to_owned();
        let query = req.uri().query().unwrap_or_default().to_owned();
        let kind = path.split('/').nth(1).unwrap_or_default().to_owned();
        if kind == "new" {
            return Response::builder()
                .status(200)
                .header(
                    "content-type",
                    "application/x-git-upload-pack-advertisement",
                )
                .body(Body::from(format!("here {path}?{query}")))
                .unwrap();
        }
        let (status, to) = location(&kind, port, &query);
        Response::builder()
            .status(status)
            .header("location", to)
            .body(Body::from("moved"))
            .unwrap()
    };
    let app = axum::Router::new().fallback(handler);
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    FakeHost { port, task }
}

/// Where each kind of repository redirects to; `query` is the request's.
fn location(kind: &str, port: u16, query: &str) -> (u16, String) {
    let refs = format!("new/r.git/info/refs?{query}");
    match kind {
        // Within the host: relative, absolute, and to a repository `test` may not read.
        "moved" => (301, format!("/{refs}")),
        "absolute" => (302, format!("http://git.test:{port}/{refs}")),
        "secret" => (301, format!("/private/r.git/info/refs?{query}")),
        // Refused.
        "elsewhere" => (301, format!("http://other.test:{port}/{refs}")),
        "port" => (
            301,
            format!("http://git.test:{}/{refs}", port.wrapping_add(1)),
        ),
        // The fake host is reached by http:, so https: is its other scheme; the unit
        // tests in `git::relay` check http: from a real https: host.
        "scheme" => (301, format!("https://git.test:{port}/{refs}")),
        "login" => (302, "/login?return_to=/secret/token".into()),
        "service" => (301, "/new/r.git/info/refs?service=git-receive-pack".into()),
        "post" => (307, "/new/r.git/git-upload-pack".into()),
        _ => (404, String::new()),
    }
}

struct Setup {
    v: TestValet,
    _host: FakeHost,
    /// `git.test:<port>`, as in the path and `[git].hosts`.
    name: String,
}

/// valet with the fake host listed, accepting `Host: host.docker.internal:<port>` too.
/// `test` may read every kind of repository but `private`.
async fn setup() -> Setup {
    let host = spawn_host().await;
    let name = format!("git.test:{}", host.port);
    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    let lookup = move |n: &str| match n {
        "git.test" | "other.test" => Ok(vec![loopback]),
        _ => Err(std::io::Error::other("unknown")),
    };
    let timeouts = Timeouts::default();
    let git =
        valet_proxy::git::connect::test_client(timeouts.connect, Arc::new(lookup), vec![loopback]);
    let kinds = [
        "new",
        "moved",
        "absolute",
        "secret",
        "elsewhere",
        "port",
        "scheme",
        "login",
        "service",
        "post",
    ];
    let read = kinds
        .iter()
        .map(|k| format!("\"{name}/{k}/*\""))
        .collect::<Vec<_>>()
        .join(", ");
    let builder = ConfigBuilder {
        extra_hosts: vec!["host.docker.internal:{port}".into()],
        git_hosts: vec![name.clone(), format!("other.test:{}", host.port)],
        client: format!("models = [\"*\"]\ngit_read = [{read}]"),
        ..ConfigBuilder::default()
    };
    let v = spawn_valet_git(&builder, timeouts, git).await;
    Setup {
        v,
        _host: host,
        name,
    }
}

fn refs(host: &str, kind: &str) -> String {
    format!("/git/{host}/{kind}/r.git/info/refs?service=git-upload-pack")
}

fn git(req: Req) -> Req {
    req.header("X-Valet-Token", TOKEN)
}

/// The path and query of a valet URL from `Location`, checked to point at `valet`.
fn on_valet<'a>(location: &'a str, valet: &str) -> &'a str {
    location
        .strip_prefix(&format!("http://{valet}"))
        .unwrap_or_else(|| panic!("{location} does not point to {valet}"))
}

#[tokio::test]
async fn a_move_within_the_host_comes_back_as_a_valet_url() {
    let s = setup().await;
    for kind in ["moved", "absolute"] {
        let r = s.v.send(git(Req::get(&refs(&s.name, kind)))).await;
        assert!(r.status == 301 || r.status == 302, "{kind}: {}", r.text());
        let location = r.header("location").expect("a Location");
        let path = on_valet(location, &s.v.addr.to_string());
        assert_eq!(path, refs(&s.name, "new"), "{kind}");
        assert!(
            r.body.is_empty(),
            "{kind}: the host's body is not passed on"
        );

        // The client follows it, and gets the repository from its new place.
        let followed = s.v.send(git(Req::get(path))).await;
        assert_eq!(followed.status, 200, "{kind}: {}", followed.text());
        assert_eq!(
            followed.text(),
            "here /new/r.git/info/refs?service=git-upload-pack"
        );
    }
}

#[tokio::test]
async fn the_location_uses_the_host_valet_was_called_as() {
    let s = setup().await;
    let docker = format!("host.docker.internal:{}", s.v.addr.port());
    let r =
        s.v.send(git(Req::get(&refs(&s.name, "moved"))).header("Host", &docker))
            .await;
    assert_eq!(r.status, 301, "{}", r.text());
    let location = r.header("location").unwrap();
    assert_eq!(location, format!("http://{docker}{}", refs(&s.name, "new")));
}

#[tokio::test]
async fn other_redirects_are_502_naming_only_the_host() {
    let s = setup().await;
    let port = s.name.rsplit_once(':').unwrap().1.parse::<u16>().unwrap();
    let cases = [
        (
            "elsewhere",
            format!(
                "{} redirects to another host, other.test:{port}; use that URL instead",
                s.name
            ),
        ),
        (
            "port",
            format!(
                "{} redirects to another host, git.test:{}; use that URL instead",
                s.name,
                port.wrapping_add(1)
            ),
        ),
        (
            "scheme",
            format!("{} redirects to https:, which valet does not use", s.name),
        ),
        (
            "login",
            format!(
                "{} redirects to a URL that is not this git request's",
                s.name
            ),
        ),
        (
            "service",
            format!(
                "{} redirects to a URL that is not this git request's",
                s.name
            ),
        ),
    ];
    for (kind, reason) in cases {
        let r = s.v.send(git(Req::get(&refs(&s.name, kind)))).await;
        assert_eq!(r.status, 502, "{kind}: {}", r.text());
        assert!(r.header("location").is_none(), "{kind}");
        assert_eq!(
            r.header("content-type"),
            Some("text/plain; charset=utf-8"),
            "{kind}"
        );
        assert_eq!(r.text(), format!("valet: {reason}\n"), "{kind}");
        for leak in ["new/r.git", "service=", "login", "secret", "token"] {
            assert!(!r.text().contains(leak), "{kind}: {leak} in {}", r.text());
        }
    }
}

#[tokio::test]
async fn a_redirected_post_is_502() {
    let s = setup().await;
    let path = format!("/git/{}/post/r.git/git-upload-pack", s.name);
    let r = s.v.send(git(Req::post(&path, "0000"))).await;
    assert_eq!(r.status, 502, "{}", r.text());
    assert!(r.header("location").is_none());
    assert_eq!(
        r.text(),
        format!(
            "valet: {} redirects a POST; valet passes on moves of info/refs only\n",
            s.name
        )
    );
}

#[tokio::test]
async fn a_move_to_a_repository_the_client_may_not_read_is_403() {
    let s = setup().await;
    let r = s.v.send(git(Req::get(&refs(&s.name, "secret")))).await;
    assert_eq!(r.status, 301, "{}", r.text());
    let path = on_valet(r.header("location").unwrap(), &s.v.addr.to_string()).to_owned();
    assert_eq!(path, refs(&s.name, "private"));

    let followed = s.v.send(git(Req::get(&path))).await;
    assert_eq!(followed.status, 403, "{}", followed.text());
    assert_eq!(
        followed.text(),
        format!("valet: test may not read {}/private/r.git\n", s.name)
    );
}
