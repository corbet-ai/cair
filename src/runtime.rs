//! Runtime declarations: where a local or remote model runtime runs, as data.
//!
//! A declaration names a back end and an endpoint. It never carries a secret,
//! and this module never contacts an endpoint: loading and validation are
//! pure file and shape checks. A runtime whose endpoint is still the
//! `"to be declared"` placeholder is retained by the loader (so it can be
//! listed as undeclared) but rejected by [`validate`].

use anyhow::{Context, Result, bail};
use caiw::manifest::WeightSet;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Where a runtime runs, as a trust zone: the family's zone type, owned by `caiz`.
pub use caiz::Zone;

/// The placeholder endpoint meaning "not declared yet".
pub const PLACEHOLDER_ENDPOINT: &str = "to be declared";

fn default_models_path() -> String {
    "/v1/models".to_string()
}

fn default_health_path() -> String {
    "/health".to_string()
}

fn default_timeout_secs() -> u64 {
    600
}

fn default_output() -> String {
    "text".to_string()
}

/// One runtime declaration, as written in a `[[runtime]]` entry.
///
/// `endpoint` is an `http://`/`https://` base URL or an absolute unix-socket
/// path, or the [`PLACEHOLDER_ENDPOINT`] sentinel while the runtime is not
/// yet declared. It is never a key or other secret.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeDecl {
    pub id: String,
    pub title: String,
    pub backend: String,
    pub zone: Zone,
    pub endpoint: String,
    #[serde(default = "default_models_path")]
    pub models_path: String,
    #[serde(default = "default_health_path")]
    pub health_path: String,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    #[serde(default)]
    pub tools: bool,
    #[serde(default = "default_output")]
    pub output: String,
    #[serde(default)]
    pub note: String,
    /// The weight set this runtime serves: the set id `caiw` declares it under.
    #[serde(default)]
    pub weights_id: Option<String>,
}

/// A catalog of runtime declarations (toml shape: `[[runtime]]` entries).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeCatalog {
    #[serde(rename = "runtime")]
    pub runtimes: Vec<RuntimeDecl>,
}

fn is_placeholder_endpoint(endpoint: &str) -> bool {
    endpoint.trim().eq_ignore_ascii_case(PLACEHOLDER_ENDPOINT)
}

/// Whether `decl` has a real endpoint: present and not the placeholder.
pub fn is_declared(decl: &RuntimeDecl) -> bool {
    let endpoint = decl.endpoint.trim();
    !endpoint.is_empty() && !is_placeholder_endpoint(endpoint)
}

/// Whether an `http(s)` endpoint carries `user[:password]@`, which would be
/// sent as a credential.
pub(crate) fn has_userinfo(endpoint: &str) -> bool {
    let endpoint = endpoint.trim();
    endpoint
        .strip_prefix("http://")
        .or_else(|| endpoint.strip_prefix("https://"))
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .is_some_and(|authority| authority.contains('@'))
}

pub(crate) fn effective_url(endpoint: &str, path: &str) -> String {
    let endpoint = endpoint.trim();
    if endpoint.starts_with('/') {
        return endpoint.to_string();
    }
    let base = endpoint.trim_end_matches('/');
    if path.starts_with('/') {
        format!("{base}{path}")
    } else {
        format!("{base}/{path}")
    }
}

/// The health URL for a declaration: endpoint plus `health_path`, joined
/// without doubling the slash. Socket endpoints are returned unchanged.
pub fn effective_health_url(decl: &RuntimeDecl) -> String {
    effective_url(&decl.endpoint, &decl.health_path)
}

/// The models URL for a declaration: endpoint plus `models_path`, joined
/// without doubling the slash. Socket endpoints are returned unchanged.
pub fn effective_models_url(decl: &RuntimeDecl) -> String {
    effective_url(&decl.endpoint, &decl.models_path)
}

fn is_kebab_case(s: &str) -> bool {
    !s.is_empty()
        && s.split('-').all(|seg| {
            !seg.is_empty()
                && seg
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

fn validate_decl(decl: &RuntimeDecl, allow_placeholder: bool) -> Result<()> {
    if decl.id.trim().is_empty() {
        bail!("runtime id must not be empty");
    }
    if !is_kebab_case(&decl.id) {
        bail!(
            "runtime id {:?} must be kebab-case ([a-z0-9]+(-[a-z0-9]+)*)",
            decl.id
        );
    }
    if decl.title.trim().is_empty() {
        bail!("runtime `{}`: title must not be empty", decl.id);
    }
    if decl.backend.trim().is_empty() {
        bail!("runtime `{}`: backend must not be empty", decl.id);
    }
    if decl.backend.chars().any(char::is_control) {
        bail!(
            "runtime `{}`: backend must not contain control characters",
            decl.id
        );
    }
    let endpoint = decl.endpoint.trim();
    // Whatever stands before an `@` may be a password, in any spelling of a URL.
    let quoted = if decl.endpoint.contains('@') {
        "(not shown: it holds `@`)".to_string()
    } else {
        format!("{endpoint:?}")
    };
    if endpoint.starts_with('/') && !endpoint.starts_with("//") && decl.endpoint.contains('\0') {
        bail!(
            "runtime `{}`: endpoint {quoted} holds a NUL, which no socket path can",
            decl.id
        );
    }
    if decl.endpoint.chars().any(char::is_control) {
        bail!(
            "runtime `{}`: endpoint {quoted} must not contain control characters",
            decl.id
        );
    }
    if is_placeholder_endpoint(endpoint) {
        if !allow_placeholder {
            bail!(
                "runtime `{}`: endpoint is not declared yet ({PLACEHOLDER_ENDPOINT:?})",
                decl.id
            );
        }
    } else if endpoint.starts_with('/') && !endpoint.starts_with("//") {
        // Absolute unix-socket path: shape only, never contacted here.
    } else if has_userinfo(endpoint) {
        // Checked before the messages that quote the endpoint.
        bail!(
            "runtime `{}`: endpoint holds userinfo (`user@`); a declaration carries no credential",
            decl.id
        );
    } else if endpoint.contains(char::is_whitespace) {
        bail!(
            "runtime `{}`: endpoint {quoted} is not a URL or socket path",
            decl.id
        );
    } else {
        let rest = endpoint
            .strip_prefix("http://")
            .or_else(|| endpoint.strip_prefix("https://"));
        match rest {
            Some(rest) => {
                let hostport = rest.split('/').next().unwrap_or_default();
                let host = if let Some(bracketed) = hostport.strip_prefix('[') {
                    bracketed.split(']').next().unwrap_or_default()
                } else {
                    hostport
                        .rsplit_once(':')
                        .map(|(h, _)| h)
                        .unwrap_or(hostport)
                };
                if host.is_empty() {
                    bail!("runtime `{}`: endpoint {quoted} has no host", decl.id);
                }
            }
            None => {
                bail!(
                    "runtime `{}`: endpoint {quoted} is not an http(s) URL or socket path",
                    decl.id
                )
            }
        }
    }
    if let Some(id) = &decl.weights_id {
        // `caiw`'s set id shape; it also keeps the id from naming a path.
        let shaped = !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        if !shaped {
            bail!(
                "runtime `{}`: weights_id {id:?} is not a weight set id ([a-z0-9_-]+)",
                decl.id
            );
        }
    }
    if decl.timeout_secs == 0 {
        bail!("runtime `{}`: timeout_secs must be > 0", decl.id);
    }
    if !decl.models_path.starts_with('/') {
        bail!(
            "runtime `{}`: models_path {:?} must start with `/`",
            decl.id,
            decl.models_path
        );
    }
    if !decl.health_path.starts_with('/') {
        bail!(
            "runtime `{}`: health_path {:?} must start with `/`",
            decl.id,
            decl.health_path
        );
    }
    Ok(())
}

/// Strict validation of one declaration. Rejects the placeholder endpoint:
/// a runtime that is not declared yet is "unknown", never silently runnable.
pub fn validate(decl: &RuntimeDecl) -> Result<()> {
    validate_decl(decl, false)
}

/// Validation that tolerates the placeholder endpoint (it still checks every
/// other rule). Used by `cair check --allow-undeclared`.
pub fn validate_allowing_undeclared(decl: &RuntimeDecl) -> Result<()> {
    validate_decl(decl, true)
}

/// Check the weight set `decl` names against the store at `store`, by `caiw`'s
/// own rules: `<store>/<weights_id>/weights.toml` loads and declares that id.
/// Payload bytes are not read; `caiw check` verifies them. A declaration that
/// names no set passes.
pub fn check_weights(decl: &RuntimeDecl, store: &Path) -> Result<()> {
    validate_decl(decl, true)?;
    if let Some(id) = &decl.weights_id {
        WeightSet::load(&store.join(id)).with_context(|| {
            format!(
                "runtime `{}`: weights_id `{id}` in store `{}`",
                decl.id,
                store.display()
            )
        })?;
    }
    Ok(())
}

/// Load every `*.toml` runtime declaration in `dir`, in sorted filename
/// order. Fails on the first parse or structural validation error (with the
/// file path in context), on duplicate ids, and on a directory with no
/// declarations. Placeholder endpoints are retained so callers can list or
/// allow them; use [`validate`] or [`is_declared`] for the strict rule.
pub fn load_catalog(dir: &Path) -> Result<RuntimeCatalog> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let entries = std::fs::read_dir(dir)
        .with_context(|| format!("reading runtime directory `{}`", dir.display()))?;
    for entry in entries {
        let entry =
            entry.with_context(|| format!("reading runtime directory `{}`", dir.display()))?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "toml") {
            paths.push(path);
        }
    }
    paths.sort();
    if paths.is_empty() {
        bail!("no runtime declarations in `{}`", dir.display());
    }
    let mut catalog = RuntimeCatalog {
        runtimes: Vec::new(),
    };
    let mut seen: HashMap<String, PathBuf> = HashMap::new();
    for path in &paths {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading `{}`", path.display()))?;
        let file: RuntimeCatalog =
            toml::from_str(&text).with_context(|| format!("parsing `{}`", path.display()))?;
        for decl in file.runtimes {
            validate_decl(&decl, true)
                .with_context(|| format!("invalid runtime in `{}`", path.display()))?;
            if let Some(first) = seen.get(&decl.id) {
                bail!(
                    "duplicate runtime id `{}` in `{}` (first declared in `{}`)",
                    decl.id,
                    path.display(),
                    first.display()
                );
            }
            seen.insert(decl.id.clone(), path.clone());
            catalog.runtimes.push(decl);
        }
    }
    if catalog.runtimes.is_empty() {
        bail!("no runtime declarations in `{}`", dir.display());
    }
    Ok(catalog)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decl(endpoint: &str) -> RuntimeDecl {
        RuntimeDecl {
            id: "local-llama-cpp".to_string(),
            title: "Local llama.cpp".to_string(),
            backend: "llama.cpp".to_string(),
            zone: Zone::Private,
            endpoint: endpoint.to_string(),
            models_path: "/v1/models".to_string(),
            health_path: "/health".to_string(),
            timeout_secs: 600,
            tools: false,
            output: "text".to_string(),
            note: String::new(),
            weights_id: None,
        }
    }

    #[test]
    fn models_url_joins_endpoint_and_path() {
        let d = decl("http://127.0.0.1:8080");
        assert_eq!(effective_models_url(&d), "http://127.0.0.1:8080/v1/models");
    }

    #[test]
    fn models_url_tolerates_trailing_slash() {
        let d = decl("http://127.0.0.1:8080/");
        assert_eq!(effective_models_url(&d), "http://127.0.0.1:8080/v1/models");
    }

    #[test]
    fn models_url_trims_endpoint_whitespace() {
        let d = decl("  http://127.0.0.1:8080/  ");
        assert_eq!(effective_models_url(&d), "http://127.0.0.1:8080/v1/models");
    }

    #[test]
    fn models_url_returns_socket_path_unchanged() {
        let d = decl("/run/user/1000/cair.sock");
        assert_eq!(effective_models_url(&d), "/run/user/1000/cair.sock");
    }

    #[test]
    fn declared_requires_real_endpoint() {
        assert!(is_declared(&decl("http://127.0.0.1:8080")));
        assert!(is_declared(&decl("/run/cair.sock")));
        assert!(!is_declared(&decl("to be declared")));
        assert!(!is_declared(&decl("  To Be Declared  ")));
        assert!(!is_declared(&decl("")));
    }

    #[test]
    fn validate_rejects_placeholder_and_accepts_declared() {
        let err = validate(&decl("to be declared")).expect_err("placeholder must fail");
        let msg = format!("{err:#}");
        assert!(msg.contains("local-llama-cpp"), "{msg}");
        assert!(msg.contains("not declared"), "{msg}");
        validate(&decl("http://127.0.0.1:8080")).expect("declared endpoint validates");
        validate(&decl("/run/cair.sock")).expect("socket endpoint validates");
    }

    #[test]
    fn validate_rejects_hostless_http_endpoint() {
        let err = validate(&decl("http://:8080")).expect_err("hostless endpoint must fail");
        let msg = format!("{err:#}");
        assert!(msg.contains("has no host"), "{msg}");
    }
}
