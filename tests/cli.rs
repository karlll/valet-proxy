//! The `valet` binary's command line (M0 T1; `valet token new`, M1 T5; log format, M2 T6).

mod common;

use std::process::Command;

use common::valet_token_new;
use valet_proxy::{config, token};

fn valet() -> Command {
    Command::new(env!("CARGO_BIN_EXE_valet"))
}

#[test]
fn missing_config_exits_1_naming_the_path() {
    let out = valet().args(["--config", "/nonexistent"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("/nonexistent"), "{stderr}");
}

#[test]
fn invalid_config_exits_1_naming_the_key() {
    let dir = std::env::temp_dir().join(format!("valet-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("valet.toml");
    std::fs::write(
        &path,
        r#"
[[listen]]
address = "0.0.0.0:8080"
hosts = ["127.0.0.1:8080"]

[upstream]
key_env = "OPENROUTER_API_KEY"

[[client]]
name = "cli"
token_sha256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
models = ["*"]
"#,
    )
    .unwrap();
    let out = valet().arg("--config").arg(&path).output().unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("listen[0].address"), "{stderr}");
}

#[test]
fn unknown_argument_exits_1() {
    let out = valet().arg("--bogus").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn help_exits_0() {
    let out = valet().arg("--help").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("--config"), "{stdout}");
    assert!(stdout.contains("token new <name>"), "{stdout}");
}

/// Fail closed (S10): a valid config whose key cannot be read stops startup.
#[test]
fn missing_key_exits_1_naming_the_variable() {
    let dir = std::env::temp_dir().join(format!("valet-cli-key-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("valet.toml");
    std::fs::write(
        &path,
        r#"
[[listen]]
address = "127.0.0.1:8080"
hosts = ["127.0.0.1:8080"]

[upstream]
key_env = "VALET_TEST_KEY_THAT_IS_NOT_SET"

[[client]]
name = "cli"
token_sha256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
models = ["*"]
"#,
    )
    .unwrap();
    let out = valet()
        .arg("--config")
        .arg(&path)
        .env_remove("VALET_TEST_KEY_THAT_IS_NOT_SET")
        .output()
        .unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("VALET_TEST_KEY_THAT_IS_NOT_SET"),
        "{stderr}"
    );
}

/// A config that is valid without any `[[client]]`, so the printed block completes it.
const CONFIG_WITHOUT_CLIENTS: &str = r#"
[[listen]]
address = "127.0.0.1:8080"
hosts = ["127.0.0.1:8080"]

[upstream]
key_env = "OPENROUTER_API_KEY"
"#;

fn parse_with_block(block: &str) -> config::Config {
    let mut c = config::parse(&format!("{CONFIG_WITHOUT_CLIENTS}\n{block}"))
        .unwrap_or_else(|e| panic!("{e}\n{block}"));
    c.validate().unwrap();
    c
}

#[test]
fn token_new_prints_a_token_and_its_client_block() {
    let t = valet_token_new("waos");
    assert!(t.stdout.contains("shown only once"), "{}", t.stdout);
    assert!(t.stdout.contains("restart valet"), "{}", t.stdout);
    let hex = t.token.strip_prefix("valet_").unwrap();
    assert_eq!(hex.len(), 64);
    let c = parse_with_block(&t.block);
    assert_eq!(c.client.len(), 1);
    assert_eq!(c.client[0].name, "waos");
    assert_eq!(c.client[0].token_sha256, token::sha256_hex(&t.token));
    // Pasted as printed, it is a local client allowed every model (D34).
    assert_eq!(c.client[0].model_patterns(), ["*"]);
    assert!(c.client[0].origins.is_empty());
}

#[test]
fn token_new_quotes_any_name() {
    for name in [r#"my "agent""#, "it's", r"back\slash", "two words"] {
        let t = valet_token_new(name);
        let c = parse_with_block(&t.block);
        assert_eq!(c.client[0].name, name, "{}", t.block);
    }
}

#[test]
fn token_new_tokens_differ() {
    assert_ne!(valet_token_new("a").token, valet_token_new("a").token);
}

#[test]
fn token_new_needs_no_config_file() {
    let out = valet()
        .args(["token", "new", "x"])
        .env("HOME", "/nonexistent-home-for-valet-test")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn token_new_without_a_usable_name_exits_1() {
    for args in [
        &["token", "new"][..],
        &["token", "new", ""],
        &["token", "new", "  "],
        &["token"],
        &["token", "old", "x"],
        &["token", "new", "two", "args"],
    ] {
        let out = valet().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?} printed to stdout");
        assert!(!out.stderr.is_empty(), "{args:?} gave no message");
    }
}

/// Run the real `valet` with `[log] format = <format>` in front of a fake upstream,
/// send one chat call whose body holds a marker, stop it, and return its stderr.
async fn run_valet_with_log_format(format: &str, marker: &str) -> String {
    let up = common::spawn_upstream(common::Reply::Json(200, r#"{"id":"x"}"#.into())).await;
    // A free port: bind, note it, release it for valet.
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let dir = std::env::temp_dir().join(format!("valet-cli-log-{format}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("valet.toml");
    std::fs::write(
        &path,
        format!(
            r#"
[[listen]]
address = "{addr}"
hosts = ["{addr}"]

[upstream]
base_url = "{base}"
key_env = "VALET_TEST_LOG_KEY"

[log]
format = "{format}"

[[client]]
name = "cli"
token_sha256 = "{sha}"
models = ["*"]
"#,
            base = up.base_url(),
            sha = common::TOKEN_SHA256,
        ),
    )
    .unwrap();
    let mut child = valet()
        .arg("--config")
        .arg(&path)
        .env("VALET_TEST_LOG_KEY", common::TEST_KEY)
        .env("RUST_LOG", "info")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();

    let http = reqwest::Client::new();
    let url = format!("http://{addr}/v1/chat/completions");
    let body =
        format!(r#"{{"model":"test/model","messages":[{{"role":"user","content":"{marker}"}}]}}"#);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let status = loop {
        match http
            .post(&url)
            .bearer_auth(common::TOKEN)
            .body(body.clone())
            .send()
            .await
        {
            Ok(r) => break r.status(),
            Err(_) if std::time::Instant::now() < deadline => {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            Err(e) => panic!("valet did not start: {e}"),
        }
    };
    child.kill().unwrap();
    let out = child.wait_with_output().unwrap();
    std::fs::remove_dir_all(&dir).ok();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(status, 200, "{stderr}");
    stderr
}

/// D31: with `json`, every line is one JSON object; the access line carries the
/// client, model, status and latency as top-level fields. No body text in any line.
#[tokio::test(flavor = "multi_thread")]
async fn json_log_format_writes_json_lines() {
    let marker = "PROMPT-MARKER-json-91c2";
    let stderr = run_valet_with_log_format("json", marker).await;
    assert!(!stderr.contains(marker), "body text in the log:\n{stderr}");
    let lines: Vec<serde_json::Value> = stderr
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not JSON ({e}): {l}")))
        .collect();
    let access = lines
        .iter()
        .find(|l| l["message"] == "request")
        .unwrap_or_else(|| panic!("no access line in:\n{stderr}"));
    assert_eq!(access["client"], "cli", "{access}");
    assert_eq!(access["model"], "test/model", "{access}");
    assert_eq!(access["status"], 200, "{access}");
    assert!(access["latency_ms"].is_number(), "{access}");
    assert_eq!(access["path"], "/v1/chat/completions", "{access}");
}

/// The default `text` format: lines are not JSON, and name the model.
#[tokio::test(flavor = "multi_thread")]
async fn text_log_format_writes_text_lines() {
    let marker = "PROMPT-MARKER-text-91c2";
    let stderr = run_valet_with_log_format("text", marker).await;
    assert!(!stderr.contains(marker), "body text in the log:\n{stderr}");
    assert!(!stderr.trim().is_empty());
    for line in stderr.lines() {
        assert!(
            serde_json::from_str::<serde_json::Value>(line).is_err(),
            "a JSON line in text format: {line}"
        );
    }
    let access = stderr
        .lines()
        .find(|l| l.contains("path=\"/v1/chat/completions\""))
        .unwrap_or_else(|| panic!("no access line in:\n{stderr}"));
    assert!(access.contains("client=\"cli\""), "{access}");
    assert!(access.contains("model=\"test/model\""), "{access}");
    assert!(access.contains("status=200"), "{access}");
}
