//! #15: a request refused before its body is read (here: 401 at the token check) must
//! still reach the client as a response, not as a TCP reset. The body is sent after a
//! pause, so valet has answered before it arrives: the case that loses the response if
//! valet closes the socket with unread bytes.

mod common;

use std::time::Duration;

use common::*;

const CHAT: &str = "/v1/chat/completions";

/// `body_len` is the whole body's length in bytes.
async fn refused_with_late_body(body_len: usize, delay_ms: u64) {
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let body = format!("{{\"x\":\"{}\"}}", "a".repeat(body_len - 8));
    assert_eq!(body.len(), body_len);
    let mut failures = Vec::new();
    for i in 0..20 {
        let req = Req::post(CHAT, &body).bearer("wrong");
        match v.try_send(req, Some(Duration::from_millis(delay_ms))).await {
            Ok(r) if r.status == 401 => {}
            Ok(r) => failures.push(format!("run {i}: status {}", r.status)),
            Err(e) => failures.push(format!("run {i}: {e}")),
        }
    }
    assert!(
        failures.is_empty(),
        "{} of 20 lost:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[tokio::test]
async fn a_401_survives_a_small_late_body() {
    refused_with_late_body(1024, 50).await;
}

#[tokio::test]
async fn a_401_survives_a_late_body_at_the_drain_limit() {
    refused_with_late_body(valet_proxy::drain::DRAIN_LIMIT as usize, 50).await;
}

/// The drained body goes nowhere: not upstream, not into any log line (trace level).
#[tokio::test(flavor = "current_thread")]
async fn the_drained_body_is_neither_forwarded_nor_logged() {
    let logs = capture_logs();
    let up = spawn_upstream(Reply::Json(200, "{}".into())).await;
    let v = spawn_valet_with(&up).await;
    let marker = "DRAINEDBODYMARKER";
    let body = format!("{{\"messages\":\"{marker}\"}}");
    for req in [
        Req::post(CHAT, &body).bearer("wrong"),                // 401
        Req::post("/v1/other", &body).bearer(TOKEN),           // 404
        Req::post(CHAT, &body).origin("https://evil.example"), // 403
        Req::post(CHAT, &body).header("Host", "evil.example"), // 421
    ] {
        let r = v
            .try_send(req, Some(Duration::from_millis(20)))
            .await
            .unwrap();
        assert!([401, 403, 404, 421].contains(&r.status), "{}", r.status);
    }
    assert!(
        up.received().is_empty(),
        "a refused request reached upstream"
    );
    let log = logs.text();
    assert!(log.contains("drained an unread request body"), "{log}");
    assert!(!log.contains(marker), "the body was logged:\n{log}");
}
