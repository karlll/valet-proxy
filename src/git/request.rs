//! Which requests are git's (D43): the path, method and query of git's smart HTTP
//! protocol under `/git/<host>/<repository path>`, and the upstream URL built from them.
//!
//! The path is the one in the request line, not decoded (plan choice 2), and only
//! characters that a URL path carries unchanged are accepted, so that what is checked
//! is what is sent.

use axum::http::Method;
use url::Url;

/// The prefix of every git path.
pub const PREFIX: &str = "/git/";

/// Which side of git's protocol: fetch or push.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    /// `git-upload-pack`: clone and fetch. Needs `git_read` or `git_push`.
    UploadPack,
    /// `git-receive-pack`: push. Needs `git_push`.
    ReceivePack,
}

impl Service {
    /// The name git uses, in the query and in the `POST` path.
    pub fn name(self) -> &'static str {
        match self {
            Service::UploadPack => "git-upload-pack",
            Service::ReceivePack => "git-receive-pack",
        }
    }

    fn from_name(name: &str) -> Option<Service> {
        match name {
            "git-upload-pack" => Some(Service::UploadPack),
            "git-receive-pack" => Some(Service::ReceivePack),
            _ => None,
        }
    }
}

/// Which of the endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    /// `GET …/info/refs?service=<service>`: the ref advertisement.
    InfoRefs,
    /// `POST …/<service>`: the exchange itself.
    Rpc,
}

/// A request that has the shape of one of git's smart HTTP endpoints. Borrowed from
/// the request line: nothing is decoded or rewritten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GitRequest<'a> {
    /// Lower case, `name` or `name:port`. Not yet compared with `[git].hosts`.
    pub host: &'a str,
    /// The repository path as sent, e.g. `karlll/scratch.git`.
    pub repo: &'a str,
    pub service: Service,
    pub endpoint: Endpoint,
}

/// `None` unless method, path and query are exactly one of:
///
/// ```text
/// GET  /git/<host>/<repo>/info/refs?service=git-upload-pack | git-receive-pack
/// POST /git/<host>/<repo>/git-upload-pack | git-receive-pack        (no query)
/// ```
///
/// Refused besides: an empty, `.` or `..` segment; any character outside RFC 3986's
/// `pchar` without percent-encoding (so `%`, `\`, `?`, `#`, spaces and anything not
/// printable ASCII); a host that is not lower-case `name` or `name:port`.
pub fn parse<'a>(method: &Method, path: &'a str, query: Option<&str>) -> Option<GitRequest<'a>> {
    let rest = path.strip_prefix(PREFIX)?;
    let (host, rest) = rest.split_once('/')?;
    if !is_host(host) {
        return None;
    }

    let (repo, service, endpoint) = if *method == Method::GET {
        let repo = rest.strip_suffix("/info/refs")?;
        let service = Service::from_name(query?.strip_prefix("service=")?)?;
        (repo, service, Endpoint::InfoRefs)
    } else if *method == Method::POST {
        if query.is_some() {
            return None;
        }
        let (repo, name) = rest.rsplit_once('/')?;
        (repo, Service::from_name(name)?, Endpoint::Rpc)
    } else {
        return None;
    };

    if !repo.split('/').all(is_segment) {
        return None;
    }
    Some(GitRequest {
        host,
        repo,
        service,
        endpoint,
    })
}

impl GitRequest<'_> {
    /// The URL on the host: always `https:` (D43), the path as sent.
    pub fn upstream_url(&self) -> Url {
        let tail = match self.endpoint {
            Endpoint::InfoRefs => format!("info/refs?service={}", self.service.name()),
            Endpoint::Rpc => self.service.name().to_owned(),
        };
        Url::parse(&format!("https://{}/{}/{}", self.host, self.repo, tail))
            .expect("parse admits only a valid host and URL path characters")
    }

    /// The repository without a trailing `.git`, as rights compare it (D44).
    pub fn repo_name(&self) -> &str {
        self.repo.strip_suffix(".git").unwrap_or(self.repo)
    }
}

/// `name` or `name:port`, lower case: the only shape a `[git].hosts` entry can have.
fn is_host(h: &str) -> bool {
    let (name, port) = match h.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (h, None),
    };
    !name.is_empty()
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.'))
        && port.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// A repository path segment: not empty, `.` or `..`, and only `pchar` characters that
/// need no percent-encoding, which a URL path keeps as they are.
fn is_segment(s: &str) -> bool {
    !matches!(s, "" | "." | "..")
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'-' | b'.'
                        | b'_'
                        | b'~'
                        | b'!'
                        | b'$'
                        | b'&'
                        | b'\''
                        | b'('
                        | b')'
                        | b'*'
                        | b'+'
                        | b','
                        | b';'
                        | b'='
                        | b':'
                        | b'@'
                )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: Option<&str> = Some("service=git-upload-pack");
    const RECV: Option<&str> = Some("service=git-receive-pack");

    fn get<'a>(path: &'a str, query: Option<&str>) -> Option<GitRequest<'a>> {
        parse(&Method::GET, path, query)
    }

    fn post(path: &str) -> Option<GitRequest<'_>> {
        parse(&Method::POST, path, None)
    }

    #[test]
    fn the_four_accepted_forms() {
        let r = get("/git/github.com/karlll/scratch.git/info/refs", UP).unwrap();
        assert_eq!(
            r,
            GitRequest {
                host: "github.com",
                repo: "karlll/scratch.git",
                service: Service::UploadPack,
                endpoint: Endpoint::InfoRefs,
            }
        );
        let r = get("/git/github.com/karlll/scratch/info/refs", RECV).unwrap();
        assert_eq!(
            (r.repo, r.service, r.endpoint),
            ("karlll/scratch", Service::ReceivePack, Endpoint::InfoRefs)
        );
        let r = post("/git/github.com/karlll/scratch.git/git-upload-pack").unwrap();
        assert_eq!(
            (r.repo, r.service, r.endpoint),
            ("karlll/scratch.git", Service::UploadPack, Endpoint::Rpc)
        );
        let r = post("/git/codeberg.org:8443/a/b/c/git-receive-pack").unwrap();
        assert_eq!(
            (r.host, r.repo, r.service, r.endpoint),
            (
                "codeberg.org:8443",
                "a/b/c",
                Service::ReceivePack,
                Endpoint::Rpc
            )
        );
    }

    #[test]
    fn bad_segments_are_refused() {
        for path in [
            "/git/github.com/a/../b/info/refs",
            "/git/github.com/../info/refs",
            "/git/github.com/a/./b/info/refs",
            "/git/github.com/./info/refs",
            "/git/github.com/a//b/info/refs",
            "/git/github.com//a/info/refs",
            "/git/github.com/a/b//info/refs",
            "/git/github.com/info/refs",
            "/git/github.com/a/%2e%2e/b/info/refs",
            "/git/github.com/a/%2E/info/refs",
            "/git/github.com/a%2fb/info/refs",
            "/git/github.com/a%2Fb/info/refs",
            "/git/github.com/a\\b/info/refs",
            "/git/github.com/a\\..\\b/info/refs",
            "/git/github.com/a b/info/refs",
            "/git/github.com/a#b/info/refs",
            "/git/github.com/a?b/info/refs",
            "/git/github.com/a\"b/info/refs",
            "/git/github.com/a<b>/info/refs",
            "/git/github.com/a`b/info/refs",
            "/git/github.com/a{b}/info/refs",
            "/git/github.com/a\tb/info/refs",
            "/git/github.com/å/info/refs",
        ] {
            assert_eq!(get(path, UP), None, "{path}");
        }
    }

    #[test]
    fn bad_hosts_are_refused() {
        for path in [
            "/git/GitHub.com/a/b/info/refs",
            "/git/github.COM/a/b/info/refs",
            "/git//a/b/info/refs",
            "/git/user@github.com/a/b/info/refs",
            "/git/github.com:/a/b/info/refs",
            "/git/github.com:x/a/b/info/refs",
            "/git/github.com:1:2/a/b/info/refs",
            "/git/[::1]/a/b/info/refs",
            "/git/github%2ecom/a/b/info/refs",
            "/git/github.com\\evil.com/a/b/info/refs",
        ] {
            assert_eq!(get(path, UP), None, "{path}");
        }
    }

    #[test]
    fn only_the_exact_queries() {
        let path = "/git/github.com/a/b/info/refs";
        for q in [
            None,
            Some(""),
            Some("service=git-upload-archive"),
            Some("service=Git-Upload-Pack"),
            Some("service="),
            Some("x=1"),
            Some("service=git-upload-pack&x=1"),
            Some("x=1&service=git-upload-pack"),
            Some("service=git-upload-pack&service=git-receive-pack"),
            Some("service=git%2dupload-pack"),
        ] {
            assert_eq!(get(path, q), None, "{q:?}");
        }
    }

    #[test]
    fn only_get_and_post() {
        let path = "/git/github.com/a/b/info/refs";
        for m in [Method::HEAD, Method::PUT, Method::DELETE, Method::OPTIONS] {
            assert_eq!(parse(&m, path, UP), None, "{m}");
        }
        // The endpoints don't swap methods.
        assert_eq!(parse(&Method::POST, path, None), None);
        assert_eq!(get("/git/github.com/a/b/git-upload-pack", None), None);
        assert_eq!(get("/git/github.com/a/b/git-upload-pack", UP), None);
    }

    #[test]
    fn a_post_with_a_query_is_refused() {
        for q in [UP, Some(""), Some("x=1")] {
            assert_eq!(
                parse(&Method::POST, "/git/github.com/a/b/git-upload-pack", q),
                None,
                "{q:?}"
            );
        }
    }

    #[test]
    fn the_dumb_protocol_is_refused() {
        assert_eq!(get("/git/github.com/a/b/info/refs", None), None);
        for path in [
            "/git/github.com/a/b/objects/info/packs",
            "/git/github.com/a/b/objects/ab/cdef0123",
            "/git/github.com/a/b/objects/pack/pack-1.pack",
            "/git/github.com/a/b/HEAD",
            "/git/github.com/a/b/info/refs/",
            "/git/github.com/a/b/git-upload-archive",
        ] {
            assert_eq!(get(path, None), None, "{path}");
            assert_eq!(get(path, UP), None, "{path}");
            assert_eq!(post(path), None, "{path}");
        }
    }

    #[test]
    fn outside_git_is_refused() {
        for path in [
            "/v1/chat/completions",
            "/git",
            "/git/",
            "/gitx/github.com/a/info/refs",
        ] {
            assert_eq!(get(path, UP), None, "{path}");
        }
    }

    #[test]
    fn the_upstream_url_keeps_host_and_path() {
        for (method, path, query) in [
            (
                Method::GET,
                "/git/github.com/karlll/scratch.git/info/refs",
                UP,
            ),
            (
                Method::GET,
                "/git/github.com/karlll/scratch/info/refs",
                RECV,
            ),
            (
                Method::POST,
                "/git/github.com/karlll/scratch.git/git-upload-pack",
                None,
            ),
            (
                Method::POST,
                "/git/gitlab.example:8443/g/sub/p/git-receive-pack",
                None,
            ),
            (
                Method::POST,
                "/git/github.com/a-b_c.d~e/!$&'()*+,;=:@/git-upload-pack",
                None,
            ),
        ] {
            let r = parse(&method, path, query).unwrap();
            let url = r.upstream_url();
            let again = Url::parse(url.as_str()).unwrap();
            assert_eq!(again.scheme(), "https");
            let (name, port) = r.host.split_once(':').unwrap_or((r.host, ""));
            assert_eq!(again.host_str(), Some(name), "{path}");
            assert_eq!(
                again.port().map(|p| p.to_string()).unwrap_or_default(),
                port,
                "{path}"
            );
            // The path on the host is the path after /git/<host>, byte for byte.
            assert_eq!(again.path(), &path[PREFIX.len() + r.host.len()..], "{path}");
            assert_eq!(again.query(), query, "{path}");
            assert_eq!(again.fragment(), None);
        }
    }

    #[test]
    fn repo_name_drops_one_dot_git() {
        let r = get("/git/github.com/a/b.git/info/refs", UP).unwrap();
        assert_eq!(r.repo_name(), "a/b");
        let r = get("/git/github.com/a/b/info/refs", UP).unwrap();
        assert_eq!(r.repo_name(), "a/b");
        let r = get("/git/github.com/a/b.git.git/info/refs", UP).unwrap();
        assert_eq!(r.repo_name(), "a/b.git");
    }
}
