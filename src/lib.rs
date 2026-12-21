//! cair: letter `r` (Runtimes) of `corbet-ai`.
//!
//! This crate is the shell only: it declares where a local or remote model
//! runtime runs, as data. No runtime capability (probing, launching, or
//! serving) exists yet; a later slice owns those types.

/// The crate version, from `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
