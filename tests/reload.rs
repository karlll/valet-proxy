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

/// Both services on, each client with models and git rights.
fn both(up: &FakeUpstream) -> ConfigBuilder {
    ConfigBuilder {
        git_hosts: vec!["github.com".into()],
        client: "models = [\"*\"]\ngit_read = [\"github.com/*\"]".into(),
        ..builder(up)
    }
}

/// Git only: neither client may use models.
fn git_only(up: &FakeUpstream) -> ConfigBuilder {
    ConfigBuilder {
        inference: false,
        client: "git_read = [\"github.com/*\"]".into(),
        browser_client: "git_read = [\"github.com/*\"]".into(),
        ..both(up)
    }
}

#[tokio::test]
async fn upstream_and_git_can_be_added_and_removed() {
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet(&builder(&up)).await;
    assert_eq!(v.state.live().config.services(), "inference");
    assert_eq!(v.send(chat(TOKEN)).await.status, 200);

    v.reload(&both(&up), TEST_KEY);
    assert_eq!(v.state.live().config.services(), "inference, git");
    assert_eq!(v.send(chat(TOKEN)).await.status, 200);

    v.reload(&git_only(&up), TEST_KEY);
    assert_eq!(v.state.live().config.services(), "git");
    assert!(v.state.live().key.is_none());
    assert_eq!(v.send(chat(TOKEN)).await.status, 404);

    v.reload(&builder(&up), TEST_KEY);
    assert_eq!(v.state.live().config.services(), "inference");
    assert_eq!(v.send(chat(TOKEN)).await.status, 200);
}

#[tokio::test]
async fn a_client_keeps_both_its_buckets() {
    use std::time::Instant;
    let up = spawn_upstream(ok_json()).await;
    let v = spawn_valet(&both(&up)).await;
    let left = |l: &valet_proxy::ratelimit::Limiter| l.peek("test", Instant::now()).unwrap();
    assert_eq!(v.send(chat(TOKEN)).await.status, 200);
    // Taking from one bucket leaves the other alone.
    assert_eq!(left(v.state.limiter()).remaining, 59);
    assert_eq!(left(v.state.git_limiter()).remaining, 300);
    for _ in 0..100 {
        v.state.git_limiter().take("test", Instant::now());
    }

    v.reload(&both(&up), TEST_KEY);
    // A token or two may have been refilled meanwhile.
    assert!((200..210).contains(&left(v.state.git_limiter()).remaining));
    assert!((59..=60).contains(&left(v.state.limiter()).remaining));
}

/// `[git]` is served on loopback only (D45). A reload keeps the running `[[listen]]`, so
/// one that adds `[git]` to a valet listening elsewhere fails, though the new file is
/// valid in itself.
#[test]
fn a_reload_cannot_add_git_to_a_valet_that_is_not_on_loopback() {
    let config = |address: &str, services: &str, client: &str| {
        format!(
            "[[listen]]\naddress = \"{address}\"\nhosts = [\"x\"]\n{services}\n[[client]]\nname = \"c\"\ntoken_sha256 = \"{TOKEN_SHA256}\"\n{client}\n"
        )
    };
    let running = config(
        "192.168.1.5:8080",
        "[upstream]\nkey_env = \"K\"",
        "models = [\"*\"]",
    );
    let mut running = valet_proxy::config::parse(&running).unwrap();
    running.validate().unwrap();
    let key = valet_proxy::key::load_with_env(running.upstream.as_ref().unwrap(), |_| {
        Ok(TEST_KEY.to_owned())
    })
    .unwrap();
    let state = valet_proxy::AppState::new(running, Some(key), Default::default()).unwrap();

    let path = std::env::temp_dir().join(format!("valet-reload-git-{}.toml", std::process::id()));
    let new = config(
        "127.0.0.1:8080",
        "[git]\nhosts = [\"github.com\"]",
        "git_read = [\"github.com/*\"]",
    );
    std::fs::write(&path, new).unwrap();
    let err = state.reload_from_file(&path).unwrap_err();
    std::fs::remove_file(&path).unwrap();
    assert!(err.contains("restart"), "{err}");
    assert_eq!(state.live().config.services(), "inference");
}

/// M6 T1: a git-only config with one `[[git.credential]]` whose token is in `token_file`.
fn credential_config(token_file: &std::path::Path) -> String {
    format!(
        "[[listen]]\naddress = \"127.0.0.1:8080\"\nhosts = [\"x\"]\n\n[git]\nhosts = [\"github.com\"]\n\n\
         [[git.credential]]\nname = \"github\"\nrepos = [\"github.com/owner/repo\"]\nclients = [\"c\"]\n\
         token_file = \"{}\"\n\n[[client]]\nname = \"c\"\ntoken_sha256 = \"{TOKEN_SHA256}\"\n\
         git_read = [\"github.com/*\"]\n",
        token_file.display()
    )
}

/// A reload rereads the token files (D59); one that cannot be read keeps the running
/// config and its tokens, and the error names the credential, not the token.
#[test]
fn a_reload_rereads_token_files_all_or_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("valet-reload-cred-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let token = dir.join("github.token");
    let write_token = |text: &str, mode: u32| {
        std::fs::write(&token, text).unwrap();
        std::fs::set_permissions(&token, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    let config_path = dir.join("valet.toml");
    std::fs::write(&config_path, credential_config(&token)).unwrap();

    write_token("ghp_FIRSTTOKEN0123456789abcdefABCDEF01\n", 0o600);
    let running = valet_proxy::config::load(&config_path).unwrap();
    let credentials = test_credentials(&running);
    let state = valet_proxy::AppState::new(running, None, credentials).unwrap();
    assert_eq!(state.live().credentials().len(), 1);

    write_token("ghp_SECONDTOKEN123456789abcdefABCDEF01\n", 0o600);
    let reloaded = state.reload_from_file(&config_path).unwrap();
    assert_eq!(reloaded.credentials, 1);

    let secret = "ghp_THIRDTOKEN0123456789abcdefABCDEF01";
    write_token(secret, 0o644);
    let err = state.reload_from_file(&config_path).unwrap_err();
    assert!(
        err.contains("\"github\"") && err.contains("chmod 600"),
        "{err}"
    );
    assert!(!err.contains(secret), "{err}");
    // The running config keeps its credential.
    assert_eq!(
        state.live().credentials().names().collect::<Vec<_>>(),
        ["github"]
    );

    std::fs::remove_file(&token).unwrap();
    let err = state.reload_from_file(&config_path).unwrap_err();
    assert!(err.contains("cannot read token file"), "{err}");
    assert_eq!(state.live().credentials().len(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A reload error that quotes config text does not show a running token, even one with
/// no host's prefix (D57).
#[test]
fn a_reload_error_does_not_show_a_running_token() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("valet-reload-redact-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let token_path = dir.join("github.token");
    let token = "plainTokenWithoutAnyPrefix0123";
    std::fs::write(&token_path, token).unwrap();
    std::fs::set_permissions(&token_path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let config_path = dir.join("valet.toml");
    std::fs::write(&config_path, credential_config(&token_path)).unwrap();
    let running = valet_proxy::config::load(&config_path).unwrap();
    let credentials = test_credentials(&running);
    let state = valet_proxy::AppState::new(running, None, credentials).unwrap();

    // The token pasted into the config, where it does not parse.
    let broken = credential_config(&token_path)
        .replace("[[client]]", &format!("token = {token}\n\n[[client]]"));
    std::fs::write(&config_path, broken).unwrap();
    let err = state.reload_from_file(&config_path).unwrap_err();
    assert!(err.contains(valet_proxy::key::REDACTED), "{err}");
    assert!(!err.contains(token), "{err}");
    std::fs::remove_dir_all(&dir).unwrap();
}
