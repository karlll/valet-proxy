//! M3 T2: `AppState::reload` on a running valet (D36). Clients, `[cors]` and
//! `[upstream]` (key included) apply to the next request; a stream already open runs to
//! the end; `[[listen]]` and `[log]` are reported as needing a restart.

mod common;

use std::time::Duration;

use common::*;
use futures_util::StreamExt;

const CHAT: &str = "/v1/chat/completions";
const EXTRA_TOKEN: &str = "extra";

fn ok_json() -> Reply {
    Reply::Json(200, r#"{"id":"x"}"#.into())
}

/// A third, local client whose token is [`EXTRA_TOKEN`].
fn extra_client() -> String {
    format!(
        "[[client]]\nname = \"extra\"\ntoken_sha256 = \"{}\"\nmodels = [\"*\"]\n",
        valet_proxy::token::sha256_hex(EXTRA_TOKEN)
    )
}

fn builder(up: &FakeUpstream) -> ConfigBuilder {
    ConfigBuilder {
        base_url: up.base_url(),
        ..ConfigBuilder::default()
    }
}

fn with_extra(up: &FakeUpstream) -> ConfigBuilder {
    ConfigBuilder {
        extra: extra_client(),
        ..builder(up)
    }
}

fn chat(token: &str) -> Req {
    Req::post(CHAT, BODY).bearer(token)
}

#[tokio::test]
async fn a_removed_clients_token_is_refused_on_the_next_request() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet(&with_extra(&up)).await;
    assert_eq!(v.send(chat(EXTRA_TOKEN)).await.status, 200);

    v.reload(&builder(&up), TEST_KEY);
    let r = v.send(chat(EXTRA_TOKEN)).await;
    assert_eq!(r.status, 401);
    assert_eq!(r.error_code(), "invalid_api_key");
    // The others are untouched.
    assert_eq!(v.send(chat(TOKEN)).await.status, 200);
    assert_eq!(up.received().len(), 2);
}

#[tokio::test]
async fn an_added_client_works() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet(&builder(&up)).await;
    assert_eq!(v.send(chat(EXTRA_TOKEN)).await.status, 401);

    let r = v.reload(&with_extra(&up), TEST_KEY);
    assert_eq!(r.clients, 3);
    let r = v.send(chat(EXTRA_TOKEN)).await;
    assert_eq!(r.status, 200, "{}", r.text());
    // A new client starts with a full bucket.
    assert_eq!(r.header("x-ratelimit-remaining"), Some("59"));
}

#[tokio::test]
async fn changed_models_apply() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet(&builder(&up)).await;
    assert_eq!(v.send(chat(TOKEN)).await.status, 200);

    v.reload(
        &ConfigBuilder {
            client: "models = [\"other/*\"]".into(),
            ..builder(&up)
        },
        TEST_KEY,
    );
    let r = v.send(chat(TOKEN)).await;
    assert_eq!(r.status, 403);
    assert_eq!(r.error_code(), "model_not_allowed");
    assert_eq!(up.received().len(), 1);
}

#[tokio::test]
async fn an_origin_removed_from_cors_is_refused() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet(&builder(&up)).await;
    let from_dev = || chat(BROWSER_TOKEN).origin(DEV);
    assert_eq!(v.send(from_dev()).await.status, 200);

    v.reload(
        &ConfigBuilder {
            origins: vec![WAOS.into()],
            browser_client: format!("origins = [{WAOS:?}]\nmodels = [\"*\"]"),
            ..builder(&up)
        },
        TEST_KEY,
    );
    let r = v.send(from_dev()).await;
    assert_eq!(r.status, 403);
    assert_eq!(r.error_code(), "origin_not_allowed");
    assert!(!r.has_any_cors_header(), "{:?}", r.headers);
    assert_eq!(
        v.send(chat(BROWSER_TOKEN).origin(WAOS)).await.status,
        200,
        "the remaining origin still works"
    );
}

#[tokio::test]
async fn a_changed_key_reaches_the_upstream_on_the_next_request() {
    const NEW_KEY: &str = "sk-or-v1-VALETTESTKEY-rotated-fedcba9876543210";
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet(&builder(&up)).await;
    assert_eq!(v.send(chat(TOKEN)).await.status, 200);

    v.reload(&builder(&up), NEW_KEY);
    assert_eq!(v.send(chat(TOKEN)).await.status, 200);
    let received = up.received();
    let auth = |i: usize| received[i].header("authorization").unwrap().to_owned();
    assert_eq!(auth(0), format!("Bearer {TEST_KEY}"));
    assert_eq!(auth(1), format!("Bearer {NEW_KEY}"));
}

#[tokio::test]
async fn a_removed_clients_open_stream_runs_to_the_end() {
    let up = spawn_upstream(Reply::Sse {
        n: 8,
        interval: Duration::from_millis(50),
    })
    .await;
    let v = spawn_valet(&with_extra(&up)).await;
    let resp = reqwest::Client::new()
        .post(format!("http://{}{CHAT}", v.addr))
        .bearer_auth(EXTRA_TOKEN)
        .body(r#"{"model":"test/model","stream":true}"#)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let mut stream = resp.bytes_stream();
    let mut text = String::from_utf8(stream.next().await.unwrap().unwrap().to_vec()).unwrap();

    v.reload(&builder(&up), TEST_KEY);
    // New requests with the removed token are refused while the stream goes on.
    assert_eq!(v.send(chat(EXTRA_TOKEN)).await.status, 401);

    while let Some(chunk) = stream.next().await {
        text.push_str(std::str::from_utf8(&chunk.unwrap()).unwrap());
    }
    assert!(text.ends_with("data: [DONE]\n\n"), "{text}");
    assert_eq!(text.matches("data: ").count(), 9, "{text}");
    assert!(up.state.lock().unwrap().completed);
}

#[tokio::test]
async fn listen_and_log_changes_need_a_restart() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet(&builder(&up)).await;
    let docker = ConfigBuilder {
        extra_hosts: vec!["host.docker.internal:{port}".into()],
        ..builder(&up)
    };
    let json_log = ConfigBuilder {
        extra: "[log]\nformat = \"json\"\n".into(),
        ..builder(&up)
    };
    let both = ConfigBuilder {
        extra_hosts: docker.extra_hosts.clone(),
        ..json_log.clone()
    };

    assert!(v.reload(&builder(&up), TEST_KEY).needs_restart.is_empty());
    assert_eq!(v.reload(&docker, TEST_KEY).needs_restart, ["listen"]);
    assert_eq!(v.reload(&json_log, TEST_KEY).needs_restart, ["log"]);
    assert_eq!(v.reload(&both, TEST_KEY).needs_restart, ["listen", "log"]);
    // Still compared with what valet runs, not with the last reload.
    assert_eq!(v.reload(&both, TEST_KEY).needs_restart, ["listen", "log"]);
    assert!(v.reload(&builder(&up), TEST_KEY).needs_restart.is_empty());
}

#[tokio::test]
async fn a_listen_change_does_not_apply_until_restart() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet(&builder(&up)).await;
    v.reload(
        &ConfigBuilder {
            extra_hosts: vec!["host.docker.internal:{port}".into()],
            ..builder(&up)
        },
        TEST_KEY,
    );
    let host = format!("host.docker.internal:{}", v.addr.port());
    let r = v.send(chat(TOKEN).header("Host", &host)).await;
    assert_eq!(r.status, 421);
    assert_eq!(v.send(chat(TOKEN)).await.status, 200);
}
