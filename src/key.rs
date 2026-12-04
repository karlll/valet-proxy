//! The OpenRouter key: loaded once from the one source the config names (D13), held in
//! a type that cannot be printed (S1), and never part of an error message (S4).

use std::path::{Path, PathBuf};

use axum::http::HeaderValue;
use secrecy::{ExposeSecret, SecretString};
use zeroize::Zeroize;

use crate::config::Upstream;

/// The upstream API key. It has no `Debug` or `Display`, and its memory is zeroed on
/// drop (`secrecy`). The only way out is [`UpstreamKey::bearer`].
pub struct UpstreamKey(SecretString);

/// Why the key could not be loaded. Messages name the source, never the key.
#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error("environment variable {name} (upstream.key_env) is not set")]
    EnvUnset { name: String },
    #[error("environment variable {name} (upstream.key_env) is not valid UTF-8")]
    EnvNotUnicode { name: String },
    #[error("cannot read key file {path} (upstream.key_file): {source}")]
    FileRead {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(
        "key file {path} (upstream.key_file) has mode {mode:04o}; it must not be readable by group or others (chmod 600)"
    )]
    Permissions { path: PathBuf, mode: u32 },
    #[error("the key from {source_name} is empty")]
    Empty { source_name: String },
    #[error("the key from {source_name} contains characters that cannot be sent in an HTTP header")]
    NotHeaderSafe { source_name: String },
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
    fn from_raw(mut raw: String, source_name: &str) -> Result<Self, KeyError> {
        let result = (|| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(KeyError::Empty {
                    source_name: source_name.to_owned(),
                });
            }
            if !trimmed.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(KeyError::NotHeaderSafe {
                    source_name: source_name.to_owned(),
                });
            }
            // Exact capacity, so `SecretString::from` (which boxes the string) does not
            // reallocate and leave an unzeroed copy behind.
            let mut exact = String::with_capacity(trimmed.len());
            exact.push_str(trimmed);
            Ok(UpstreamKey(SecretString::from(exact)))
        })();
        raw.zeroize();
        result
    }
}

/// Load the key from `upstream.key_env` or `upstream.key_file`. Config validation
/// guarantees exactly one is set.
pub fn load(upstream: &Upstream) -> Result<UpstreamKey, KeyError> {
    load_with_env(upstream, |name| std::env::var(name))
}

/// [`load`] with the environment lookup passed in, so tests need not change the
/// process environment.
pub fn load_with_env(
    upstream: &Upstream,
    getenv: impl Fn(&str) -> Result<String, std::env::VarError>,
) -> Result<UpstreamKey, KeyError> {
    match (&upstream.key_env, &upstream.key_file) {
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
    let read_err = |source| KeyError::FileRead {
        path: path.to_owned(),
        source,
    };
    check_permissions(path)?;
    let raw = std::fs::read_to_string(path).map_err(read_err)?;
    UpstreamKey::from_raw(raw, &format!("key file {}", path.display()))
}

#[cfg(unix)]
fn check_permissions(path: &Path) -> Result<(), KeyError> {
    use std::os::unix::fs::PermissionsExt;
    let meta = std::fs::metadata(path).map_err(|source| KeyError::FileRead {
        path: path.to_owned(),
        source,
    })?;
    let mode = meta.permissions().mode() & 0o7777;
    if mode & 0o077 != 0 {
        return Err(KeyError::Permissions {
            path: path.to_owned(),
            mode,
        });
    }
    Ok(())
}

#[cfg(not(unix))]
fn check_permissions(_path: &Path) -> Result<(), KeyError> {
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
