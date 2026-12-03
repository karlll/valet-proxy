//! valet-proxy: a local proxy that lets agents call OpenRouter through an
//! OpenAI-compatible API without holding the OpenRouter key.
//!
//! The design is in `docs/architecture.md`; the current milestone plan in `docs/plans/`.

pub mod config;
pub mod key;
