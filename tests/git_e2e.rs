//! M5 T7 (#42): the system's `git` through valet, against two fake hosts that run
//! `git http-backend` (`common::git_host`). git has its own `HOME`, set up as the README
//! says: an `insteadOf` per host and the token as an extra header, which `valet init`
//! prints, and one credential helper per host for git outside a sandbox (D52). No test
//! uses the internet.
//!
//! Every test ends with [`E2e::assert_no_leaks`]: the OpenRouter key is in no git output
//! and no request to a host, and the valet token in no request to a host.

mod common;

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::sync::Arc;

use common::git_host::*;
use common::*;
use valet_proxy::upstream::Timeouts;

/// The git client's token, distinctive so the leak checks can search for it.
const E2E_TOKEN: &str = "valet_E2ETOKENMARK_7c1d";
const E2E_TOKEN_SHA256: &str = "bbdfc16a8f6874a4a142095b882c3721d4687537a6bfca7dabd3f1fb4af0342f";

/// Host a's login, stored in a's credential helper only.
const LOGIN: (&str, &str) = ("alice", "LOGINMARK-pa");

struct E2e {
    v: TestValet,
    a: GitHost,
    b: GitHost,
    /// `a.test:<port>` and `b.test:<port>`, as in `[git].hosts`.
    an: String,
    bn: String,
    /// git's `HOME`, set up with the right token.
    home: PathBuf,
    /// Where tests clone to.
    work: PathBuf,
    dir: PathBuf,
    /// Everything git printed, for the leak checks.
    printed: std::sync::Mutex<String>,
}

impl Drop for E2e {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Two hosts, each with `pub/r.git` and `private/s.git`; a also has `pub/w.git`, the
/// only repository the client `e2e` may push to. `e2e` may read everything on both.
async fn setup() -> E2e {
    let dir = temp_dir("git-e2e");
    let (ra, rb) = (dir.join("a"), dir.join("b"));
    bare_repo(&ra, "pub/r.git", "a public\n");
    bare_repo(&ra, "pub/w.git", "a writable\n");
    bare_repo(&ra, "private/s.git", "a private\n");
    bare_repo(&rb, "pub/r.git", "b public\n");
    bare_repo(&rb, "private/s.git", "b private\n");
    let a = spawn_git_host(&ra, LOGIN).await;
    let b = spawn_git_host(&rb, ("bob", "pb")).await;
    let (an, bn) = (format!("a.test:{}", a.port), format!("b.test:{}", b.port));

    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    let lookup = move |n: &str| match n {
        "a.test" | "b.test" => Ok(vec![loopback]),
        _ => Err(std::io::Error::other("unknown")),
    };
    let timeouts = Timeouts::default();
    let http =
        valet_proxy::git::connect::test_client(timeouts.connect, Arc::new(lookup), vec![loopback]);
    let builder = ConfigBuilder {
        git_hosts: vec![an.clone(), bn.clone()],
        extra: format!(
            r#"
[[client]]
name = "e2e"
token_sha256 = "{E2E_TOKEN_SHA256}"
git_read = ["{an}/*", "{bn}/*"]
git_push = ["{an}/pub/w"]
"#
        ),
        ..ConfigBuilder::default()
    };
    let v = spawn_valet_git(&builder, timeouts, http).await;

    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let e = E2e {
        v,
        a,
        b,
        an,
        bn,
        home: home.clone(),
        work,
        dir,
        printed: Default::default(),
    };
    e.configure(&home, E2E_TOKEN);
    // A login for a only, in a's own file, as a user who has pushed there once would have.
    let valet = e.v.addr.to_string();
    std::fs::write(
        home.join(format!(".git-credentials-{}", e.an)),
        format!("http://{}:{}@{valet}\n", LOGIN.0, LOGIN.1),
    )
    .unwrap();
    e
}

impl E2e {
    /// Set up a `HOME` for git with `token`, by the lines `valet init` prints, once per
    /// host.
    fn configure(&self, home: &Path, token: &str) {
        std::fs::create_dir_all(home).unwrap();
        let valet = format!("http://{}", self.v.addr);
        let global = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("config")
                .arg("--global")
                .args(args)
                .env_clear()
                .env("PATH", std::env::var_os("PATH").unwrap_or_default())
                .env("HOME", home)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        global(&["user.name", "t"]);
        global(&["user.email", "t@example.com"]);
        global(&[
            &format!("http.{valet}/.extraHeader"),
            &format!("X-Valet-Token: {token}"),
        ]);
        for host in [&self.an, &self.bn] {
            global(&[
                &format!("url.{valet}/git/{host}/.insteadOf"),
                &format!("https://{host}/"),
            ]);
            // git percent-encodes the path when it matches `credential.<url>`, so the
            // `:` before a port must be written `%3A` there (not in `http.<url>`).
            global(&[
                &format!("credential.{valet}/git/{}.helper", host.replace(':', "%3A")),
                &format!(
                    "store --file={}",
                    home.join(format!(".git-credentials-{host}")).display()
                ),
            ]);
        }
    }

    /// Run git with `home` as its `HOME`, in `dir`, never prompting.
    async fn git_in(&self, home: &Path, dir: &Path, args: &[&str]) -> Output {
        let out = tokio::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("LANG", "C")
            // `E2E_TRACE=1 cargo test --test git_e2e` shows what git does.
            .env("GIT_TRACE", std::env::var("E2E_TRACE").unwrap_or_default())
            .output()
            .await
            .expect("git runs");
        let mut printed = self.printed.lock().unwrap();
        printed.push_str(&String::from_utf8_lossy(&out.stdout));
        printed.push_str(&String::from_utf8_lossy(&out.stderr));
        out
    }

    async fn git(&self, dir: &Path, args: &[&str]) -> Output {
        self.git_in(&self.home, dir, args).await
    }

    /// `git clone <url> <name>` in the work directory; the clone's path.
    async fn clone(&self, url: &str, name: &str) -> (Output, PathBuf) {
        let out = self.git(&self.work, &["clone", "-q", url, name]).await;
        (out, self.work.join(name))
    }

    fn assert_no_leaks(&self) {
        let printed = self.printed.lock().unwrap();
        assert!(
            !printed.contains(TEST_KEY) && !printed.contains("VALETTESTKEY"),
            "git printed the key:\n{printed}"
        );
        for (name, host) in [("a", &self.a), ("b", &self.b)] {
            for r in host.requests() {
                let text = r.text();
                assert!(
                    !text.contains(TEST_KEY) && !text.contains("VALETTESTKEY"),
                    "{name} received the key:\n{text}"
                );
                assert!(
                    !text.contains(E2E_TOKEN) && !text.contains("E2ETOKENMARK"),
                    "{name} received the valet token:\n{text}"
                );
                assert!(r.headers.get("x-valet-token").is_none(), "{name}: {text}");
            }
        }
    }
}

fn ok(out: &Output) {
    assert!(
        out.status.success(),
        "git failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn failed(out: &Output) -> String {
    assert!(!out.status.success(), "git succeeded");
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn clone_fetch_and_push() {
    let e = setup().await;
    let url = format!("https://{}/pub/w.git", e.an);
    let (out, clone) = e.clone(&url, "w").await;
    ok(&out);
    assert_eq!(read(&clone.join("README")), "a writable\n");

    // A commit made on the host meanwhile arrives by fetch.
    let bare = e.a.root.join("pub/w.git");
    let side = e.dir.join("side");
    git_ok(&e.dir, &["clone", "-q", bare.to_str().unwrap(), "side"]);
    std::fs::write(side.join("NEWS"), "from the host\n").unwrap();
    git_ok(&side, &["add", "NEWS"]);
    git_ok(&side, &["commit", "-q", "-m", "on the host"]);
    git_ok(&side, &["push", "-q", "origin", "main"]);
    ok(&e.git(&clone, &["fetch", "-q"]).await);
    ok(&e
        .git(&clone, &["merge", "-q", "--ff-only", "origin/main"])
        .await);
    assert_eq!(read(&clone.join("NEWS")), "from the host\n");

    // A commit pushed through valet arrives on the host.
    std::fs::write(clone.join("PUSHED"), "through valet\n").unwrap();
    ok(&e.git(&clone, &["add", "PUSHED"]).await);
    ok(&e.git(&clone, &["commit", "-q", "-m", "pushed"]).await);
    ok(&e.git(&clone, &["push", "-q", "origin", "main"]).await);
    let shown = git_ok(&bare, &["show", "main:PUSHED"]);
    assert_eq!(shown, "through valet\n");

    // git sent its requests to the host by way of valet, and valet's to the right paths.
    let targets: Vec<String> = e.a.requests().iter().map(|r| r.target.clone()).collect();
    assert!(
        targets.contains(&"/pub/w.git/info/refs?service=git-receive-pack".to_owned()),
        "{targets:?}"
    );
    assert!(
        targets.contains(&"/pub/w.git/git-receive-pack".to_owned()),
        "{targets:?}"
    );
    e.assert_no_leaks();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_without_the_right_is_refused_with_valets_reason() {
    let e = setup().await;
    let (out, clone) = e.clone(&format!("https://{}/pub/r.git", e.an), "r").await;
    ok(&out);
    std::fs::write(clone.join("X"), "x\n").unwrap();
    ok(&e.git(&clone, &["add", "X"]).await);
    ok(&e.git(&clone, &["commit", "-q", "-m", "x"]).await);
    let err = failed(&e.git(&clone, &["push", "-q", "origin", "main"]).await);
    assert!(
        err.contains(&format!(
            "remote: valet: e2e may not push to {}/pub/r.git",
            e.an
        )),
        "{err}"
    );
    // Refused before the host: it saw no request for receive-pack.
    assert!(
        e.a.requests()
            .iter()
            .all(|r| !r.target.contains("receive-pack")),
    );
    e.assert_no_leaks();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_moved_repository_is_cloned_from_its_new_place() {
    let e = setup().await;
    let (out, clone) = e
        .clone(&format!("https://{}/old/pub/r.git", e.an), "moved")
        .await;
    ok(&out);
    assert_eq!(read(&clone.join("README")), "a public\n");
    let targets: Vec<String> = e.a.requests().iter().map(|r| r.target.clone()).collect();
    assert_eq!(
        targets.first().map(String::as_str),
        Some("/old/pub/r.git/info/refs?service=git-upload-pack"),
        "{targets:?}"
    );
    assert!(
        targets.contains(&"/pub/r.git/git-upload-pack".to_owned()),
        "git kept the new URL: {targets:?}"
    );
    e.assert_no_leaks();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_private_repository_with_a_login_and_the_other_host_never_gets_it() {
    let e = setup().await;
    let (out, clone) = e
        .clone(&format!("https://{}/private/s.git", e.an), "a-private")
        .await;
    ok(&out);
    assert_eq!(read(&clone.join("README")), "a private\n");
    let login = basic(LOGIN.0, LOGIN.1);
    assert!(
        e.a.requests().iter().any(|r| r
            .headers
            .get("authorization")
            .is_some_and(|v| v == login.as_str())),
        "a received its login"
    );

    // b's private repository: b's helper has no login, so git asks for one and,
    // never prompting, gives up. a's login never reaches b, on any path.
    let err = failed(
        &e.clone(&format!("https://{}/private/s.git", e.bn), "b-private")
            .await
            .0,
    );
    assert!(err.contains("could not read Username"), "{err}");
    ok(&e
        .clone(&format!("https://{}/pub/r.git", e.bn), "b-public")
        .await
        .0);
    let b = e.b.requests();
    assert!(b.iter().any(|r| r.target.starts_with("/private/s.git/")));
    for r in &b {
        assert!(r.headers.get("authorization").is_none(), "{}", r.text());
        let text = r.text();
        assert!(
            !text.contains(LOGIN.1) && !text.contains(&login[6..]),
            "{text}"
        );
    }
    e.assert_no_leaks();
}

#[tokio::test(flavor = "multi_thread")]
async fn git_prints_valets_reasons() {
    let e = setup().await;

    // A wrong token, from a HOME set up with it.
    let wrong = e.dir.join("wrong-home");
    e.configure(&wrong, "valet_wrong");
    let url = format!("https://{}/pub/r.git", e.an);
    let err = failed(
        &e.git_in(&wrong, &e.work, &["clone", "-q", &url, "w1"])
            .await,
    );
    assert!(
        err.contains(&format!(
            "remote: valet: wrong or missing token; set http.http://{}/.extraHeader",
            e.v.addr
        )),
        "{err}"
    );

    // An unlisted host, by its valet URL directly.
    let unlisted = format!("http://{}/git/c.test/x.git", e.v.addr);
    let err = failed(&e.clone(&unlisted, "w2").await.0);
    assert!(
        err.contains("remote: valet: c.test is not in [git].hosts"),
        "{err}"
    );

    // A repository the client may not read: `test` has no git rights.
    let other = e.dir.join("test-home");
    e.configure(&other, TOKEN);
    let err = failed(
        &e.git_in(&other, &e.work, &["clone", "-q", &url, "w3"])
            .await,
    );
    assert!(
        err.contains(&format!(
            "remote: valet: test may not read {}/pub/r.git",
            e.an
        )),
        "{err}"
    );

    // None of them reached a host.
    assert!(e.a.requests().is_empty());
    e.assert_no_leaks();
}

/// The contrast to the test above, and why D52 has one helper per host: with one helper
/// for all of valet, git sees one server and sends a's login to b.
#[tokio::test(flavor = "multi_thread")]
async fn one_helper_for_all_of_valet_sends_as_login_to_b() {
    let e = setup().await;
    let shared = e.dir.join("shared-home");
    e.configure(&shared, E2E_TOKEN);
    let valet = format!("http://{}", e.v.addr);
    let file = shared.join(".git-credentials");
    std::fs::write(
        &file,
        format!("http://{}:{}@{}\n", LOGIN.0, LOGIN.1, e.v.addr),
    )
    .unwrap();
    let out = std::process::Command::new("git")
        .args(["config", "--global", &format!("credential.{valet}.helper")])
        .arg(format!("store --file={}", file.display()))
        .env("HOME", &shared)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success());

    let url = format!("https://{}/private/s.git", e.bn);
    let _ = e
        .git_in(&shared, &e.work, &["clone", "-q", &url, "b"])
        .await;
    let login = basic(LOGIN.0, LOGIN.1);
    assert!(
        e.b.requests().iter().any(|r| r
            .headers
            .get("authorization")
            .is_some_and(|v| v == login.as_str())),
        "with one helper for all of valet, b receives a's login"
    );
}
