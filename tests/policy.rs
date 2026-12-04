//! M2 T3: the model allowlist and paid extras on chat and Responses (F13, D1,
//! D27–D29, D33, D34). Every refusal is checked to reach nothing upstream.

mod common;

use common::*;

const CHAT: &str = "/v1/chat/completions";
const RESPONSES: &str = "/v1/responses";
const PATHS: [&str; 2] = [CHAT, RESPONSES];

/// A valet whose clients (local `TOKEN`, and the browser client) may call
/// `anthropic/*` with the given extras.
async fn setup(extras: &str) -> (FakeUpstream, TestValet) {
    let up = spawn_upstream(Reply::Json(200, r#"{"id":"x"}"#.into())).await;
    let lines = format!("models = [\"anthropic/*\"]\nextras = [{extras}]");
    let v = spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        client: lines.clone(),
        browser_client: format!("origins = [{WAOS:?}]\n{lines}"),
        ..ConfigBuilder::default()
    })
    .await;
    (up, v)
}

fn assert_403(r: &Resp, code: &str) {
    assert_eq!(r.status, 403, "{}", r.text());
    assert_eq!(r.error_code(), code, "{}", r.text());
    assert_eq!(r.json()["error"]["type"], "permission_error");
}

/// Send `body` to both paths as the local client; each must be refused with `code`
/// and reach nothing upstream.
async fn refused_everywhere(extras: &str, body: &str, code: &str) -> String {
    let (up, v) = setup(extras).await;
    let mut message = String::new();
    for path in PATHS {
        let r = v.send(Req::post(path, body).bearer(TOKEN)).await;
        assert_403(&r, code);
        message = r.json()["error"]["message"].as_str().unwrap().to_owned();
    }
    assert!(
        up.received().is_empty(),
        "a refused request reached upstream"
    );
    message
}

/// Send `body` to both paths; each must reach upstream with exactly those bytes.
async fn allowed_everywhere(extras: &str, body: &str) {
    let (up, v) = setup(extras).await;
    for path in PATHS {
        let r = v.send(Req::post(path, body).bearer(TOKEN)).await;
        assert_eq!(r.status, 200, "{path}: {}", r.text());
    }
    let got = up.received();
    assert_eq!(got.len(), 2);
    for g in got {
        assert_eq!(g.body, body.as_bytes(), "{}: bytes changed", g.path);
    }
}

#[tokio::test]
async fn an_allowed_model_reaches_upstream_byte_for_byte() {
    allowed_everywhere(
        "",
        "{\"model\": \"anthropic/claude-x\",\n  \"models\":[\"anthropic/claude-y:free\"], \"x\":1}",
    )
    .await;
}

#[tokio::test]
async fn a_model_outside_the_allowlist_is_403() {
    let msg = refused_everywhere("", r#"{"model":"openai/gpt-5"}"#, "model_not_allowed").await;
    assert!(msg.contains("openai/gpt-5"), "{msg}");
}

#[tokio::test]
async fn a_bad_model_hidden_in_models_is_403() {
    let msg = refused_everywhere(
        "",
        r#"{"model":"anthropic/claude-x","models":["anthropic/claude-y","openai/gpt-5"]}"#,
        "model_not_allowed",
    )
    .await;
    assert!(msg.contains("openai/gpt-5"), "{msg}");
}

#[tokio::test]
async fn no_model_is_403() {
    refused_everywhere("", r#"{"messages":[]}"#, "model_not_allowed").await;
}

#[tokio::test]
async fn the_web_plugin_needs_web_search() {
    let body = r#"{"model":"anthropic/claude-x","plugins":[{"id":"web"}]}"#;
    let msg = refused_everywhere("", body, "extra_not_allowed").await;
    assert!(msg.contains("web_search"), "{msg}");
    allowed_everywhere("\"web_search\"", body).await;
}

#[tokio::test]
async fn online_needs_web_search() {
    let body = r#"{"model":"anthropic/claude-x:online"}"#;
    refused_everywhere("", body, "extra_not_allowed").await;
    allowed_everywhere("\"web_search\"", body).await;
}

#[tokio::test]
async fn a_server_tool_needs_its_tool_entry() {
    let body = r#"{"model":"anthropic/claude-x","tools":[{"type":"openrouter:datetime"}]}"#;
    let msg = refused_everywhere("", body, "extra_not_allowed").await;
    assert!(msg.contains("tool:openrouter:datetime"), "{msg}");
    allowed_everywhere("\"tool:openrouter:datetime\"", body).await;
}

#[tokio::test]
async fn function_tools_are_always_allowed() {
    allowed_everywhere(
        "",
        r#"{"model":"anthropic/claude-x","tools":[{"type":"function","name":"f"}]}"#,
    )
    .await;
}

#[tokio::test]
async fn a_wrongly_shaped_models_is_400() {
    let (up, v) = setup("").await;
    for path in PATHS {
        let r = v
            .send(
                Req::post(path, r#"{"model":"anthropic/a","models":"anthropic/b"}"#).bearer(TOKEN),
            )
            .await;
        assert_eq!(r.status, 400, "{}", r.text());
        assert_eq!(r.error_code(), "invalid_request");
    }
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn a_403_to_an_allowed_origin_carries_cors_headers() {
    let (up, v) = setup("").await;
    for body in [
        r#"{"model":"openai/gpt-5"}"#,
        r#"{"model":"anthropic/claude-x:online"}"#,
    ] {
        let r = v
            .send(Req::post(CHAT, body).bearer(BROWSER_TOKEN).origin(WAOS))
            .await;
        assert_eq!(r.status, 403, "{}", r.text());
        assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
        assert_eq!(r.header("vary"), Some("origin"));
    }
    assert!(up.received().is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn a_refusal_is_logged_without_the_body() {
    let logs = capture_logs();
    let (_up, v) = setup("").await;
    v.send(
        Req::post(
            CHAT,
            r#"{"model":"openai/gpt-5","messages":[{"role":"user","content":"SECRETPROMPT"}]}"#,
        )
        .bearer(TOKEN),
    )
    .await;
    let log = logs.text();
    let line = log
        .lines()
        .find(|l| l.contains("refused: request not allowed for client"))
        .unwrap_or_else(|| panic!("no refusal line in:\n{log}"));
    assert!(line.contains(" INFO "), "{line}");
    assert!(line.contains("client=\"test\""), "{line}");
    assert!(line.contains("model_not_allowed"), "{line}");
    assert!(line.contains("openai/gpt-5"), "{line}");
    assert!(!log.contains("SECRETPROMPT"), "{log}");
}
