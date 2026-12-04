//! #23: valet's own error bodies (D21) end with a newline, so a shell prompt after
//! `curl` or waos's `fetch` does not overwrite them. The JSON is unchanged.

mod common;

use common::*;

const CHAT: &str = "/v1/chat/completions";

/// The body ends in `}\n`, `Content-Length` counts it, and it parses as a D21 error
/// with `code`.
fn assert_terminated(r: &Resp, status: u16, code: &str) {
    assert_eq!(r.status, status, "{}", r.text());
    assert!(r.body.ends_with(b"}\n"), "{:?}", r.text());
    assert_eq!(
        r.header("content-length"),
        Some(r.body.len().to_string().as_str())
    );
    assert_eq!(r.header("content-type"), Some("application/json"));
    let json = r.json();
    assert_eq!(json["error"]["code"], code);
    assert!(json["error"]["type"].is_string() && json["error"]["message"].is_string());
    assert_eq!(json.as_object().unwrap().len(), 1, "{json}");
}

#[tokio::test]
async fn a_401_body_ends_with_a_newline() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(Req::get("/v1/models")).await;
    assert_terminated(&r, 401, "invalid_api_key");
}

#[tokio::test]
async fn a_403_body_ends_with_a_newline() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(Req::post(CHAT, BODY).origin(WAOS).bearer(TOKEN))
        .await;
    assert_terminated(&r, 403, "origin_not_allowed");
}

#[tokio::test]
async fn a_429_body_ends_with_a_newline() {
    let up = spawn_upstream(Reply::Json(200, r#"{"id":"x"}"#.into())).await;
    let v = spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        client: "models = [\"*\"]\nrequests_per_minute = 1".into(),
        ..ConfigBuilder::default()
    })
    .await;
    assert_eq!(
        v.send(Req::post(CHAT, BODY).bearer(TOKEN)).await.status,
        200
    );
    let r = v.send(Req::post(CHAT, BODY).bearer(TOKEN)).await;
    assert_terminated(&r, 429, "rate_limit_exceeded");
}

/// Upstream bodies pass through untouched: no newline is added to them.
#[tokio::test]
async fn an_upstream_error_body_is_not_changed() {
    let body = r#"{"error":{"message":"slow down"}}"#;
    let up = spawn_upstream(Reply::Json(429, body.into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v.send(Req::post(CHAT, BODY).bearer(TOKEN)).await;
    assert_eq!(r.status, 429);
    assert_eq!(r.text(), body);
}
