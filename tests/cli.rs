//! The `valet` binary's command line (M0 T1; `valet token new`, M1 T5; log format, M2 T6; `--version`, D40).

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

/// D40: the version comes from `Cargo.toml` only.
#[test]
fn version_prints_the_crate_version() {
    for flag in ["-V", "--version"] {
        let out = valet().arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0), "{flag}");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            stdout.trim_end(),
            format!("valet {}", env!("CARGO_PKG_VERSION")),
            "{flag}"
        );
    }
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

/// D41: a config for git only needs no OpenRouter key.
#[test]
fn a_git_only_config_starts_without_a_key() {
    use std::io::{BufRead, BufReader};
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let dir = std::env::temp_dir().join(format!("valet-cli-git-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("valet.toml");
    std::fs::write(
        &path,
        format!(
            r#"
[[listen]]
address = "{addr}"
hosts = ["{addr}"]

[git]
hosts = ["github.com"]

[[client]]
name = "git"
token_sha256 = "{sha}"
git_read = ["github.com/*"]
"#,
            sha = common::TOKEN_SHA256,
        ),
    )
    .unwrap();
    let mut child = valet()
        .arg("--config")
        .arg(&path)
        .env_remove("OPENROUTER_API_KEY")
        .env("RUST_LOG", "info")
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // The first line is either `valet listening` or the reason it did not start.
    let mut line = String::new();
    let read = BufReader::new(child.stderr.take().unwrap()).read_line(&mut line);
    child.kill().unwrap();
    child.wait().unwrap();
    std::fs::remove_dir_all(&dir).ok();
    read.unwrap();
    assert!(line.contains("valet listening"), "{line}");
    assert!(line.contains(r#"services="git""#), "{line}");
}

/// #31: a key pasted as `key_env` stops startup without being repeated on stderr.
#[test]
fn a_key_given_as_key_env_is_not_printed() {
    let dir = std::env::temp_dir().join(format!("valet-cli-pasted-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("valet.toml");
    std::fs::write(
        &path,
        format!(
            r#"
[[listen]]
address = "127.0.0.1:8080"
hosts = ["127.0.0.1:8080"]

[upstream]
key_env = "{key}"

[[client]]
name = "cli"
token_sha256 = "{sha}"
models = ["*"]
"#,
            key = common::TEST_KEY,
            sha = common::TOKEN_SHA256,
        ),
    )
    .unwrap();
    let out = valet().arg("--config").arg(&path).output().unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("upstream.key_env"), "{stderr}");
    assert!(stderr.contains("looks like the key itself"), "{stderr}");
    assert!(!stderr.contains("VALETTESTKEY"), "{stderr}");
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

/// A running `valet` binary whose stderr is collected as it is written, for the
/// SIGHUP tests (M3 T3).
#[cfg(unix)]
struct RunningValet {
    child: std::process::Child,
    addr: std::net::SocketAddr,
    path: std::path::PathBuf,
    dir: std::path::PathBuf,
    base: String,
    stderr: std::sync::Arc<std::sync::Mutex<String>>,
    _up: common::FakeUpstream,
}

/// A config for the SIGHUP tests: `[[listen]]` on `listen`, `hosts` naming `host`.
#[cfg(unix)]
fn reload_config(
    listen: std::net::SocketAddr,
    host: std::net::SocketAddr,
    base: &str,
    clients: &[(&str, &str)],
) -> String {
    let mut text = format!(
        r#"
[[listen]]
address = "{listen}"
hosts = ["{host}"]

[upstream]
base_url = "{base}"
key_env = "VALET_TEST_RELOAD_KEY"
"#
    );
    for (name, sha) in clients {
        text.push_str(&format!(
            "\n[[client]]\nname = \"{name}\"\ntoken_sha256 = \"{sha}\"\nmodels = [\"*\"]\n"
        ));
    }
    text
}

#[cfg(unix)]
impl RunningValet {
    /// Start `valet` on a config with two clients, `cli` (`TOKEN`) and `other`
    /// (`BROWSER_TOKEN`), in front of a fake upstream; return once it answers.
    async fn start(name: &str) -> Self {
        let up = common::spawn_upstream(common::Reply::Json(200, r#"{"id":"x"}"#.into())).await;
        let addr = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let dir = std::env::temp_dir().join(format!("valet-cli-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("valet.toml");
        let base = up.base_url();
        std::fs::write(
            &path,
            reload_config(
                addr,
                addr,
                &base,
                &[
                    ("cli", common::TOKEN_SHA256),
                    ("other", common::BROWSER_TOKEN_SHA256),
                ],
            ),
        )
        .unwrap();
        let child = valet()
            .arg("--config")
            .arg(&path)
            .env("VALET_TEST_RELOAD_KEY", common::TEST_KEY)
            .env("RUST_LOG", "info")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut v = RunningValet {
            child,
            addr,
            path,
            dir,
            base,
            stderr: Default::default(),
            _up: up,
        };
        let mut pipe = v.child.stderr.take().unwrap();
        let sink = v.stderr.clone();
        std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = [0u8; 4096];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                sink.lock()
                    .unwrap()
                    .push_str(&String::from_utf8_lossy(&buf[..n]));
            }
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match v.try_status(common::TOKEN).await {
                Ok(_) => break,
                Err(_) if std::time::Instant::now() < deadline => {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                Err(e) => panic!("valet did not start: {e}\n{}", v.log()),
            }
        }
        v
    }

    /// Write the config with `clients`, listening where valet started.
    fn write_config(&self, clients: &[(&str, &str)]) {
        self.write_config_listening(self.addr, clients);
    }

    fn write_config_listening(&self, listen: std::net::SocketAddr, clients: &[(&str, &str)]) {
        let text = reload_config(listen, self.addr, &self.base, clients);
        std::fs::write(&self.path, text).unwrap();
    }

    fn hup(&self) {
        let status = Command::new("kill")
            .args(["-HUP", &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());
    }

    async fn try_status(&self, token: &str) -> reqwest::Result<u16> {
        let r = reqwest::Client::new()
            .post(format!("http://{}/v1/chat/completions", self.addr))
            .bearer_auth(token)
            .body(common::BODY)
            .send()
            .await?;
        Ok(r.status().as_u16())
    }

    async fn status(&self, token: &str) -> u16 {
        self.try_status(token)
            .await
            .unwrap_or_else(|e| panic!("request failed: {e}\n{}", self.log()))
    }

    fn log(&self) -> String {
        self.stderr.lock().unwrap().clone()
    }

    /// Wait up to 5 s for `needle` in the log.
    async fn wait_log(&self, needle: &str) -> String {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let log = self.log();
            if log.contains(needle) {
                return log;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "no {needle:?} in the log:\n{log}"
            );
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }
}

#[cfg(unix)]
impl Drop for RunningValet {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

/// F18, D36: SIGHUP re-reads the file; a removed client's token gets 401 within 5 s,
/// the other client keeps working, and the process is the same one.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn sighup_reloads_the_config_file() {
    let v = RunningValet::start("hup-ok").await;
    assert_eq!(v.status(common::TOKEN).await, 200);
    assert_eq!(v.status(common::BROWSER_TOKEN).await, 200);

    v.write_config(&[("cli", common::TOKEN_SHA256)]);
    v.hup();
    let log = v.wait_log("config reloaded").await;
    assert_eq!(v.status(common::BROWSER_TOKEN).await, 401, "{log}");
    assert_eq!(v.status(common::TOKEN).await, 200, "{log}");
    assert!(!log.contains("needs a restart"), "{log}");
}

/// D36: a reload that fails validation keeps the running config and logs the key that
/// is wrong; valet keeps serving both clients.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn sighup_with_an_invalid_file_keeps_serving() {
    let v = RunningValet::start("hup-bad").await;
    v.write_config(&[("cli", common::TOKEN_SHA256), ("other", "not-a-hash")]);
    v.hup();
    let log = v.wait_log("reload failed").await;
    let line = log.lines().find(|l| l.contains("reload failed")).unwrap();
    assert!(line.contains("client[1].token_sha256"), "{line}");
    assert!(!log.contains("config reloaded"), "{log}");
    assert_eq!(v.status(common::TOKEN).await, 200, "{log}");
    assert_eq!(v.status(common::BROWSER_TOKEN).await, 200, "{log}");
    assert!(!log.contains(common::TEST_KEY), "key in the log:\n{log}");
}

/// D36: a `[[listen]]` change is reported as needing a restart; the old listener keeps
/// serving and the rest of the file still reloads.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn sighup_with_a_listen_change_warns_and_keeps_the_listener() {
    let v = RunningValet::start("hup-listen").await;
    let other = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    v.write_config_listening(other, &[("cli", common::TOKEN_SHA256)]);
    v.hup();
    let log = v.wait_log("needs a restart").await;
    let line = log.lines().find(|l| l.contains("needs a restart")).unwrap();
    assert!(line.contains("[[listen]]"), "{line}");
    assert!(log.contains("config reloaded"), "{log}");
    assert_eq!(v.status(common::TOKEN).await, 200, "{log}");
    assert_eq!(v.status(common::BROWSER_TOKEN).await, 401, "{log}");
}

/// A fresh directory to serve as `HOME` for one `valet init` test.
fn init_home(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("valet-init-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Every `valet_` + 64 hex token in `text`, in order, repeats included.
fn tokens_in(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("valet_") {
        let candidate = &rest[i..];
        let hex: String = candidate[6..]
            .chars()
            .take_while(|c| c.is_ascii_hexdigit())
            .collect();
        if hex.len() == 64 {
            found.push(format!("valet_{hex}"));
        }
        rest = &rest[i + 6..];
    }
    found
}

/// Every file under `dir`, with its bytes.
fn files_under(dir: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files_under(&path));
        } else {
            out.push((path.clone(), std::fs::read(&path).unwrap()));
        }
    }
    out
}

#[cfg(unix)]
fn mode(path: &std::path::Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// F27, D50: each service, and both, give a config that loads, private to its owner;
/// each token is printed once and stored nowhere.
#[cfg(unix)]
#[test]
fn init_writes_a_config_that_loads() {
    for (tag, flags, clients) in [
        ("git", &["--git"][..], &["waos-git"][..]),
        ("or", &["--openrouter"], &["waos-openrouter"]),
        (
            "both",
            &["--openrouter", "--git"],
            &["waos-openrouter", "waos-git"],
        ),
    ] {
        let home = init_home(tag);
        let out = valet()
            .arg("init")
            .args(flags)
            .env("HOME", &home)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        assert_eq!(
            out.status.code(),
            Some(0),
            "{tag}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let dir = home.join(".config/valet");
        let path = dir.join("valet.toml");
        assert_eq!(mode(&dir), 0o700, "{tag}");
        assert_eq!(mode(&path), 0o600, "{tag}");
        let c = config::load(&path).unwrap_or_else(|e| panic!("{tag}: {e}"));
        let names: Vec<_> = c.client.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, clients, "{tag}");
        assert_eq!(
            c.upstream.is_some(),
            flags.contains(&"--openrouter"),
            "{tag}"
        );
        assert_eq!(c.git.is_some(), flags.contains(&"--git"), "{tag}");
        if let Some(u) = &c.upstream {
            assert_eq!(u.key_file.as_deref(), Some(&*dir.join("openrouter.key")));
            assert!(stdout.contains("chmod 600"), "{stdout}");
        }

        let tokens = tokens_in(&stdout);
        assert_eq!(
            tokens.len(),
            clients.len(),
            "{tag}: one token per client\n{stdout}"
        );
        for t in &tokens {
            assert_eq!(stdout.matches(t.as_str()).count(), 1, "{tag}: printed once");
            assert!(
                c.client
                    .iter()
                    .any(|c| c.token_sha256 == token::sha256_hex(t)),
                "{tag}: {t} belongs to no client"
            );
            for (file, bytes) in files_under(&home) {
                assert!(
                    !String::from_utf8_lossy(&bytes).contains(t.as_str()),
                    "{tag}: the token is in {}",
                    file.display()
                );
            }
        }
        if c.git.is_some() {
            assert!(
                stdout.contains("http.http://127.0.0.1:8080/.extraHeader \"X-Valet-Token: valet_"),
                "{stdout}"
            );
        }
        std::fs::remove_dir_all(&home).ok();
    }
}

/// `--config` names the file; the key file is named next to it, as an absolute path.
#[test]
fn init_writes_where_config_says() {
    let home = init_home("path");
    let out = valet()
        .args(["init", "--openrouter", "--config", "a/b/v.toml"])
        .current_dir(&home)
        .env("HOME", "/nonexistent-home-for-valet-test")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let path = home.canonicalize().unwrap().join("a/b/v.toml");
    let c = config::load(&path).unwrap();
    let key_file = c.upstream.unwrap().key_file.unwrap();
    assert!(key_file.is_absolute(), "{}", key_file.display());
    assert_eq!(key_file.file_name().unwrap(), "openrouter.key");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("valet --config /"), "{stdout}");
    std::fs::remove_dir_all(&home).ok();
}

#[test]
fn init_without_a_service_exits_1_naming_the_flags() {
    for args in [&["init"][..], &["init", "--config", "/tmp/x.toml"]] {
        let out = valet().args(args).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("--git") && stderr.contains("--openrouter"),
            "{stderr}"
        );
    }
    let out = valet().args(["init", "--bogus"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
}

/// D60: `--push` needs `--git` and one repository, `owner/repo`; a refusal writes nothing.
#[test]
fn init_push_usage_errors_exit_1() {
    let home = init_home("push-usage");
    for (args, said) in [
        (
            &["init", "--openrouter", "--push", "octo/site"][..],
            "--push needs --git",
        ),
        (&["init", "--git", "--push", "octo/*"], "owner/repo"),
        (&["init", "--git", "--push=octo"], "owner/repo"),
        (
            &["init", "--git", "--push", "github.com/octo/site"],
            "owner/repo",
        ),
        (&["init", "--git", "--push"], "--push needs owner/repo"),
    ] {
        let out = valet().args(args).env("HOME", &home).output().unwrap();
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(said), "{args:?}: {stderr}");
    }
    assert!(files_under(&home).is_empty());
    std::fs::remove_dir_all(&home).ok();
}

/// D60: `init --git --push` writes a config that loads, names the token file next to it
/// and never creates it; valet then refuses to start until the file is there (S10).
#[cfg(unix)]
#[test]
fn init_push_names_the_token_file_and_never_writes_it() {
    let home = init_home("push");
    let out = valet()
        .args(["init", "--git", "--push=octo/site"])
        .env("HOME", &home)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let dir = home.join(".config/valet");
    let token_file = dir.join("github.token");
    let c = config::load(&dir.join("valet.toml")).unwrap();
    let cred = &c.git.as_ref().unwrap().credential;
    assert_eq!(cred.len(), 1);
    assert_eq!(cred[0].token_file, token_file);
    assert_eq!(c.client[0].git_push, ["github.com/octo/site"]);
    assert!(!token_file.exists());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains(&format!("chmod 600 {}", token_file.display())),
        "{stdout}"
    );

    let out = valet().env("HOME", &home).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("cannot read token file"), "{stderr}");
    std::fs::remove_dir_all(&home).ok();
}

/// D23, D50: an existing config is never changed, and no token is printed for it.
#[test]
fn init_leaves_an_existing_file_as_it_was() {
    let home = init_home("exists");
    let dir = home.join(".config/valet");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("valet.toml");
    let before = b"# mine\n[[listen]]\nnot even valid \xff\n".to_vec();
    std::fs::write(&path, &before).unwrap();
    for flags in [
        &["--git"][..],
        &["--openrouter"],
        &["--git", "--openrouter"],
    ] {
        let out = valet()
            .arg("init")
            .args(flags)
            .env("HOME", &home)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "{flags:?}");
        assert!(out.stdout.is_empty(), "{flags:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("already exists"), "{stderr}");
        assert!(stderr.contains(&*path.to_string_lossy()), "{stderr}");
        assert_eq!(std::fs::read(&path).unwrap(), before, "{flags:?}");
    }
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no other file");
    std::fs::remove_dir_all(&home).ok();
}

/// Without a config, plain `valet` says how to make one.
#[test]
fn no_config_points_at_init() {
    let home = init_home("none");
    let out = valet().env("HOME", &home).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("valet.toml"), "{stderr}");
    assert!(stderr.contains("valet init"), "{stderr}");
    std::fs::remove_dir_all(&home).ok();
}

/// After `valet init --git`, plain `valet` starts. The written address is moved to a
/// free port first, so the test does not depend on 8080 being free; nothing else changes.
#[test]
fn plain_valet_starts_after_init_git() {
    use std::io::{BufRead, BufReader};
    let home = init_home("start");
    let out = valet()
        .args(["init", "--git"])
        .env("HOME", &home)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let path = home.join(".config/valet/valet.toml");
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.matches("127.0.0.1:8080").count(), 2, "{text}");
    std::fs::write(&path, text.replace("127.0.0.1:8080", &addr.to_string())).unwrap();

    let mut child = valet()
        .env("HOME", &home)
        .env_remove("OPENROUTER_API_KEY")
        .env("RUST_LOG", "info")
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    let read = BufReader::new(child.stderr.take().unwrap()).read_line(&mut line);
    child.kill().unwrap();
    child.wait().unwrap();
    std::fs::remove_dir_all(&home).ok();
    read.unwrap();
    assert!(line.contains("valet listening"), "{line}");
    assert!(line.contains(r#"services="git""#), "{line}");
}
