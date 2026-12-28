//! valet-proxy: a local proxy that lets agents call OpenRouter through an
//! OpenAI-compatible API without holding the OpenRouter key.
//!
//! The design is in `docs/architecture.md`; the current milestone plan in `docs/plans/`.
//!
//! This library exists to build the `valet` binary and its tests. Its API is internal:
//! it is not covered by the crate's semantic versioning (D40), which covers the command
//! line, the config format, the HTTP behaviour and the JSON log fields.

pub mod config;
pub mod cors;
pub mod drain;
pub mod error;
pub mod git;
pub mod init;
pub mod key;
pub mod pipeline;
pub mod policy;
pub mod ratelimit;
pub mod token;
pub mod upstream;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use axum::Router;
use axum::http::Method;
use axum::middleware::{from_fn, from_fn_with_state};
use axum::routing::{get, post};

use crate::config::Config;
use crate::error::ApiError;
use crate::git::Rights;
use crate::git::credential::Credentials;
use crate::key::UpstreamKey;
use crate::policy::Policy;
use crate::ratelimit::Limiter;
use crate::upstream::Timeouts;

/// Shared state for every request: the reloadable [`Live`] snapshot, and what does not
/// reload (plan choice 2): the HTTP client, the timeouts and the rate limiter.
#[derive(Clone)]
pub struct AppState(Arc<Inner>);

struct Inner {
    live: RwLock<Arc<Live>>,
    timeouts: Timeouts,
    http: reqwest::Client,
    /// Every client's rate-limit bucket (D30), reconfigured in place on reload (D36).
    limiter: Limiter,
    /// The same for git requests (D49).
    git_limiter: Limiter,
    /// The git relay's own HTTP client (D45), and the scheme it reaches hosts by.
    git_http: reqwest::Client,
    git_scheme: git::relay::Scheme,
}

/// Everything a reload replaces (D36). Built from a validated config and its key.
/// `pipeline::front` takes one per request and puts it in the request's extensions, so
/// a request sees one config from start to end (plan choice 1).
pub struct Live {
    pub config: Config,
    /// `Some` exactly when the config has `[upstream]`.
    pub key: Option<UpstreamKey>,
    /// Each client's [`Policy`], by name.
    policies: HashMap<String, Policy>,
    /// Each client's git [`Rights`], by name.
    rights: HashMap<String, Rights>,
    /// The git hosts' tokens held by valet (D51), loaded with the config.
    credentials: Credentials,
}

impl Live {
    /// `config` must have passed [`Config::validate`], and `key` and `credentials` come
    /// from it.
    pub fn new(config: Config, key: Option<UpstreamKey>, credentials: Credentials) -> Live {
        debug_assert_eq!(config.upstream.is_some(), key.is_some());
        Live {
            policies: config
                .client
                .iter()
                .map(|c| (c.name.clone(), Policy::from_client(c)))
                .collect(),
            rights: config
                .client
                .iter()
                .map(|c| (c.name.clone(), Rights::from_client(c)))
                .collect(),
            config,
            key,
            credentials,
        }
    }

    /// The policy of the client named `name`, if there is one.
    pub fn policy(&self, name: &str) -> Option<&Policy> {
        self.policies.get(name)
    }

    /// The git hosts' tokens held by valet.
    pub fn credentials(&self) -> &Credentials {
        &self.credentials
    }

    /// The git rights of the client named `name`, if there is one.
    pub fn rights(&self, name: &str) -> Option<&Rights> {
        self.rights.get(name)
    }
}

/// What [`AppState::reload`] did, for the log line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reloaded {
    /// Clients in the new config.
    pub clients: usize,
    /// `[[git.credential]]`s in the new config, each with its token loaded.
    pub credentials: usize,
    /// Tables that changed but take effect only after a restart: `"listen"`, `"log"`.
    pub needs_restart: Vec<&'static str>,
}

impl AppState {
    /// `config` must have passed [`Config::validate`]. Timeouts are D24's defaults.
    /// Fails when the HTTP clients cannot be built, as on a system without CA
    /// certificates (#46); `main.rs` calls it before it listens.
    pub fn new(
        config: Config,
        key: Option<UpstreamKey>,
        credentials: Credentials,
    ) -> Result<Self, String> {
        Self::build(Live::new(config, key, credentials), Timeouts::default())
    }

    fn build(live: Live, timeouts: Timeouts) -> Result<Self, String> {
        Ok(AppState(Arc::new(Inner {
            http: upstream::client(&timeouts)?,
            limiter: Limiter::new(rates(&live.config)),
            git_limiter: Limiter::new(git_rates(&live.config)),
            git_http: git::connect::client(timeouts.connect)?,
            git_scheme: git::relay::Scheme::Https,
            live: RwLock::new(Arc::new(live)),
            timeouts,
        })))
    }

    /// The same state with other timeouts (tests use short ones). Call it before the
    /// state is shared.
    pub fn with_timeouts(self, timeouts: Timeouts) -> Self {
        let inner = Arc::try_unwrap(self.0)
            .unwrap_or_else(|_| panic!("with_timeouts on a state that is already shared"));
        let live = inner.live.into_inner().unwrap_or_else(|e| e.into_inner());
        let live = Arc::try_unwrap(live)
            .unwrap_or_else(|_| panic!("with_timeouts on a state that is already shared"));
        // `new` built the same clients a moment ago, so this cannot fail where that did not.
        Self::build(live, timeouts).expect("the HTTP clients were built before")
    }

    /// The same state with `client` as the git relay's HTTP client, reaching hosts by
    /// `http:`: for tests, whose fake host is on loopback (see
    /// `git::connect::test_client`). `main.rs` never calls this. Call it after
    /// [`AppState::with_timeouts`] and before the state is shared.
    #[doc(hidden)]
    pub fn with_git_test_client(mut self, client: reqwest::Client) -> Self {
        let inner = Arc::get_mut(&mut self.0)
            .unwrap_or_else(|| panic!("with_git_test_client on a state that is already shared"));
        inner.git_http = client;
        inner.git_scheme = git::relay::Scheme::Http;
        self
    }

    /// The current snapshot; requests take it once, in `pipeline::front`.
    pub fn live(&self) -> Arc<Live> {
        self.0
            .live
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Swap in `config`, `key` and `credentials`, already loaded and validated (D36, D59). Requests already
    /// running, open streams included, keep their snapshot; rate-limit buckets carry
    /// over by client name. `[[listen]]` and `[log]` are not reloaded: the snapshot keeps
    /// the ones valet started with, and [`Reloaded::needs_restart`] names those that
    /// differ in `config`.
    pub fn reload(
        &self,
        mut config: Config,
        key: Option<UpstreamKey>,
        credentials: Credentials,
    ) -> Reloaded {
        let mut live = self.0.live.write().unwrap_or_else(|e| e.into_inner());
        // `[[listen]]` and `[log]` stay as valet started (D36): the running snapshot
        // always holds those, so compare with it and carry them over.
        let mut needs_restart = Vec::new();
        if config.listen != live.config.listen {
            needs_restart.push("listen");
        }
        if config.log != live.config.log {
            needs_restart.push("log");
        }
        config.listen = live.config.listen.clone();
        config.log = live.config.log.clone();
        let reloaded = Reloaded {
            clients: config.client.len(),
            credentials: credentials.len(),
            needs_restart,
        };
        self.0.limiter.reconfigure(rates(&config));
        self.0.git_limiter.reconfigure(git_rates(&config));
        *live = Arc::new(Live::new(config, key, credentials));
        reloaded
    }

    /// What SIGHUP does (F18, D36): load the config file at `path` and its key the way
    /// startup does, then [`AppState::reload`]. Logs `config reloaded` and a `needs a
    /// restart` warning per table in [`Reloaded::needs_restart`]; if loading fails,
    /// nothing changes and `reload failed` is logged with the startup error text, which
    /// names the file and the config key but never holds key material (S1).
    pub fn reload_from_file(&self, path: &std::path::Path) -> Result<Reloaded, String> {
        let loaded = config::load(path)
            .map_err(|e| e.to_string())
            .and_then(|config| {
                // `config` has its own [[listen]], but valet keeps the running one, and
                // git is served on loopback only (D45).
                if config.git.is_some() && !self.live().config.listens_on_loopback() {
                    return Err(format!(
                        "{}: [git] needs valet to listen on 127.0.0.1; restart valet for the new [[listen]]",
                        path.display()
                    ));
                }
                let key =
                    key::load_optional(config.upstream.as_ref()).map_err(|e| e.to_string())?;
                // The token files too, all or nothing (D59).
                let credentials =
                    Credentials::load(config.git.as_ref()).map_err(|e| e.to_string())?;
                Ok((config, key, credentials))
            });
        let (config, key, credentials) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                // The error may quote config text; the running tokens are known (D57).
                let error = self.live().credentials().redact(&error);
                tracing::error!(%error, "reload failed; keeping the running config");
                return Err(error);
            }
        };
        let origins = config.cors.origins.len();
        let services = config.services();
        let reloaded = self.reload(config, key, credentials);
        tracing::info!(
            config = %path.display(),
            clients = reloaded.clients,
            credentials = reloaded.credentials,
            origins,
            services,
            "config reloaded",
        );
        for &table in &reloaded.needs_restart {
            let shown = if table == "listen" {
                "[[listen]]"
            } else {
                "[log]"
            };
            tracing::warn!(
                table,
                "a change to {shown} needs a restart; the running one stays",
            );
        }
        Ok(reloaded)
    }

    pub fn timeouts(&self) -> &Timeouts {
        &self.0.timeouts
    }

    /// The per-client rate limiter for inference.
    pub fn limiter(&self) -> &Limiter {
        &self.0.limiter
    }

    /// The per-client rate limiter for git requests (D49).
    pub fn git_limiter(&self) -> &Limiter {
        &self.0.git_limiter
    }

    /// The git relay's HTTP client and scheme; never the inference client (S15).
    pub fn git_http(&self) -> (&reqwest::Client, git::relay::Scheme) {
        (&self.0.git_http, self.0.git_scheme)
    }

    /// The shared upstream HTTP client.
    pub fn http(&self) -> &reqwest::Client {
        &self.0.http
    }
}

fn rates(config: &Config) -> impl Iterator<Item = (&str, u32)> {
    let clients = config.client.iter();
    clients.map(|c| (c.name.as_str(), c.requests_per_minute))
}

fn git_rates(config: &Config) -> impl Iterator<Item = (&str, u32)> {
    let clients = config.client.iter();
    clients.map(|c| (c.name.as_str(), c.git_requests_per_minute))
}

/// valet's routes for inference: path and method (S5). They exist only with `[upstream]`
/// (D41). The router and the preflight check both read
/// this table, so a preflight is allowed exactly for what a real request may do.
pub const ROUTES: &[(&str, Method)] = &[
    ("/v1/chat/completions", Method::POST),
    ("/v1/responses", Method::POST),
    ("/v1/models", Method::GET),
];

/// The whole HTTP application: the pipeline front (Host, Origin, preflight, CORS)
/// around the fixed routes, each behind the token check; everything else is 404 (S5).
pub fn app(state: AppState) -> Router {
    let mut router = Router::new();
    for (path, method) in ROUTES {
        let handler = match (*path, method) {
            ("/v1/chat/completions", &Method::POST) => post(upstream::chat_completions),
            ("/v1/responses", &Method::POST) => post(upstream::responses),
            ("/v1/models", &Method::GET) => get(upstream::models),
            _ => unreachable!("every route in ROUTES has a handler"),
        };
        router = router.route(path, handler);
    }
    router
        // Token check on matched routes only: unknown paths are 404 first (S12).
        .route_layer(from_fn_with_state(state.clone(), pipeline::auth))
        .fallback(not_found)
        .method_not_allowed_fallback(not_found)
        .layer(from_fn_with_state(state.clone(), pipeline::front))
        // A refused request's unread body is drained, so the refusal is not lost to a
        // TCP reset (#15). Inside the access log, so its latency counts the drain.
        .layer(from_fn(drain::drain_unread))
        .layer(from_fn(pipeline::access_log))
        .with_state(state)
}

async fn not_found() -> ApiError {
    ApiError::not_found()
}
