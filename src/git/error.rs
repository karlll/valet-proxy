//! valet's own answers on git paths (D48): `text/plain`, one line `valet: <reason>`,
//! which git prints as `remote: valet: …`. A missing or wrong valet token is 403, never
//! 401: a 401 makes git ask for the host's login, which is the host's to ask for.
//!
//! Reasons name configured values and the request's host and repository only; never a
//! token or another header (S4).

use axum::http::header::{CONTENT_TYPE, RETRY_AFTER};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitError {
    pub status: StatusCode,
    pub reason: String,
    /// Seconds for `retry-after`, on a 429.
    pub retry_after: Option<u64>,
}

impl GitError {
    fn new(status: StatusCode, reason: impl Into<String>) -> GitError {
        GitError {
            status,
            reason: reason.into(),
            retry_after: None,
        }
    }

    /// 421: `Host` is not one of the listener's `hosts` (F11), as on `/v1`.
    pub fn misdirected_host(expected: &str) -> GitError {
        Self::new(
            StatusCode::MISDIRECTED_REQUEST,
            format!("misdirected request: use {expected}"),
        )
    }

    /// 403: the request's `Origin` is not in `[cors].origins`, as on `/v1`.
    pub fn origin_not_allowed() -> GitError {
        Self::new(
            StatusCode::FORBIDDEN,
            "this origin is not allowed to use the proxy",
        )
    }

    /// 404: not one of git's smart HTTP requests, or no `[git]` (step 4).
    pub fn not_found() -> GitError {
        Self::new(
            StatusCode::NOT_FOUND,
            "not a git request, or [git] is not configured",
        )
    }

    /// 403: no `X-Valet-Token`, or one that matches no client (step 5, D46). `valet` is
    /// the URL git uses for valet, `http://<Host>/`, as `http.<url>.extraHeader` wants it.
    pub fn bad_token(valet: &str) -> GitError {
        Self::new(
            StatusCode::FORBIDDEN,
            format!("wrong or missing token; set http.{valet}.extraHeader to \"X-Valet-Token: …\""),
        )
    }

    /// 403: the token is valid, but not with this `Origin`, or without one (step 6, F15).
    pub fn client_origin_not_allowed() -> GitError {
        Self::new(
            StatusCode::FORBIDDEN,
            "this token is not allowed from this origin",
        )
    }

    /// 403: the host is not in `[git].hosts` (step 7).
    pub fn host_not_listed(host: &str) -> GitError {
        Self::new(
            StatusCode::FORBIDDEN,
            format!("{host} is not in [git].hosts"),
        )
    }

    /// 403: the client's rights do not cover the repository (step 7, D44).
    pub fn may_not(client: &str, push: bool, host: &str, repo: &str) -> GitError {
        let what = if push { "push to" } else { "read" };
        Self::new(
            StatusCode::FORBIDDEN,
            format!("{client} may not {what} {host}/{repo}"),
        )
    }

    /// 429: the client's git bucket is empty (step 8, D49).
    pub fn rate_limited(retry_after_s: u64) -> GitError {
        GitError {
            retry_after: Some(retry_after_s),
            ..Self::new(
                StatusCode::TOO_MANY_REQUESTS,
                format!("too many git requests; try again in {retry_after_s} s"),
            )
        }
    }

    /// 403: the host's name resolved to no public address (step 9, S13, D45).
    pub fn no_public_address(host: &str) -> GitError {
        Self::new(
            StatusCode::FORBIDDEN,
            format!("{host} has no public address"),
        )
    }

    /// 502: the host could not be reached, or failed before its answer.
    pub fn unreachable(host: &str) -> GitError {
        Self::new(StatusCode::BAD_GATEWAY, format!("cannot reach {host}"))
    }

    /// 502: the host redirects to another host or port (S14). `other` is the target's
    /// host, never its path or query.
    pub fn redirect_elsewhere(host: &str, other: &str) -> GitError {
        Self::new(
            StatusCode::BAD_GATEWAY,
            format!("{host} redirects to another host, {other}; use that URL instead"),
        )
    }

    /// 502: the host redirects to its own name and port by another scheme (S14).
    pub fn redirect_scheme(host: &str, scheme: &str) -> GitError {
        Self::new(
            StatusCode::BAD_GATEWAY,
            format!("{host} redirects to {scheme}:, which valet does not use"),
        )
    }

    /// 502: the host redirects a `POST`, which git does not follow (S14).
    pub fn redirect_post(host: &str) -> GitError {
        Self::new(
            StatusCode::BAD_GATEWAY,
            format!("{host} redirects a POST; valet passes on moves of info/refs only"),
        )
    }

    /// 502: the target is on the host, but not `info/refs` for the same service (S14).
    pub fn redirect_not_git(host: &str) -> GitError {
        Self::new(
            StatusCode::BAD_GATEWAY,
            format!("{host} redirects to a URL that is not this git request's"),
        )
    }

    /// 502: a 3xx that is not a move, or one without a usable `Location` (S14).
    pub fn redirect_unusable(host: &str) -> GitError {
        Self::new(
            StatusCode::BAD_GATEWAY,
            format!("{host} answered with a redirect valet cannot pass on"),
        )
    }

    /// 502: the host answered 401 to the login of credential `name` (D56): the token is
    /// wrong, expired or without access. Never the token itself.
    pub fn login_refused(host: &str, name: &str) -> GitError {
        Self::new(
            StatusCode::BAD_GATEWAY,
            format!("{host} refused the login of credential {name}; check its token_file"),
        )
    }

    /// 502: the host wants a login, and no credential covers `host/repo` for this
    /// client, which sends none of its own (D55, D56).
    pub fn no_login(host: &str, repo: &str) -> GitError {
        Self::new(
            StatusCode::BAD_GATEWAY,
            format!(
                "{host} wants a login for {repo}, and no [[git.credential]] covers it for this client"
            ),
        )
    }

    /// 504: no response headers in time, or the request body made no progress (D24).
    pub fn timeout(host: &str) -> GitError {
        Self::new(
            StatusCode::GATEWAY_TIMEOUT,
            format!("{host} did not answer in time"),
        )
    }
}

impl IntoResponse for GitError {
    fn into_response(self) -> Response {
        let body = format!("valet: {}\n", self.reason);
        let mut resp = (
            self.status,
            [(CONTENT_TYPE, "text/plain; charset=utf-8")],
            body,
        )
            .into_response();
        if let Some(s) = self.retry_after {
            resp.headers_mut().insert(RETRY_AFTER, HeaderValue::from(s));
        }
        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn one_line_of_text_plain() {
        let resp = GitError::rate_limited(7).into_response();
        assert_eq!(resp.status(), 429);
        assert_eq!(resp.headers()[CONTENT_TYPE], "text/plain; charset=utf-8");
        assert_eq!(resp.headers()[RETRY_AFTER], "7");
        let body = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
        assert_eq!(
            &body[..],
            b"valet: too many git requests; try again in 7 s\n"
        );
    }
}
