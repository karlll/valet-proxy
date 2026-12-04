//! valet-proxy: a local proxy that lets agents call OpenRouter through an
//! OpenAI-compatible API without holding the OpenRouter key.
//!
//! The design is in `docs/architecture.md`; the current milestone plan in `docs/plans/`.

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
use std::sync::Arc;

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

/// Shared, read-only state for every request.
#[derive(Clone)]
pub struct AppState(Arc<Inner>);

struct Inner {
    config: Config,
    key: UpstreamKey,
    timeouts: Timeouts,
    http: reqwest::Client,
    /// Each client's [`Policy`], by name, built at startup.
    policies: HashMap<String, Policy>,
    /// Every client's rate-limit bucket (D30).
    limiter: Limiter,
}

impl AppState {
    /// `config` must have passed [`Config::validate`]. Timeouts are D24's defaults.
    pub fn new(config: Config, key: UpstreamKey) -> Self {
        Self::build(config, key, Timeouts::default())
    }

    fn build(config: Config, key: UpstreamKey, timeouts: Timeouts) -> Self {
        AppState(Arc::new(Inner {
            http: upstream::client(&timeouts),
            policies: config
                .client
                .iter()
                .map(|c| (c.name.clone(), Policy::from_client(c)))
                .collect(),
            limiter: Limiter::new(&config.client),
            config,
            key,
            timeouts,
        }))
    }

    /// The same state with other timeouts (tests use short ones). Call it before the
    /// state is shared.
    pub fn with_timeouts(self, timeouts: Timeouts) -> Self {
        let inner = Arc::try_unwrap(self.0)
            .unwrap_or_else(|_| panic!("with_timeouts on a state that is already shared"));
        Self::build(inner.config, inner.key, timeouts)
    }

    pub fn timeouts(&self) -> &Timeouts {
        &self.0.timeouts
    }

    pub fn config(&self) -> &Config {
        &self.0.config
    }

    pub fn key(&self) -> &UpstreamKey {
        &self.0.key
    }

    /// The policy of the client named `name`, if there is one.
    pub fn policy(&self, name: &str) -> Option<&Policy> {
        self.0.policies.get(name)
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
