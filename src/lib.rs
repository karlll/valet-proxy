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
}

/// Everything a reload replaces (D36). Built from a validated config and its key.
/// `pipeline::front` takes one per request and puts it in the request's extensions, so
/// a request sees one config from start to end (plan choice 1).
pub struct Live {
    pub config: Config,
    pub key: UpstreamKey,
    /// Each client's [`Policy`], by name.
    policies: HashMap<String, Policy>,
}

impl Live {
    /// `config` must have passed [`Config::validate`].
    pub fn new(config: Config, key: UpstreamKey) -> Live {
        Live {
            policies: config
                .client
                .iter()
                .map(|c| (c.name.clone(), Policy::from_client(c)))
                .collect(),
            config,
            key,
        }
    }

    /// The policy of the client named `name`, if there is one.
    pub fn policy(&self, name: &str) -> Option<&Policy> {
        self.policies.get(name)
    }
}

/// What [`AppState::reload`] did, for the log line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reloaded {
    /// Clients in the new config.
    pub clients: usize,
    /// Tables that changed but take effect only after a restart: `"listen"`, `"log"`.
    pub needs_restart: Vec<&'static str>,
}

impl AppState {
    /// `config` must have passed [`Config::validate`]. Timeouts are D24's defaults.
    pub fn new(config: Config, key: UpstreamKey) -> Self {
        Self::build(Live::new(config, key), Timeouts::default())
    }

    fn build(live: Live, timeouts: Timeouts) -> Self {
        AppState(Arc::new(Inner {
            http: upstream::client(&timeouts),
            limiter: Limiter::new(&live.config.client),
            live: RwLock::new(Arc::new(live)),
            timeouts,
        }))
    }

    /// The same state with other timeouts (tests use short ones). Call it before the
    /// state is shared.
    pub fn with_timeouts(self, timeouts: Timeouts) -> Self {
        let inner = Arc::try_unwrap(self.0)
            .unwrap_or_else(|_| panic!("with_timeouts on a state that is already shared"));
        let live = inner.live.into_inner().unwrap_or_else(|e| e.into_inner());
        let live = Arc::try_unwrap(live)
            .unwrap_or_else(|_| panic!("with_timeouts on a state that is already shared"));
        Self::build(live, timeouts)
    }

    /// The current snapshot; requests take it once, in `pipeline::front`.
    pub fn live(&self) -> Arc<Live> {
        self.0
            .live
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Swap in `config` and `key`, already loaded and validated (D36). Requests already
    /// running, open streams included, keep their snapshot; rate-limit buckets carry
    /// over by client name. `[[listen]]` and `[log]` are not reloaded: the snapshot keeps
    /// the ones valet started with, and [`Reloaded::needs_restart`] names those that
    /// differ in `config`.
    pub fn reload(&self, mut config: Config, key: UpstreamKey) -> Reloaded {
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
            needs_restart,
        };
        self.0.limiter.reconfigure(&config.client);
        *live = Arc::new(Live::new(config, key));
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
                let key = key::load(&config.upstream).map_err(|e| e.to_string())?;
                Ok((config, key))
            });
        let (config, key) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                tracing::error!(%error, "reload failed; keeping the running config");
                return Err(error);
            }
        };
        let origins = config.cors.origins.len();
        let reloaded = self.reload(config, key);
        tracing::info!(
            config = %path.display(),
            clients = reloaded.clients,
            origins,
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

    /// The per-client rate limiter.
    pub fn limiter(&self) -> &Limiter {
        &self.0.limiter
    }

    /// The shared upstream HTTP client.
    pub fn http(&self) -> &reqwest::Client {
        &self.0.http
    }
}

/// valet's routes: path and method (S5). The router and the preflight check both read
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
