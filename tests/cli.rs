//! The `valet` binary's command line (M0 T1).

use std::process::Command;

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
    assert!(String::from_utf8_lossy(&out.stdout).contains("--config"));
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
