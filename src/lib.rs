//! cair: letter `r` (Runtimes) of `corbet-ai`.
//!
//! This crate declares where a local or remote model runtime runs, as data:
//! back end, zone and endpoint. Declarations are loaded and validated as
//! files; nothing here probes, launches or serves a runtime.

pub mod runtime;

pub use runtime::{RuntimeCatalog, RuntimeDecl, effective_models_url, is_declared, load_catalog};

/// The crate version, from `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
