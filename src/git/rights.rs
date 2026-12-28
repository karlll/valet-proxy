//! Which repositories a client may use (D44): `git_read` and `git_push`, patterns of
//! `host/path` in which `*` in the path matches any run of characters (D27's matcher).
//! The host is written out, and case matters. A trailing `/` or `.git` is ignored, on
//! the pattern and on the repository. `git_push` includes read.

use crate::config::Client;
use crate::git::request::{GitRequest, Service};
use crate::policy::Pattern;

/// One `git_read` or `git_push` entry, or a `[[git.credential]]`'s `repos` entry.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    /// Lower case, as config validation stores it; compared exactly.
    host: String,
    /// The path part, without a trailing `/` or `.git`.
    path: Pattern,
}

impl Entry {
    /// `p` has passed config validation: `host/path`, with the host in lower case.
    pub(crate) fn new(p: &str) -> Entry {
        let (host, path) = p.split_once('/').expect("validated as host/path");
        let path = path.trim_end_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        Entry {
            host: host.to_owned(),
            path: Pattern::new(path),
        }
    }

    pub(crate) fn matches(&self, r: &GitRequest) -> bool {
        self.host == r.host && self.path.matches(r.repo_name())
    }
}

/// A client's git rights, built once per config like its `Policy`.
#[derive(Debug, Clone, Default)]
pub struct Rights {
    read: Vec<Entry>,
    push: Vec<Entry>,
}

impl Rights {
    /// `c` must have passed config validation.
    pub fn from_client(c: &Client) -> Rights {
        Rights {
            read: c.git_read.iter().map(|p| Entry::new(p)).collect(),
            push: c.git_push.iter().map(|p| Entry::new(p)).collect(),
        }
    }

    /// May this client make `r`? `git-receive-pack` needs push, at `info/refs` too;
    /// `git-upload-pack` needs read or push. Whether the host is in `[git].hosts` is
    /// checked apart.
    pub fn allows(&self, r: &GitRequest) -> bool {
        let push = self.push.iter().any(|e| e.matches(r));
        match r.service {
            Service::ReceivePack => push,
            Service::UploadPack => push || self.read.iter().any(|e| e.matches(r)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::request::parse;
    use axum::http::Method;

    fn rights(read: &[&str], push: &[&str]) -> Rights {
        Rights::from_client(&Client {
            name: "t".into(),
            token_sha256: String::new(),
            origins: vec![],
            models: None,
            extras: vec![],
            requests_per_minute: 60,
            git_read: read.iter().map(|s| s.to_string()).collect(),
            git_push: push.iter().map(|s| s.to_string()).collect(),
            git_requests_per_minute: 300,
        })
    }

    /// Whether `r` allows the request git makes to `target` (`host/repo`) at `end`.
    fn allows(r: &Rights, m: Method, target: &str, end: &str, q: Option<&str>) -> bool {
        let path = format!("/git/{target}/{end}");
        r.allows(&parse(&m, &path, q).unwrap_or_else(|| panic!("{path} parses")))
    }
    fn fetch_refs(r: &Rights, target: &str) -> bool {
        allows(
            r,
            Method::GET,
            target,
            "info/refs",
            Some("service=git-upload-pack"),
        )
    }
    fn fetch(r: &Rights, target: &str) -> bool {
        allows(r, Method::POST, target, "git-upload-pack", None)
    }
    fn push_refs(r: &Rights, target: &str) -> bool {
        allows(
            r,
            Method::GET,
            target,
            "info/refs",
            Some("service=git-receive-pack"),
        )
    }
    fn push(r: &Rights, target: &str) -> bool {
        allows(r, Method::POST, target, "git-receive-pack", None)
    }

    fn can_read(r: &Rights, target: &str) -> bool {
        let (a, b) = (fetch_refs(r, target), fetch(r, target));
        assert_eq!(a, b, "{target}: both fetch requests agree");
        a
    }

    fn can_push(r: &Rights, target: &str) -> bool {
        let (a, b) = (push_refs(r, target), push(r, target));
        assert_eq!(a, b, "{target}: both push requests agree");
        a
    }

    #[test]
    fn dot_git_is_ignored_on_either_side() {
        for pattern in ["github.com/o/r", "github.com/o/r.git", "github.com/o/r/"] {
            let r = rights(&[pattern], &[]);
            assert!(can_read(&r, "github.com/o/r"), "{pattern}");
            assert!(can_read(&r, "github.com/o/r.git"), "{pattern}");
            assert!(!can_read(&r, "github.com/o/r2"), "{pattern}");
            assert!(!can_read(&r, "github.com/o/r/x"), "{pattern}");
        }
    }

    #[test]
    fn wildcards() {
        let r = rights(&["github.com/o/*"], &[]);
        assert!(can_read(&r, "github.com/o/r"));
        assert!(can_read(&r, "github.com/o/r.git"));
        assert!(!can_read(&r, "github.com/other/r"));
        let r = rights(&["github.com/*"], &[]);
        assert!(can_read(&r, "github.com/o/r"));
        assert!(!can_read(&r, "gitlab.com/o/r"));
        let r = rights(&["github.com/o/pre-*-post"], &[]);
        assert!(can_read(&r, "github.com/o/pre-x-post.git"));
        assert!(!can_read(&r, "github.com/o/pre-x"));
    }

    #[test]
    fn case_matters_in_the_path() {
        let r = rights(&["github.com/Owner/Repo"], &[]);
        assert!(can_read(&r, "github.com/Owner/Repo"));
        assert!(!can_read(&r, "github.com/owner/repo"));
        assert!(!can_read(&r, "github.com/Owner/repo"));
        let r = rights(&["github.com/owner/*"], &[]);
        assert!(!can_read(&r, "github.com/OWNER/r"));
    }

    #[test]
    fn push_includes_read() {
        let r = rights(&[], &["github.com/o/r"]);
        assert!(can_read(&r, "github.com/o/r"));
        assert!(can_push(&r, "github.com/o/r"));
    }

    #[test]
    fn read_does_not_include_push() {
        let r = rights(&["github.com/o/*"], &[]);
        assert!(can_read(&r, "github.com/o/r"));
        assert!(!can_push(&r, "github.com/o/r"));
    }

    #[test]
    fn receive_pack_info_refs_needs_push() {
        let r = rights(&["github.com/*"], &["github.com/o/mine"]);
        assert!(!push_refs(&r, "github.com/o/theirs"));
        assert!(fetch_refs(&r, "github.com/o/theirs"));
        assert!(push_refs(&r, "github.com/o/mine"));
    }

    #[test]
    fn a_host_wildcard_does_not_reach_another_host() {
        let r = rights(&["github.com/a*"], &["github.com/a*"]);
        assert!(can_read(&r, "github.com/a/r"));
        for other in [
            "gitlab.com/a/r",
            "github.com.evil.com/a/r",
            "github.com:8443/a/r",
        ] {
            assert!(!can_read(&r, other), "{other}");
            assert!(!can_push(&r, other), "{other}");
        }
    }

    #[test]
    fn no_rights_allow_nothing() {
        let r = rights(&[], &[]);
        assert!(!can_read(&r, "github.com/o/r"));
        assert!(!can_push(&r, "github.com/o/r"));
    }
}
