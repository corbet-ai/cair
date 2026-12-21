//! cair: letter `r` (Runtimes) of `corbet-ai`.
//!
//! This crate declares where a local or remote model runtime runs, as data:
//! back end, zone and endpoint. Declarations are loaded and validated as
//! files; the read-only probe contacts only an explicitly declared endpoint
//! and reports status as a structured enum, never a body dump.

pub mod probe;
pub mod runtime;
mod socket;

pub use probe::{ProbeStatus, probe};
pub use runtime::{
    RuntimeCatalog, RuntimeDecl, check_weights, effective_health_url, effective_models_url,
    is_declared, load_catalog,
};

/// The crate version, from `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
