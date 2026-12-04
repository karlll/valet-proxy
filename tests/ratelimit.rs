//! M2 T5: the per-client rate limit and its headers (F14, D9, D30).

mod common;

use common::*;

const CHAT: &str = "/v1/chat/completions";
const OK: &str = r#"{"choices":[]}"#;

/// The test client at 5 per minute; the browser client keeps the default 60.
async fn valet_at_five(up: &FakeUpstream) -> TestValet {
    spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        client: "models = [\"anthropic/*\"]\nrequests_per_minute = 5".into(),
        ..ConfigBuilder::default()
    })
    .await
}

fn chat(model: &str) -> Req {
    Req::post(CHAT, &format!(r#"{{"model":{model:?}}}"#)).bearer(TOKEN)
}

#[tokio::test]
async fn the_sixth_request_in_a_minute_is_429() {
    let up = spawn_upstream(Reply::Json(200, OK.into())).await;
    let v = valet_at_five(&up).await;
    for expected in ["4", "3", "2", "1", "0"] {
        let r = v.send(chat("anthropic/a")).await;
        assert_eq!(r.status, 200, "{}", r.text());
        assert_eq!(r.header("x-ratelimit-remaining"), Some(expected));
        assert!(r.header("x-ratelimit-reset").is_some());
    }
    let r = v.send(chat("anthropic/a")).await;
    assert_eq!(r.status, 429);
    assert_eq!(r.error_code(), "rate_limit_exceeded");
    assert_eq!(r.json()["error"]["type"], "requests");
    let retry: u64 = r.header("retry-after").unwrap().parse().unwrap();
    assert!((1..=12).contains(&retry), "retry-after {retry}");
    assert_eq!(r.header("x-ratelimit-remaining"), Some("0"));
    let reset: u64 = r.header("x-ratelimit-reset").unwrap().parse().unwrap();
    assert!((59..=60).contains(&reset), "reset {reset}");
    assert_eq!(up.received().len(), 5, "the 429 reached upstream");

    // Another client is unaffected.
    let r = v
        .send(Req::post(CHAT, BODY).bearer(BROWSER_TOKEN).origin(WAOS))
        .await;
    assert_eq!(r.status, 200);
    assert_eq!(r.header("x-ratelimit-remaining"), Some("59"));
}

#[tokio::test]
async fn models_takes_a_token_too() {
    let up = spawn_upstream(Reply::Json(200, models_list(&["anthropic/a"]))).await;
    let v = valet_at_five(&up).await;
    let r = v.send(Req::get("/v1/models").bearer(TOKEN)).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.header("x-ratelimit-remaining"), Some("4"));
}

#[tokio::test]
async fn a_policy_refusal_takes_no_token_but_carries_the_headers() {
    let up = spawn_upstream(Reply::Json(200, OK.into())).await;
    let v = valet_at_five(&up).await;
    for _ in 0..3 {
        let r = v.send(chat("openai/c")).await;
        assert_eq!(r.status, 403);
        assert_eq!(r.header("x-ratelimit-remaining"), Some("5"));
        assert_eq!(r.header("x-ratelimit-reset"), Some("0"));
    }
    let r = v.send(Req::post(CHAT, "not json").bearer(TOKEN)).await;
    assert_eq!(r.status, 400);
    assert_eq!(r.header("x-ratelimit-remaining"), Some("5"));
    let r = v.send(chat("anthropic/a")).await;
    assert_eq!(r.header("x-ratelimit-remaining"), Some("4"));
}

#[tokio::test]
async fn an_origin_refusal_takes_no_token_but_carries_the_headers() {
    let up = spawn_upstream(Reply::Json(200, OK.into())).await;
    let v = valet_at_five(&up).await;
    let r = v
        .send(
            Req::post(CHAT, r#"{"model":"anthropic/a"}"#)
                .bearer(TOKEN)
                .origin(WAOS),
        )
        .await;
    assert_eq!(r.status, 403);
    assert_eq!(r.error_code(), "origin_not_allowed");
    assert_eq!(r.header("x-ratelimit-remaining"), Some("5"));
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn requests_refused_before_the_token_carry_no_headers() {
    let up = spawn_upstream(Reply::Json(200, OK.into())).await;
    let v = valet_at_five(&up).await;
    let r = v.send(Req::post(CHAT, BODY)).await;
    assert_eq!(r.status, 401);
    assert_eq!(r.header("x-ratelimit-remaining"), None);
    assert_eq!(r.header("x-ratelimit-reset"), None);
}

#[tokio::test]
async fn a_page_can_read_the_headers() {
    let up = spawn_upstream(Reply::Json(200, OK.into())).await;
    let v = spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        browser_client: format!("origins = [{WAOS:?}]\nmodels = [\"*\"]\nrequests_per_minute = 1"),
        ..ConfigBuilder::default()
    })
    .await;
    let send = || Req::post(CHAT, BODY).bearer(BROWSER_TOKEN).origin(WAOS);
    let r = v.send(send()).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.header("x-ratelimit-remaining"), Some("0"));
    let exposed = r.header("access-control-expose-headers").unwrap();
    for name in ["retry-after", "x-ratelimit-remaining", "x-ratelimit-reset"] {
        assert!(exposed.contains(name), "{exposed}");
    }
    // The 429 is readable from the page too.
    let r = v.send(send()).await;
    assert_eq!(r.status, 429);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
    assert!(r.header("retry-after").is_some());
}

#[tokio::test]
async fn a_streamed_response_carries_the_headers() {
    let up = spawn_upstream(Reply::Sse {
        n: 2,
        interval: std::time::Duration::from_millis(10),
    })
    .await;
    let v = valet_at_five(&up).await;
    let r = v.send(chat("anthropic/a")).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.header("content-type"), Some("text/event-stream"));
    assert_eq!(r.header("x-ratelimit-remaining"), Some("4"));
}
