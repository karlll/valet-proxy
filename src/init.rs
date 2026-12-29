//! `valet init` (F27, D50): a first config for inference, git or both, written once.
//!
//! It never edits a config (D23 stands): the file is created with `create_new`, so an
//! existing one is left as it was. It never asks for the OpenRouter key either (plan
//! choice 8): with `--openrouter` it names a `key_file` and says how to create it. The
//! tokens are printed once, in the text to paste into the client, and stored only as
//! hashes. With `--push` it adds one `[[git.credential]]` and names its `token_file`,
//! but never reads or writes the git host's token (D60).

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::token;

/// The address `valet init` listens on, and the `Host` it accepts.
pub const ADDRESS: &str = "127.0.0.1:8080";
/// The browser origin the clients are for.
pub const ORIGIN: &str = "https://waos.computer";
/// The git host the config allows.
pub const GIT_HOST: &str = "github.com";
/// The credential `--push` adds, and its token file's name next to the config.
pub const PUSH_CREDENTIAL: &str = "github";
pub const PUSH_TOKEN_FILE: &str = "github.token";
/// Client names, one per service.
pub const GIT_CLIENT: &str = "waos-git";
pub const OPENROUTER_CLIENT: &str = "waos-openrouter";

/// What to set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Services {
    pub git: bool,
    pub openrouter: bool,
    /// `owner/repo` on [`GIT_HOST`] the git client may push to with a held token
    /// (D60); only with `git`. Checked by [`check_push`].
    pub push: Option<String>,
}

/// An `--push` value: `owner/repo`, each part of the characters GitHub allows in names
/// (so no `*`, `/` or `..`).
pub fn check_push(repo: &str) -> Result<(), String> {
    let part_ok = |p: &str| {
        !p.is_empty()
            && !matches!(p, "." | "..")
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    match repo.split_once('/') {
        Some((owner, name)) if part_ok(owner) && part_ok(name) => Ok(()),
        _ => Err(format!(
            "--push needs one repository as owner/repo, such as \"octo/site\", not {repo:?}"
        )),
    }
}

/// A config ready to write, and what to print once it is written.
pub struct Plan {
    /// The config file's text, holding token hashes only.
    pub config: String,
    /// The message for stdout, holding each token once.
    pub message: String,
}

/// Build the config and the message for `services`, with new tokens. `config_path` must
/// be absolute: the key and token files are named next to it. `explicit_path` says
/// whether the user gave `--config`, so the message can say how to start valet.
pub fn plan(services: &Services, config_path: &Path, explicit_path: bool) -> Plan {
    let git_token = services.git.then(token::generate);
    let openrouter_token = services.openrouter.then(token::generate);
    let files = Files {
        key: config_path.with_file_name("openrouter.key"),
        push: services
            .push
            .as_deref()
            .filter(|_| services.git)
            .map(|repo| (repo, config_path.with_file_name(PUSH_TOKEN_FILE))),
    };
    let config = render(git_token.as_deref(), openrouter_token.as_deref(), &files);
    let message = message(
        config_path,
        explicit_path,
        git_token.as_deref(),
        openrouter_token.as_deref(),
        &files,
    );
    Plan { config, message }
}

/// The files the config names, which `init` never writes.
struct Files<'a> {
    /// The OpenRouter key's.
    key: PathBuf,
    /// With `--push`: the repository, and the file for its token.
    push: Option<(&'a str, PathBuf)>,
}

/// Validate `plan.config`, then create the directory (`0700`) and the file (`0600`).
/// An existing file is an error and stays untouched.
pub fn write(path: &Path, plan: &Plan) -> Result<(), String> {
    let mut parsed = crate::config::parse(&plan.config)
        .map_err(|e| format!("valet init built an invalid config (a bug): {e}"))?;
    parsed
        .validate()
        .map_err(|e| format!("valet init built an invalid config (a bug): {e}"))?;

    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(dir)
            .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            format!(
                "{} already exists; valet init never changes a config. \
                 Edit it, or move it away and run valet init again",
                path.display()
            )
        } else {
            format!("cannot create {}: {e}", path.display())
        }
    })?;
    if let Err(e) = file
        .write_all(plan.config.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        // The file is ours, made a moment ago: do not leave half a config behind.
        let _ = std::fs::remove_file(path);
        return Err(format!("cannot write {}: {e}", path.display()));
    }
    Ok(())
}

fn toml_string(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

fn render(git_token: Option<&str>, openrouter_token: Option<&str>, files: &Files) -> String {
    let mut c = String::new();
    c.push_str(
        "# Written by `valet init`. valet reads it at start, and again on SIGHUP\n\
         # (kill -HUP <pid>). Unknown keys are an error.\n\n",
    );
    c.push_str(&format!(
        "[[listen]]\naddress = \"{ADDRESS}\"\nhosts = [\"{ADDRESS}\"]          # accepted Host values\n\n"
    ));
    if openrouter_token.is_some() {
        c.push_str(&format!(
            "[upstream]\n\
             # The OpenRouter key, in a file readable by you alone (chmod 600).\n\
             key_file = {}\n\n",
            toml_string(&files.key.to_string_lossy())
        ));
    }
    if git_token.is_some() {
        c.push_str(&format!(
            "[git]\n\
             # The hosts git may reach through valet.\n\
             hosts = [\"{GIT_HOST}\"]\n\n"
        ));
    }
    c.push_str(&format!(
        "[cors]\n\
         # Browser pages allowed to call valet, exactly as the browser sends Origin.\n\
         origins = [\"{ORIGIN}\"]\n"
    ));
    if let Some(t) = openrouter_token {
        c.push_str(&format!(
            "\n[[client]]\n\
             name = \"{OPENROUTER_CLIENT}\"\n\
             token_sha256 = \"{}\"\n\
             origins = [\"{ORIGIN}\"]\n\
             models = [\"*\"]                 # narrow it: e.g. [\"anthropic/claude-haiku-*\"]\n",
            token::sha256_hex(t)
        ));
    }
    if let Some(t) = git_token {
        c.push_str(&format!(
            "\n[[client]]\n\
             name = \"{GIT_CLIENT}\"\n\
             token_sha256 = \"{}\"\n\
             origins = [\"{ORIGIN}\"]\n\
             # Repositories it may clone and fetch: every one on {GIT_HOST}.\n\
             git_read = [\"{GIT_HOST}/*\"]\n",
            token::sha256_hex(t)
        ));
        match &files.push {
            None => c.push_str(
                "# Repositories it may push to, and so read: none. Pushing needs a token that\n\
                 # valet holds, in a [[git.credential]] (see the README, \"git through valet\").\n\
                 git_push = []\n",
            ),
            Some((repo, token_file)) => {
                let repo = toml_string(&format!("{GIT_HOST}/{repo}"));
                c.push_str(&format!(
                    "# Repositories it may push to, and so read.\n\
                     git_push = [{repo}]\n\
                     \n\
                     # The token valet sends to {GIT_HOST} for this repository; the client never\n\
                     # sees it. On every other repository the client sends no login at all.\n\
                     [[git.credential]]\n\
                     name = \"{PUSH_CREDENTIAL}\"\n\
                     repos = [{repo}]\n\
                     clients = [\"{GIT_CLIENT}\"]\n\
                     # The token alone, in a file readable by you alone (chmod 600).\n\
                     token_file = {}\n",
                    toml_string(&token_file.to_string_lossy())
                ));
            }
        }
    }
    c
}

/// Quote `s` for a POSIX shell, unless it needs none.
fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-+:@%".contains(&b))
    {
        s.to_owned()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

fn message(
    config_path: &Path,
    explicit_path: bool,
    git_token: Option<&str>,
    openrouter_token: Option<&str>,
    files: &Files,
) -> String {
    let services = match (git_token.is_some(), openrouter_token.is_some()) {
        (true, true) => "OpenRouter and git",
        (true, false) => "git",
        _ => "OpenRouter",
    };
    let mut m = format!(
        "Wrote {} for {services}, for {ORIGIN}.\n\
         Each token below is shown only this once; valet stores only its hash.\n",
        config_path.display()
    );
    let valet = format!("http://{ADDRESS}");
    if let Some(t) = openrouter_token {
        m.push_str(&format!(
            "\nOpenRouter: in waos, use this token as the API key, with the base URL {valet}/v1:\n\n    \
             {t}\n\n\
             valet does not start until the OpenRouter key is in {key}, readable by you alone:\n\n    \
             printf %s 'sk-or-v1-…' > {q}\n    \
             chmod 600 {q}\n",
            key = files.key.display(),
            q = shell_quote(&files.key.to_string_lossy()),
        ));
    }
    if let Some(t) = git_token {
        m.push_str(&format!(
            "\ngit: in waos, run these; the second line holds the token:\n\n    \
             git config --global url.{valet}/git/{GIT_HOST}/.insteadOf https://{GIT_HOST}/\n    \
             git config --global http.{valet}/.extraHeader \"X-Valet-Token: {t}\"\n\n\
             The client {GIT_CLIENT:?} may clone and fetch every public repository on {GIT_HOST}.\n"
        ));
        match &files.push {
            None => m.push_str(&format!(
                "Private repositories and pushing need a {GIT_HOST} token, which valet can hold\n\
                 (valet init --git --push <owner>/<repo>, or see the README); don't store one in\n\
                 waos, where every program could read it.\n"
            )),
            Some((repo, token_file)) => m.push_str(&format!(
                "It may push to {GIT_HOST}/{repo} with a token valet holds; waos never sees it.\n\n\
                 valet does not start until that token is in {file}, readable by you alone.\n\
                 Create a fine-grained token at https://github.com/settings/personal-access-tokens/new\n\
                 with access to {repo} only and the permission Contents: Read and write, then:\n\n    \
                 printf %s 'github_pat_…' > {q}\n    \
                 chmod 600 {q}\n",
                file = token_file.display(),
                q = shell_quote(&token_file.to_string_lossy()),
            )),
        }
    }
    let start = if explicit_path {
        format!(
            "valet --config {}",
            shell_quote(&config_path.to_string_lossy())
        )
    } else {
        "valet".to_owned()
    };
    m.push_str(&format!("\nThen start valet:\n\n    {start}\n"));
    m
}

/// The absolute form of `path`, against the current directory, without touching the
/// file system otherwise.
pub fn absolute(path: PathBuf) -> Result<PathBuf, String> {
    std::path::absolute(&path).map_err(|e| format!("cannot resolve {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(services: Services) -> (Plan, crate::config::Config) {
        let p = plan(
            &services,
            Path::new("/home/u/.config/valet/valet.toml"),
            false,
        );
        let mut c = crate::config::parse(&p.config).expect(&p.config);
        c.validate().expect(&p.config);
        (p, c)
    }

    #[test]
    fn git_only() {
        let (_, c) = load(Services {
            git: true,
            openrouter: false,
            push: None,
        });
        assert!(c.upstream.is_none());
        assert_eq!(c.git.unwrap().hosts, ["github.com"]);
        assert_eq!(c.client.len(), 1);
        assert_eq!(c.client[0].name, GIT_CLIENT);
        assert_eq!(c.client[0].git_read, ["github.com/*"]);
        assert!(c.client[0].git_push.is_empty());
        assert!(c.client[0].models.is_none());
        assert_eq!(c.client[0].origins, [ORIGIN]);
        assert_eq!(c.cors.origins, [ORIGIN]);
    }

    #[test]
    fn openrouter_only() {
        let (_, c) = load(Services {
            git: false,
            openrouter: true,
            push: None,
        });
        assert!(c.git.is_none());
        assert_eq!(
            c.upstream.unwrap().key_file.unwrap(),
            Path::new("/home/u/.config/valet/openrouter.key")
        );
        assert_eq!(c.client.len(), 1);
        assert_eq!(c.client[0].name, OPENROUTER_CLIENT);
        assert_eq!(c.client[0].model_patterns(), ["*"]);
        assert!(!c.client[0].has_git_rights());
    }

    #[test]
    fn both() {
        let (_, c) = load(Services {
            git: true,
            openrouter: true,
            push: None,
        });
        assert!(c.git.is_some() && c.upstream.is_some());
        let names: Vec<_> = c.client.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, [OPENROUTER_CLIENT, GIT_CLIENT]);
    }

    #[test]
    fn a_key_file_path_with_quotes_is_written_safely() {
        let p = plan(
            &Services {
                git: false,
                openrouter: true,
                push: None,
            },
            Path::new("/tmp/it's \"odd\"/valet.toml"),
            true,
        );
        let c = crate::config::parse(&p.config).expect(&p.config);
        assert_eq!(
            c.upstream.unwrap().key_file.unwrap(),
            Path::new("/tmp/it's \"odd\"/openrouter.key")
        );
        assert!(p.message.contains(r"'/tmp/it'\''s "), "{}", p.message);
    }

    /// D52 as changed 2026-12-28: no login is stored in the client, so no helper is printed.
    #[test]
    fn git_settings_have_no_credential_helper() {
        let p = plan(
            &Services {
                git: true,
                openrouter: false,
                push: None,
            },
            Path::new("/home/u/.config/valet/valet.toml"),
            false,
        );
        assert_eq!(
            p.message.matches("git config --global").count(),
            2,
            "{}",
            p.message
        );
        assert!(!p.message.contains("credential"), "{}", p.message);
        assert!(
            p.message.contains(".insteadOf https://github.com/"),
            "{}",
            p.message
        );
    }

    fn push(repo: &str) -> (Plan, crate::config::Config) {
        load(Services {
            git: true,
            openrouter: true,
            push: Some(repo.into()),
        })
    }

    /// D60, plan choice 3: the client may push to that repository, and one credential
    /// covers it alone, for that client alone, from a file next to the config.
    #[test]
    fn push_adds_one_credential_for_that_repository() {
        let (_, c) = push("octo/site");
        let git = c.git.as_ref().unwrap();
        assert_eq!(git.credential.len(), 1);
        let cred = &git.credential[0];
        assert_eq!(cred.name, PUSH_CREDENTIAL);
        assert_eq!(cred.repos, ["github.com/octo/site"]);
        assert_eq!(cred.clients, [GIT_CLIENT]);
        assert_eq!(cred.username, "x-access-token");
        assert_eq!(
            cred.token_file,
            Path::new("/home/u/.config/valet/github.token")
        );
        let client = c.client.iter().find(|c| c.name == GIT_CLIENT).unwrap();
        assert_eq!(client.git_read, ["github.com/*"]);
        assert_eq!(client.git_push, ["github.com/octo/site"]);
        // The OpenRouter client is in no credential and may not push.
        let other = c
            .client
            .iter()
            .find(|c| c.name == OPENROUTER_CLIENT)
            .unwrap();
        assert!(other.git_push.is_empty());
    }

    #[test]
    fn push_says_how_to_store_the_token_and_prints_no_helper() {
        let (p, _) = push("octo/site");
        let file = "/home/u/.config/valet/github.token";
        for needed in [
            format!("printf %s 'github_pat_…' > {file}"),
            format!("chmod 600 {file}"),
            "Contents: Read and write".to_owned(),
            "access to octo/site only".to_owned(),
        ] {
            assert!(p.message.contains(&needed), "{needed}:\n{}", p.message);
        }
        assert_eq!(p.message.matches("git config --global").count(), 2);
        assert!(!p.message.contains("credential"), "{}", p.message);
        assert!(!p.config.contains("github_pat_"), "{}", p.config);
    }

    #[test]
    fn without_push_there_is_no_credential() {
        let (p, c) = load(Services {
            git: true,
            openrouter: false,
            push: None,
        });
        assert!(c.git.unwrap().credential.is_empty());
        assert!(!p.message.contains("github.token"), "{}", p.message);
    }

    #[test]
    fn check_push_takes_owner_slash_repo_only() {
        for ok in ["octo/site", "o-1/r.e_p", "O/R"] {
            assert_eq!(check_push(ok), Ok(()), "{ok}");
        }
        for bad in [
            "octo/*",
            "*/site",
            "octo",
            "octo/",
            "/site",
            "a/b/c",
            "octo/..",
            "../x",
            "o/r s",
            "github.com/octo/site",
        ] {
            assert!(check_push(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn shell_quote_leaves_plain_paths_alone() {
        assert_eq!(shell_quote("/a/b-c_d.toml"), "/a/b-c_d.toml");
        assert_eq!(shell_quote("/a b"), "'/a b'");
        assert_eq!(shell_quote("$x"), "'$x'");
    }
}
