//! `GET /v1/models`: forwarded with its query string (D22, M1 T2), and its 200 answer
//! filtered by the client's allowlist (D32, M2 T4).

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

// --- M2 T4: the filter (D32) ---

const FOUR: &[&str] = &["anthropic/a", "anthropic/b:free", "openai/c", "x/y:batch"];

async fn valet_with_models(up: &FakeUpstream, models: &str) -> TestValet {
    spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        client: format!("models = {models}"),
        ..ConfigBuilder::default()
    })
    .await
}

fn ids(r: &Resp) -> Vec<String> {
    r.json()["data"]
        .as_array()
        .unwrap_or_else(|| panic!("no data array: {}", r.text()))
        .iter()
        .map(|e| e["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn a_client_sees_only_the_models_it_may_call() {
    let up = spawn_upstream(Reply::Json(200, models_list(FOUR))).await;
    let v = valet_with_models(&up, r#"["anthropic/*"]"#).await;
    let r = v.send(Req::get(MODELS).bearer(TOKEN)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert_eq!(ids(&r), ["anthropic/a", "anthropic/b:free"]);

    // Every kept entry and every other top-level field is as the upstream sent it.
    let upstream: serde_json::Value = serde_json::from_str(&models_list(FOUR)).unwrap();
    let got = r.json();
    assert_eq!(got["data"][0], upstream["data"][0]);
    assert_eq!(got["data"][1], upstream["data"][1]);
    let keys: Vec<_> = got.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["data", "next"]);
    assert_eq!(got["next"], serde_json::Value::Null);
}

#[tokio::test]
async fn star_still_drops_a_suffix_that_is_not_allowed() {
    let up = spawn_upstream(Reply::Json(200, models_list(FOUR))).await;
    let v = valet_with_models(&up, r#"["*"]"#).await;
    let r = v.send(Req::get(MODELS).bearer(TOKEN)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(ids(&r), ["anthropic/a", "anthropic/b:free", "openai/c"]);
}

#[tokio::test]
async fn the_filter_uses_the_calling_clients_allowlist() {
    let up = spawn_upstream(Reply::Json(200, models_list(FOUR))).await;
    let v = spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        client: r#"models = ["anthropic/*"]"#.into(),
        browser_client: format!("origins = [{WAOS:?}]\nmodels = [\"openai/*\"]"),
        ..ConfigBuilder::default()
    })
    .await;
    let r = v
        .send(Req::get(MODELS).bearer(BROWSER_TOKEN).origin(WAOS))
        .await;
    assert_eq!(ids(&r), ["openai/c"]);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
}

#[tokio::test]
async fn an_upstream_error_passes_through_unfiltered() {
    let body = r#"{"error":{"message":"boom","code":500},"data":[{"id":"openai/c"}]}"#;
    let up = spawn_upstream(Reply::Json(500, body.into())).await;
    let v = valet_with_models(&up, r#"["anthropic/*"]"#).await;
    let r = v.send(Req::get(MODELS).bearer(TOKEN)).await;
    assert_eq!(r.status, 500);
    assert_eq!(r.text(), body);
}

#[tokio::test(flavor = "current_thread")]
async fn a_list_that_is_not_json_is_502() {
    let logs = capture_logs();
    let up = spawn_upstream(Reply::Json(200, "<html>MARKER-BODY</html>".into())).await;
    let v = valet_with_models(&up, r#"["*"]"#).await;
    let r = v.send(Req::get(MODELS).bearer(TOKEN)).await;
    assert_eq!(r.status, 502);
    assert_eq!(r.error_code(), "upstream_invalid_response");
    assert_eq!(r.json()["error"]["type"], "api_error");
    assert!(!r.text().contains("MARKER-BODY"));
    let logs = logs.text();
    assert!(logs.contains("upstream model list not usable"), "{logs}");
    assert!(!logs.contains("MARKER-BODY"), "the body was logged: {logs}");
}

#[tokio::test]
async fn a_list_of_the_wrong_shape_is_502() {
    for body in ["[]", "{}", r#"{"data":{"id":"openai/c"}}"#] {
        let up = spawn_upstream(Reply::Json(200, body.into())).await;
        let v = valet_with_models(&up, r#"["*"]"#).await;
        let r = v.send(Req::get(MODELS).bearer(TOKEN)).await;
        assert_eq!(r.status, 502, "{body}");
        assert_eq!(r.error_code(), "upstream_invalid_response", "{body}");
    }
}

#[tokio::test]
async fn a_list_over_16_mib_is_502() {
    // Valid JSON, so only the size can be the reason.
    let pad = "x".repeat(valet_proxy::upstream::MAX_MODELS_BYTES);
    let body = format!(r#"{{"data":[{{"id":"openai/c"}}],"pad":"{pad}"}}"#);
    let up = spawn_upstream(Reply::Json(200, body)).await;
    let v = valet_with_models(&up, r#"["*"]"#).await;
    let r = v.send(Req::get(MODELS).bearer(TOKEN)).await;
    assert_eq!(r.status, 502);
    assert_eq!(r.error_code(), "upstream_invalid_response");
}

#[tokio::test]
async fn a_list_just_under_the_cap_is_filtered() {
    let head = r#"{"data":[{"id":"openai/c"}],"pad":""#;
    let pad = "x".repeat(valet_proxy::upstream::MAX_MODELS_BYTES - head.len() - 2);
    let body = format!(r#"{head}{pad}"}}"#);
    assert_eq!(body.len(), valet_proxy::upstream::MAX_MODELS_BYTES);
    let up = spawn_upstream(Reply::Json(200, body)).await;
    let v = valet_with_models(&up, r#"["*"]"#).await;
    let r = v.send(Req::get(MODELS).bearer(TOKEN)).await;
    assert_eq!(r.status, 200, "{}", &r.text()[..200.min(r.text().len())]);
    assert_eq!(ids(&r), ["openai/c"]);
}
