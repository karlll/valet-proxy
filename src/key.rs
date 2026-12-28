//! The OpenRouter key: loaded once from the one source the config names (D13), held in
//! a type that cannot be printed (S1), and never part of an error message (S4).
//!
//! The config itself can hold a key by mistake (pasted as `key_env`, or anywhere in a
//! line), and error messages repeat config text. So any message that does,
//! here and in `config`, passes through [`redact_keys`] first.

use std::path::{Path, PathBuf};

use axum::http::HeaderValue;
use secrecy::{ExposeSecret, SecretString};
use zeroize::Zeroize;

use crate::config::Upstream;

/// The upstream API key. It has no `Debug` or `Display`, and its memory is zeroed on
/// drop (`secrecy`). The only way out is [`UpstreamKey::bearer`].
pub struct UpstreamKey(SecretString);

/// Why the key could not be loaded. Messages name the source, never the key, and show
/// configured names and paths through [`redact_keys`].
#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    /// `key_env` or `key_file` is set to what looks like the key itself.
    #[error("{setting} looks like the key itself; set it to {wanted} that holds the key")]
    LooksLikeKey {
        setting: &'static str,
        wanted: &'static str,
    },
    #[error(
        "environment variable {} (upstream.key_env) is not set",
        redact_keys(name)
    )]
    EnvUnset { name: String },
    #[error(
        "environment variable {} (upstream.key_env) is not valid UTF-8",
        redact_keys(name)
    )]
    EnvNotUnicode { name: String },
    #[error("cannot read key file {} (upstream.key_file): {source}", shown(path))]
    FileRead {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(
        "key file {} (upstream.key_file) has mode {mode:04o}; it must not be readable by group or others (chmod 600)",
        shown(path)
    )]
    Permissions { path: PathBuf, mode: u32 },
    #[error("the key from {} is empty", redact_keys(source_name))]
    Empty { source_name: String },
    #[error(
        "the key from {} contains characters that cannot be sent in an HTTP header",
        redact_keys(source_name)
    )]
    NotHeaderSafe { source_name: String },
}

/// What replaces a key-like token in a message.
pub const REDACTED: &str = "<looks like a key; not shown>";

/// A key-like token starts with one of these and is at least [`KEY_MIN_LEN`] long:
/// `sk-` for OpenRouter's `sk-or-v1-…` and other providers' keys (D39), and the git
/// hosts' token prefixes (D57): GitHub's classic, OAuth, user, server, refresh and
/// fine-grained tokens, GitLab's personal tokens, Bitbucket's app passwords. Bare hex
/// is not among them: commit ids look the same.
const KEY_PREFIXES: [&str; 9] = [
    "sk-",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "ATBB",
];

/// Shorter tokens, such as a file named `sk-or.key` or `ghp_token`, are left alone.
const KEY_MIN_LEN: usize = 24;

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// Whether `value` as a whole is a key-like token (after trimming spaces).
pub fn looks_like_key(value: &str) -> bool {
    let v = value.trim();
    KEY_PREFIXES.iter().any(|p| v.starts_with(p))
        && v.len() >= KEY_MIN_LEN
        && v.chars().all(is_token_char)
}

/// `text` with every key-like token (a run of letters, digits, `-` and `_` that
/// [`looks_like_key`]) replaced by [`REDACTED`]. For messages that repeat config text.
pub fn redact_keys(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(is_token_char) {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(|c: char| !is_token_char(c)).unwrap_or(rest.len());
        let token = &rest[..end];
        out.push_str(if looks_like_key(token) {
            REDACTED
        } else {
            token
        });
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

pub(crate) fn shown(path: &Path) -> String {
    redact_keys(&path.display().to_string())
}

impl UpstreamKey {
    /// The value for the outgoing `Authorization` header: `Bearer <key>`, marked
    /// sensitive so `http`'s own `Debug` output hides it.
    pub fn bearer(&self) -> HeaderValue {
        let mut text = String::with_capacity(7 + self.0.expose_secret().len());
        text.push_str("Bearer ");
        text.push_str(self.0.expose_secret());
        let mut value =
            HeaderValue::from_str(&text).expect("checked to be header-safe when loaded");
        text.zeroize();
        value.set_sensitive(true);
        value
    }

    /// Build a key from raw text: trim surrounding whitespace (a trailing newline in a
    /// key file is usual), check it, and zero `raw` afterwards whatever the outcome.
    fn from_raw(raw: String, source_name: &str) -> Result<Self, KeyError> {
        secret_from_raw(raw)
            .map(UpstreamKey)
            .map_err(|problem| match problem {
                RawProblem::Empty => KeyError::Empty {
                    source_name: source_name.to_owned(),
                },
                RawProblem::NotHeaderSafe | RawProblem::MultiLine => KeyError::NotHeaderSafe {
                    source_name: source_name.to_owned(),
                },
            })
    }
}

/// What is wrong with a secret's text ([`secret_from_raw`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RawProblem {
    Empty,
    /// A line break inside it, after trimming.
    MultiLine,
    /// A space or a character that is not printable ASCII.
    NotHeaderSafe,
}

/// A secret from raw text, for the OpenRouter key and git hosts' tokens (D58): surrounding
/// whitespace trimmed, then it must be one non-empty run of printable ASCII. `raw` is
/// zeroed afterwards whatever the outcome.
pub(crate) fn secret_from_raw(mut raw: String) -> Result<SecretString, RawProblem> {
    let result = (|| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(RawProblem::Empty);
        }
        if trimmed.contains(['\n', '\r']) {
            return Err(RawProblem::MultiLine);
        }
        if !trimmed.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(RawProblem::NotHeaderSafe);
        }
        // Exact capacity, so `SecretString::from` (which boxes the string) does not
        // reallocate and leave an unzeroed copy behind.
        let mut exact = String::with_capacity(trimmed.len());
        exact.push_str(trimmed);
        Ok(SecretString::from(exact))
    })();
    raw.zeroize();
    result
}

/// Load the key from `upstream.key_env` or `upstream.key_file`. Config validation
/// guarantees exactly one is set.
pub fn load(upstream: &Upstream) -> Result<UpstreamKey, KeyError> {
    load_with_env(upstream, |name| std::env::var(name))
}

/// [`load`] for a config that may have no `[upstream]`, and then has no key (D41).
pub fn load_optional(upstream: Option<&Upstream>) -> Result<Option<UpstreamKey>, KeyError> {
    upstream.map(load).transpose()
}

/// [`load`] with the environment lookup passed in, so tests need not change the
/// process environment.
pub fn load_with_env(
    upstream: &Upstream,
    getenv: impl Fn(&str) -> Result<String, std::env::VarError>,
) -> Result<UpstreamKey, KeyError> {
    match (&upstream.key_env, &upstream.key_file) {
        (Some(name), _) if looks_like_key(name) => Err(KeyError::LooksLikeKey {
            setting: "upstream.key_env",
            wanted: "the name of the environment variable",
        }),
        (None, Some(path)) if path.to_str().is_some_and(looks_like_key) => {
            Err(KeyError::LooksLikeKey {
                setting: "upstream.key_file",
                wanted: "the path of a file",
            })
        }
        (Some(name), _) => {
            let raw = getenv(name).map_err(|e| match e {
                std::env::VarError::NotPresent => KeyError::EnvUnset { name: name.clone() },
                std::env::VarError::NotUnicode(_) => KeyError::EnvNotUnicode { name: name.clone() },
            })?;
            UpstreamKey::from_raw(raw, &format!("environment variable {name}"))
        }
        (None, Some(path)) => load_file(path),
        (None, None) => unreachable!("config validation requires key_env or key_file"),
    }
}

fn load_file(path: &Path) -> Result<UpstreamKey, KeyError> {
    let raw = read_private_file(path).map_err(|problem| match problem {
        FileProblem::Read(source) => KeyError::FileRead {
            path: path.to_owned(),
            source,
        },
        FileProblem::Mode(mode) => KeyError::Permissions {
            path: path.to_owned(),
            mode,
        },
    })?;
    UpstreamKey::from_raw(raw, &format!("key file {}", path.display()))
}

/// Why a file holding a secret could not be read ([`read_private_file`]).
#[derive(Debug)]
pub(crate) enum FileProblem {
    Read(std::io::Error),
    /// Readable by group or others: the file's mode.
    Mode(u32),
}

/// The text of a file that holds a secret: the key file, or a git host's token file
/// (D58). The file must not be readable by group or others.
pub(crate) fn read_private_file(path: &Path) -> Result<String, FileProblem> {
    check_permissions(path)?;
    std::fs::read_to_string(path).map_err(FileProblem::Read)
}

#[cfg(unix)]
fn check_permissions(path: &Path) -> Result<(), FileProblem> {
    use std::os::unix::fs::PermissionsExt;
    let meta = std::fs::metadata(path).map_err(FileProblem::Read)?;
    let mode = meta.permissions().mode() & 0o7777;
    if mode & 0o077 != 0 {
        return Err(FileProblem::Mode(mode));
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_permissions(_path: &Path) -> Result<(), FileProblem> {
    Ok(())
}

// Compile-time proof that the key cannot be formatted (S1).
#[cfg(test)]
static_assertions::assert_not_impl_any!(UpstreamKey: std::fmt::Debug, std::fmt::Display);

#[cfg(test)]
mod tests {
    use super::*;
    use std::env::VarError;
    use std::os::unix::fs::PermissionsExt;

    const KEY: &str = "sk-or-v1-TESTKEY0123456789abcdef";

    fn upstream_env(name: &str) -> Upstream {
        Upstream {
            base_url: url::Url::parse("https://openrouter.ai/api/v1").unwrap(),
            key_env: Some(name.to_owned()),
            key_file: None,
            referer: None,
            title: None,
        }
    }

    fn upstream_file(path: &Path) -> Upstream {
        Upstream {
            base_url: url::Url::parse("https://openrouter.ai/api/v1").unwrap(),
            key_env: None,
            key_file: Some(path.to_owned()),
            referer: None,
            title: None,
        }
    }

    /// A fresh directory for one test's key file.
    fn temp_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("valet-key-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_key_file(test: &str, contents: &str, mode: u32) -> PathBuf {
        let path = temp_dir(test).join("key");
        std::fs::write(&path, contents).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        path
    }

    fn assert_no_key(err: &KeyError) {
        let text = format!("{err} / {err:?}");
        assert!(!text.contains(KEY), "error leaks the key: {text}");
        assert!(
            !text.contains("TESTKEY"),
            "error leaks part of the key: {text}"
        );
    }

    fn bearer_text(k: &UpstreamKey) -> String {
        k.bearer().to_str().unwrap().to_owned()
    }

    #[test]
    fn env_set_loads() {
        let k = load_with_env(&upstream_env("OR_KEY"), |_| Ok(KEY.to_owned())).unwrap();
        assert_eq!(bearer_text(&k), format!("Bearer {KEY}"));
        assert!(k.bearer().is_sensitive());
    }

    #[test]
    fn env_unset_names_the_variable() {
        let err = load_with_env(&upstream_env("OR_KEY"), |_| Err(VarError::NotPresent))
            .err()
            .unwrap();
        assert!(matches!(err, KeyError::EnvUnset { .. }));
        assert!(err.to_string().contains("OR_KEY"), "{err}");
    }

    #[test]
    fn env_empty_is_refused() {
        let err = load_with_env(&upstream_env("OR_KEY"), |_| Ok("  \n".to_owned()))
            .err()
            .unwrap();
        assert!(matches!(err, KeyError::Empty { .. }));
        assert!(err.to_string().contains("OR_KEY"), "{err}");
    }

    #[test]
    fn key_with_header_unsafe_characters_is_refused_without_echo() {
        let bad = format!("{KEY}\r\nX-Injected: 1");
        let err = load_with_env(&upstream_env("OR_KEY"), |_| Ok(bad.clone()))
            .err()
            .unwrap();
        assert!(matches!(err, KeyError::NotHeaderSafe { .. }));
        assert_no_key(&err);
    }

    #[test]
    fn file_0600_loads_with_newline_trimmed() {
        let path = write_key_file("ok", &format!("{KEY}\n"), 0o600);
        let k = load(&upstream_file(&path)).unwrap();
        assert_eq!(bearer_text(&k), format!("Bearer {KEY}"));
    }

    #[test]
    fn file_0400_loads() {
        let path = write_key_file("ro", KEY, 0o400);
        assert!(load(&upstream_file(&path)).is_ok());
    }

    #[test]
    fn file_0644_is_refused_naming_path_and_mode() {
        let path = write_key_file("wide", KEY, 0o644);
        let err = load(&upstream_file(&path)).err().unwrap();
        assert!(
            matches!(err, KeyError::Permissions { mode: 0o644, .. }),
            "{err:?}"
        );
        let msg = err.to_string();
        assert!(msg.contains(&path.display().to_string()), "{msg}");
        assert!(msg.contains("0644"), "{msg}");
        assert_no_key(&err);
    }

    #[test]
    fn file_0640_is_refused() {
        let path = write_key_file("group", KEY, 0o640);
        assert!(matches!(
            load(&upstream_file(&path)).err().unwrap(),
            KeyError::Permissions { .. }
        ));
    }

    #[test]
    fn empty_file_is_refused() {
        let path = write_key_file("empty", "\n", 0o600);
        let err = load(&upstream_file(&path)).err().unwrap();
        assert!(matches!(err, KeyError::Empty { .. }), "{err:?}");
        assert!(err.to_string().contains(&path.display().to_string()));
    }

    #[test]
    fn missing_file_names_the_path() {
        let path = temp_dir("missing").join("nope");
        let err = load(&upstream_file(&path)).err().unwrap();
        assert!(matches!(err, KeyError::FileRead { .. }), "{err:?}");
        assert!(err.to_string().contains(&path.display().to_string()));
    }

    /// #31: a key pasted where its name or path belongs is refused without being
    /// repeated, and the message says what to put there.
    #[test]
    fn a_key_given_as_key_env_or_key_file_is_not_repeated() {
        let err = load_with_env(&upstream_env(KEY), |_| Ok("unused".into()))
            .err()
            .unwrap();
        assert!(matches!(err, KeyError::LooksLikeKey { .. }), "{err:?}");
        assert!(err.to_string().contains("upstream.key_env"), "{err}");
        assert!(err.to_string().contains("environment variable"), "{err}");
        assert_no_key(&err);

        let err = load(&upstream_file(Path::new(KEY))).err().unwrap();
        assert!(matches!(err, KeyError::LooksLikeKey { .. }), "{err:?}");
        assert!(err.to_string().contains("upstream.key_file"), "{err}");
        assert_no_key(&err);
    }

    /// A name or path with a key inside it (not the whole value) still loads normally,
    /// and its errors show it redacted.
    #[test]
    fn a_key_inside_a_name_or_path_is_redacted() {
        let err = load_with_env(&upstream_env(&format!("X {KEY}")), |_| {
            Err(VarError::NotPresent)
        })
        .err()
        .unwrap();
        assert!(matches!(err, KeyError::EnvUnset { .. }), "{err:?}");
        assert!(err.to_string().contains(REDACTED), "{err}");
        assert!(!err.to_string().contains("TESTKEY"), "{err}");

        let path = PathBuf::from(format!("/nonexistent/{KEY}/key"));
        let err = load(&upstream_file(&path)).err().unwrap();
        assert!(matches!(err, KeyError::FileRead { .. }), "{err:?}");
        assert!(err.to_string().contains("/nonexistent/"), "{err}");
        assert!(!err.to_string().contains("TESTKEY"), "{err}");
    }

    #[test]
    fn looks_like_key_and_redact_keys() {
        assert!(looks_like_key(KEY));
        assert!(looks_like_key(&format!("  {KEY}\n")));
        assert!(!looks_like_key("OPENROUTER_API_KEY"));
        assert!(!looks_like_key("sk-or.key"));
        assert!(!looks_like_key("sk-short"));
        assert!(!looks_like_key("/home/me/.config/valet/openrouter.key"));
        assert!(!looks_like_key(&format!("disk-{KEY}")));

        assert_eq!(
            redact_keys(&format!("5 | key_env = {KEY}\n  |           ^^^")),
            format!("5 | key_env = {REDACTED}\n  |           ^^^")
        );
        assert_eq!(
            redact_keys(&format!("key = \"{KEY}\", other = \"x\"")),
            format!("key = \"{REDACTED}\", other = \"x\"")
        );
        // Not at a token start: part of a longer word, left as it is.
        assert_eq!(
            redact_keys("disk-or-v1-0123456789abcdefgh"),
            "disk-or-v1-0123456789abcdefgh"
        );
        assert_eq!(
            redact_keys("no keys here: sk-or.key"),
            "no keys here: sk-or.key"
        );
        assert_eq!(redact_keys(""), "");
        assert_eq!(redact_keys("é sk-€"), "é sk-€");
    }

    /// The git hosts' tokens (D57), each redacted inside a sentence.
    #[test]
    fn git_host_tokens_are_redacted() {
        // Built at run time: a literal token in the source trips secret scanners.
        let body = "0123456789abcdefABCDEF0123456789abcd";
        let tokens = [
            "ghp_",
            "gho_",
            "ghu_",
            "ghs_",
            "ghr_",
            "github_pat_",
            "glpat-",
            "ATBB",
        ]
        .map(|prefix| format!("{prefix}{body}"));
        for token in &tokens {
            assert!(looks_like_key(token), "{token}");
            assert_eq!(
                redact_keys(&format!("the token {token}, in a sentence")),
                format!("the token {REDACTED}, in a sentence"),
            );
        }
    }

    /// Commit ids and short names that only begin like a token are left alone.
    #[test]
    fn commit_ids_and_short_names_are_not_redacted() {
        for text in [
            "0123456789abcdef0123456789abcdef01234567",
            "ghp_x",
            "glpat-file",
            "ghp_token",
            "/home/me/.config/valet/github.token",
            "xghp_0123456789abcdefABCDEF0123456789abcd",
        ] {
            assert_eq!(redact_keys(text), text);
        }
    }

    #[test]
    fn no_error_message_contains_the_key() {
        // Every error path that sees key material.
        let cases: Vec<KeyError> = vec![
            load_with_env(&upstream_env("K"), |_| Ok(format!("{KEY} \u{7f}")))
                .err()
                .unwrap(),
            load(&upstream_file(&write_key_file("leak", KEY, 0o666)))
                .err()
                .unwrap(),
            load(&upstream_file(&write_key_file(
                "leak2",
                &format!("{KEY}\u{0}"),
                0o600,
            )))
            .err()
            .unwrap(),
        ];
        for err in &cases {
            assert_no_key(err);
        }
    }
}
