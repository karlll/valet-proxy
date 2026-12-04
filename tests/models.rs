//! M1 T2: `GET /v1/models`, forwarded unfiltered with its query string (D22).

mod common;

use common::*;

const MODELS: &str = "/v1/models";
const LIST: &str = r#"{"data":[{"id":"openai/gpt-4o"},{"id":"anthropic/claude-x"}]}"#;

#[tokio::test]
async fn returns_the_upstream_list_unchanged() {
    let up = spawn_upstream(Reply::Json(200, LIST.into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v.send(Req::get(MODELS).bearer(TOKEN)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.text(), LIST);
    assert_eq!(r.header("content-type"), Some("application/json"));

    let got = up.received();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].method, "GET");
    assert_eq!(got[0].path, "/api/v1/models");
    assert_eq!(got[0].query, None);
    assert!(got[0].body.is_empty(), "a body was sent");
    assert_eq!(got[0].header("content-type"), None);
    assert_eq!(
        got[0].header("authorization"),
        Some(format!("Bearer {TEST_KEY}").as_str())
    );
}

#[tokio::test]
async fn the_query_string_is_passed_through() {
    let up = spawn_upstream(Reply::Json(200, LIST.into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v
        .send(Req::get("/v1/models?category=programming").bearer(TOKEN))
        .await;
    assert_eq!(r.status, 200);
    let got = &up.received()[0];
    assert_eq!(got.path, "/api/v1/models");
    assert_eq!(got.query.as_deref(), Some("category=programming"));
}

#[tokio::test]
async fn a_query_cannot_change_the_upstream_path() {
    let up = spawn_upstream(Reply::Json(200, LIST.into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v
        .send(Req::get("/v1/models?x=/../chat/completions&y=%2F..").bearer(TOKEN))
        .await;
    assert_eq!(r.status, 200);
    let got = &up.received()[0];
    assert_eq!(got.path, "/api/v1/models");
    assert_eq!(got.query.as_deref(), Some("x=/../chat/completions&y=%2F.."));
}

#[tokio::test]
async fn a_client_body_is_not_forwarded() {
    let up = spawn_upstream(Reply::Json(200, LIST.into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v
        .send(
            Req::get(MODELS)
                .bearer(TOKEN)
                .header("Content-Type", "application/json")
                .body(r#"{"x":1}"#),
        )
        .await;
    assert_eq!(r.status, 200);
    let got = &up.received()[0];
    assert!(got.body.is_empty());
    assert_eq!(got.header("content-type"), None);
}

#[tokio::test]
async fn needs_a_token() {
    let up = spawn_upstream(Reply::Json(200, LIST.into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v.send(Req::get(MODELS)).await;
    assert_eq!(r.status, 401);
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn post_is_404() {
    let up = spawn_upstream(Reply::Json(200, LIST.into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v.send(Req::post(MODELS, BODY).bearer(TOKEN)).await;
    assert_eq!(r.status, 404);
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn preflight_for_get_from_an_allowed_origin_is_204() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(
            Req::new("OPTIONS", MODELS)
                .origin(WAOS)
                .header("Access-Control-Request-Method", "GET")
                .header("Access-Control-Request-Headers", "authorization"),
        )
        .await;
    assert_eq!(r.status, 204);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
}

#[tokio::test]
async fn upstream_errors_pass_through_with_cors_headers() {
    let body = r#"{"error":{"message":"Bad gateway","code":502}}"#;
    let up = spawn_upstream(Reply::Json(502, body.into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v
        .send(Req::get(MODELS).bearer(BROWSER_TOKEN).origin(WAOS))
        .await;
    assert_eq!(r.status, 502);
    assert_eq!(r.text(), body);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
}
