//! M1 T3: upstream timeouts (D24): 504 for slow headers, a cut for an idle stream,
//! and 502 for an unreachable upstream.

mod common;

use std::time::{Duration, Instant};

use common::*;
use futures_util::StreamExt;
use valet_proxy::upstream::Timeouts;

const CHAT: &str = "/v1/chat/completions";

fn short(headers_ms: u64, idle_ms: u64) -> Timeouts {
    Timeouts {
        connect: Duration::from_secs(1),
        headers: Duration::from_millis(headers_ms),
        stream_idle: Duration::from_millis(idle_ms),
    }
}

async fn valet_for(up: &FakeUpstream, timeouts: Timeouts) -> TestValet {
    let builder = ConfigBuilder {
        base_url: up.base_url(),
        ..ConfigBuilder::default()
    };
    spawn_valet_timeouts(&builder, timeouts).await
}

#[tokio::test]
async fn slow_headers_are_504_in_openai_format() {
    let up = spawn_upstream(Reply::Delay(Duration::from_secs(1))).await;
    let v = valet_for(&up, short(200, 10_000)).await;
    let start = Instant::now();
    let r = v
        .send(Req::post(CHAT, BODY).bearer(BROWSER_TOKEN).origin(WAOS))
        .await;
    let took = start.elapsed();
    assert_eq!(r.status, 504, "{}", r.text());
    assert_eq!(r.error_code(), "upstream_timeout");
    assert_eq!(r.json()["error"]["type"], "api_error");
    assert!(r.json()["error"]["message"].is_string());
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
    assert!(took < Duration::from_millis(500), "took {took:?}");
    assert_eq!(up.received().len(), 1, "the request did reach upstream");
}

#[tokio::test(flavor = "current_thread")]
async fn an_idle_stream_is_cut_after_the_chunks_it_sent() {
    let logs = capture_logs();
    let up = spawn_upstream(Reply::SseStall {
        n: 2,
        stall: Duration::from_secs(5),
    })
    .await;
    let v = valet_for(&up, short(10_000, 200)).await;
    let start = Instant::now();
    let resp = reqwest::Client::new()
        .post(format!("http://{}{CHAT}", v.addr))
        .bearer_auth(TOKEN)
        .body(r#"{"model":"test/model","stream":true}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let mut stream = resp.bytes_stream();
    let mut text = String::new();
    let mut ended_with_error = false;
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(c) => text.push_str(std::str::from_utf8(&c).unwrap()),
            Err(_) => {
                ended_with_error = true;
                break;
            }
        }
    }
    let ended = start.elapsed();
    assert!(
        text.contains("chunk 0") && text.contains("chunk 1"),
        "{text}"
    );
    assert!(!text.contains("[DONE]"), "{text}");
    assert!(ended_with_error, "the client saw a clean end, not a cut");
    assert!(ended < Duration::from_secs(1), "ended after {ended:?}");

    assert!(
        up.wait_disconnect(Duration::from_secs(1)).await.is_some(),
        "the upstream stream was not dropped"
    );
    assert!(!up.state.lock().unwrap().completed);
    let log = logs.text();
    assert!(
        log.lines()
            .any(|l| l.contains("WARN") && l.contains("upstream stream idle; cut")),
        "{log}"
    );
}

#[tokio::test]
async fn activity_resets_the_idle_limit() {
    let up = spawn_upstream(Reply::Sse {
        n: 5,
        interval: Duration::from_millis(100),
    })
    .await;
    let v = valet_for(&up, short(10_000, 200)).await;
    let resp = reqwest::Client::new()
        .post(format!("http://{}{CHAT}", v.addr))
        .bearer_auth(TOKEN)
        .body(r#"{"model":"test/model","stream":true}"#)
        .send()
        .await
        .unwrap();
    // Five gaps of 100 ms: 500 ms in all, more than the 200 ms limit.
    let text = resp.text().await.expect("the stream ran to its end");
    assert!(text.ends_with("data: [DONE]\n\n"), "{text}");
    assert!(up.state.lock().unwrap().completed);
}

#[tokio::test]
async fn unreachable_upstream_is_still_502() {
    let v = spawn_valet_timeouts(&ConfigBuilder::default(), short(200, 200)).await;
    let r = v.send(Req::post(CHAT, BODY).bearer(TOKEN)).await;
    assert_eq!(r.status, 502);
    assert_eq!(r.error_code(), "upstream_unreachable");
}
