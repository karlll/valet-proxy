//! M0 T7, extended in M1, M2 and M3: the upstream key appears in no response (status
//! line, headers, body) and no log line, text or JSON, in any scenario valet serves.
//! The fake upstream is the only place it may arrive.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use futures_util::StreamExt;
use valet_proxy::upstream::Timeouts;

const CHAT: &str = "/v1/chat/completions";

/// The key a reload switches to (M3). It holds the same marker as [`TEST_KEY`], so
/// [`leaks`] catches it too.
const RELOAD_KEY: &str = "sk-or-v1-VALETTESTKEY-reloaded-fedcba9876543210";

/// Fragments of the key: the whole of it, and a distinctive part, so a truncated or
/// re-encoded copy is caught too.
fn leaks(haystack: &[u8]) -> bool {
    let text = String::from_utf8_lossy(haystack);
    text.contains(TEST_KEY) || text.contains("VALETTESTKEY")
}

fn preflight(origin: &str, headers: &str) -> Req {
    Req::new("OPTIONS", CHAT)
        .origin(origin)
        .header("Access-Control-Request-Method", "POST")
        .header("Access-Control-Request-Headers", headers)
}

/// Read a streamed response from valet through reqwest; with `abort_after`, drop it
/// after that many chunks. Returns the status line and headers as text, and the body.
async fn stream(v: &TestValet, abort_after: Option<usize>) -> Vec<u8> {
    let resp = reqwest::Client::new()
        .post(format!("http://{}{CHAT}", v.addr))
        .bearer_auth(BROWSER_TOKEN)
        .header("Origin", WAOS)
        .body(r#"{"model":"test/model","stream":true}"#)
        .send()
        .await
        .unwrap();
    let mut seen = format!("{:?} {}\n", resp.version(), resp.status()).into_bytes();
    for (n, val) in resp.headers() {
        seen.extend_from_slice(format!("{n}: ").as_bytes());
        seen.extend_from_slice(val.as_bytes());
        seen.push(b'\n');
    }
    let mut body = resp.bytes_stream();
    let mut chunks = 0;
    // A cut stream ends in an error after the chunks that did arrive.
    while let Some(Ok(c)) = body.next().await {
        seen.extend_from_slice(&c);
        chunks += 1;
        if abort_after == Some(chunks) {
            break;
        }
    }
    seen
}

#[tokio::test(flavor = "current_thread")]
async fn the_key_leaks_nowhere() {
    let logs = capture_logs_text_and_json();
    let mut seen: Vec<(&str, Vec<u8>)> = Vec::new();

    // A valet in front of a fake upstream that answers 200 JSON.
    let up_ok = spawn_upstream(Reply::Json(200, r#"{"id":"ok","choices":[]}"#.into())).await;
    let v = spawn_valet_with(&up_ok).await;
    let big = format!("{{\"x\":\"{}\"}}", "a".repeat(4 * 1024 * 1024));
    let cases: Vec<(&str, Req)> = vec![
        ("421 Host", Req::get("/x").header("Host", "evil.example")),
        (
            "403 Origin",
            Req::post(CHAT, BODY)
                .origin("https://evil.example")
                .bearer(TOKEN),
        ),
        (
            "204 preflight",
            preflight(WAOS, "authorization, content-type"),
        ),
        ("403 preflight", preflight(WAOS, "x-custom")),
        (
            "401 wrong token",
            Req::post(CHAT, BODY).origin(WAOS).bearer("wrong"),
        ),
        ("401 no token", Req::post(CHAT, BODY)),
        (
            "404 path",
            Req::post("/v1/other", BODY)
                .origin(WAOS)
                .bearer(BROWSER_TOKEN),
        ),
        ("404 method", Req::get(CHAT).bearer(TOKEN)),
        (
            "400 not JSON",
            Req::post(CHAT, "nope").origin(WAOS).bearer(BROWSER_TOKEN),
        ),
        ("413 too large", Req::post(CHAT, &big).bearer(TOKEN)),
        (
            "200 JSON",
            Req::post(CHAT, BODY).origin(WAOS).bearer(BROWSER_TOKEN),
        ),
        (
            "200 responses",
            Req::post("/v1/responses", BODY)
                .origin(WAOS)
                .bearer(BROWSER_TOKEN),
        ),
        // The fake's chat-shaped body is no model list (D32).
        (
            "502 models not a list",
            Req::get("/v1/models?category=programming")
                .origin(WAOS)
                .bearer(BROWSER_TOKEN),
        ),
        ("401 models", Req::get("/v1/models").origin(WAOS)),
        // F15: a local token with an Origin, a browser token without one.
        (
            "403 client origin, local",
            Req::post(CHAT, BODY).origin(WAOS).bearer(TOKEN),
        ),
        (
            "403 client origin, browser",
            Req::post(CHAT, BODY).bearer(BROWSER_TOKEN),
        ),
    ];
    for (name, req) in cases {
        seen.push((name, v.send(req).await.raw));
    }

    // M2 policy: a client allowed `anthropic/*`, no extras, 3 requests a minute, in
    // front of an upstream whose answer is a model list.
    let up_list = spawn_upstream(Reply::Json(
        200,
        models_list(&["anthropic/claude-x", "openai/gpt-5"]),
    ))
    .await;
    let vp = spawn_valet(&ConfigBuilder {
        base_url: up_list.base_url(),
        client: "models = [\"anthropic/*\"]\nrequests_per_minute = 3".into(),
        ..ConfigBuilder::default()
    })
    .await;
    let policy_cases: Vec<(&str, Req)> = vec![
        (
            "403 model",
            Req::post(CHAT, r#"{"model":"openai/gpt-5"}"#).bearer(TOKEN),
        ),
        (
            "403 model in models",
            Req::post(
                CHAT,
                r#"{"model":"anthropic/claude-x","models":["openai/gpt-5"]}"#,
            )
            .bearer(TOKEN),
        ),
        (
            "403 extra",
            Req::post(CHAT, r#"{"model":"anthropic/claude-x:online"}"#).bearer(TOKEN),
        ),
        ("200 models filtered", Req::get("/v1/models").bearer(TOKEN)),
        (
            "200 allowed model",
            Req::post(CHAT, r#"{"model":"anthropic/claude-x"}"#).bearer(TOKEN),
        ),
        (
            "200 allowed model again",
            Req::post(CHAT, r#"{"model":"anthropic/claude-x"}"#).bearer(TOKEN),
        ),
        (
            "429 rate limit",
            Req::post(CHAT, r#"{"model":"anthropic/claude-x"}"#).bearer(TOKEN),
        ),
    ];
    for (name, req) in policy_cases {
        seen.push((name, vp.send(req).await.raw));
    }

    // Upstream 4xx with a body, passed through.
    let up_429 = spawn_upstream(Reply::Json(
        429,
        r#"{"error":{"message":"slow down"}}"#.into(),
    ))
    .await;
    let v429 = spawn_valet_with(&up_429).await;
    seen.push((
        "429 upstream",
        v429.send(Req::post(CHAT, BODY).origin(WAOS).bearer(BROWSER_TOKEN))
            .await
            .raw,
    ));

    // Unreachable upstream (closed port).
    let v502 = spawn_valet(&ConfigBuilder::default()).await;
    seen.push((
        "502 unreachable",
        v502.send(Req::post(CHAT, BODY).origin(WAOS).bearer(BROWSER_TOKEN))
            .await
            .raw,
    ));

    // Upstream too slow to send headers: 504.
    let short = Timeouts {
        connect: Duration::from_secs(1),
        headers: Duration::from_millis(200),
        stream_idle: Duration::from_millis(200),
    };
    let up_slow = spawn_upstream(Reply::Delay(Duration::from_secs(1))).await;
    let v504 = spawn_valet_timeouts(
        &ConfigBuilder {
            base_url: up_slow.base_url(),
            ..ConfigBuilder::default()
        },
        short,
    )
    .await;
    seen.push((
        "504 timeout",
        v504.send(Req::post(CHAT, BODY).origin(WAOS).bearer(BROWSER_TOKEN))
            .await
            .raw,
    ));

    // A stream that stalls and is cut by the idle limit.
    let up_stall = spawn_upstream(Reply::SseStall {
        n: 2,
        stall: Duration::from_secs(1),
    })
    .await;
    let vstall = spawn_valet_timeouts(
        &ConfigBuilder {
            base_url: up_stall.base_url(),
            ..ConfigBuilder::default()
        },
        short,
    )
    .await;
    seen.push(("idle cut", stream(&vstall, None).await));

    // A full stream, and one aborted after the first chunk.
    let up_sse = spawn_upstream(Reply::Sse {
        n: 3,
        interval: Duration::from_millis(20),
    })
    .await;
    let vs = spawn_valet_with(&up_sse).await;
    seen.push(("200 stream", stream(&vs, None).await));
    let up_cut = spawn_upstream(Reply::Sse {
        n: 50,
        interval: Duration::from_millis(20),
    })
    .await;
    let vc = spawn_valet_with(&up_cut).await;
    seen.push(("aborted stream", stream(&vc, Some(1)).await));
    assert!(
        up_cut
            .wait_disconnect(Duration::from_secs(1))
            .await
            .is_some()
    );

    // M3 T1: a Docker Desktop container's call, `Host: host.docker.internal:<port>`.
    let up_docker = spawn_upstream(Reply::Json(200, r#"{"id":"ok","choices":[]}"#.into())).await;
    let vd = spawn_valet(&ConfigBuilder {
        base_url: up_docker.base_url(),
        extra_hosts: vec!["host.docker.internal:{port}".into()],
        ..ConfigBuilder::default()
    })
    .await;
    let docker_host = format!("host.docker.internal:{}", vd.addr.port());
    seen.push((
        "200 docker host",
        vd.send(
            Req::post(CHAT, BODY)
                .header("Host", &docker_host)
                .bearer(TOKEN),
        )
        .await
        .raw,
    ));

    // M3 T2–T3: reloads as SIGHUP runs them (`reload_from_file`), logged. One to a
    // config whose `key_file` holds another key, then three that fail and keep it.
    let up_reload = spawn_upstream(Reply::Json(200, r#"{"id":"ok","choices":[]}"#.into())).await;
    let reload_builder = ConfigBuilder {
        base_url: up_reload.base_url(),
        ..ConfigBuilder::default()
    };
    let vr = spawn_valet(&reload_builder).await;
    seen.push((
        "200 before reload",
        vr.send(Req::post(CHAT, BODY).bearer(TOKEN)).await.raw,
    ));
    let dir = std::env::temp_dir().join(format!("valet-leak-reload-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write_key = |name: &str, content: &str, mode: u32| {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        #[cfg(not(unix))]
        let _ = mode;
        path
    };
    // One config file per key file, so each case keeps its own.
    let write_config = |key_path: &std::path::Path| {
        let path = key_path.with_extension("toml");
        let text = ConfigBuilder {
            key: format!("key_file = {:?}", key_path.display().to_string()),
            ..reload_builder.clone()
        }
        .text(vr.addr);
        std::fs::write(&path, text).unwrap();
        path
    };
    let good = write_config(&write_key("good.key", &format!("{RELOAD_KEY}\n"), 0o600));
    let reloaded = vr.state.reload_from_file(&good);
    assert!(reloaded.is_ok(), "{reloaded:?}");
    seen.push((
        "200 after reload",
        vr.send(Req::post(CHAT, BODY).bearer(TOKEN)).await.raw,
    ));

    // (case, config path, a fragment its error must have: the right failure was hit)
    let mut failed: Vec<(&str, std::path::PathBuf, &str)> = vec![(
        "key not header-safe",
        write_config(&write_key(
            "bad.key",
            &format!("{TEST_KEY}\u{1}{RELOAD_KEY}"),
            0o600,
        )),
        "cannot be sent in an HTTP header",
    )];
    #[cfg(unix)]
    failed.push((
        "key file readable by others",
        write_config(&write_key("open.key", RELOAD_KEY, 0o644)),
        "must not be readable by group or others",
    ));
    let invalid = dir.join("invalid.toml");
    std::fs::write(
        &invalid,
        reload_builder
            .text(vr.addr)
            .replace(TOKEN_SHA256, "not-a-hash"),
    )
    .unwrap();
    failed.push(("invalid config", invalid, "client[0].token_sha256"));
    // #31: the key pasted into the config itself, as `key_env` and unquoted.
    for (name, line, expected) in [
        (
            "key as key_env",
            format!("key_env = {TEST_KEY:?}"),
            "looks like the key itself",
        ),
        (
            "key unquoted",
            format!("key_env = {TEST_KEY}"),
            "string values must be quoted",
        ),
    ] {
        let path = dir.join(format!("{}.toml", name.replace(' ', "-")));
        let text = ConfigBuilder {
            key: line,
            ..reload_builder.clone()
        }
        .text(vr.addr);
        std::fs::write(&path, text).unwrap();
        failed.push((name, path, expected));
    }
    for (name, path, expected) in &failed {
        let err = vr
            .state
            .reload_from_file(path)
            .expect_err("a reload that cannot load fails");
        assert!(err.contains(expected), "{name}: {err}");
        assert!(!leaks(err.as_bytes()), "{name}: {err}");
    }
    let failed_reloads = failed.len();
    seen.push((
        "200 after failed reloads",
        vr.send(Req::post(CHAT, BODY).bearer(TOKEN)).await.raw,
    ));
    std::fs::remove_dir_all(&dir).ok();
    // The first request used the startup key, every later one the reloaded key.
    let keys: Vec<String> = up_reload
        .received()
        .iter()
        .map(|r| r.header("authorization").unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        keys,
        [
            format!("Bearer {TEST_KEY}"),
            format!("Bearer {RELOAD_KEY}"),
            format!("Bearer {RELOAD_KEY}"),
        ]
    );

    // The scenarios really ran, and the key really was in play.
    let statuses: Vec<String> = seen
        .iter()
        .map(|(n, raw)| {
            format!(
                "{n}: {}",
                String::from_utf8_lossy(raw).lines().next().unwrap_or("")
            )
        })
        .collect();
    for (name, raw) in &seen {
        assert!(!raw.is_empty(), "{name}: no response");
        // A name that starts with a status must get it, so scenarios cannot drift.
        if let Some(code) = name.split(' ').next().filter(|c| c.parse::<u16>().is_ok()) {
            let line = String::from_utf8_lossy(raw);
            let status = line.lines().next().unwrap_or("");
            assert!(
                status.split(' ').nth(1) == Some(code),
                "{name}: got {status}"
            );
        }
    }
    let listed = String::from_utf8_lossy(
        &seen
            .iter()
            .find(|(n, _)| *n == "200 models filtered")
            .unwrap()
            .1,
    )
    .into_owned();
    assert!(
        listed.contains("anthropic/claude-x") && !listed.contains("openai/gpt-5"),
        "{listed}"
    );
    for up in [
        &up_ok, &up_list, &up_429, &up_slow, &up_stall, &up_sse, &up_cut, &up_docker,
    ] {
        let got = up.received();
        assert!(!got.is_empty());
        assert_eq!(
            got[0].header("authorization"),
            Some(format!("Bearer {TEST_KEY}").as_str())
        );
    }

    for (name, raw) in &seen {
        assert!(
            !leaks(raw),
            "{name} leaks the key:\n{}",
            String::from_utf8_lossy(raw)
        );
    }
    let log = logs.text();
    let json_lines = log
        .lines()
        .filter(|l| serde_json::from_str::<serde_json::Value>(l).is_ok())
        .count();
    let text_lines = log.lines().count() - json_lines;
    assert!(
        json_lines > 50 && text_lines > 50,
        "logs were not captured at trace level in both formats ({text_lines} text, {json_lines} JSON):\n{log}"
    );
    // Each reload was logged in both formats: one success, `failed.len()` failures.
    let count = |needle: &str| log.lines().filter(|l| l.contains(needle)).count();
    assert_eq!(count("config reloaded"), 2, "{log}");
    assert_eq!(count("reload failed"), 2 * failed_reloads, "{log}");
    for line in log.lines() {
        assert!(!leaks(line.as_bytes()), "log line leaks the key: {line}");
    }
    println!(
        "{} scenarios, {text_lines} text and {json_lines} JSON log lines, no leaks:\n{}",
        seen.len(),
        statuses.join("\n")
    );
}

/// Git clients' tokens for [`git_secrets_leak_nowhere`], all holding one marker:
/// `leak` (local, rights on a), `rate` (one git request a minute) and `web` (from WAOS).
const LEAK_TOKEN: &str = "valet_LEAKTOKENMARK_git";
const RATE_TOKEN: &str = "valet_LEAKTOKENMARK_rate";
const WEB_TOKEN: &str = "valet_LEAKTOKENMARK_web";
/// A wrong token, which must not be logged either.
const WRONG_TOKEN: &str = "valet_WRONGTOKENMARK";
/// The fake host's login.
const GIT_LOGIN: (&str, &str) = ("alice", "LOGINMARK-pa");

/// M5 T7 (#42): every git path and refusal, against a fake host running
/// `git http-backend`. The OpenRouter key is in no git response, log line or request to
/// the host; valet tokens and the host's login are in no log line; valet tokens in no
/// request to the host.
#[tokio::test(flavor = "current_thread")]
async fn git_secrets_leak_nowhere() {
    use common::git_host::*;
    use std::net::IpAddr;

    let logs = capture_logs_text_and_json();
    let root = temp_dir("leak-git");
    bare_repo(&root, "pub/r.git", "public\n");
    bare_repo(&root, "pub/w.git", "writable\n");
    bare_repo(&root, "private/s.git", "private\n");
    let host = spawn_git_host(&root, GIT_LOGIN).await;
    let a = format!("a.test:{}", host.port);
    let dead = {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        format!("a.test:{}", l.local_addr().unwrap().port())
    };

    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    let lookup = move |n: &str| match n {
        "a.test" => Ok(vec![loopback]),
        "private.test" => Ok(vec!["10.0.0.1".parse().unwrap()]),
        _ => Err(std::io::Error::other("unknown")),
    };
    let short = Timeouts {
        connect: Duration::from_secs(1),
        headers: Duration::from_millis(500),
        stream_idle: Duration::from_millis(500),
    };
    let http =
        valet_proxy::git::connect::test_client(short.connect, Arc::new(lookup), vec![loopback]);
    let sha = |t: &str| {
        use sha2::Digest;
        sha2::Sha256::digest(t.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let rights = format!(
        "git_read = [\"{a}/pub/*\", \"{a}/private/*\", \"{a}/old/*\", \"{a}/away/*\", \"{a}/silent/*\", \"{dead}/*\", \"private.test/*\"]\ngit_push = [\"{a}/pub/w\"]"
    );
    let builder = ConfigBuilder {
        git_hosts: vec![a.clone(), dead.clone(), "private.test".into()],
        extra: format!(
            r#"
[[client]]
name = "leak"
token_sha256 = "{}"
{rights}

[[client]]
name = "rate"
token_sha256 = "{}"
{rights}
git_requests_per_minute = 1

[[client]]
name = "web"
token_sha256 = "{}"
origins = ["{WAOS}"]
{rights}
"#,
            sha(LEAK_TOKEN),
            sha(RATE_TOKEN),
            sha(WEB_TOKEN)
        ),
        ..ConfigBuilder::default()
    };
    let v = spawn_valet_git(&builder, short, http).await;

    let refs = |repo: &str, service: &str| format!("/git/{a}/{repo}/info/refs?service={service}");
    let rpc = |repo: &str, service: &str| format!("/git/{a}/{repo}/{service}");
    let login = basic(GIT_LOGIN.0, GIT_LOGIN.1);
    let git = |r: Req| r.header("X-Valet-Token", LEAK_TOKEN);
    let up = "git-upload-pack";
    let rp = "git-receive-pack";
    let cases: Vec<(&str, Req)> = vec![
        ("200 info/refs", git(Req::get(&refs("pub/r.git", up)))),
        (
            "200 info/refs with login",
            git(Req::get(&refs("pub/r.git", up))).header("Authorization", &login),
        ),
        (
            "200 upload-pack",
            git(Req::post(&rpc("pub/r.git", up), "0000"))
                .header("Content-Type", "application/x-git-upload-pack-request"),
        ),
        (
            "200 info/refs for push",
            git(Req::get(&refs("pub/w.git", rp))),
        ),
        (
            "200 receive-pack",
            git(Req::post(&rpc("pub/w.git", rp), "0000"))
                .header("Content-Type", "application/x-git-receive-pack-request"),
        ),
        (
            "401 private, no login",
            git(Req::get(&refs("private/s.git", up))),
        ),
        (
            "401 private, wrong login",
            git(Req::get(&refs("private/s.git", up)))
                .header("Authorization", &basic(GIT_LOGIN.0, "LOGINMARK-wrong")),
        ),
        (
            "200 private with login",
            git(Req::get(&refs("private/s.git", up))).header("Authorization", &login),
        ),
        (
            "301 moved within the host",
            git(Req::get(&refs("old/pub/r.git", up))).header("Authorization", &login),
        ),
        (
            "502 moved to another host",
            git(Req::get(&refs("away/pub/r.git", up))).header("Authorization", &login),
        ),
        (
            "504 host silent",
            git(Req::get(&refs("silent/r.git", up))).header("Authorization", &login),
        ),
        (
            "502 host unreachable",
            Req::get(&format!("/git/{dead}/r.git/info/refs?service={up}"))
                .header("X-Valet-Token", LEAK_TOKEN)
                .header("Authorization", &login),
        ),
        (
            "403 no public address",
            Req::get(&format!("/git/private.test/r.git/info/refs?service={up}"))
                .header("X-Valet-Token", LEAK_TOKEN)
                .header("Authorization", &login),
        ),
        (
            "204 git preflight",
            Req::new("OPTIONS", &refs("pub/r.git", up))
                .origin(WAOS)
                .header("Access-Control-Request-Method", "GET")
                .header(
                    "Access-Control-Request-Headers",
                    "authorization, x-valet-token",
                ),
        ),
        (
            "200 from the browser",
            Req::get(&refs("pub/r.git", up))
                .origin(WAOS)
                .header("X-Valet-Token", WEB_TOKEN)
                .header("Authorization", &login),
        ),
        (
            "421 Host",
            git(Req::get(&refs("pub/r.git", up))).header("Host", "evil.example"),
        ),
        (
            "403 Origin not in [cors]",
            git(Req::get(&refs("pub/r.git", up))).origin("https://evil.example"),
        ),
        (
            "404 not git",
            git(Req::get(&format!("/git/{a}/pub/r.git/objects/info/packs")))
                .header("Authorization", &login),
        ),
        (
            "403 wrong token",
            Req::get(&refs("pub/r.git", up))
                .header("X-Valet-Token", WRONG_TOKEN)
                .header("Authorization", &login),
        ),
        ("403 no token", Req::get(&refs("pub/r.git", up))),
        (
            "403 token as Bearer",
            Req::get(&refs("pub/r.git", up)).bearer(LEAK_TOKEN),
        ),
        (
            "403 client origin, local",
            git(Req::get(&refs("pub/r.git", up))).origin(WAOS),
        ),
        (
            "403 client origin, browser",
            Req::get(&refs("pub/r.git", up)).header("X-Valet-Token", WEB_TOKEN),
        ),
        (
            "403 unlisted host",
            Req::get(&format!("/git/c.test/r.git/info/refs?service={up}"))
                .header("X-Valet-Token", LEAK_TOKEN)
                .header("Authorization", &login),
        ),
        (
            "403 may not read",
            git(Req::get(&refs("secret/r.git", up))).header("Authorization", &login),
        ),
        (
            "403 may not push",
            git(Req::get(&refs("pub/r.git", rp))).header("Authorization", &login),
        ),
        (
            "403 may not push, rpc",
            git(Req::post(&rpc("pub/r.git", rp), "0000")).header("Authorization", &login),
        ),
        (
            "200 rate, first",
            Req::get(&refs("pub/r.git", up)).header("X-Valet-Token", RATE_TOKEN),
        ),
        (
            "429 rate, second",
            Req::get(&refs("pub/r.git", up))
                .header("X-Valet-Token", RATE_TOKEN)
                .header("Authorization", &login),
        ),
        // The OpenRouter token header on a git path, and the git one on /v1.
        (
            "401 git token on /v1",
            Req::post(CHAT, BODY).header("X-Valet-Token", LEAK_TOKEN),
        ),
    ];
    let mut seen: Vec<(&str, Vec<u8>)> = Vec::new();
    for (name, req) in cases {
        seen.push((name, v.send(req).await.raw));
    }

    for (name, raw) in &seen {
        let text = String::from_utf8_lossy(raw);
        let status = text.lines().next().unwrap_or("");
        let code = name.split(' ').next().unwrap();
        assert_eq!(
            status.split(' ').nth(1),
            Some(code),
            "{name}: got {status}\n{text}"
        );
        assert!(!leaks(raw), "{name} leaks the key:\n{text}");
        assert!(!text.contains("TOKENMARK"), "{name} has a token:\n{text}");
        assert!(
            !text.contains("LOGINMARK") && !text.contains(&login[6..]),
            "{name} has the login:\n{text}"
        );
    }
    let moved =
        String::from_utf8_lossy(&seen.iter().find(|(n, _)| n.starts_with("301")).unwrap().1)
            .into_owned();
    assert!(
        moved.to_ascii_lowercase().contains(&format!(
            "location: http://{}/git/{a}/pub/r.git/info/refs",
            v.addr
        )),
        "{moved}"
    );

    // The host got what valet passed on, the login included, but no valet token and no key.
    let received = host.requests();
    assert!(received.len() >= 10, "{}", received.len());
    assert!(received.iter().any(|r| {
        r.headers
            .get("authorization")
            .is_some_and(|l| l == login.as_str())
    }));
    for r in &received {
        let text = r.text();
        assert!(
            !leaks(text.as_bytes()),
            "the host received the key:\n{text}"
        );
        assert!(
            !text.contains("TOKENMARK"),
            "the host received a valet token:\n{text}"
        );
    }

    let log = logs.text();
    let json_lines = log
        .lines()
        .filter(|l| serde_json::from_str::<serde_json::Value>(l).is_ok())
        .count();
    let text_lines = log.lines().count() - json_lines;
    assert!(
        json_lines > 30 && text_lines > 30,
        "logs were not captured at trace level in both formats ({text_lines} text, {json_lines} JSON):\n{log}"
    );
    assert!(log.contains("git"), "{log}");
    for line in log.lines() {
        assert!(!leaks(line.as_bytes()), "log line leaks the key: {line}");
        assert!(
            !line.contains("TOKENMARK"),
            "log line has a valet token: {line}"
        );
        assert!(
            !line.contains("LOGINMARK") && !line.contains(&login[6..]),
            "log line has the git login: {line}"
        );
    }
    std::fs::remove_dir_all(&root).ok();
    println!(
        "{} git scenarios, {text_lines} text and {json_lines} JSON log lines, no leaks",
        seen.len()
    );
}
