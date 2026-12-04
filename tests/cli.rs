//! The `valet` binary's command line (M0 T1; `valet token new`, M1 T5).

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
