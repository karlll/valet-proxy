//! M0 T3: the Host and Origin checks, error format and CORS headers on responses; M3 T1:
//! a Docker Desktop container's `host.docker.internal` as an accepted Host.

mod common;

use common::*;

#[tokio::test]
async fn wrong_host_gets_421_naming_the_expected_address() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(Req::get("/v1/models").header("Host", "evil.example"))
        .await;
    assert_eq!(r.status, 421);
    assert_eq!(r.error_code(), "misdirected_host");
    let msg = r.json()["error"]["message"].as_str().unwrap().to_owned();
    assert!(msg.contains(&v.addr.to_string()), "{msg}");
    assert!(!r.has_any_cors_header(), "{:?}", r.headers);
}

#[tokio::test]
async fn localhost_is_a_different_host() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let host = format!("localhost:{}", v.addr.port());
    let r = v.send(Req::get("/x").header("Host", &host)).await;
    assert_eq!(r.status, 421);
}

#[tokio::test]
async fn host_comparison_ignores_case() {
    // The configured host is an IP address; upper case only matters for names, but the
    // comparison must not depend on the client's spelling.
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(Req::get("/x").header("Host", &v.addr.to_string().to_uppercase()))
        .await;
    assert_eq!(r.status, 404);
}

#[tokio::test]
async fn disallowed_origin_gets_403_without_cors_headers() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(Req::get("/v1/chat/completions").origin("https://evil.example"))
        .await;
    assert_eq!(r.status, 403);
    assert_eq!(r.error_code(), "origin_not_allowed");
    assert_eq!(r.json()["error"]["type"], "permission_error");
    assert!(!r.has_any_cors_header(), "{:?}", r.headers);
}

#[tokio::test]
async fn null_origin_is_refused() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(Req::get("/x").origin("null")).await;
    assert_eq!(r.status, 403);
}

#[tokio::test]
async fn origin_match_is_exact() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    for near_miss in [
        "https://waos.computer/",
        "https://WAOS.computer",
        "http://waos.computer",
        "https://waos.computer:443",
    ] {
        let r = v.send(Req::get("/x").origin(near_miss)).await;
        assert_eq!(r.status, 403, "{near_miss}");
    }
}

#[tokio::test]
async fn allowed_origin_gets_cors_headers_on_errors() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    for origin in [WAOS, DEV] {
        let r = v.send(Req::get("/nope").origin(origin)).await;
        assert_eq!(r.status, 404);
        assert_eq!(r.error_code(), "not_found");
        assert_eq!(r.header("access-control-allow-origin"), Some(origin));
        assert_eq!(r.header("vary"), Some("origin"));
        assert_eq!(
            r.header("access-control-expose-headers"),
            Some("retry-after, x-ratelimit-remaining, x-ratelimit-reset")
        );
        assert_eq!(r.header("access-control-allow-credentials"), None);
    }
}

#[tokio::test]
async fn no_origin_gets_no_cors_headers() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(Req::get("/nope")).await;
    assert_eq!(r.status, 404);
    assert!(!r.has_any_cors_header(), "{:?}", r.headers);
}

#[tokio::test]
async fn host_is_checked_before_origin() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(
            Req::get("/x")
                .header("Host", "evil.example")
                .origin("https://evil.example"),
        )
        .await;
    assert_eq!(r.status, 421);
}

#[tokio::test]
async fn wrong_method_on_a_known_route_is_404() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(Req::get("/v1/chat/completions").origin(WAOS)).await;
    assert_eq!(r.status, 404);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
}

#[tokio::test]
async fn chat_route_forwards_after_the_checks() {
    // The default test upstream is a closed port, so a forwarded request is a 502.
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(Req::post("/v1/chat/completions", BODY).bearer(TOKEN))
        .await;
    assert_eq!(r.status, 502);
}

/// The Host a Docker Desktop container sends when it calls valet on the Mac (S3, D38).
fn docker_host(v: &TestValet) -> String {
    format!("host.docker.internal:{}", v.addr.port())
}

fn with_docker_host(base_url: String) -> ConfigBuilder {
    ConfigBuilder {
        extra_hosts: vec!["host.docker.internal:{port}".into()],
        base_url,
        ..ConfigBuilder::default()
    }
}

#[tokio::test]
async fn docker_host_in_hosts_reaches_the_token_check_and_upstream() {
    let up = spawn_upstream(Reply::Json(200, r#"{"id":"x"}"#.into())).await;
    let v = spawn_valet(&with_docker_host(up.base_url())).await;
    let host = docker_host(&v);

    let r = v
        .send(Req::post("/v1/chat/completions", BODY).header("Host", &host))
        .await;
    assert_eq!(r.status, 401, "{}", r.text());
    assert_eq!(r.error_code(), "invalid_api_key");

    let r = v
        .send(
            Req::post("/v1/chat/completions", BODY)
                .header("Host", &host)
                .bearer(TOKEN),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(up.received().len(), 1);
}

#[tokio::test]
async fn docker_host_not_in_hosts_is_421() {
    let up = spawn_upstream(Reply::Json(200, r#"{"id":"x"}"#.into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v
        .send(
            Req::post("/v1/chat/completions", BODY)
                .header("Host", &docker_host(&v))
                .bearer(TOKEN),
        )
        .await;
    assert_eq!(r.status, 421);
    assert_eq!(r.error_code(), "misdirected_host");
    assert!(up.received().is_empty());
}
