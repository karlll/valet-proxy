//! M2 T6: the access log names the client and the model it asked for (S9, D15, D31),
//! and never any body text.

mod common;

use common::*;

const CHAT: &str = "/v1/chat/completions";
/// Body text that must never reach a log line.
const MARKER: &str = "PROMPT-MARKER-7f3a";

/// The captured access line (message `request`) for `path`.
fn access_line<'l>(logs: &'l str, path: &str) -> &'l str {
    logs.lines()
        .find(|l| {
            l.contains("valet_proxy::pipeline: request ") && l.contains(&format!("path=\"{path}\""))
        })
        .unwrap_or_else(|| panic!("no access line for {path} in:\n{logs}"))
}

#[tokio::test(flavor = "current_thread")]
async fn a_chat_call_logs_client_model_status_and_latency() {
    let logs = capture_logs();
    let up = spawn_upstream(Reply::Json(200, r#"{"id":"x"}"#.into())).await;
    let v = spawn_valet_with(&up).await;
    let body =
        format!(r#"{{"model":"test/model","messages":[{{"role":"user","content":"{MARKER}"}}]}}"#);
    let r = v.send(Req::post(CHAT, &body).bearer(TOKEN)).await;
    assert_eq!(r.status, 200, "{}", r.text());

    let text = logs.text();
    let line = access_line(&text, CHAT);
    assert!(line.contains("client=\"test\""), "{line}");
    assert!(line.contains("model=\"test/model\""), "{line}");
    assert!(line.contains("status=200"), "{line}");
    assert!(line.contains("latency_ms="), "{line}");
    assert!(!text.contains(MARKER), "body text in the log:\n{text}");
}

#[tokio::test(flavor = "current_thread")]
async fn a_refused_model_is_logged_too() {
    let logs = capture_logs();
    let up = spawn_upstream(Reply::Json(200, r#"{"id":"x"}"#.into())).await;
    let v = spawn_valet(&ConfigBuilder {
        base_url: up.base_url(),
        client: "models = [\"anthropic/*\"]".into(),
        ..ConfigBuilder::default()
    })
    .await;
    let body = format!(r#"{{"model":"openai/gpt-5","input":"{MARKER}"}}"#);
    let r = v.send(Req::post(CHAT, &body).bearer(TOKEN)).await;
    assert_eq!(r.status, 403, "{}", r.text());

    let text = logs.text();
    let line = access_line(&text, CHAT);
    assert!(line.contains("client=\"test\""), "{line}");
    assert!(line.contains("model=\"openai/gpt-5\""), "{line}");
    assert!(line.contains("status=403"), "{line}");
    assert!(!text.contains(MARKER), "body text in the log:\n{text}");
    assert!(up.received().is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn without_a_model_the_field_is_a_dash() {
    let logs = capture_logs();
    let v = spawn_valet(&ConfigBuilder::default()).await;
    let r = v.send(Req::get("/v1/models").bearer(TOKEN)).await;
    assert_eq!(r.status, 502, "{}", r.text());
    let text = logs.text();
    let line = access_line(&text, "/v1/models");
    assert!(line.contains("model=\"-\""), "{line}");
}

#[tokio::test(flavor = "current_thread")]
async fn a_long_model_is_clipped_in_the_log() {
    let logs = capture_logs();
    let up = spawn_upstream(Reply::Json(200, r#"{"id":"x"}"#.into())).await;
    let v = spawn_valet_with(&up).await;
    let long = format!("test/{}", "m".repeat(500));
    let r = v
        .send(Req::post(CHAT, &format!(r#"{{"model":"{long}"}}"#)).bearer(TOKEN))
        .await;
    assert_eq!(r.status, 200, "{}", r.text());
    let text = logs.text();
    let line = access_line(&text, CHAT);
    assert!(!line.contains(&long), "{line}");
    assert!(
        line.contains(&format!("model=\"test/{}…\"", "m".repeat(115))),
        "{line}"
    );
}

/// M5 T4 (#39, plan choice 7): `git` is `read` or `push` for git's requests, `-`
/// otherwise; the query is not logged.
#[tokio::test(flavor = "current_thread")]
async fn git_requests_log_read_or_push() {
    let logs = capture_logs();
    let v = spawn_valet(&ConfigBuilder {
        git_hosts: vec!["github.com".into()],
        client: "models = [\"*\"]\ngit_read = [\"github.com/*\"]".into(),
        ..ConfigBuilder::default()
    })
    .await;
    let fetch = "/git/github.com/o/r/info/refs";
    let push = "/git/github.com/o/r/git-receive-pack";
    let r = v
        .send(Req::get(&format!("{fetch}?service=git-upload-pack")).header("X-Valet-Token", TOKEN))
        .await;
    assert_eq!(r.status, 502, "{}", r.text());
    let r = v
        .send(Req::post(push, "0000").header("X-Valet-Token", TOKEN))
        .await;
    assert_eq!(r.status, 403, "{}", r.text());
    let r = v.send(Req::get("/git/github.com/o/r/HEAD")).await;
    assert_eq!(r.status, 404);
    v.send(Req::get("/v1/models").bearer(TOKEN)).await;

    let text = logs.text();
    let line = access_line(&text, fetch);
    assert!(line.contains("git=\"read\""), "{line}");
    assert!(line.contains("client=\"test\""), "{line}");
    assert!(
        !line.contains("service="),
        "the query is not logged: {line}"
    );
    let line = access_line(&text, push);
    assert!(line.contains("git=\"push\""), "{line}");
    assert!(line.contains("status=403"), "{line}");
    assert!(access_line(&text, "/git/github.com/o/r/HEAD").contains("git=\"-\""));
    assert!(access_line(&text, "/v1/models").contains("git=\"-\""));
    assert!(!text.contains(TOKEN_SHA256));
}
