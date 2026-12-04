//! M0 T5: proxy tokens checked against stored hashes.

mod common;

use common::*;

const CHAT: &str = "/v1/chat/completions";

/// SHA-256 of the second client's token, "other".
const OTHER_SHA256: &str = "d9298a10d1b0735837dc4bd85dac641b0f3cef27a47e5d53a54f2f3f5b2fcffa";

fn two_clients() -> ConfigBuilder {
    ConfigBuilder {
        extra: format!(
            "\n[[client]]\nname = \"second\"\ntoken_sha256 = \"{OTHER_SHA256}\"\nmodels = [\"*\"]\n"
        ),
        ..ConfigBuilder::default()
    }
}

fn assert_401(r: &Resp) {
    assert_eq!(r.status, 401, "{}", r.text());
    assert_eq!(r.error_code(), "invalid_api_key");
    assert_eq!(r.json()["error"]["type"], "authentication_error");
}

#[tokio::test]
async fn valid_token_reaches_the_handler() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(Req::post(CHAT, "{}").bearer(TOKEN)).await;
    assert_eq!(
        r.status, 502,
        "past auth: forwarded to the closed test port"
    );
}

#[tokio::test]
async fn bearer_scheme_is_case_insensitive() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(Req::post(CHAT, "{}").header("Authorization", &format!("bearer {TOKEN}")))
        .await;
    assert_eq!(r.status, 502);
}

#[tokio::test]
async fn wrong_token_is_401() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    assert_401(&v.send(Req::post(CHAT, "{}").bearer("wrong")).await);
}

#[tokio::test]
async fn missing_header_is_401() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    assert_401(&v.send(Req::post(CHAT, "{}")).await);
}

#[tokio::test]
async fn other_schemes_and_malformed_values_are_401() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    for value in [
        "Basic dGVzdDp0ZXN0",
        "Bearer",
        "Bearer ",
        TOKEN,
        &format!("Token {TOKEN}"),
    ] {
        let r = v
            .send(Req::post(CHAT, "{}").header("Authorization", value))
            .await;
        assert_401(&r);
    }
}

#[tokio::test]
async fn the_hash_itself_is_not_a_token() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    assert_401(&v.send(Req::post(CHAT, "{}").bearer(TOKEN_SHA256)).await);
}

#[tokio::test]
async fn a_401_to_an_allowed_origin_carries_cors_headers() {
    // PRD M2 criterion, brought forward: the browser must be able to read the 401.
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(Req::post(CHAT, "{}").origin(WAOS).bearer("wrong"))
        .await;
    assert_401(&r);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
    assert_eq!(r.header("vary"), Some("origin"));
}

#[tokio::test]
async fn unknown_path_is_404_before_the_token_is_checked() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(Req::post("/v1/other", "{}")).await;
    assert_eq!(r.status, 404);
}

#[tokio::test]
async fn wrong_method_is_404_without_a_token() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(Req::get(CHAT)).await;
    assert_eq!(r.status, 404);
}

#[tokio::test(flavor = "current_thread")]
async fn each_token_authenticates_as_its_own_client() {
    let logs = capture_logs();
    let v = spawn_valet(&two_clients()).await;
    assert_eq!(
        v.send(Req::post(CHAT, "{}").bearer(TOKEN)).await.status,
        502
    );
    assert_eq!(
        v.send(Req::post(CHAT, "{}").bearer("other")).await.status,
        502
    );
    assert_401(&v.send(Req::post(CHAT, "{}").bearer("neither")).await);
    let log = logs.text();
    let request_lines: Vec<&str> = log
        .lines()
        .filter(|l| l.contains("valet_proxy::pipeline: request "))
        .collect();
    assert_eq!(request_lines.len(), 3, "{log}");
    assert!(
        request_lines[0].contains("client=\"test\""),
        "{}",
        request_lines[0]
    );
    assert!(
        request_lines[1].contains("client=\"second\""),
        "{}",
        request_lines[1]
    );
    assert!(
        request_lines[2].contains("client=\"-\""),
        "{}",
        request_lines[2]
    );
}

#[tokio::test(flavor = "current_thread")]
async fn tokens_and_hashes_never_reach_the_log() {
    let logs = capture_logs();
    let v = spawn_valet(&ConfigBuilder::default()).await;
    v.send(Req::post(CHAT, "{}").bearer(TOKEN)).await;
    v.send(Req::post(CHAT, "{}").bearer("wrong-secret-token"))
        .await;
    let log = logs.text();
    assert!(!log.is_empty());
    assert!(!log.contains(TOKEN_SHA256), "{log}");
    assert!(!log.contains("wrong-secret-token"), "{log}");
    assert!(!log.to_ascii_lowercase().contains("bearer "), "{log}");
}

/// M1 T5: a token from the real `valet token new`, with the block it printed in the
/// config, authenticates.
#[tokio::test]
async fn a_token_from_valet_token_new_authenticates() {
    let t = valet_token_new("fresh");
    let up = spawn_upstream(Reply::Json(200, "{}".into())).await;
    let v = spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        extra: format!("\n{}", t.block),
        ..ConfigBuilder::default()
    })
    .await;
    let r = v.send(Req::post(CHAT, "{}").bearer(&t.token)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(up.received().len(), 1);
    // The same token with its last hex digit changed does not.
    let (head, last) = t.token.split_at(t.token.len() - 1);
    let wrong = format!("{head}{}", if last == "0" { "1" } else { "0" });
    assert_401(&v.send(Req::post(CHAT, "{}").bearer(&wrong)).await);
}
