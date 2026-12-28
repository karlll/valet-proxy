//! M5 T4 (#39): every refusal on `/git/` before a host is contacted, in § 2b's order,
//! as `text/plain` with CORS headers for an allowed origin (D46, D48, D49, S5).

mod common;

use std::time::Duration;

use common::*;

const REFS: &str = "/git/github.com/o/r/info/refs?service=git-upload-pack";
const PUSH_REFS: &str = "/git/github.com/o/r/info/refs?service=git-receive-pack";
const PACK: &str = "/git/github.com/o/r.git/git-upload-pack";
const RECEIVE: &str = "/git/github.com/o/r.git/git-receive-pack";

/// `[git]` with github.com and codeberg.org. The local client `test` may read
/// github.com/o/* and push to github.com/o/mine; `browser` (from WAOS only) reads
/// github.com/*.
fn git() -> ConfigBuilder {
    ConfigBuilder {
        git_hosts: vec!["github.com".into(), "codeberg.org".into()],
        client:
            "models = [\"*\"]\ngit_read = [\"github.com/o/*\"]\ngit_push = [\"github.com/o/mine\"]"
                .into(),
        browser_client: format!("origins = [{WAOS:?}]\ngit_read = [\"github.com/*\"]"),
        ..ConfigBuilder::default()
    }
}

fn token(req: Req, t: &str) -> Req {
    req.header("X-Valet-Token", t)
}

/// A git answer from valet itself: `status`, one `valet:` line of `text/plain`.
fn assert_git_error(r: &Resp, status: u16, reason: &str) {
    assert_eq!(r.status, status, "{}", r.text());
    assert_eq!(
        r.header("content-type"),
        Some("text/plain; charset=utf-8"),
        "{}",
        r.text()
    );
    let text = r.text();
    assert!(
        text.starts_with("valet: ") && text.ends_with('\n') && text.lines().count() == 1,
        "{text:?}"
    );
    assert!(text.contains(reason), "{text:?} lacks {reason:?}");
}

/// The CORS headers of a git answer to WAOS (D47).
fn assert_git_cors(r: &Resp) {
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
    assert_eq!(r.header("vary"), Some("origin"));
    assert_eq!(
        r.header("access-control-expose-headers"),
        Some("www-authenticate, retry-after")
    );
}

#[tokio::test]
async fn without_git_every_git_path_is_404() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    for req in [
        token(Req::get(REFS), TOKEN),
        Req::get(REFS),
        token(Req::post(PACK, "0000"), TOKEN),
    ] {
        let r = v.send(req).await;
        assert_git_error(&r, 404, "not a git request, or [git] is not configured");
    }
    let r = v.send(Req::get(REFS).origin(WAOS)).await;
    assert_git_error(&r, 404, "not a git request");
    assert_git_cors(&r);
}

/// Step 4 comes before the token: a request that is not git's is 404 with any token.
#[tokio::test]
async fn not_a_git_request_is_404_before_the_token() {
    let v = spawn_valet(&git()).await;
    for path in [
        "/git/github.com/o/r/info/refs",
        "/git/github.com/o/r/objects/info/packs",
        "/git/github.com/o/../r/info/refs?service=git-upload-pack",
        "/git/github.com/o/%2e%2e/info/refs?service=git-upload-pack",
        "/git/GitHub.com/o/r/info/refs?service=git-upload-pack",
        "/git/github.com/o/r/info/refs?service=git-upload-pack&x=1",
        "/git/",
    ] {
        for t in [None, Some(TOKEN), Some("wrong")] {
            let req = Req::get(path);
            let req = match t {
                Some(t) => token(req, t),
                None => req,
            };
            let r = v.send(req).await;
            assert_git_error(&r, 404, "not a git request");
        }
    }
    let r = v.send(token(Req::new("HEAD", REFS), TOKEN)).await;
    assert_eq!(r.status, 404);
    let r = v
        .send(token(Req::post(&format!("{PACK}?x=1"), "0000"), TOKEN))
        .await;
    assert_git_error(&r, 404, "not a git request");
    let r = v
        .send(Req::get("/git/github.com/o/r/HEAD").origin(WAOS))
        .await;
    assert_git_error(&r, 404, "not a git request");
    assert_git_cors(&r);
}

#[tokio::test]
async fn a_missing_or_wrong_token_is_403_never_401() {
    let v = spawn_valet(&git()).await;
    let hint = format!(
        "set http.http://{}/.extraHeader to \"X-Valet-Token: …\"",
        v.addr
    );
    for req in [
        Req::get(REFS),
        token(Req::get(REFS), "wrong"),
        token(Req::get(REFS), ""),
        token(Req::post(PACK, "0000"), "wrong"),
        // The /v1 header is not valet's token on /git/ (D46): it is the host's login.
        Req::get(REFS).bearer(TOKEN),
        Req::get(REFS).header("Authorization", &format!("Bearer {TOKEN}")),
    ] {
        let r = v.send(req).await;
        assert_git_error(&r, 403, &hint);
        assert!(r.header("www-authenticate").is_none());
    }
    let r = v.send(Req::get(REFS).origin(WAOS)).await;
    assert_git_error(&r, 403, "wrong or missing token");
    assert_git_cors(&r);
}

/// And the reverse: `X-Valet-Token` is not a token on /v1 (D46).
#[tokio::test]
async fn x_valet_token_is_not_accepted_on_v1() {
    let v = spawn_valet(&git()).await;
    let r = v.send(token(Req::get("/v1/models"), TOKEN)).await;
    assert_eq!(r.status, 401, "{}", r.text());
    assert_eq!(r.error_code(), "invalid_api_key");
}

#[tokio::test]
async fn the_origin_rule_applies_to_git_tokens() {
    let v = spawn_valet(&git()).await;
    let reason = "this token is not allowed from this origin";
    // A browser client's token without an Origin, or from another listed origin.
    let r = v.send(token(Req::get(REFS), BROWSER_TOKEN)).await;
    assert_git_error(&r, 403, reason);
    let r = v
        .send(token(Req::get(REFS), BROWSER_TOKEN).origin(DEV))
        .await;
    assert_git_error(&r, 403, reason);
    assert_eq!(r.header("access-control-allow-origin"), Some(DEV));
    // A local program's token from a page.
    let r = v.send(token(Req::get(REFS), TOKEN).origin(WAOS)).await;
    assert_git_error(&r, 403, reason);
    assert_git_cors(&r);
    // From its own origin it passes the checks (and gets #40's 502 for now).
    let r = v
        .send(token(Req::get(REFS), BROWSER_TOKEN).origin(WAOS))
        .await;
    assert_eq!(r.status, 502, "{}", r.text());
    assert_git_cors(&r);
}

#[tokio::test]
async fn a_host_not_listed_is_403() {
    let v = spawn_valet(&git()).await;
    let r = v
        .send(token(
            Req::get("/git/gitlab.com/o/r/info/refs?service=git-upload-pack"),
            TOKEN,
        ))
        .await;
    assert_git_error(&r, 403, "gitlab.com is not in [git].hosts");
    // A listed host with a port that is not listed is another host.
    let r = v
        .send(
            token(
                Req::get("/git/github.com:8443/o/r/info/refs?service=git-upload-pack"),
                BROWSER_TOKEN,
            )
            .origin(WAOS),
        )
        .await;
    assert_git_error(&r, 403, "github.com:8443 is not in [git].hosts");
    assert_git_cors(&r);
}

#[tokio::test]
async fn rights_decide_read_and_push() {
    let v = spawn_valet(&git()).await;
    // test: read github.com/o/*, push github.com/o/mine.
    let r = v
        .send(token(
            Req::get("/git/github.com/other/r/info/refs?service=git-upload-pack"),
            TOKEN,
        ))
        .await;
    assert_git_error(&r, 403, "test may not read github.com/other/r");
    let r = v
        .send(token(
            Req::get("/git/codeberg.org/o/r/info/refs?service=git-upload-pack"),
            TOKEN,
        ))
        .await;
    assert_git_error(&r, 403, "test may not read codeberg.org/o/r");
    // Read does not include push, already at info/refs.
    let r = v.send(token(Req::get(PUSH_REFS), TOKEN)).await;
    assert_git_error(&r, 403, "test may not push to github.com/o/r");
    let r = v.send(token(Req::post(RECEIVE, "0000"), TOKEN)).await;
    assert_git_error(&r, 403, "test may not push to github.com/o/r.git");
    // Allowed: they pass to step 9.
    for req in [
        token(Req::get(REFS), TOKEN),
        token(Req::post(PACK, "0000"), TOKEN),
        token(
            Req::get("/git/github.com/o/mine/info/refs?service=git-receive-pack"),
            TOKEN,
        ),
        token(
            Req::post("/git/github.com/o/mine.git/git-receive-pack", "0000"),
            TOKEN,
        ),
    ] {
        let r = v.send(req).await;
        assert_eq!(r.status, 502, "{}", r.text());
    }
    let r = v
        .send(token(Req::get(PUSH_REFS), BROWSER_TOKEN).origin(WAOS))
        .await;
    assert_git_error(&r, 403, "browser may not push to github.com/o/r");
    assert_git_cors(&r);
}

#[tokio::test]
async fn the_git_bucket_is_429_with_retry_after() {
    let v = spawn_valet(&ConfigBuilder {
        browser_client: format!(
            "origins = [{WAOS:?}]\ngit_read = [\"github.com/*\"]\ngit_requests_per_minute = 2"
        ),
        ..git()
    })
    .await;
    let req = || token(Req::get(REFS), BROWSER_TOKEN).origin(WAOS);
    for _ in 0..2 {
        assert_eq!(v.send(req()).await.status, 502);
    }
    let r = v.send(req()).await;
    assert_git_error(&r, 429, "too many git requests; try again in 30 s");
    assert_eq!(r.header("retry-after"), Some("30"));
    // git does not read x-ratelimit-*, so it is not sent (plan choice 6).
    assert!(r.header("x-ratelimit-remaining").is_none());
    assert_git_cors(&r);
    // A refusal before step 8 takes no token and shows no 429.
    let r = v
        .send(token(Req::get(PUSH_REFS), BROWSER_TOKEN).origin(WAOS))
        .await;
    assert_eq!(r.status, 403);
}

fn two_and_two() -> ConfigBuilder {
    ConfigBuilder {
        client: "models = [\"*\"]\nrequests_per_minute = 2\ngit_read = [\"github.com/*\"]\ngit_requests_per_minute = 2"
            .into(),
        ..git()
    }
}

#[tokio::test]
async fn using_up_git_leaves_inference_full() {
    let v = spawn_valet(&two_and_two()).await;
    for _ in 0..2 {
        assert_eq!(v.send(token(Req::get(REFS), TOKEN)).await.status, 502);
    }
    assert_eq!(v.send(token(Req::get(REFS), TOKEN)).await.status, 429);
    // The inference bucket is untouched: this takes its first token.
    let r = v.send(Req::get("/v1/models").bearer(TOKEN)).await;
    assert_eq!(r.status, 502, "{}", r.text());
    assert_eq!(r.header("x-ratelimit-remaining"), Some("1"));
}

#[tokio::test]
async fn using_up_inference_leaves_git_full() {
    let v = spawn_valet(&two_and_two()).await;
    for _ in 0..2 {
        assert_eq!(
            v.send(Req::get("/v1/models").bearer(TOKEN)).await.status,
            502
        );
    }
    assert_eq!(
        v.send(Req::get("/v1/models").bearer(TOKEN)).await.status,
        429
    );
    for _ in 0..2 {
        let r = v.send(token(Req::get(REFS), TOKEN)).await;
        assert_eq!(r.status, 502, "{}", r.text());
    }
    assert_eq!(v.send(token(Req::get(REFS), TOKEN)).await.status, 429);
}

#[tokio::test]
async fn host_and_origin_refusals_are_text_on_git_paths() {
    let v = spawn_valet(&git()).await;
    let r = v
        .send(token(Req::get(REFS), TOKEN).header("Host", "evil.example"))
        .await;
    assert_git_error(&r, 421, &format!("misdirected request: use {}", v.addr));
    let r = v
        .send(token(Req::get(REFS), TOKEN).origin("https://evil.example"))
        .await;
    assert_git_error(&r, 403, "this origin is not allowed to use the proxy");
    assert!(!r.has_any_cors_header(), "{:?}", r.headers);
    // /v1 keeps its JSON.
    let r = v
        .send(Req::get("/v1/models").header("Host", "evil.example"))
        .await;
    assert_eq!(r.error_code(), "misdirected_host");
}

fn preflight(path: &str, method: &str) -> Req {
    Req::new("OPTIONS", path)
        .origin(WAOS)
        .header("Access-Control-Request-Method", method)
}

/// The headers of a preflight answer that a browser reads, for comparing two answers.
fn preflight_answer(r: &Resp) -> (u16, Vec<(String, String)>) {
    let mut h: Vec<(String, String)> = r
        .headers
        .iter()
        .filter(|(n, _)| n.starts_with("access-control-") || n == "vary")
        .cloned()
        .collect();
    h.sort();
    (r.status, h)
}

#[tokio::test]
async fn a_git_preflight_is_answered_by_shape() {
    let v = spawn_valet(&git()).await;
    let r = v
        .send(preflight(PACK, "POST").header(
            "Access-Control-Request-Headers",
            "content-type, accept, git-protocol, x-valet-token, authorization, pragma, accept-language, content-encoding",
        ))
        .await;
    assert_eq!(r.status, 204, "{:?}", r.headers);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
    assert_eq!(r.header("access-control-allow-methods"), Some("GET, POST"));
    assert_eq!(
        r.header("access-control-allow-headers"),
        Some(
            "accept, accept-language, authorization, content-encoding, content-type, git-protocol, pragma, x-valet-token"
        )
    );
    assert_eq!(v.send(preflight(REFS, "GET")).await.status, 204);
    assert_eq!(v.send(preflight(PUSH_REFS, "GET")).await.status, 204);
    assert_eq!(v.send(preflight(RECEIVE, "POST")).await.status, 204);
}

#[tokio::test]
async fn a_git_preflight_is_the_same_for_any_host_and_repository() {
    let v = spawn_valet(&git()).await;
    let answers: Vec<_> = [
        // allowed for `browser`
        "/git/github.com/o/r.git/git-upload-pack",
        // forbidden: push, for a client that may only read
        "/git/github.com/o/r.git/git-receive-pack",
        // forbidden: a listed host nobody may read
        "/git/codeberg.org/x/y/git-upload-pack",
        // a host not in [git].hosts
        "/git/gitlab.com/x/y/git-upload-pack",
    ]
    .into_iter()
    .map(|p| {
        (
            p,
            v.send(preflight(p, "POST").header(
                "Access-Control-Request-Headers",
                "content-type, x-valet-token",
            )),
        )
    })
    .collect();
    let mut seen = Vec::new();
    for (p, fut) in answers {
        let r = fut.await;
        assert_eq!(r.status, 204, "{p}");
        seen.push(preflight_answer(&r));
    }
    assert!(seen.windows(2).all(|w| w[0] == w[1]), "{seen:#?}");
}

#[tokio::test]
async fn refused_git_preflights_are_bare_403s() {
    let v = spawn_valet(&git()).await;
    for req in [
        // not a git request, or the wrong method for it
        preflight("/git/github.com/o/r/info/refs", "GET"),
        preflight("/git/github.com/o/r/objects/info/packs", "GET"),
        preflight(REFS, "POST"),
        preflight(PACK, "GET"),
        preflight(PACK, "PUT"),
        preflight("/git/github.com/o/../r/git-upload-pack", "POST"),
        // a header outside git's list; [cors].allow_headers does not count here
        preflight(PACK, "POST").header("Access-Control-Request-Headers", "x-other"),
        preflight(PACK, "POST").header("Access-Control-Request-Headers", "cookie"),
        // no Access-Control-Request-Method, no Origin
        Req::new("OPTIONS", PACK).origin(WAOS),
        Req::new("OPTIONS", PACK).header("Access-Control-Request-Method", "POST"),
    ] {
        let r = v.send(req).await;
        assert_eq!(r.status, 403, "{:?}", r.headers);
        assert!(!r.has_any_cors_header(), "{:?}", r.headers);
    }
    // Without [git] a git preflight is refused too.
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(preflight(PACK, "POST")).await;
    assert_eq!(r.status, 403);
    assert!(!r.has_any_cors_header());
}

/// D26: a refused POST's body is drained, so the 403 is not lost to a TCP reset.
#[tokio::test]
async fn a_refused_push_survives_a_late_body() {
    let v = spawn_valet(&git()).await;
    let body = "0".repeat(8 * 1024);
    let mut lost = Vec::new();
    for i in 0..20 {
        let req = token(Req::post(RECEIVE, &body), "wrong");
        match v.try_send(req, Some(Duration::from_millis(50))).await {
            Ok(r) if r.status == 403 => {}
            Ok(r) => lost.push(format!("run {i}: status {}", r.status)),
            Err(e) => lost.push(format!("run {i}: {e}")),
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}
