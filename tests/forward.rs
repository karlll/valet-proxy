//! M0 T6: forwarding to the upstream, and streaming the response back; M1 T4:
//! attribution headers from config.

mod common;

use std::time::{Duration, Instant};

use common::*;
use futures_util::StreamExt;

const CHAT: &str = "/v1/chat/completions";

fn ok_json() -> Reply {
    Reply::Json(200, r#"{"id":"x","choices":[]}"#.into())
}

#[tokio::test]
async fn forwards_the_exact_body_with_the_real_key() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet_with(&up).await;
    let body = "{\"model\":\"m\",  \"messages\":[],\n \"stream\":false}";
    let r = v
        .send(
            Req::post(CHAT, body)
                .bearer(TOKEN)
                .header("Content-Type", "application/json; charset=utf-8"),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.text(), r#"{"id":"x","choices":[]}"#);
    assert_eq!(r.header("content-type"), Some("application/json"));

    let got = up.received();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].method, "POST");
    assert_eq!(got[0].path, "/api/v1/chat/completions");
    assert_eq!(got[0].body, body.as_bytes(), "body forwarded byte for byte");
    assert_eq!(
        got[0].header("authorization"),
        Some(format!("Bearer {TEST_KEY}").as_str())
    );
    assert_eq!(
        got[0].header("content-type"),
        Some("application/json; charset=utf-8")
    );
}

#[tokio::test]
async fn client_headers_are_not_forwarded() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet_with(&up).await;
    let r = v
        .send(
            Req::post(CHAT, BODY)
                .bearer(BROWSER_TOKEN)
                .origin(WAOS)
                .header("Cookie", "session=1")
                .header("Referer", "https://waos.computer/app")
                .header("HTTP-Referer", "https://agent.example")
                .header("X-Title", "agent")
                .header("X-Stainless-Lang", "js")
                .header("X-Api-Key", "sk-client")
                .header("X-Custom", "1"),
        )
        .await;
    assert_eq!(r.status, 200);
    let got = &up.received()[0];
    for name in [
        "cookie",
        "origin",
        "referer",
        "http-referer",
        "x-title",
        "x-stainless-lang",
        "x-api-key",
        "x-custom",
    ] {
        assert_eq!(got.header(name), None, "{name} was forwarded");
    }
    // The client's token never goes upstream: only the real key.
    assert!(!got.headers.iter().any(|(_, v)| v.contains("Bearer test")));
    // What does arrive is the allowlist plus the client library's own framing.
    let names: Vec<&str> = got.headers.iter().map(|(n, _)| n.as_str()).collect();
    for n in &names {
        assert!(
            [
                "authorization",
                "content-type",
                "content-length",
                "host",
                "accept"
            ]
            .contains(n),
            "unexpected upstream header {n}: {names:?}"
        );
    }
}

#[tokio::test]
async fn upstream_headers_other_than_content_type_are_dropped() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet_with(&up).await;
    let r = v.send(Req::post(CHAT, BODY).bearer(TOKEN)).await;
    assert_eq!(r.header("set-cookie"), None);
    // The fake upstream sends `x-ratelimit-remaining: 0`; valet's own replaces it (D9).
    assert_eq!(r.header("x-ratelimit-remaining"), Some("59"));
}

#[tokio::test]
async fn sse_chunks_arrive_as_they_are_sent() {
    let up = spawn_upstream(Reply::Sse {
        n: 5,
        interval: Duration::from_millis(200),
    })
    .await;
    let v = spawn_valet_with(&up).await;
    let resp = reqwest::Client::new()
        .post(format!("http://{}{CHAT}", v.addr))
        .bearer_auth(TOKEN)
        .body(r#"{"model":"test/model","stream":true}"#)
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
    assert_eq!(text.matches("data: ").count(), 6, "{text}");
    // 5 chunks + [DONE], each its own read, spread over ~1 s, not one lump at the end.
    assert_eq!(arrivals.len(), 6, "reads: {}", arrivals.len());
    let sent = up.state.lock().unwrap().chunk_sent_at.clone();
    assert_eq!(sent.len(), 6);
    assert!(
        arrivals[0] < sent[1],
        "the first chunk arrived only after the second was sent"
    );
    assert!(arrivals[5] - arrivals[0] >= Duration::from_millis(900));
    assert!(up.state.lock().unwrap().completed);
}

#[tokio::test]
async fn client_disconnect_stops_the_upstream_stream() {
    let up = spawn_upstream(Reply::Sse {
        n: 50,
        interval: Duration::from_millis(200),
    })
    .await;
    let v = spawn_valet_with(&up).await;
    let resp = reqwest::Client::new()
        .post(format!("http://{}{CHAT}", v.addr))
        .bearer_auth(TOKEN)
        .body(r#"{"model":"test/model","stream":true}"#)
        .send()
        .await
        .unwrap();
    let mut stream = resp.bytes_stream();
    stream.next().await.unwrap().unwrap();
    let dropped_at = Instant::now();
    drop(stream);
    let gone = up
        .wait_disconnect(Duration::from_secs(1))
        .await
        .expect("the upstream stream was not dropped within 1 s");
    assert!(gone >= dropped_at);
    let s = up.state.lock().unwrap();
    assert!(!s.completed);
    assert!(s.chunk_sent_at.len() < 10, "sent {}", s.chunk_sent_at.len());
}

#[tokio::test]
async fn upstream_errors_pass_through_with_cors_headers() {
    let body = r#"{"error":{"message":"Rate limit exceeded","code":429}}"#;
    let up = spawn_upstream(Reply::Json(429, body.into())).await;
    let v = spawn_valet_with(&up).await;
    let r = v
        .send(Req::post(CHAT, BODY).bearer(BROWSER_TOKEN).origin(WAOS))
        .await;
    assert_eq!(r.status, 429);
    assert_eq!(r.text(), body);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
}

#[tokio::test]
async fn unreachable_upstream_is_502() {
    // The default test config points at a closed port.
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(Req::post(CHAT, BODY).bearer(TOKEN)).await;
    assert_eq!(r.status, 502);
    assert_eq!(r.error_code(), "upstream_unreachable");
    assert!(!r.text().contains("127.0.0.1:9"), "{}", r.text());
}

#[tokio::test]
async fn body_over_4_mib_is_413_and_not_forwarded() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet_with(&up).await;
    let big = format!("{{\"x\":\"{}\"}}", "a".repeat(4 * 1024 * 1024));
    let r = v.send(Req::post(CHAT, &big).bearer(TOKEN)).await;
    assert_eq!(r.status, 413);
    assert_eq!(r.error_code(), "body_too_large");
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn body_just_under_the_limit_is_forwarded() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet_with(&up).await;
    let body = format!(
        "{{\"model\":\"m\",\"x\":\"{}\"}}",
        "a".repeat(4 * 1024 * 1024 - 32)
    );
    let r = v.send(Req::post(CHAT, &body).bearer(TOKEN)).await;
    assert_eq!(r.status, 200);
    assert_eq!(up.received()[0].body.len(), body.len());
}

#[tokio::test]
async fn non_object_bodies_are_400_and_not_forwarded() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet_with(&up).await;
    for body in ["[1,2]", "not json", "", "\"text\"", "{\"a\":"] {
        let r = v.send(Req::post(CHAT, body).bearer(TOKEN)).await;
        assert_eq!(r.status, 400, "{body:?}");
        assert_eq!(r.error_code(), "invalid_json", "{body:?}");
    }
    assert!(up.received().is_empty());
}

async fn valet_with_attribution(up: &FakeUpstream) -> TestValet {
    spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        upstream_extra: "referer = \"https://example.local\"\ntitle = \"valet test\"".into(),
        ..ConfigBuilder::default()
    })
    .await
}

#[tokio::test]
async fn attribution_headers_come_from_config() {
    let up = spawn_upstream(ok_json()).await;
    let v = valet_with_attribution(&up).await;
    let r = v.send(Req::post(CHAT, BODY).bearer(TOKEN)).await;
    assert_eq!(r.status, 200);
    let got = &up.received()[0];
    assert_eq!(got.header("http-referer"), Some("https://example.local"));
    assert_eq!(got.header("x-title"), Some("valet test"));
}

#[tokio::test]
async fn config_attribution_overrides_the_clients() {
    let up = spawn_upstream(ok_json()).await;
    let v = valet_with_attribution(&up).await;
    let r = v
        .send(
            Req::post(CHAT, BODY)
                .bearer(TOKEN)
                .header("HTTP-Referer", "https://agent.example")
                .header("X-Title", "agent"),
        )
        .await;
    assert_eq!(r.status, 200);
    let got = &up.received()[0];
    let values = |name: &str| -> Vec<&str> {
        got.headers
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
            .collect()
    };
    assert_eq!(values("http-referer"), ["https://example.local"]);
    assert_eq!(values("x-title"), ["valet test"]);
}

#[tokio::test]
async fn attribution_is_sent_on_every_endpoint() {
    let up = spawn_upstream(ok_json()).await;
    let v = valet_with_attribution(&up).await;
    v.send(Req::post("/v1/responses", BODY).bearer(TOKEN)).await;
    v.send(Req::get("/v1/models").bearer(TOKEN)).await;
    let got = up.received();
    assert_eq!(got.len(), 2);
    for g in &got {
        assert_eq!(
            g.header("http-referer"),
            Some("https://example.local"),
            "{}",
            g.path
        );
        assert_eq!(g.header("x-title"), Some("valet test"), "{}", g.path);
    }
}

#[tokio::test]
async fn without_config_no_attribution_reaches_upstream() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet_with(&up).await;
    let r = v
        .send(
            Req::post(CHAT, BODY)
                .bearer(TOKEN)
                .header("HTTP-Referer", "https://agent.example")
                .header("X-Title", "agent"),
        )
        .await;
    assert_eq!(r.status, 200);
    let got = &up.received()[0];
    assert_eq!(got.header("http-referer"), None);
    assert_eq!(got.header("x-title"), None);
}
