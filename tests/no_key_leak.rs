//! M0 T7, extended in M1 and M2: the upstream key appears in no response (status
//! line, headers, body) and no log line, text or JSON, in any scenario valet serves.
//! The fake upstream is the only place it may arrive.

mod common;

use std::time::Duration;

use common::*;
use futures_util::StreamExt;
use valet_proxy::upstream::Timeouts;

const CHAT: &str = "/v1/chat/completions";

/// Fragments of the key: the whole of it, and a distinctive part, so a truncated or
/// re-encoded copy is caught too.
fn leaks(haystack: &[u8]) -> bool {
    let text = String::from_utf8_lossy(haystack);
    text.contains(TEST_KEY) || text.contains("VALETTESTKEY")
}

fn preflight(origin: &str, headers: &str) -> Req {
    Req::new("OPTIONS", CHAT)
        .origin(origin)
        .header("Access-Control-Request-Method", "POST")
        .header("Access-Control-Request-Headers", headers)
}

/// Read a streamed response from valet through reqwest; with `abort_after`, drop it
/// after that many chunks. Returns the status line and headers as text, and the body.
async fn stream(v: &TestValet, abort_after: Option<usize>) -> Vec<u8> {
    let resp = reqwest::Client::new()
        .post(format!("http://{}{CHAT}", v.addr))
        .bearer_auth(BROWSER_TOKEN)
        .header("Origin", WAOS)
        .body(r#"{"model":"test/model","stream":true}"#)
        .send()
        .await
        .unwrap();
    let mut seen = format!("{:?} {}\n", resp.version(), resp.status()).into_bytes();
    for (n, val) in resp.headers() {
        seen.extend_from_slice(format!("{n}: ").as_bytes());
        seen.extend_from_slice(val.as_bytes());
        seen.push(b'\n');
    }
    let mut body = resp.bytes_stream();
    let mut chunks = 0;
    // A cut stream ends in an error after the chunks that did arrive.
    while let Some(Ok(c)) = body.next().await {
        seen.extend_from_slice(&c);
        chunks += 1;
        if abort_after == Some(chunks) {
            break;
        }
    }
    seen
}

#[tokio::test(flavor = "current_thread")]
async fn the_key_leaks_nowhere() {
    let logs = capture_logs_text_and_json();
    let mut seen: Vec<(&str, Vec<u8>)> = Vec::new();

    // A valet in front of a fake upstream that answers 200 JSON.
    let up_ok = spawn_upstream(Reply::Json(200, r#"{"id":"ok","choices":[]}"#.into())).await;
    let v = spawn_valet_with(&up_ok).await;
    let big = format!("{{\"x\":\"{}\"}}", "a".repeat(4 * 1024 * 1024));
    let cases: Vec<(&str, Req)> = vec![
        ("421 Host", Req::get("/x").header("Host", "evil.example")),
        (
            "403 Origin",
            Req::post(CHAT, BODY)
                .origin("https://evil.example")
                .bearer(TOKEN),
        ),
        (
            "204 preflight",
            preflight(WAOS, "authorization, content-type"),
        ),
        ("403 preflight", preflight(WAOS, "x-custom")),
        (
            "401 wrong token",
            Req::post(CHAT, BODY).origin(WAOS).bearer("wrong"),
        ),
        ("401 no token", Req::post(CHAT, BODY)),
        (
            "404 path",
            Req::post("/v1/other", BODY)
                .origin(WAOS)
                .bearer(BROWSER_TOKEN),
        ),
        ("404 method", Req::get(CHAT).bearer(TOKEN)),
        (
            "400 not JSON",
            Req::post(CHAT, "nope").origin(WAOS).bearer(BROWSER_TOKEN),
        ),
        ("413 too large", Req::post(CHAT, &big).bearer(TOKEN)),
        (
            "200 JSON",
            Req::post(CHAT, BODY).origin(WAOS).bearer(BROWSER_TOKEN),
        ),
        (
            "200 responses",
            Req::post("/v1/responses", BODY)
                .origin(WAOS)
                .bearer(BROWSER_TOKEN),
        ),
        // The fake's chat-shaped body is no model list (D32).
        (
            "502 models not a list",
            Req::get("/v1/models?category=programming")
                .origin(WAOS)
                .bearer(BROWSER_TOKEN),
        ),
        ("401 models", Req::get("/v1/models").origin(WAOS)),
        // F15: a local token with an Origin, a browser token without one.
        (
            "403 client origin, local",
            Req::post(CHAT, BODY).origin(WAOS).bearer(TOKEN),
        ),
        (
            "403 client origin, browser",
            Req::post(CHAT, BODY).bearer(BROWSER_TOKEN),
        ),
    ];
    for (name, req) in cases {
        seen.push((name, v.send(req).await.raw));
    }

    // M2 policy: a client allowed `anthropic/*`, no extras, 3 requests a minute, in
    // front of an upstream whose answer is a model list.
    let up_list = spawn_upstream(Reply::Json(
        200,
        models_list(&["anthropic/claude-x", "openai/gpt-5"]),
    ))
    .await;
    let vp = spawn_valet(&ConfigBuilder {
        base_url: up_list.base_url(),
        client: "models = [\"anthropic/*\"]\nrequests_per_minute = 3".into(),
        ..ConfigBuilder::default()
    })
    .await;
    let policy_cases: Vec<(&str, Req)> = vec![
        (
            "403 model",
            Req::post(CHAT, r#"{"model":"openai/gpt-5"}"#).bearer(TOKEN),
        ),
        (
            "403 model in models",
            Req::post(
                CHAT,
                r#"{"model":"anthropic/claude-x","models":["openai/gpt-5"]}"#,
            )
            .bearer(TOKEN),
        ),
        (
            "403 extra",
            Req::post(CHAT, r#"{"model":"anthropic/claude-x:online"}"#).bearer(TOKEN),
        ),
        ("200 models filtered", Req::get("/v1/models").bearer(TOKEN)),
        (
            "200 allowed model",
            Req::post(CHAT, r#"{"model":"anthropic/claude-x"}"#).bearer(TOKEN),
        ),
        (
            "200 allowed model again",
            Req::post(CHAT, r#"{"model":"anthropic/claude-x"}"#).bearer(TOKEN),
        ),
        (
            "429 rate limit",
            Req::post(CHAT, r#"{"model":"anthropic/claude-x"}"#).bearer(TOKEN),
        ),
    ];
    for (name, req) in policy_cases {
        seen.push((name, vp.send(req).await.raw));
    }

    // Upstream 4xx with a body, passed through.
    let up_429 = spawn_upstream(Reply::Json(
        429,
        r#"{"error":{"message":"slow down"}}"#.into(),
    ))
    .await;
    let v429 = spawn_valet_with(&up_429).await;
    seen.push((
        "429 upstream",
        v429.send(Req::post(CHAT, BODY).origin(WAOS).bearer(BROWSER_TOKEN))
            .await
            .raw,
    ));

    // Unreachable upstream (closed port).
    let v502 = spawn_valet(&ConfigBuilder::default()).await;
    seen.push((
        "502 unreachable",
        v502.send(Req::post(CHAT, BODY).origin(WAOS).bearer(BROWSER_TOKEN))
            .await
            .raw,
    ));

    // Upstream too slow to send headers: 504.
    let short = Timeouts {
        connect: Duration::from_secs(1),
        headers: Duration::from_millis(200),
        stream_idle: Duration::from_millis(200),
    };
    let up_slow = spawn_upstream(Reply::Delay(Duration::from_secs(1))).await;
    let v504 = spawn_valet_timeouts(
        &ConfigBuilder {
            base_url: up_slow.base_url(),
            ..ConfigBuilder::default()
        },
        short,
    )
    .await;
    seen.push((
        "504 timeout",
        v504.send(Req::post(CHAT, BODY).origin(WAOS).bearer(BROWSER_TOKEN))
            .await
            .raw,
    ));

    // A stream that stalls and is cut by the idle limit.
    let up_stall = spawn_upstream(Reply::SseStall {
        n: 2,
        stall: Duration::from_secs(1),
    })
    .await;
    let vstall = spawn_valet_timeouts(
        &ConfigBuilder {
            base_url: up_stall.base_url(),
            ..ConfigBuilder::default()
        },
        short,
    )
    .await;
    seen.push(("idle cut", stream(&vstall, None).await));

    // A full stream, and one aborted after the first chunk.
    let up_sse = spawn_upstream(Reply::Sse {
        n: 3,
        interval: Duration::from_millis(20),
    })
    .await;
    let vs = spawn_valet_with(&up_sse).await;
    seen.push(("200 stream", stream(&vs, None).await));
    let up_cut = spawn_upstream(Reply::Sse {
        n: 50,
        interval: Duration::from_millis(20),
    })
    .await;
    let vc = spawn_valet_with(&up_cut).await;
    seen.push(("aborted stream", stream(&vc, Some(1)).await));
    assert!(
        up_cut
            .wait_disconnect(Duration::from_secs(1))
            .await
            .is_some()
    );

    // The scenarios really ran, and the key really was in play.
    let statuses: Vec<String> = seen
        .iter()
        .map(|(n, raw)| {
            format!(
                "{n}: {}",
                String::from_utf8_lossy(raw).lines().next().unwrap_or("")
            )
        })
        .collect();
    for (name, raw) in &seen {
        assert!(!raw.is_empty(), "{name}: no response");
        // A name that starts with a status must get it, so scenarios cannot drift.
        if let Some(code) = name.split(' ').next().filter(|c| c.parse::<u16>().is_ok()) {
            let line = String::from_utf8_lossy(raw);
            let status = line.lines().next().unwrap_or("");
            assert!(
                status.split(' ').nth(1) == Some(code),
                "{name}: got {status}"
            );
        }
    }
    let listed = String::from_utf8_lossy(
        &seen
            .iter()
            .find(|(n, _)| *n == "200 models filtered")
            .unwrap()
            .1,
    )
    .into_owned();
    assert!(
        listed.contains("anthropic/claude-x") && !listed.contains("openai/gpt-5"),
        "{listed}"
    );
    for up in [
        &up_ok, &up_list, &up_429, &up_slow, &up_stall, &up_sse, &up_cut,
    ] {
        let got = up.received();
        assert!(!got.is_empty());
        assert_eq!(
            got[0].header("authorization"),
            Some(format!("Bearer {TEST_KEY}").as_str())
        );
    }

    for (name, raw) in &seen {
        assert!(
            !leaks(raw),
            "{name} leaks the key:\n{}",
            String::from_utf8_lossy(raw)
        );
    }
    let log = logs.text();
    let json_lines = log
        .lines()
        .filter(|l| serde_json::from_str::<serde_json::Value>(l).is_ok())
        .count();
    let text_lines = log.lines().count() - json_lines;
    assert!(
        json_lines > 50 && text_lines > 50,
        "logs were not captured at trace level in both formats ({text_lines} text, {json_lines} JSON):\n{log}"
    );
    for line in log.lines() {
        assert!(!leaks(line.as_bytes()), "log line leaks the key: {line}");
    }
    println!(
        "{} scenarios, {text_lines} text and {json_lines} JSON log lines, no leaks:\n{}",
        seen.len(),
        statuses.join("\n")
    );
}
