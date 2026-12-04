//! M1 T1: `POST /v1/responses`, forwarded like chat completions.

mod common;

use std::time::{Duration, Instant};

use common::*;
use futures_util::StreamExt;

const RESPONSES: &str = "/v1/responses";

#[tokio::test]
async fn non_streamed_call_reaches_upstream_with_exact_body_and_real_key() {
    let reply = r#"{"id":"resp_1","object":"response","output":[]}"#;
    let up = spawn_upstream(Reply::Json(200, reply.into())).await;
    let v = spawn_valet_with(&up).await;
    let body = "{\"model\":\"m\",  \"input\":\"hi\",\n \"stream\":false}";
    let r = v
        .send(
            Req::post(RESPONSES, body)
                .bearer(TOKEN)
                .header("Content-Type", "application/json"),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.text(), reply);
    assert_eq!(r.header("content-type"), Some("application/json"));

    let got = up.received();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].method, "POST");
    assert_eq!(got[0].path, "/api/v1/responses");
    assert_eq!(got[0].body, body.as_bytes(), "body forwarded byte for byte");
    assert_eq!(
        got[0].header("authorization"),
        Some(format!("Bearer {TEST_KEY}").as_str())
    );
    assert_eq!(got[0].header("content-type"), Some("application/json"));
}

#[tokio::test]
async fn streamed_call_arrives_chunk_by_chunk() {
    let up = spawn_upstream(Reply::Sse {
        n: 5,
        interval: Duration::from_millis(200),
    })
    .await;
    let v = spawn_valet_with(&up).await;
    let resp = reqwest::Client::new()
        .post(format!("http://{}{RESPONSES}", v.addr))
        .bearer_auth(TOKEN)
        .body(r#"{"model":"test/model","input":"hi","stream":true}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(
        resp.headers()["content-type"].to_str().unwrap(),
        "text/event-stream"
    );
    let mut stream = resp.bytes_stream();
    let mut arrivals = Vec::new();
    let mut text = String::new();
    while let Some(chunk) = stream.next().await {
        arrivals.push(Instant::now());
        text.push_str(std::str::from_utf8(&chunk.unwrap()).unwrap());
    }
    assert!(text.ends_with("data: [DONE]\n\n"), "{text}");
    assert_eq!(arrivals.len(), 6, "reads: {}", arrivals.len());
    let sent = up.state.lock().unwrap().chunk_sent_at.clone();
    assert!(
        arrivals[0] < sent[1],
        "the first chunk arrived only after the second was sent"
    );
    assert!(arrivals[5] - arrivals[0] >= Duration::from_millis(900));
    assert_eq!(up.received()[0].path, "/api/v1/responses");
}

#[tokio::test]
async fn upstream_400_passes_through_with_cors_headers() {
    // Stand-in for OpenRouter refusing `previous_response_id` (stateless Responses API).
    let body = r#"{"error":{"message":"previous_response_id is not supported","code":400}}"#;
    let up = spawn_upstream(Reply::Json(400, body.into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v
        .send(
            Req::post(
                RESPONSES,
                r#"{"model":"test/model","input":"hi","previous_response_id":"resp_0"}"#,
            )
            .bearer(BROWSER_TOKEN)
            .origin(WAOS),
        )
        .await;
    assert_eq!(r.status, 400);
    assert_eq!(r.text(), body);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
    assert_eq!(up.received().len(), 1, "valet itself refused nothing");
}

#[tokio::test]
async fn body_rules_are_the_same_as_for_chat() {
    let up = spawn_upstream(Reply::Json(200, "{}".into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v.send(Req::post(RESPONSES, "[1]").bearer(TOKEN)).await;
    assert_eq!(r.status, 400);
    assert_eq!(r.error_code(), "invalid_json");
    let big = format!("{{\"x\":\"{}\"}}", "a".repeat(4 * 1024 * 1024));
    let r = v.send(Req::post(RESPONSES, &big).bearer(TOKEN)).await;
    assert_eq!(r.status, 413);
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn needs_a_token() {
    let up = spawn_upstream(Reply::Json(200, "{}".into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v.send(Req::post(RESPONSES, BODY)).await;
    assert_eq!(r.status, 401);
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn get_is_404() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(Req::get(RESPONSES).bearer(TOKEN)).await;
    assert_eq!(r.status, 404);
}

#[tokio::test]
async fn preflight_from_an_allowed_origin_is_204() {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v
        .send(
            Req::new("OPTIONS", RESPONSES)
                .origin(WAOS)
                .header("Access-Control-Request-Method", "POST")
                .header(
                    "Access-Control-Request-Headers",
                    "authorization, content-type",
                ),
        )
        .await;
    assert_eq!(r.status, 204);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
}
