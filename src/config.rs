//! Loading and validating `valet.toml`.
//!
//! The schema is the PRD's, without the keys of M3 and M4 (see `docs/plans/m0.md`,
//! "Configuration", `docs/plans/m2.md`, "Configuration", and `docs/plans/m5.md`,
//! "Config", for git).
//! Unknown keys are an error (`deny_unknown_fields`), so a config written for a later
//! milestone fails to load instead of running without the rules it asks for.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use axum::http::HeaderName;
use serde::Deserialize;
use url::{Host, Url};

/// Default upstream: OpenRouter's OpenAI-compatible API.
pub const DEFAULT_BASE_URL: &str = "https://openrouter.ai/api/v1";

/// Default `[cors].allow_headers` (decision D8): what browser clients may send. The
/// `x-stainless-*` names are those the OpenAI JS SDK sends on chat and Responses calls
/// (`openai` 7.69.0). Allowing a header here does not mean it is forwarded upstream.
pub const DEFAULT_ALLOW_HEADERS: &[&str] = &[
    "authorization",
    "content-type",
    "x-stainless-arch",
    "x-stainless-helper-method",
    "x-stainless-lang",
    "x-stainless-os",
    "x-stainless-package-version",
    "x-stainless-retry-count",
    "x-stainless-runtime",
    "x-stainless-runtime-version",
    "x-stainless-timeout",
];

/// Default `[cors].expose_headers`: response headers a page may read.
pub const DEFAULT_EXPOSE_HEADERS: &[&str] =
    &["retry-after", "x-ratelimit-remaining", "x-ratelimit-reset"];

/// Default `[cors].max_age_seconds`.
pub const DEFAULT_MAX_AGE_SECONDS: u32 = 600;

/// Default `[[client]] requests_per_minute` (D30).
pub const DEFAULT_REQUESTS_PER_MINUTE: u32 = 60;
/// Default `[[client]] git_requests_per_minute` (D49).
pub const DEFAULT_GIT_REQUESTS_PER_MINUTE: u32 = 300;
/// Highest `requests_per_minute` and `git_requests_per_minute` accepted.
pub const MAX_REQUESTS_PER_MINUTE: u32 = 100_000;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub listen: Vec<Listen>,
    /// Inference through OpenRouter; off without it (D41).
    pub upstream: Option<Upstream>,
    /// The git relay; off without it (D41).
    pub git: Option<Git>,
    #[serde(default)]
    pub cors: Cors,
    #[serde(default)]
    pub client: Vec<Client>,
    #[serde(default)]
    pub log: Log,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listen {
    pub address: SocketAddr,
    /// Accepted `Host` header values (F11), compared lowercased.
    pub hosts: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Upstream {
    #[serde(default = "default_base_url")]
    pub base_url: Url,
    pub key_env: Option<String>,
    pub key_file: Option<PathBuf>,
    /// Sent upstream as `HTTP-Referer` when set (D5): an `http(s)` URL naming the app.
    pub referer: Option<String>,
    /// Sent upstream as `X-Title` when set (D5): the app's name on OpenRouter.
    pub title: Option<String>,
}

/// `[git]`: the git relay (D41, D45).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Git {
    /// The hosts git may be relayed to: `name` or `name:port`, never an IP address.
    /// Stored lowercase after validation.
    pub hosts: Vec<String>,
    /// Logins valet holds for these hosts (D51), in file order (D53).
    #[serde(default)]
    pub credential: Vec<Credential>,
}

/// `[[git.credential]]`: a host's token that valet adds to matching requests (D51, D54,
/// D58). The token itself is in `token_file`, read by `git::credential`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credential {
    /// Shown in errors and logs: letters, digits, `-`, `_` and `.`; unique.
    pub name: String,
    /// The repositories it is for: `host/path` patterns as `git_read` (D44).
    pub repos: Vec<String>,
    /// The clients that may use it, each with git rights (D54).
    pub clients: Vec<String>,
    /// The user name sent with the token. GitHub and Gitea take any; GitLab wants
    /// `oauth2`, Bitbucket the account name.
    #[serde(default = "default_git_username")]
    pub username: String,
    /// An absolute path to a file holding the token, mode `0600` (D58).
    pub token_file: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Cors {
    /// Allowed origins, exact `scheme://host[:port]` strings (S11).
    pub origins: Vec<String>,
    pub allow_headers: Vec<String>,
    pub expose_headers: Vec<String>,
    pub max_age_seconds: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Client {
    pub name: String,
    /// Hex SHA-256 of the client's proxy token; stored lowercase after validation.
    pub token_sha256: String,
    /// The origins this client's token is accepted with (F15). Empty: local programs
    /// only, never with an `Origin` (D34). Each must also be in `[cors].origins` (D7).
    #[serde(default)]
    pub origins: Vec<String>,
    /// Model id patterns (D27). Required (D34) unless the client has git rights (D41):
    /// then `None` means no inference.
    pub models: Option<Vec<String>>,
    /// Paid extras this client may use (D28): `web_search`, `nitro`, `plugin:<id>`,
    /// `tool:<type>`.
    #[serde(default)]
    pub extras: Vec<String>,
    /// Token-bucket size and refill per minute (D30).
    #[serde(default = "default_requests_per_minute")]
    pub requests_per_minute: u32,
    /// Repositories this client may read, as `host/path` patterns (D44).
    #[serde(default)]
    pub git_read: Vec<String>,
    /// Repositories this client may push to, and so also read (D44).
    #[serde(default)]
    pub git_push: Vec<String>,
    /// The same as `requests_per_minute`, for git requests, counted apart (D49).
    #[serde(default = "default_git_requests_per_minute")]
    pub git_requests_per_minute: u32,
}

impl Client {
    /// The validated model patterns; empty for a client without inference.
    pub fn model_patterns(&self) -> &[String] {
        self.models.as_deref().unwrap_or_default()
    }

    /// Whether the client may use git at all.
    pub fn has_git_rights(&self) -> bool {
        !self.git_read.is_empty() || !self.git_push.is_empty()
    }
}

/// `[log]` (D31).
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Log {
    pub format: LogFormat,
}

/// How log lines are written: the same fields either way (D31).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    #[default]
    Text,
    Json,
}

impl Default for Cors {
    fn default() -> Self {
        Cors {
            origins: Vec::new(),
            allow_headers: DEFAULT_ALLOW_HEADERS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            expose_headers: DEFAULT_EXPOSE_HEADERS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            max_age_seconds: DEFAULT_MAX_AGE_SECONDS,
        }
    }
}

fn default_requests_per_minute() -> u32 {
    DEFAULT_REQUESTS_PER_MINUTE
}

/// Default `[[git.credential]] username` (plan choice 4).
pub const DEFAULT_GIT_USERNAME: &str = "x-access-token";

fn default_git_username() -> String {
    DEFAULT_GIT_USERNAME.to_owned()
}

fn default_git_requests_per_minute() -> u32 {
    DEFAULT_GIT_REQUESTS_PER_MINUTE
}

fn default_base_url() -> Url {
    Url::parse(DEFAULT_BASE_URL).expect("default base URL is valid")
}

/// Why a config could not be loaded. Every variant names the file.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read config file {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid config file {path}: {message}")]
    Parse { path: PathBuf, message: String },
    #[error("invalid config file {path}: {source}")]
    Invalid {
        path: PathBuf,
        source: ValidationError,
    },
}

/// A rule broken by a parsed config: `key` names the offending key, such as
/// `client[1].name` or `cors.origins[0]`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{key}`: {message}")]
pub struct ValidationError {
    pub key: String,
    pub message: String,
}

/// Messages quote config values, which may hold a key pasted by mistake (#31): it is
/// redacted here.
fn invalid(key: impl Into<String>, message: impl Into<String>) -> ValidationError {
    ValidationError {
        key: key.into(),
        message: crate::key::redact_keys(&message.into()),
    }
}

/// Read, parse and validate the config file at `path`.
pub fn load(path: &Path) -> Result<Config, ConfigError> {
    let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
        path: path.to_owned(),
        source,
    })?;
    let mut config = parse(&text).map_err(|message| ConfigError::Parse {
        path: path.to_owned(),
        message,
    })?;
    config.validate().map_err(|source| ConfigError::Invalid {
        path: path.to_owned(),
        source,
    })?;
    Ok(config)
}

/// Parse TOML into a `Config` without validating it. The error message names the key
/// and position, as the `toml` crate reports them.
/// Parse errors quote the offending line; a key-like token in it is redacted (#31).
pub fn parse(text: &str) -> Result<Config, String> {
    toml::from_str(text).map_err(|e| crate::key::redact_keys(e.to_string().trim_end()))
}

impl Config {
    /// Enforce the load-time rules (`docs/architecture.md` § 4, M0 part) and normalize
    /// case where comparisons are case-insensitive.
    pub fn validate(&mut self) -> Result<(), ValidationError> {
        self.validate_listen()?;
        if self.upstream.is_none() && self.git.is_none() {
            return Err(invalid(
                "upstream",
                "nothing to serve: configure [upstream] (OpenRouter), [git], or both",
            ));
        }
        self.validate_upstream()?;
        self.validate_git()?;
        self.validate_cors()?;
        self.validate_clients()?;
        self.validate_credentials()
    }

    /// The services this config turns on, for the log.
    pub fn services(&self) -> &'static str {
        match (&self.upstream, &self.git) {
            (Some(_), Some(_)) => "inference, git",
            (Some(_), None) => "inference",
            (None, Some(_)) => "git",
            (None, None) => "-",
        }
    }

    /// Whether valet listens on a loopback address, which `[git]` requires (D45).
    pub fn listens_on_loopback(&self) -> bool {
        self.listen.iter().all(|l| l.address.ip().is_loopback())
    }

    fn validate_listen(&mut self) -> Result<(), ValidationError> {
        match self.listen.len() {
            0 => return Err(invalid("listen", "exactly one [[listen]] is required")),
            1 => {}
            _ => {
                return Err(invalid(
                    "listen",
                    "only one [[listen]] is supported until M4 (further listeners)",
                ));
            }
        }
        let l = &mut self.listen[0];
        if l.address.ip().is_unspecified() {
            return Err(invalid(
                "listen[0].address",
                format!(
                    "{} listens on every interface; use a specific address such as 127.0.0.1",
                    l.address
                ),
            ));
        }
        if l.hosts.is_empty() {
            return Err(invalid(
                "listen[0].hosts",
                format!(
                    "at least one accepted Host value is required, e.g. [\"{}\"]",
                    l.address
                ),
            ));
        }
        for (i, h) in l.hosts.iter_mut().enumerate() {
            if h.trim().is_empty() || h.chars().any(|c| c.is_whitespace() || c == '/') {
                return Err(invalid(
                    format!("listen[0].hosts[{i}]"),
                    format!("{h:?} is not a host[:port] value"),
                ));
            }
            *h = h.to_ascii_lowercase();
        }
        Ok(())
    }

    fn validate_upstream(&self) -> Result<(), ValidationError> {
        let Some(u) = &self.upstream else {
            return Ok(());
        };
        if !matches!(u.base_url.scheme(), "http" | "https") {
            return Err(invalid("upstream.base_url", "must be an http or https URL"));
        }
        if !u.base_url.username().is_empty() || u.base_url.password().is_some() {
            return Err(invalid(
                "upstream.base_url",
                "must not contain credentials; the key is read from key_env or key_file",
            ));
        }
        if let Some(referer) = &u.referer {
            header_text("upstream.referer", referer)?;
            match Url::parse(referer) {
                Ok(url) if matches!(url.scheme(), "http" | "https") => {}
                _ => return Err(invalid("upstream.referer", "must be an http or https URL")),
            }
        }
        if let Some(title) = &u.title {
            header_text("upstream.title", title)?;
        }
        match (&u.key_env, &u.key_file) {
            (None, None) => Err(invalid(
                "upstream",
                "one of key_env or key_file is required",
            )),
            (Some(_), Some(_)) => Err(invalid("upstream", "set only one of key_env and key_file")),
            (Some(name), None) if name.trim().is_empty() => Err(invalid(
                "upstream.key_env",
                "must name an environment variable",
            )),
            (None, Some(path)) if path.as_os_str().is_empty() => {
                Err(invalid("upstream.key_file", "must be a file path"))
            }
            _ => Ok(()),
        }
    }

    fn validate_git(&mut self) -> Result<(), ValidationError> {
        if self.git.is_some() && !self.listens_on_loopback() {
            return Err(invalid(
                "listen[0].address",
                format!(
                    "{} is not a loopback address; with [git] valet listens on 127.0.0.1 only",
                    self.listen[0].address
                ),
            ));
        }
        let Some(git) = &mut self.git else {
            return Ok(());
        };
        if git.hosts.is_empty() {
            return Err(invalid(
                "git.hosts",
                "must list at least one git host, such as \"github.com\"",
            ));
        }
        let mut seen = HashSet::new();
        for (i, h) in git.hosts.iter_mut().enumerate() {
            let key = format!("git.hosts[{i}]");
            *h = h.to_ascii_lowercase();
            check_git_host(h).map_err(|m| invalid(&key, m))?;
            if !seen.insert(h.clone()) {
                return Err(invalid(key, format!("{h:?} is listed twice")));
            }
        }
        Ok(())
    }

    /// `[[git.credential]]` (D51, D54, D58), after the clients, which it names.
    fn validate_credentials(&mut self) -> Result<(), ValidationError> {
        let Some(git) = &mut self.git else {
            return Ok(());
        };
        let mut names = HashSet::new();
        for (i, c) in git.credential.iter_mut().enumerate() {
            let key = |field: &str| format!("git.credential[{i}].{field}");
            if c.name.is_empty()
                || !c
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            {
                return Err(invalid(
                    key("name"),
                    format!(
                        "{:?}: letters, digits, `-`, `_` and `.` only, such as \"github\"",
                        c.name
                    ),
                ));
            }
            if !names.insert(c.name.clone()) {
                return Err(invalid(key("name"), format!("{:?} is used twice", c.name)));
            }
            if c.repos.is_empty() {
                return Err(invalid(
                    key("repos"),
                    "must list the repositories the token is for, such as \"github.com/owner/repo\"",
                ));
            }
            for (j, p) in c.repos.iter_mut().enumerate() {
                *p = check_git_pattern(p, &git.hosts)
                    .map_err(|m| invalid(format!("git.credential[{i}].repos[{j}]"), m))?;
            }
            if c.clients.is_empty() {
                return Err(invalid(
                    key("clients"),
                    "must name the clients that may use the token (D54)",
                ));
            }
            let mut seen = HashSet::new();
            for (j, name) in c.clients.iter().enumerate() {
                let k = format!("git.credential[{i}].clients[{j}]");
                let Some(client) = self.client.iter().find(|cl| &cl.name == name) else {
                    return Err(invalid(k, format!("{name:?} is not a [[client]]")));
                };
                if !client.has_git_rights() {
                    return Err(invalid(
                        k,
                        format!("client {name:?} has no git_read or git_push"),
                    ));
                }
                if !seen.insert(name) {
                    return Err(invalid(k, format!("{name:?} is listed twice")));
                }
            }
            if c.username.is_empty()
                || c.username.contains(':')
                || !c.username.bytes().all(|b| b.is_ascii_graphic())
            {
                return Err(invalid(
                    key("username"),
                    "printable ASCII without spaces or `:`, such as \"x-access-token\"",
                ));
            }
            if c.token_file
                .to_str()
                .is_some_and(crate::key::looks_like_key)
            {
                return Err(invalid(
                    key("token_file"),
                    "looks like the token itself; set it to the path of a file that holds the token",
                ));
            }
            if !c.token_file.is_absolute() {
                return Err(invalid(
                    key("token_file"),
                    format!(
                        "{} must be an absolute path",
                        crate::key::shown(&c.token_file)
                    ),
                ));
            }
        }
        Ok(())
    }

    fn validate_cors(&mut self) -> Result<(), ValidationError> {
        let mut seen = HashSet::new();
        for (i, o) in self.cors.origins.iter().enumerate() {
            let key = format!("cors.origins[{i}]");
            check_origin(o).map_err(|m| invalid(&key, m))?;
            if !seen.insert(o.clone()) {
                return Err(invalid(key, format!("{o:?} is listed twice")));
            }
        }
        for (field, list) in [
            ("allow_headers", &mut self.cors.allow_headers),
            ("expose_headers", &mut self.cors.expose_headers),
        ] {
            for (i, h) in list.iter_mut().enumerate() {
                *h = h.to_ascii_lowercase();
                // `*` is a legal header-name character, but in CORS lists it is a
                // wildcard, so it is refused explicitly (S11's spirit: exact names only).
                if h.contains('*') || HeaderName::from_bytes(h.as_bytes()).is_err() {
                    return Err(invalid(
                        format!("cors.{field}[{i}]"),
                        format!("{h:?} is not a valid header name (wildcards are not allowed)"),
                    ));
                }
            }
        }
        Ok(())
    }

    fn validate_clients(&mut self) -> Result<(), ValidationError> {
        if self.client.is_empty() {
            return Err(invalid("client", "at least one [[client]] is required"));
        }
        let mut names = HashSet::new();
        for (i, c) in self.client.iter_mut().enumerate() {
            if c.name.trim().is_empty() {
                return Err(invalid(format!("client[{i}].name"), "must not be empty"));
            }
            if !names.insert(c.name.clone()) {
                return Err(invalid(
                    format!("client[{i}].name"),
                    format!("{:?} is used by another client", c.name),
                ));
            }
            if c.token_sha256.len() != 64 || !c.token_sha256.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(invalid(
                    format!("client[{i}].token_sha256"),
                    "must be the 64 hex characters of the token's SHA-256",
                ));
            }
            c.token_sha256 = c.token_sha256.to_ascii_lowercase();

            for (j, o) in c.origins.iter().enumerate() {
                let key = format!("client[{i}].origins[{j}]");
                check_origin(o).map_err(|m| invalid(&key, m))?;
                if !self.cors.origins.contains(o) {
                    return Err(invalid(
                        key,
                        format!("{o:?} must also be listed in [cors].origins"),
                    ));
                }
            }

            for (field, patterns) in [("git_read", &mut c.git_read), ("git_push", &mut c.git_push)]
            {
                if patterns.is_empty() {
                    continue;
                }
                let Some(git) = &self.git else {
                    return Err(invalid(
                        format!("client[{i}].{field}"),
                        "needs a [git] table with the hosts: add [git] with \
                         hosts = [\"github.com\"] (the hosts git may reach)",
                    ));
                };
                for (j, p) in patterns.iter_mut().enumerate() {
                    *p = check_git_pattern(p, &git.hosts)
                        .map_err(|m| invalid(format!("client[{i}].{field}[{j}]"), m))?;
                }
            }

            if self.upstream.is_none() {
                for (field, used) in [
                    ("models", c.models.is_some()),
                    ("extras", !c.extras.is_empty()),
                ] {
                    if used {
                        return Err(invalid(
                            format!("client[{i}].{field}"),
                            format!(
                                "needs an [upstream] table with the OpenRouter key: add \
                                 [upstream] with key_file = \"<path to the key file>\" \
                                 (or key_env), or remove {field} for a client for git only"
                            ),
                        ));
                    }
                }
            }
            if c.models.is_none() && !c.has_git_rights() {
                return Err(invalid(
                    format!("client[{i}].models"),
                    "is required: list the model id patterns this client may call, \
                     or write models = [\"*\"] for every model; a client for git only \
                     has git_read or git_push instead",
                ));
            }
            if c.models.as_ref().is_some_and(Vec::is_empty) {
                return Err(invalid(
                    format!("client[{i}].models"),
                    "must list at least one model id pattern, such as \"anthropic/*\"",
                ));
            }
            for (j, m) in c.model_patterns().iter().enumerate() {
                check_model_pattern(m)
                    .map_err(|e| invalid(format!("client[{i}].models[{j}]"), e))?;
            }

            for (j, e) in c.extras.iter().enumerate() {
                check_extra(e).map_err(|m| invalid(format!("client[{i}].extras[{j}]"), m))?;
            }

            for (field, rate) in [
                ("requests_per_minute", c.requests_per_minute),
                ("git_requests_per_minute", c.git_requests_per_minute),
            ] {
                if !(1..=MAX_REQUESTS_PER_MINUTE).contains(&rate) {
                    return Err(invalid(
                        format!("client[{i}].{field}"),
                        format!("must be between 1 and {MAX_REQUESTS_PER_MINUTE}"),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// A model id pattern (D27): printable ASCII without spaces; `*` is the only special
/// character; no `:`, since suffixes are allowed through `extras` (D28).
fn check_model_pattern(p: &str) -> Result<(), String> {
    if p.is_empty() {
        return Err("must not be empty".into());
    }
    if !p.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return Err(format!("{p:?}: printable ASCII without spaces only"));
    }
    if p.contains(':') {
        return Err(format!(
            "{p:?}: no `:` suffix in a pattern; suffixes such as :online are allowed through extras"
        ));
    }
    Ok(())
}

/// A `[git].hosts` entry, already lowercase: `name` or `name:port` (D45). An IP address
/// is refused here because the HTTP client connects to one without asking the resolver
/// that keeps git away from private addresses (S13). `url`'s own parser decides, so
/// that forms like `127.1` and `0x7f000001` count as addresses too.
fn check_git_host(h: &str) -> Result<(), String> {
    let (name, port) = match h.rsplit_once(':') {
        Some((name, port)) if !h.ends_with(']') => (name, Some(port)),
        _ => (h, None),
    };
    let parsed = Host::parse(name);
    if matches!(parsed, Ok(Host::Ipv4(_) | Host::Ipv6(_))) {
        return Err(format!("{h:?} is an IP address; use the host's name"));
    }
    // `url` allows more in a name than DNS does, `*` for one.
    let is_name = matches!(parsed, Ok(Host::Domain(d)) if d == name)
        && !h.contains('/')
        && !name.ends_with('.')
        && name
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.'));
    if !is_name {
        return Err(format!(
            "{h:?} is not a host name such as \"github.com\" (no scheme, path or `*`)"
        ));
    }
    match port {
        None => Ok(()),
        Some("443") => Err(format!("{h:?}: 443 is the default port; leave it out")),
        // `parse` alone would also take "+22" and "022", which no URL is written with.
        Some(p) if p.parse::<u16>().is_ok_and(|n| n > 0 && n.to_string() == p) => Ok(()),
        Some(_) => Err(format!("{h:?}: not a port number")),
    }
}

/// A `git_read` or `git_push` entry (D44): `host/path`, where `*` in the path matches
/// any run of characters. Returned with the host in lower case; the path's case counts.
fn check_git_pattern(p: &str, hosts: &[String]) -> Result<String, String> {
    let Some((host, path)) = p.split_once('/').filter(|(_, path)| !path.is_empty()) else {
        return Err(format!(
            "{p:?} is not host/path, such as \"github.com/owner/repo\" or \"github.com/*\""
        ));
    };
    let host = host.to_ascii_lowercase();
    if !hosts.contains(&host) {
        return Err(format!("{host:?} must also be listed in [git].hosts"));
    }
    if !path.bytes().all(|b| (0x21..=0x7e).contains(&b)) || path.contains(['%', '\\']) {
        return Err(format!(
            "{p:?}: printable ASCII without spaces, `%` or `\\` only"
        ));
    }
    // Such a request is refused, so the pattern would never match (D43).
    if path
        .trim_end_matches('/')
        .split('/')
        .any(|s| matches!(s, "" | "." | ".."))
    {
        return Err(format!("{p:?}: no empty, `.` or `..` part in the path"));
    }
    Ok(format!("{host}/{path}"))
}

/// An `extras` entry (D28).
fn check_extra(e: &str) -> Result<(), String> {
    match e {
        "web_search" | "nitro" => return Ok(()),
        "plugin:web" => return Err("web search is allowed with \"web_search\"".into()),
        "tool:function" => return Err("function tools are always allowed".into()),
        "tool:openrouter:web_search" | "tool:web_search" | "tool:web_search_preview" => {
            return Err("web search is allowed with \"web_search\"".into());
        }
        _ => {}
    }
    for prefix in ["plugin:", "tool:"] {
        if let Some(rest) = e.strip_prefix(prefix) {
            if rest.is_empty() || !rest.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
                return Err(format!(
                    "{e:?}: {prefix} needs a name after it, without spaces"
                ));
            }
            return Ok(());
        }
    }
    Err(format!(
        "{e:?} is not an extra; use \"web_search\", \"nitro\", \"plugin:<id>\" or \"tool:<type>\""
    ))
}

/// An allowed origin must be an exact, serialized origin: `scheme://host[:port]` as a
/// browser sends it in `Origin`. No wildcard, no `null`, no path, no default port.
fn check_origin(o: &str) -> Result<(), String> {
    if o == "null" {
        return Err("\"null\" is never an allowed origin".into());
    }
    if o.contains('*') {
        return Err(format!(
            "{o:?}: wildcards are not allowed; list each origin exactly"
        ));
    }
    let url =
        Url::parse(o).map_err(|_| format!("{o:?} is not an origin like https://example.com"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("{o:?}: the scheme must be http or https"));
    }
    let canonical = url.origin().ascii_serialization();
    if o != canonical {
        return Err(format!(
            "{o:?} is not written as the browser sends it; use {canonical:?}"
        ));
    }
    Ok(())
}

/// A config value sent as an HTTP header value: not empty, printable ASCII only
/// (spaces allowed inside), no leading or trailing space.
fn header_text(key: &str, value: &str) -> Result<(), ValidationError> {
    if value.is_empty() || value.trim() != value {
        return Err(invalid(
            key,
            "must not be empty or start or end with a space",
        ));
    }
    if !value.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
        return Err(invalid(
            key,
            "must be printable ASCII (it is sent as a header value)",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A valid M0 config; tests modify one thing at a time.
    const VALID: &str = r#"
[[listen]]
address = "127.0.0.1:8080"
hosts = ["127.0.0.1:8080"]

[upstream]
key_env = "OPENROUTER_API_KEY"

[cors]
origins = ["https://waos.computer", "http://localhost:5173"]

[[client]]
name = "waos"
token_sha256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
models = ["*"]
"#;

    fn validated(text: &str) -> Result<Config, ValidationError> {
        let mut c = parse(text).expect("parses");
        c.validate().map(|()| c)
    }

    fn upstream(c: &Config) -> &Upstream {
        c.upstream.as_ref().expect("has [upstream]")
    }

    /// Validate `text` and return the key the error names.
    fn error_key(text: &str) -> String {
        validated(text).expect_err("should be invalid").key
    }

    #[test]
    fn valid_config_loads() {
        let c = validated(VALID).unwrap();
        assert_eq!(c.listen[0].address.to_string(), "127.0.0.1:8080");
        assert_eq!(
            upstream(&c).base_url.as_str(),
            "https://openrouter.ai/api/v1"
        );
        assert_eq!(c.client[0].name, "waos");
    }

    /// The PRD's example config, taken from `docs/PRD.md` itself, loads with the
    /// `<hash>` placeholders filled in; the CORS and client defaults apply where it leaves
    /// keys out.
    #[test]
    fn prd_example_loads() {
        let prd = include_str!("../docs/PRD.md");
        let start = prd
            .find("```toml\n[[listen]]")
            .expect("PRD has the example")
            + 8;
        let end = start + prd[start..].find("```").unwrap();
        let text = prd[start..end].replace(
            "<hash>",
            "60303AE22B998861BCE3B28F33EEC1BE758A213C86C93C076DBE9F558C11C752",
        );
        let c = validated(&text).unwrap();
        assert_eq!(
            upstream(&c).referer.as_deref(),
            Some("https://example.local")
        );
        assert_eq!(upstream(&c).title.as_deref(), Some("valet"));
        assert_eq!(c.cors.max_age_seconds, 600);
        assert_eq!(c.client.len(), 2);
        let (cli, waos) = (&c.client[0], &c.client[1]);
        assert!(cli.origins.is_empty());
        assert_eq!(cli.model_patterns(), ["anthropic/*", "openai/gpt-*"]);
        assert_eq!(cli.requests_per_minute, 60);
        assert_eq!(
            waos.origins,
            ["https://waos.computer", "http://localhost:5173"]
        );
        assert_eq!(waos.requests_per_minute, 20);
        // Stored lowercase.
        assert_eq!(
            waos.token_sha256,
            "60303ae22b998861bce3b28f33eec1be758a213c86c93c076dbe9f558c11c752"
        );
        assert_eq!(c.log.format, LogFormat::Text);
    }

    /// README.md's main config ("The config file"): the ```toml block, without its
    /// fences, that has `[upstream]` with a `key_file`.
    fn readme_config() -> &'static str {
        let readme = include_str!("../README.md");
        readme
            .split("```toml\n")
            .skip(1)
            .map(|b| &b[..b.find("```").unwrap()])
            .find(|b| b.contains("[upstream]\nkey_file"))
            .expect("README has the config example")
    }

    /// The config in README.md's "The config file" loads once its placeholders are
    /// filled in. `tests/readme.rs` loads every block; this checks what this one means.
    #[test]
    fn readme_example_loads() {
        let text = readme_config().replace("\"…\"", &format!("\"{}\"", "a".repeat(64)));
        let c = validated(&text).unwrap();
        assert_eq!(c.client[0].model_patterns(), ["*"]);
        assert_eq!(c.client[0].origins, ["https://waos.computer"]);
    }

    /// README.md's two-client example ("What each client may do") loads in place of the
    /// main config's client.
    #[test]
    fn readme_client_example_loads() {
        let readme = include_str!("../README.md");
        let fill = |t: &str| t.replace("\"…\"", &format!("\"{}\"", "a".repeat(64)));
        let quick = readme_config();
        let quick = &quick[..quick.find("# A block").unwrap()];
        let start = readme
            .find("```toml\n[[client]]\nname = \"cli\"")
            .expect("README has the client example")
            + 8;
        let end = start + readme[start..].find("```").unwrap();
        let c = validated(&fill(&format!("{quick}{}", &readme[start..end]))).unwrap();
        let cli = &c.client[0];
        assert!(cli.origins.is_empty());
        assert_eq!(cli.model_patterns(), ["anthropic/*", "openai/gpt-*"]);
        assert_eq!(cli.extras, ["web_search"]);
        let waos = &c.client[1];
        assert_eq!(waos.origins.len(), 2);
        assert_eq!(waos.requests_per_minute, 20);
    }

    /// A Docker Desktop container's `host.docker.internal` is accepted next to the
    /// loopback address (D38), and stored lowercase.
    #[test]
    fn docker_host_validates_alongside_loopback() {
        let text = VALID.replace(
            "hosts = [\"127.0.0.1:8080\"]",
            "hosts = [\"127.0.0.1:8080\", \"Host.Docker.Internal:8080\"]",
        );
        let c = validated(&text).unwrap();
        assert_eq!(
            c.listen[0].hosts,
            ["127.0.0.1:8080", "host.docker.internal:8080"]
        );
    }

    /// README.md's Docker Desktop example loads: its `[[listen]]` in place of the main
    /// config's, and its client added.
    #[test]
    fn readme_docker_example_loads() {
        let readme = include_str!("../README.md");
        let fill = |t: &str| t.replace("\"…\"", &format!("\"{}\"", "a".repeat(64)));
        let quick = readme_config();
        let rest = &quick[quick.find("[upstream]").unwrap()..];
        let start = readme
            .find("```toml\n[[listen]]\naddress = \"127.0.0.1:8080\"\nhosts = [\"127.0.0.1:8080\", \"host.docker.internal:8080\"]")
            .expect("README has the Docker example")
            + 8;
        let docker = &readme[start..start + readme[start..].find("```").unwrap()];
        let split = docker.find("[[client]]").unwrap();
        let (listen, client) = docker.split_at(split);
        let c = validated(&fill(&format!("{listen}{rest}{client}"))).unwrap();
        assert_eq!(
            c.listen[0].hosts,
            ["127.0.0.1:8080", "host.docker.internal:8080"]
        );
        let container = c.client.last().unwrap();
        assert_eq!(container.name, "container");
        assert!(container.origins.is_empty());
    }

    #[test]
    fn cors_section_may_be_omitted() {
        let text = VALID.replace(
            "[cors]\norigins = [\"https://waos.computer\", \"http://localhost:5173\"]\n",
            "",
        );
        let c = validated(&text).unwrap();
        assert!(c.cors.origins.is_empty());
        assert_eq!(c.cors.allow_headers, DEFAULT_ALLOW_HEADERS);
    }

    /// #31: a key pasted into the config is not repeated by a parse or validation
    /// error; the error still says where the problem is.
    #[test]
    fn a_key_pasted_into_the_config_is_not_repeated() {
        const PASTED: &str = "sk-or-v1-PASTEDKEY-0123456789abcdef0123";
        let key_line = "key_env = \"OPENROUTER_API_KEY\"";
        // Unquoted: a TOML error, whose snippet quotes the line.
        let err = parse(&VALID.replace(key_line, &format!("key_env = {PASTED}")))
            .expect_err("an unquoted value does not parse");
        assert!(err.contains("line 7, column 11"), "{err}");
        assert!(err.contains(crate::key::REDACTED), "{err}");
        assert!(!err.contains("PASTEDKEY"), "{err}");
        // Under a key name valet does not know.
        let err = parse(&VALID.replace(key_line, &format!("{key_line}\nkey = \"{PASTED}\"")))
            .expect_err("an unknown key does not parse");
        assert!(err.contains("unknown field `key`"), "{err}");
        assert!(!err.contains("PASTEDKEY"), "{err}");
        // In a value that validation quotes back.
        let err = validated(&VALID.replace(
            "origins = [\"https://waos.computer\", ",
            &format!("origins = [\"{PASTED}\", "),
        ))
        .expect_err("not an origin");
        assert_eq!(err.key, "cors.origins[0]", "{err}");
        assert!(!err.to_string().contains("PASTEDKEY"), "{err}");
    }

    #[test]
    fn unknown_key_is_refused_and_named() {
        let text = VALID.replace(
            "name = \"waos\"",
            "name = \"waos\"\nmodel_list = [\"anthropic/*\"]",
        );
        let err = parse(&text).expect_err("unknown key must fail");
        assert!(err.contains("model_list"), "{err}");
    }

    #[test]
    fn unknown_section_is_refused_and_named() {
        let err = parse(&format!("{VALID}\n[metrics]\nport = 9000\n")).expect_err("must fail");
        assert!(err.contains("metrics"), "{err}");
    }

    #[test]
    fn listen_is_required() {
        let text = VALID.replace(
            "[[listen]]\naddress = \"127.0.0.1:8080\"\nhosts = [\"127.0.0.1:8080\"]\n",
            "",
        );
        assert_eq!(error_key(&text), "listen");
    }

    #[test]
    fn only_one_listen_in_m0() {
        let text = format!("{VALID}\n[[listen]]\naddress = \"127.0.0.1:8081\"\nhosts = [\"x\"]\n");
        let err = validated(&text).unwrap_err();
        assert_eq!(err.key, "listen");
        assert!(err.message.contains("M4"), "{}", err.message);
    }

    #[test]
    fn unspecified_address_is_refused() {
        for addr in ["0.0.0.0:8080", "[::]:8080"] {
            let text = VALID.replace(
                "address = \"127.0.0.1:8080\"",
                &format!("address = \"{addr}\""),
            );
            assert_eq!(error_key(&text), "listen[0].address", "{addr}");
        }
    }

    #[test]
    fn hosts_must_not_be_empty() {
        let text = VALID.replace("hosts = [\"127.0.0.1:8080\"]", "hosts = []");
        assert_eq!(error_key(&text), "listen[0].hosts");
    }

    #[test]
    fn hosts_must_be_host_values() {
        let text = VALID.replace(
            "hosts = [\"127.0.0.1:8080\"]",
            "hosts = [\"a\", \"http://x/\"]",
        );
        assert_eq!(error_key(&text), "listen[0].hosts[1]");
    }

    #[test]
    fn hosts_are_lowercased() {
        let text = VALID.replace(
            "hosts = [\"127.0.0.1:8080\"]",
            "hosts = [\"Valet.Local:8080\"]",
        );
        assert_eq!(
            validated(&text).unwrap().listen[0].hosts,
            ["valet.local:8080"]
        );
    }

    #[test]
    fn a_key_source_is_required() {
        let text = VALID.replace("key_env = \"OPENROUTER_API_KEY\"", "");
        assert_eq!(error_key(&text), "upstream");
    }

    #[test]
    fn only_one_key_source() {
        let text = VALID.replace(
            "key_env = \"OPENROUTER_API_KEY\"",
            "key_env = \"OPENROUTER_API_KEY\"\nkey_file = \"/tmp/k\"",
        );
        assert_eq!(error_key(&text), "upstream");
    }

    #[test]
    fn key_env_must_not_be_blank() {
        let text = VALID.replace("key_env = \"OPENROUTER_API_KEY\"", "key_env = \" \"");
        assert_eq!(error_key(&text), "upstream.key_env");
    }

    #[test]
    fn base_url_must_be_http_without_credentials() {
        let text = VALID.replace(
            "[upstream]\n",
            "[upstream]\nbase_url = \"https://user:secret@openrouter.ai/api/v1\"\n",
        );
        assert_eq!(error_key(&text), "upstream.base_url");
        let text = VALID.replace("[upstream]\n", "[upstream]\nbase_url = \"ftp://x/\"\n");
        assert_eq!(error_key(&text), "upstream.base_url");
    }

    fn with_upstream_line(line: &str) -> String {
        VALID.replace("[upstream]\n", &format!("[upstream]\n{line}\n"))
    }

    #[test]
    fn attribution_is_optional() {
        let c = validated(VALID).unwrap();
        assert_eq!(upstream(&c).referer, None);
        assert_eq!(upstream(&c).title, None);
        let c = validated(&with_upstream_line("title = \"My Agent 2\"")).unwrap();
        assert_eq!(upstream(&c).title.as_deref(), Some("My Agent 2"));
    }

    #[test]
    fn referer_must_be_an_http_url() {
        for value in ["not a url", "ftp://example.local/", "example.local", ""] {
            let text = with_upstream_line(&format!("referer = {value:?}"));
            assert_eq!(error_key(&text), "upstream.referer", "{value:?}");
        }
        let c = validated(&with_upstream_line(
            "referer = \"http://localhost:3000/app\"",
        ))
        .unwrap();
        assert_eq!(
            upstream(&c).referer.as_deref(),
            Some("http://localhost:3000/app")
        );
    }

    #[test]
    fn title_must_be_a_printable_ascii_header_value() {
        for value in [
            "a\nb",
            "a\rb",
            "tab\there",
            "",
            " lead",
            "trail ",
            "caf\u{e9}",
        ] {
            let text = with_upstream_line(&format!("title = {value:?}"));
            assert_eq!(error_key(&text), "upstream.title", "{value:?}");
        }
    }

    fn with_origins(list: &str) -> String {
        VALID.replace(
            "origins = [\"https://waos.computer\", \"http://localhost:5173\"]",
            &format!("origins = [{list}]"),
        )
    }

    #[test]
    fn origin_wildcard_is_refused() {
        assert_eq!(
            error_key(&with_origins("\"https://waos.computer\", \"*\"")),
            "cors.origins[1]"
        );
        assert_eq!(
            error_key(&with_origins("\"https://*.waos.computer\"")),
            "cors.origins[0]"
        );
    }

    #[test]
    fn origin_null_is_refused() {
        assert_eq!(error_key(&with_origins("\"null\"")), "cors.origins[0]");
    }

    #[test]
    fn origin_must_be_exact() {
        for bad in [
            "https://waos.computer/",    // trailing slash
            "https://waos.computer/app", // path
            "https://waos.computer:443", // default port
            "https://WAOS.computer",     // case
            "waos.computer",             // no scheme
            "ftp://waos.computer",       // scheme
        ] {
            assert_eq!(
                error_key(&with_origins(&format!("{bad:?}"))),
                "cors.origins[0]",
                "{bad}"
            );
        }
    }

    #[test]
    fn origin_listed_twice_is_refused() {
        let text = with_origins("\"http://localhost:5173\", \"http://localhost:5173\"");
        assert_eq!(error_key(&text), "cors.origins[1]");
    }

    #[test]
    fn header_lists_are_lowercased_and_checked() {
        let text = VALID.replace(
            "[cors]\n",
            "[cors]\nallow_headers = [\"Authorization\", \"Content-Type\"]\n",
        );
        assert_eq!(
            validated(&text).unwrap().cors.allow_headers,
            ["authorization", "content-type"]
        );

        let text = VALID.replace(
            "[cors]\n",
            "[cors]\nallow_headers = [\"authorization\", \"x-*\"]\n",
        );
        assert_eq!(error_key(&text), "cors.allow_headers[1]");
        let text = VALID.replace("[cors]\n", "[cors]\nexpose_headers = [\"bad header\"]\n");
        assert_eq!(error_key(&text), "cors.expose_headers[0]");
    }

    #[test]
    fn a_client_is_required() {
        let text = VALID.replace(
            "[[client]]\nname = \"waos\"\ntoken_sha256 = \"9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08\"\nmodels = [\"*\"]\n",
            "",
        );
        assert_eq!(error_key(&text), "client");
    }

    #[test]
    fn client_names_are_unique_and_non_empty() {
        let dup = format!(
            "{VALID}\n[[client]]\nname = \"waos\"\ntoken_sha256 = \"{}\"\nmodels = [\"*\"]\n",
            "a".repeat(64)
        );
        assert_eq!(error_key(&dup), "client[1].name");
        let empty = VALID.replace("name = \"waos\"", "name = \"\"");
        assert_eq!(error_key(&empty), "client[0].name");
    }

    #[test]
    fn token_hash_must_be_64_hex() {
        for bad in ["abc", &"g".repeat(64), &"a".repeat(65)] {
            let text = VALID.replace(
                "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
                bad,
            );
            assert_eq!(error_key(&text), "client[0].token_sha256", "{bad}");
        }
    }

    /// `VALID` with `line` added to its `[[client]]`.
    fn client_with(line: &str) -> String {
        VALID.replace("models = [\"*\"]\n", &format!("models = [\"*\"]\n{line}\n"))
    }

    #[test]
    fn client_defaults() {
        let c = validated(VALID).unwrap();
        let client = &c.client[0];
        assert!(client.origins.is_empty());
        assert!(client.extras.is_empty());
        assert_eq!(client.requests_per_minute, DEFAULT_REQUESTS_PER_MINUTE);
        assert_eq!(client.requests_per_minute, 60);
        assert_eq!(c.log.format, LogFormat::Text);
    }

    #[test]
    fn models_are_required_with_a_hint() {
        let err = validated(&VALID.replace("models = [\"*\"]\n", "")).unwrap_err();
        assert_eq!(err.key, "client[0].models");
        assert!(err.message.contains("models = [\"*\"]"), "{}", err.message);
        let empty = VALID.replace("models = [\"*\"]", "models = []");
        assert_eq!(error_key(&empty), "client[0].models");
    }

    #[test]
    fn model_patterns_are_checked() {
        let ok = VALID.replace(
            "models = [\"*\"]",
            "models = [\"anthropic/*\", \"openai/gpt-*\", \"x/y\"]",
        );
        assert_eq!(validated(&ok).unwrap().client[0].model_patterns().len(), 3);
        for bad in ["", "a/b:online", "a b", "ö"] {
            let text = VALID.replace("models = [\"*\"]", &format!("models = [\"*\", {bad:?}]"));
            assert_eq!(error_key(&text), "client[0].models[1]", "{bad:?}");
        }
    }

    #[test]
    fn client_origins_must_be_cors_origins() {
        let ok = client_with("origins = [\"https://waos.computer\"]");
        assert_eq!(
            validated(&ok).unwrap().client[0].origins,
            ["https://waos.computer"]
        );
        let missing = client_with("origins = [\"https://other.example\"]");
        let err = validated(&missing).unwrap_err();
        assert_eq!(err.key, "client[0].origins[0]");
        assert!(err.message.contains("[cors].origins"), "{}", err.message);
        for bad in ["*", "null", "https://waos.computer/"] {
            let text = client_with(&format!("origins = [{bad:?}]"));
            assert_eq!(error_key(&text), "client[0].origins[0]", "{bad}");
        }
    }

    #[test]
    fn extras_are_checked() {
        let ok = client_with(
            "extras = [\"web_search\", \"nitro\", \"plugin:response-healing\", \"tool:openrouter:datetime\"]",
        );
        assert_eq!(validated(&ok).unwrap().client[0].extras.len(), 4);
        for (bad, hint) in [
            ("plugin:web", "web_search"),
            ("tool:openrouter:web_search", "web_search"),
            ("tool:function", "always allowed"),
            ("bogus", "not an extra"),
            ("plugin:", "needs a name"),
            ("tool:a b", "needs a name"),
        ] {
            let err = validated(&client_with(&format!("extras = [{bad:?}]"))).unwrap_err();
            assert_eq!(err.key, "client[0].extras[0]", "{bad}");
            assert!(err.message.contains(hint), "{bad}: {}", err.message);
        }
    }

    #[test]
    fn requests_per_minute_is_bounded() {
        let ok = client_with("requests_per_minute = 5");
        assert_eq!(validated(&ok).unwrap().client[0].requests_per_minute, 5);
        for bad in ["0", "100001"] {
            let text = client_with(&format!("requests_per_minute = {bad}"));
            assert_eq!(error_key(&text), "client[0].requests_per_minute", "{bad}");
        }
        assert!(parse(&client_with("requests_per_minute = -1")).is_err());
    }

    #[test]
    fn log_format() {
        let json = format!("{VALID}\n[log]\nformat = \"json\"\n");
        assert_eq!(validated(&json).unwrap().log.format, LogFormat::Json);
        let text = format!("{VALID}\n[log]\nformat = \"text\"\n");
        assert_eq!(validated(&text).unwrap().log.format, LogFormat::Text);
        let err = parse(&format!("{VALID}\n[log]\nformat = \"xml\"\n")).unwrap_err();
        assert!(err.contains("xml") || err.contains("format"), "{err}");
    }

    #[test]
    fn load_names_the_file_in_every_error() {
        let missing = Path::new("/nonexistent/valet.toml");
        let err = load(missing).unwrap_err().to_string();
        assert!(err.contains("/nonexistent/valet.toml"), "{err}");
    }

    /// A valid config for git only; tests modify one thing at a time.
    const GIT: &str = r#"
[[listen]]
address = "127.0.0.1:8080"
hosts = ["127.0.0.1:8080"]

[git]
hosts = ["GitHub.com", "git.example:8443"]

[[client]]
name = "git"
token_sha256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
git_read = ["GitHub.com/Owner/*"]
"#;

    /// `GIT` with `[upstream]` too.
    fn both() -> String {
        GIT.replace("[git]", "[upstream]\nkey_env = \"K\"\n\n[git]")
    }

    #[test]
    fn git_only_loads_with_defaults() {
        let c = validated(GIT).unwrap();
        assert!(c.upstream.is_none());
        assert_eq!(
            c.git.as_ref().unwrap().hosts,
            ["github.com", "git.example:8443"]
        );
        assert_eq!(c.services(), "git");
        let client = &c.client[0];
        // The host's case is dropped, the path's is kept.
        assert_eq!(client.git_read, ["github.com/Owner/*"]);
        assert!(client.git_push.is_empty());
        assert!(client.has_git_rights());
        assert!(client.models.is_none());
        assert_eq!(client.git_requests_per_minute, 300);
    }

    /// `GIT` with `credentials` appended: `[[git.credential]]` tables.
    fn with_credentials(credentials: &str) -> String {
        format!("{GIT}{credentials}")
    }

    const CREDENTIAL: &str = r#"
[[git.credential]]
name = "github"
repos = ["GitHub.com/Owner/repo"]
clients = ["git"]
token_file = "/etc/valet/github.token"
"#;

    #[test]
    fn credentials_load_in_file_order_with_defaults() {
        let second = CREDENTIAL
            .replace("\"github\"", "\"other\"")
            .replace("Owner/repo", "Owner/*")
            .replace("token_file", "username = \"oauth2\"\ntoken_file");
        let c = validated(&with_credentials(&format!("{CREDENTIAL}{second}"))).unwrap();
        let creds = &c.git.as_ref().unwrap().credential;
        assert_eq!(creds.len(), 2);
        assert_eq!(creds[0].name, "github");
        assert_eq!(creds[0].repos, ["github.com/Owner/repo"]);
        assert_eq!(creds[0].clients, ["git"]);
        assert_eq!(creds[0].username, DEFAULT_GIT_USERNAME);
        assert_eq!(creds[0].token_file, Path::new("/etc/valet/github.token"));
        assert_eq!(creds[1].name, "other");
        assert_eq!(creds[1].username, "oauth2");
    }

    #[test]
    fn a_config_without_credentials_has_none() {
        assert!(validated(GIT).unwrap().git.unwrap().credential.is_empty());
    }

    /// Each refusal of `[[git.credential]]`, by the key it names and a word of its message.
    #[test]
    fn credential_errors() {
        let cases: &[(&str, &str, &str, &str)] = &[
            (
                "name = \"github\"",
                "name = \"\"",
                "git.credential[0].name",
                "letters",
            ),
            (
                "name = \"github\"",
                "name = \"git hub\"",
                "git.credential[0].name",
                "letters",
            ),
            (
                "repos = [\"GitHub.com/Owner/repo\"]",
                "repos = []",
                "git.credential[0].repos",
                "must list",
            ),
            (
                "GitHub.com/Owner/repo",
                "gitlab.com/Owner/repo",
                "git.credential[0].repos[0]",
                "[git].hosts",
            ),
            (
                "GitHub.com/Owner/repo",
                "GitHub.com",
                "git.credential[0].repos[0]",
                "host/path",
            ),
            (
                "clients = [\"git\"]",
                "clients = []",
                "git.credential[0].clients",
                "must name",
            ),
            (
                "clients = [\"git\"]",
                "clients = [\"nobody\"]",
                "git.credential[0].clients[0]",
                "not a [[client]]",
            ),
            (
                "clients = [\"git\"]",
                "clients = [\"git\", \"git\"]",
                "git.credential[0].clients[1]",
                "twice",
            ),
            (
                "token_file",
                "username = \"a:b\"\ntoken_file",
                "git.credential[0].username",
                "`:`",
            ),
            (
                "token_file",
                "username = \"\"\ntoken_file",
                "git.credential[0].username",
                "printable",
            ),
            (
                "token_file",
                "username = \"a b\"\ntoken_file",
                "git.credential[0].username",
                "printable",
            ),
            (
                "/etc/valet/github.token",
                "github.token",
                "git.credential[0].token_file",
                "absolute",
            ),
        ];
        for (from, to, key, word) in cases {
            let text = with_credentials(&CREDENTIAL.replace(from, to));
            let err = validated(&text).expect_err(to);
            assert_eq!(&err.key, key, "{to}");
            assert!(err.message.contains(word), "{to}: {}", err.message);
        }
    }

    /// A parse error quotes the line; a git host's token on it is not shown (D57).
    #[test]
    fn a_parse_error_does_not_show_a_git_token() {
        let token = "github_pat_11ABCDEFG0123456789_abcdefghijklmnopqrstuvwxyz0123456789";
        let text = with_credentials(&CREDENTIAL.replace(
            "token_file = \"/etc/valet/github.token\"",
            &format!("token_file = {token}"),
        ));
        let err = parse(&text).unwrap_err();
        assert!(err.contains(crate::key::REDACTED), "{err}");
        assert!(!err.contains(token), "{err}");
    }

    #[test]
    fn a_credential_name_is_used_once() {
        let err = validated(&with_credentials(&format!("{CREDENTIAL}{CREDENTIAL}"))).unwrap_err();
        assert_eq!(err.key, "git.credential[1].name");
        assert!(err.message.contains("twice"), "{}", err.message);
    }

    #[test]
    fn a_credential_client_needs_git_rights() {
        let text = format!(
            "{}\n[[client]]\nname = \"models\"\ntoken_sha256 = \"{}\"\nmodels = [\"*\"]\n{}",
            both(),
            "b".repeat(64),
            CREDENTIAL.replace("[\"git\"]", "[\"models\"]"),
        );
        let err = validated(&text).unwrap_err();
        assert_eq!(err.key, "git.credential[0].clients[0]");
        assert!(err.message.contains("no git_read"), "{}", err.message);
    }

    #[test]
    fn a_token_as_token_file_is_refused_without_showing_it() {
        let token = "ghp_0123456789abcdefABCDEF0123456789abcd";
        let text = with_credentials(&CREDENTIAL.replace("/etc/valet/github.token", token));
        let err = validated(&text).unwrap_err();
        assert_eq!(err.key, "git.credential[0].token_file");
        assert!(
            err.message.contains("looks like the token itself"),
            "{}",
            err.message
        );
        assert!(!err.to_string().contains(token), "{err}");
    }

    #[test]
    fn a_config_without_git_gives_no_git_rights() {
        let c = validated(VALID).unwrap();
        assert!(c.git.is_none());
        assert_eq!(c.services(), "inference");
        assert!(!c.client[0].has_git_rights());
    }

    #[test]
    fn both_services_and_one_client_for_both() {
        let c = validated(&both().replace("git_read", "models = [\"*\"]\ngit_read")).unwrap();
        assert_eq!(c.services(), "inference, git");
        assert!(c.client[0].has_git_rights());
        assert_eq!(c.client[0].model_patterns(), ["*"]);
    }

    /// The PRD's git example loads with the rest of its config.
    #[test]
    fn prd_git_example_loads() {
        let prd = include_str!("../docs/PRD.md");
        let block = |from: &str| {
            let start = prd.find(from).expect("PRD has the example") + 8;
            &prd[start..start + prd[start..].find("```").unwrap()]
        };
        let text = format!(
            "{}{}",
            block("```toml\n[[listen]]"),
            block("```toml\n[git]")
        )
        .replace("<hash>", &"a".repeat(64));
        let c = validated(&text).unwrap();
        let git = c.client.last().unwrap();
        assert_eq!(git.name, "rig-waos-git");
        assert_eq!(git.git_push, ["github.com/karlll/scratch"]);
        assert!(git.models.is_none());
    }

    #[test]
    fn one_service_is_required() {
        let text = GIT.replace(
            "[git]\nhosts = [\"GitHub.com\", \"git.example:8443\"]\n",
            "",
        );
        let err = validated(&text).unwrap_err();
        assert_eq!(err.key, "upstream");
        assert!(err.message.contains("[git]"), "{}", err.message);
    }

    #[test]
    fn a_clients_rights_need_their_service() {
        for (field, line) in [
            ("models", "models = [\"*\"]"),
            ("extras", "extras = [\"nitro\"]"),
        ] {
            let text = GIT.replace("git_read", &format!("{line}\ngit_read"));
            let err = validated(&text).unwrap_err();
            assert_eq!(err.key, format!("client[0].{field}"));
            // #47: the message says what to add, or what to remove.
            assert!(
                err.message.contains("add [upstream] with key_file = ")
                    && err.message.contains(&format!("or remove {field} ")),
                "{}",
                err.message
            );
        }
        for field in ["git_read", "git_push"] {
            let text = client_with(&format!("{field} = [\"github.com/*\"]"));
            let err = validated(&text).unwrap_err();
            assert_eq!(err.key, format!("client[0].{field}"));
            assert!(
                err.message
                    .contains("add [git] with hosts = [\"github.com\"]"),
                "{}",
                err.message
            );
        }
    }

    #[test]
    fn a_client_needs_some_right() {
        let text = both().replace("git_read = [\"GitHub.com/Owner/*\"]\n", "");
        let err = validated(&text).unwrap_err();
        assert_eq!(err.key, "client[0].models");
        assert!(err.message.contains("git_read"), "{}", err.message);
    }

    #[test]
    fn git_hosts_are_names() {
        let with = |list: &str| GIT.replace("\"GitHub.com\", \"git.example:8443\"", list);
        assert_eq!(error_key(&with("")), "git.hosts");
        for (bad, hint) in [
            ("127.0.0.1", "IP address"),
            ("127.1", "IP address"),
            ("0x7f000001", "IP address"),
            ("2130706433", "IP address"),
            ("10.0.0.1:8443", "IP address"),
            ("[::1]", "IP address"),
            ("[::1]:8443", "IP address"),
            ("https://github.com", "not a host name"),
            ("github.com/karlll", "not a host name"),
            ("*.github.com", "not a host name"),
            ("github.com.", "not a host name"),
            ("user@github.com", "not a host name"),
            ("git%68ub.com", "not a host name"),
            ("gïthub.com", "not a host name"),
            ("", "not a host name"),
            ("github.com:443", "default port"),
            ("github.com:0", "port number"),
            ("github.com:022", "port number"),
            ("github.com:", "port number"),
        ] {
            let err = validated(&with(&format!("\"github.com\", {bad:?}"))).unwrap_err();
            assert_eq!(err.key, "git.hosts[1]", "{bad}");
            assert!(err.message.contains(hint), "{bad}: {}", err.message);
        }
        let err = validated(&with("\"github.com\", \"GITHUB.com\"")).unwrap_err();
        assert!(err.message.contains("twice"), "{}", err.message);
    }

    #[test]
    fn git_patterns_are_checked() {
        let with = |p: &str| GIT.replace("GitHub.com/Owner/*", p);
        for ok in [
            "github.com/*",
            "github.com/a/b",
            "github.com/a/b.git",
            "github.com/a/b/",
            "git.example:8443/x",
        ] {
            assert!(validated(&with(ok)).is_ok(), "{ok}");
        }
        for (bad, hint) in [
            ("github.com", "host/path"),
            ("github.com/", "host/path"),
            ("*", "host/path"),
            ("*/x", "[git].hosts"),
            ("gitlab.com/x", "[git].hosts"),
            ("git.example/x", "[git].hosts"),
            ("github.com/a b", "printable ASCII"),
            ("github.com/a%2fb", "printable ASCII"),
            ("github.com/a/../b", "`..`"),
            ("github.com//b", "`..`"),
        ] {
            let err = validated(&with(bad)).unwrap_err();
            assert_eq!(err.key, "client[0].git_read[0]", "{bad}");
            assert!(err.message.contains(hint), "{bad}: {}", err.message);
        }
        let push = GIT.replace("git_read", "git_push = [\"x\"]\ngit_read");
        assert_eq!(error_key(&push), "client[0].git_push[0]");
    }

    #[test]
    fn git_needs_a_loopback_listener() {
        let lan = "address = \"192.168.1.5:8080\"";
        let loopback = "address = \"127.0.0.1:8080\"";
        assert_eq!(error_key(&GIT.replace(loopback, lan)), "listen[0].address");
        // Without [git] such an address is still accepted.
        assert!(validated(&VALID.replace(loopback, lan)).is_ok());
        let v6 = GIT.replace(loopback, "address = \"[::1]:8080\"");
        assert!(validated(&v6).is_ok());
    }

    #[test]
    fn git_requests_per_minute_is_bounded() {
        for bad in ["0", "100001"] {
            let text = format!("{GIT}git_requests_per_minute = {bad}\n");
            assert_eq!(
                error_key(&text),
                "client[0].git_requests_per_minute",
                "{bad}"
            );
        }
    }
}
