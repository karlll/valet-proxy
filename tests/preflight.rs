//! M0 T4: CORS preflights.

mod common;

use common::*;

const CHAT: &str = "/v1/chat/completions";

/// The PRD's preflight, from `origin`.
fn preflight(origin: &str) -> Req {
    Req::new("OPTIONS", CHAT)
        .origin(origin)
        .header("Access-Control-Request-Method", "POST")
        .header(
            "Access-Control-Request-Headers",
            "authorization, content-type",
        )
}

fn assert_refused(r: &Resp) {
    assert_eq!(r.status, 403);
    assert!(!r.has_any_cors_header(), "{:?}", r.headers);
    assert!(r.body.is_empty(), "{}", r.text());
}

#[tokio::test]
async fn allowed_preflight_gets_exactly_the_prd_headers() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(preflight(WAOS)).await;
    assert_eq!(r.status, 204);
    let cors: Vec<(&str, &str)> = r
        .headers
        .iter()
        .filter(|(n, _)| n.starts_with("access-control-") || n == "vary")
        .map(|(n, v)| (n.as_str(), v.as_str()))
        .collect();
    let allow_headers = valet_proxy::config::DEFAULT_ALLOW_HEADERS.join(", ");
    assert_eq!(
        cors,
        [
            ("access-control-allow-origin", WAOS),
            ("access-control-allow-methods", "GET, POST"),
            ("access-control-allow-headers", allow_headers.as_str()),
            ("access-control-max-age", "600"),
            ("vary", "origin"),
        ]
    );
    assert!(r.body.is_empty());
}

#[tokio::test]
async fn preflight_works_from_the_dev_origin_too() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(preflight(DEV)).await;
    assert_eq!(r.status, 204);
    assert_eq!(r.header("access-control-allow-origin"), Some(DEV));
}

#[tokio::test]
async fn all_openai_sdk_headers_are_allowed() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let sdk = "authorization, content-type, x-stainless-arch, x-stainless-helper-method, \
               x-stainless-lang, x-stainless-os, x-stainless-package-version, \
               x-stainless-retry-count, x-stainless-runtime, x-stainless-runtime-version, \
               x-stainless-timeout";
    let r = v
        .send(
            Req::new("OPTIONS", CHAT)
                .origin(WAOS)
                .header("Access-Control-Request-Method", "POST")
                .header("Access-Control-Request-Headers", sdk),
        )
        .await;
    assert_eq!(r.status, 204);
}

#[tokio::test]
async fn requested_header_names_are_case_insensitive() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(
            Req::new("OPTIONS", CHAT)
                .origin(WAOS)
                .header("Access-Control-Request-Method", "POST")
                .header(
                    "Access-Control-Request-Headers",
                    "Authorization,Content-Type",
                ),
        )
        .await;
    assert_eq!(r.status, 204);
}

#[tokio::test(flavor = "current_thread")]
async fn unlisted_header_is_refused_and_logged() {
    let logs = capture_logs();
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(
            Req::new("OPTIONS", CHAT)
                .origin(WAOS)
                .header("Access-Control-Request-Method", "POST")
                .header("Access-Control-Request-Headers", "authorization, x-custom"),
        )
        .await;
    assert_refused(&r);
    let log = logs.text();
    assert!(log.contains("refused: preflight"), "{log}");
    assert!(log.contains("x-custom"), "{log}");
    assert!(log.contains(WAOS), "{log}");
}

#[tokio::test]
async fn wrong_method_is_refused() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(
            Req::new("OPTIONS", CHAT)
                .origin(WAOS)
                .header("Access-Control-Request-Method", "DELETE"),
        )
        .await;
    assert_refused(&r);
}

#[tokio::test]
async fn unknown_path_is_refused_with_403_not_404() {
    // D6: every refused preflight is a 403.
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let mut req = preflight(WAOS);
    req.path = "/v1/other".into();
    assert_refused(&v.send(req).await);
}

#[tokio::test]
async fn disallowed_origin_is_refused() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(preflight("https://evil.example")).await;
    assert_eq!(r.status, 403);
    assert!(!r.has_any_cors_header());
}

#[tokio::test]
async fn options_without_origin_is_refused() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(Req::new("OPTIONS", CHAT).header("Access-Control-Request-Method", "POST"))
        .await;
    assert_refused(&r);
}

#[tokio::test]
async fn options_without_request_method_is_refused() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    assert_refused(&v.send(Req::new("OPTIONS", CHAT).origin(WAOS)).await);
}

#[tokio::test]
async fn private_network_access_is_answered() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(preflight(WAOS).header("Access-Control-Request-Private-Network", "true"))
        .await;
    assert_eq!(r.status, 204);
    assert_eq!(
        r.header("access-control-allow-private-network"),
        Some("true")
    );
}

#[tokio::test]
async fn private_network_header_absent_unless_asked() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(preflight(WAOS)).await;
    assert_eq!(r.header("access-control-allow-private-network"), None);
}

#[tokio::test]
async fn preflight_needs_no_token_and_ignores_a_bad_one() {
    // A preflight never carries a token; if one were sent it must not matter.
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(preflight(WAOS).bearer("wrong")).await;
    assert_eq!(r.status, 204);
}

#[tokio::test]
async fn host_check_still_comes_first() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(preflight(WAOS).header("Host", "evil.example")).await;
    assert_eq!(r.status, 421);
}
