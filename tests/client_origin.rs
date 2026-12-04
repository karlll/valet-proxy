//! M2 T2: the per-client origin rule (F15, pipeline step 6). A browser client's token
//! is accepted only with one of its own origins; a local program's token (no `origins`)
//! only without an `Origin`.

mod common;

use common::*;

const CHAT: &str = "/v1/chat/completions";

fn ok_json() -> Reply {
    Reply::Json(200, r#"{"id":"x"}"#.into())
}

/// The browser client lists only waos; `[cors].origins` holds waos and the dev origin.
/// The local client (`TOKEN`) lists none.
async fn setup() -> (FakeUpstream, TestValet) {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        browser_client: format!("origins = [{WAOS:?}]\nmodels = [\"*\"]"),
        ..ConfigBuilder::default()
    })
    .await;
    (up, v)
}

fn assert_refused(r: &Resp) {
    assert_eq!(r.status, 403, "{}", r.text());
    assert_eq!(r.error_code(), "origin_not_allowed");
    assert_eq!(r.json()["error"]["type"], "permission_error");
}

#[tokio::test]
async fn browser_client_with_its_origin_reaches_upstream() {
    let (up, v) = setup().await;
    let r = v
        .send(Req::post(CHAT, "{}").bearer(BROWSER_TOKEN).origin(WAOS))
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
    assert_eq!(up.received().len(), 1);
}

#[tokio::test]
async fn browser_client_without_origin_is_403() {
    let (up, v) = setup().await;
    let r = v.send(Req::post(CHAT, "{}").bearer(BROWSER_TOKEN)).await;
    assert_refused(&r);
    assert!(!r.has_any_cors_header());
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn browser_client_from_another_allowed_origin_is_403_with_cors_headers() {
    let (up, v) = setup().await;
    let r = v
        .send(Req::post(CHAT, "{}").bearer(BROWSER_TOKEN).origin(DEV))
        .await;
    assert_refused(&r);
    // DEV is in `[cors].origins`, so the browser can read the refusal (plan choice 3).
    assert_eq!(r.header("access-control-allow-origin"), Some(DEV));
    assert_eq!(r.header("vary"), Some("origin"));
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn local_client_without_origin_reaches_upstream() {
    let (up, v) = setup().await;
    let r = v.send(Req::post(CHAT, "{}").bearer(TOKEN)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    assert!(!r.has_any_cors_header());
    assert_eq!(up.received().len(), 1);
}

#[tokio::test]
async fn local_client_from_a_browser_is_403_with_cors_headers() {
    let (up, v) = setup().await;
    let r = v
        .send(Req::post(CHAT, "{}").bearer(TOKEN).origin(WAOS))
        .await;
    assert_refused(&r);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn the_rule_applies_to_models_too() {
    let (up, v) = setup().await;
    let r = v
        .send(Req::get("/v1/models").bearer(TOKEN).origin(WAOS))
        .await;
    assert_refused(&r);
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn preflight_is_unchanged() {
    // A preflight carries no token, so no client rule applies: 204 for DEV, which only
    // `[cors].origins` lists.
    let (up, v) = setup().await;
    let r = v
        .send(
            Req::new("OPTIONS", CHAT)
                .origin(DEV)
                .header("Access-Control-Request-Method", "POST")
                .header(
                    "Access-Control-Request-Headers",
                    "authorization, content-type",
                ),
        )
        .await;
    assert_eq!(r.status, 204);
    assert_eq!(r.header("access-control-allow-origin"), Some(DEV));
    assert!(up.received().is_empty());
}

#[tokio::test]
async fn an_unknown_token_is_still_401_not_403() {
    // Step 5 before step 6: a wrong token from a browser says nothing about origins.
    let (_up, v) = setup().await;
    let r = v
        .send(Req::post(CHAT, "{}").bearer("wrong").origin(DEV))
        .await;
    assert_eq!(r.status, 401);
    assert_eq!(r.error_code(), "invalid_api_key");
}

#[tokio::test(flavor = "current_thread")]
async fn the_refusal_is_logged_with_client_and_origin() {
    let logs = capture_logs();
    let (_up, v) = setup().await;
    v.send(Req::post(CHAT, "{}").bearer(BROWSER_TOKEN).origin(DEV))
        .await;
    let log = logs.text();
    let line = log
        .lines()
        .find(|l| l.contains("refused: origin not allowed for client"))
        .unwrap_or_else(|| panic!("no refusal line in:\n{log}"));
    assert!(line.contains(" INFO "), "{line}");
    assert!(
        line.contains("client=\"browser\"") || line.contains("client=browser"),
        "{line}"
    );
    assert!(line.contains(DEV), "{line}");
    assert!(!log.contains(BROWSER_TOKEN_SHA256), "{log}");
}
