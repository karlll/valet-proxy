//! Git hosts' tokens held by valet (D51, D53–D59): `[[git.credential]]`, each token read
//! from its `token_file` at startup and on reload, and held where it cannot be printed
//! (S17, as S1 for the OpenRouter key).
//!
//! Errors name the credential and the file, never what the file holds.

use std::path::PathBuf;

use secrecy::{ExposeSecret, SecretString};

use crate::config::Git;
use crate::key::{
    FileProblem, REDACTED, RawProblem, read_private_file, redact_keys, secret_from_raw, shown,
};

/// One host's token. It has no `Debug` or `Display`, and its memory is zeroed on drop
/// (`secrecy`).
pub struct GitToken(SecretString);

/// One loaded `[[git.credential]]`.
struct Held {
    name: String,
    #[allow(dead_code)]
    repos: Vec<String>,
    #[allow(dead_code)]
    clients: Vec<String>,
    #[allow(dead_code)]
    username: String,
    #[allow(dead_code)]
    token: GitToken,
}

/// Every `[[git.credential]]` of a config, in file order (D53), with its token.
#[derive(Default)]
pub struct Credentials {
    list: Vec<Held>,
}

/// Why a token file could not be loaded. Fail closed (S10): this stops startup, and a
/// reload keeps the running config (D59).
#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    #[error(
        "cannot read token file {} (git.credential {name:?}): {source}",
        shown(path)
    )]
    Read {
        name: String,
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(
        "token file {} (git.credential {name:?}) has mode {mode:04o}; it must not be readable by group or others (chmod 600)",
        shown(path)
    )]
    Permissions {
        name: String,
        path: PathBuf,
        mode: u32,
    },
    #[error("token file {} (git.credential {name:?}) is empty", shown(path))]
    Empty { name: String, path: PathBuf },
    #[error(
        "token file {} (git.credential {name:?}) has more than one line; it must hold the token alone",
        shown(path)
    )]
    MultiLine { name: String, path: PathBuf },
    #[error(
        "token file {} (git.credential {name:?}) holds a space or a character that cannot be sent in an HTTP header",
        shown(path)
    )]
    NotHeaderSafe { name: String, path: PathBuf },
}

impl Credentials {
    /// Read every credential's token file. `git` must have passed config validation.
    pub fn load(git: Option<&Git>) -> Result<Credentials, CredentialError> {
        let Some(git) = git else {
            return Ok(Credentials::default());
        };
        let list = git
            .credential
            .iter()
            .map(|c| {
                let name = c.name.clone();
                let path = c.token_file.clone();
                let raw = read_private_file(&path).map_err(|problem| match problem {
                    FileProblem::Read(source) => CredentialError::Read {
                        name: name.clone(),
                        path: path.clone(),
                        source,
                    },
                    FileProblem::Mode(mode) => CredentialError::Permissions {
                        name: name.clone(),
                        path: path.clone(),
                        mode,
                    },
                })?;
                let token = secret_from_raw(raw).map_err(|problem| {
                    let (name, path) = (name.clone(), path.clone());
                    match problem {
                        RawProblem::Empty => CredentialError::Empty { name, path },
                        RawProblem::MultiLine => CredentialError::MultiLine { name, path },
                        RawProblem::NotHeaderSafe => CredentialError::NotHeaderSafe { name, path },
                    }
                })?;
                Ok(Held {
                    name,
                    repos: c.repos.clone(),
                    clients: c.clients.clone(),
                    username: c.username.clone(),
                    token: GitToken(token),
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(Credentials { list })
    }

    /// How many credentials are loaded, for the log.
    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// `text` with each loaded token's exact value, then every key-like token, replaced
    /// by [`REDACTED`] (D57). For text valet does not write itself, such as a config
    /// error on reload, which could quote a token pasted where it does not belong.
    pub fn redact(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for held in &self.list {
            let token = held.token.0.expose_secret();
            if out.contains(token) {
                out = out.replace(token, REDACTED);
            }
        }
        redact_keys(&out)
    }

    /// The credentials' names, in file order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.list.iter().map(|h| h.name.as_str())
    }
}

// Compile-time proof that a token cannot be formatted (S17).
#[cfg(test)]
static_assertions::assert_not_impl_any!(GitToken: std::fmt::Debug, std::fmt::Display);
#[cfg(test)]
static_assertions::assert_not_impl_any!(Credentials: std::fmt::Debug, std::fmt::Display);

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const TOKEN: &str = "ghp_TESTTOKEN0123456789abcdefABCDEF0123";

    fn temp_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("valet-cred-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn token_file(test: &str, contents: &str, mode: u32) -> PathBuf {
        let path = temp_dir(test).join("token");
        std::fs::write(&path, contents).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        path
    }

    fn git(files: &[(&str, &PathBuf)]) -> Git {
        Git {
            hosts: vec!["github.com".into()],
            credential: files
                .iter()
                .map(|(name, path)| crate::config::Credential {
                    name: (*name).into(),
                    repos: vec!["github.com/owner/repo".into()],
                    clients: vec!["c".into()],
                    username: "x-access-token".into(),
                    token_file: (*path).clone(),
                })
                .collect(),
        }
    }

    fn load_err(test: &str, contents: &str, mode: u32) -> String {
        let path = token_file(test, contents, mode);
        let err = Credentials::load(Some(&git(&[("gh", &path)])))
            .err()
            .expect("refused")
            .to_string();
        assert!(!err.contains(TOKEN), "{err}");
        assert!(err.contains("\"gh\""), "{err}");
        err
    }

    #[test]
    fn loads_in_file_order_with_one_trailing_newline() {
        let a = token_file("order-a", &format!("{TOKEN}\n"), 0o600);
        let b = token_file("order-b", "other-token", 0o400);
        let creds = Credentials::load(Some(&git(&[("a", &a), ("b", &b)]))).unwrap();
        assert_eq!(creds.names().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(creds.list[0].token.0.expose_secret(), TOKEN);
        assert_eq!(creds.list[1].token.0.expose_secret(), "other-token");
    }

    /// A token with no host's prefix is redacted by its value; one with a prefix by
    /// `redact_keys`, whether or not it is loaded.
    #[test]
    fn redact_replaces_loaded_tokens_and_key_like_ones() {
        let path = token_file("redact", "plain-token-without-prefix\n", 0o600);
        let creds = Credentials::load(Some(&git(&[("gh", &path)]))).unwrap();
        assert_eq!(
            creds.redact("token = \"plain-token-without-prefix\" and ghp_0123456789abcdefABCDEF0123456789abcd"),
            format!("token = \"{REDACTED}\" and {REDACTED}"),
        );
        assert_eq!(creds.redact("nothing here"), "nothing here");
    }

    #[test]
    fn no_git_or_no_credentials_load_empty() {
        assert!(Credentials::load(None).unwrap().is_empty());
        assert!(Credentials::load(Some(&git(&[]))).unwrap().is_empty());
    }

    #[test]
    fn a_file_others_can_read_is_refused() {
        let err = load_err("mode", TOKEN, 0o644);
        assert!(err.contains("0644") && err.contains("chmod 600"), "{err}");
    }

    #[test]
    fn an_empty_file_is_refused() {
        assert!(load_err("empty", " \n", 0o600).contains("is empty"));
    }

    #[test]
    fn two_lines_are_refused() {
        let err = load_err("lines", &format!("{TOKEN}\n{TOKEN}\n"), 0o600);
        assert!(err.contains("more than one line"), "{err}");
    }

    #[test]
    fn a_control_character_or_space_is_refused() {
        assert!(load_err("ctrl", &format!("{TOKEN}\u{7}"), 0o600).contains("HTTP header"));
        assert!(load_err("space", &format!("ab {TOKEN}"), 0o600).contains("HTTP header"));
    }

    /// A reload takes the token now in the file (D59). Checked here, where the token can
    /// be looked at; `tests/reload.rs` covers the refusals.
    #[test]
    fn a_reload_takes_the_new_token() {
        let path = token_file("reload", TOKEN, 0o600);
        let config_path = path.with_file_name("valet.toml");
        std::fs::write(
            &config_path,
            format!(
                "[[listen]]\naddress = \"127.0.0.1:8080\"\nhosts = [\"x\"]\n\n[git]\nhosts = [\"github.com\"]\n\n\
                 [[git.credential]]\nname = \"gh\"\nrepos = [\"github.com/o/r\"]\nclients = [\"c\"]\n\
                 token_file = \"{}\"\n\n[[client]]\nname = \"c\"\ntoken_sha256 = \"{}\"\n\
                 git_read = [\"github.com/*\"]\n",
                path.display(),
                "a".repeat(64)
            ),
        )
        .unwrap();
        let config = crate::config::load(&config_path).unwrap();
        let creds = Credentials::load(config.git.as_ref()).unwrap();
        let state = crate::AppState::new(config, None, creds).unwrap();
        let token_now = |state: &crate::AppState| {
            state.live().credentials().list[0]
                .token
                .0
                .expose_secret()
                .to_owned()
        };
        assert_eq!(token_now(&state), TOKEN);

        std::fs::write(&path, "new-token\n").unwrap();
        state.reload_from_file(&config_path).unwrap();
        assert_eq!(token_now(&state), "new-token");
    }

    #[test]
    fn a_missing_file_is_refused() {
        let path = temp_dir("missing").join("nope");
        let err = Credentials::load(Some(&git(&[("gh", &path)])))
            .err()
            .unwrap()
            .to_string();
        assert!(
            err.contains("cannot read token file") && err.contains("\"gh\""),
            "{err}"
        );
    }
}
