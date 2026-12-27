//! The git relay (architecture § 2b, D41–D52): `/git/<host>/<repository path>/…` to
//! git's smart HTTP endpoints on a listed host.
//!
//! [`request`] decides which requests are git's (D43); [`rights`] which repositories a
//! client may use (D44). Neither touches HTTP.

pub mod connect;
pub mod request;
pub mod rights;

pub use request::{Endpoint, GitRequest, Service};
pub use rights::Rights;
