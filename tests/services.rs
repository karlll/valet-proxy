//! M5 T1 (#36): inference is there only with `[upstream]` (D41), and a client for git only
//! cannot use it.

mod common;

use common::*;

const CHAT: &str = "/v1/chat/completions";

fn git_only() -> ConfigBuilder {
    ConfigBuilder {
        inference: false,
        git_hosts: vec!["github.com".into()],
        client: "git_read = [\"github.com/*\"]".into(),
        browser_client: format!("origins = [{WAOS:?}]\ngit_read = [\"github.com/*\"]"),
        ..ConfigBuilder::default()
    }
}

/// 404 comes before the token check, as for any path valet does not serve (S12).
#[tokio::test]
async fn without_upstream_the_v1_paths_do_not_exist() {
    let v = spawn_valet(&git_only()).await;
    for req in [
        Req::post(CHAT, BODY).bearer(TOKEN),
        Req::post(CHAT, BODY),
        Req::post("/v1/responses", BODY).bearer(TOKEN),
        Req::get("/v1/models").bearer(TOKEN),
    ] {
        let r = v.send(req).await;
        assert_eq!(r.status, 404, "{}", r.text());
        assert_eq!(r.error_code(), "not_found");
    }
    // A browser can read the 404.
    let r = v.send(Req::post(CHAT, BODY).origin(WAOS)).await;
    assert_eq!(r.status, 404);
    assert_eq!(r.header("access-control-allow-origin"), Some(WAOS));
}

#[tokio::test]
async fn without_upstream_their_preflights_are_refused() {
    let preflight = || {
        Req::new("OPTIONS", CHAT)
            .origin(WAOS)
            .header("Access-Control-Request-Method", "POST")
    };
    let v = spawn_valet(&git_only()).await;
    let r = v.send(preflight()).await;
    assert_eq!(r.status, 403);
    assert!(!r.has_any_cors_header(), "{:?}", r.headers);
    let v = spawn_valet(&ConfigBuilder::default()).await;
    assert_eq!(v.send(preflight()).await.status, 204);
}

#[tokio::test]
async fn a_client_for_git_only_may_call_no_model() {
    let up = spawn_upstream(Reply::Json(200, models_list(&["a/b"]))).await;
    let v = spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        inference: true,
        ..git_only()
    })
    .await;
    let r = v.send(Req::post(CHAT, BODY).bearer(TOKEN)).await;
    assert_eq!(r.status, 403);
    assert_eq!(r.error_code(), "model_not_allowed");
    assert!(up.received().is_empty());
    let r = v.send(Req::get("/v1/models").bearer(TOKEN)).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.json()["data"], serde_json::json!([]));
}
