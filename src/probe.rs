//! Read-only health and models probe for a declared runtime.
//!
//! The probe makes at most two HTTP GETs (health, then models) to an
//! explicitly declared endpoint, over TCP or over a unix socket. It sends no
//! credential, follows no
//! redirect to a different host, and never reports a response body. Any
//! transport or shape mismatch is collapsed into a structured status: a
//! failed or absent observation means unknown, never runnable.

use crate::runtime::{RuntimeDecl, effective_url, has_userinfo, is_declared};
use crate::socket;
use serde::Serialize;
use std::path::Path;
use std::time::Duration;

/// The maximum number of model ids returned by a successful probe.
const MAX_MODEL_IDS: usize = 64;

/// The outcome of probing one runtime declaration.
///
/// This is a closed set: callers decide from the variant alone, never by
/// reading free text. An unreachable or undeclared runtime is never reported
/// as available.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProbeStatus {
    /// The declaration has no real endpoint yet (`"to be declared"` or
    /// empty). No network call was made.
    Undeclared,
    /// The endpoint could not be reached, answered in a way this probe
    /// cannot use (including a redirect to a different host or a
    /// non-OpenAI-compatible models payload), or the transport failed. Transport error detail is deliberately
    /// dropped so callers never depend on free-text error strings.
    Unreachable,
    /// The endpoint answered with a non-2xx HTTP status.
    HttpError {
        /// The HTTP status code.
        status: u16,
    },
    /// Health answered 2xx and the models payload yielded a usable,
    /// sorted, deduplicated list of model ids (possibly empty, capped at
    /// [`MAX_MODEL_IDS`]).
    Ok {
        /// Model ids reported by the runtime's `/v1/models` payload.
        models: Vec<String>,
    },
}

fn same_host(origin: &str, location: &str) -> bool {
    let Some((origin_scheme, origin_host)) = scheme_host_port(origin) else {
        return false;
    };
    // A single-slash relative redirect stays on the same host and scheme.
    // Scheme-relative (`//host/...`) is not treated as same-host.
    if location.starts_with('/') && !location.starts_with("//") {
        return true;
    }
    let Some((location_scheme, location_host)) = scheme_host_port(location) else {
        // An unparseable absolute-looking location is treated as cross-host.
        return false;
    };
    origin_scheme.eq_ignore_ascii_case(&location_scheme)
        && origin_host.eq_ignore_ascii_case(&location_host)
}

fn scheme_host_port(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = if let Some(rest) = url.strip_prefix("http://") {
        ("http", rest)
    } else {
        let rest = url.strip_prefix("https://")?;
        ("https", rest)
    };
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty() {
        return None;
    }
    Some((scheme.to_string(), authority.to_string()))
}

fn host_port(url: &str) -> Option<String> {
    scheme_host_port(url).map(|(_, host)| host)
}

fn effective_timeout(requested: Duration, decl: &RuntimeDecl) -> Duration {
    requested.min(Duration::from_secs(decl.timeout_secs))
}

/// The base URL requests over a unix socket name. The connection goes to the
/// socket whatever this says, but `ureq` resolves the host first: an address
/// literal, so that nothing is looked up.
const SOCKET_BASE: &str = "http://127.0.0.1";

fn agent_config(timeout: Duration) -> ureq::config::ConfigBuilder<ureq::typestate::AgentScope> {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        // Do not follow redirects automatically: we enforce same-host below.
        .max_redirects(0)
}

fn get_no_cross_host_redirect(
    agent: &ureq::Agent,
    url: &str,
) -> Result<ureq::http::Response<ureq::Body>, ()> {
    let resp = agent
        .get(url)
        .header("Accept", "application/json")
        .call()
        .map_err(|_| ())?;
    let status = resp.status().as_u16();
    if (300..400).contains(&status) {
        let location = resp
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if location.is_empty() || !same_host(url, location) {
            return Err(());
        }
        // Same-host redirect: follow it once manually.
        let target = if location.starts_with("http://") || location.starts_with("https://") {
            location.to_string()
        } else if location.starts_with('/') {
            let origin = host_port(url).ok_or(())?;
            let scheme = if url.starts_with("https://") {
                "https://"
            } else {
                "http://"
            };
            format!("{scheme}{origin}{location}")
        } else {
            return Err(());
        };
        let resp2 = agent
            .get(&target)
            .header("Accept", "application/json")
            .call()
            .map_err(|_| ())?;
        let status2 = resp2.status().as_u16();
        if (300..400).contains(&status2) {
            // A second redirect is not followed; treat as unreachable.
            return Err(());
        }
        return Ok(resp2);
    }
    Ok(resp)
}

fn parse_model_ids(body: &str) -> Option<Vec<String>> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let data = value.get("data")?.as_array()?;
    let mut ids: Vec<String> = data
        .iter()
        .filter_map(|item| {
            item.get("id")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        })
        .collect();
    // Require that every entry that contributed nothing did not silently pass
    // as "valid but empty" when the payload shape is otherwise right: we only
    // accept objects that carried string ids. A data array of non-object /
    // id-less entries yields an empty list here, which is indistinguishable
    // from "no models" — but the payload shape check below guards the
    // clearly-wrong case. For a well-formed OpenAI list with no models,
    // returning an empty Ok list is honest.
    ids.sort();
    ids.dedup();
    ids.truncate(MAX_MODEL_IDS);
    Some(ids)
}

fn is_openai_models_shape(body: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    let Some(data) = value.get("data") else {
        return false;
    };
    let Some(arr) = data.as_array() else {
        return false;
    };
    // Every element must be an object carrying a string `id`.
    arr.iter()
        .all(|item| item.is_object() && item.get("id").is_some_and(|v| v.is_string()))
}

/// Probe one runtime declaration, read-only.
///
/// - [`ProbeStatus::Undeclared`] is returned without any network call when
///   [`crate::runtime::is_declared`] is false.
/// - A unix-socket endpoint (`endpoint` starting with `/`) is probed with the
///   same requests over that socket; no proxy applies to it.
/// - The probe issues a GET to the health URL, then (on 2xx) a GET
///   to the models URL. Both requests send `Accept: application/json` and no
///   credential. Redirects to a different host are refused as
///   `Unreachable`; a single same-host redirect is followed once.
/// - Any transport error becomes [`ProbeStatus::Unreachable`] (detail
///   deliberately dropped). A non-2xx response becomes
///   [`ProbeStatus::HttpError`].
/// - A health-200 followed by a models payload that is not an
///   OpenAI-compatible `{"data":[{"id":...}, ...]}` shape is treated as
///   `Unreachable` ("answering but not an OpenAI-compatible models payload
///   is treated as unreachable-for-our-purposes").
/// - On a models transport/HTTP failure after a healthy health check, the
///   probe returns that failure (`HttpError`/`Unreachable`) and never `Ok`.
pub fn probe(decl: &RuntimeDecl, timeout: Duration) -> ProbeStatus {
    if !is_declared(decl) {
        return ProbeStatus::Undeclared;
    }
    let endpoint = decl.endpoint.trim();
    let timeout = effective_timeout(timeout, decl);
    // The agent that reaches the endpoint, and the base URL its requests name.
    let (agent, base) = if endpoint.starts_with('/') {
        let config = agent_config(timeout).proxy(None).build();
        (socket::agent(Path::new(endpoint), config), SOCKET_BASE)
    } else if !has_userinfo(endpoint)
        && (endpoint.starts_with("http://") || endpoint.starts_with("https://"))
    {
        (agent_config(timeout).build().into(), endpoint)
    } else {
        return ProbeStatus::Unreachable;
    };

    let health_url = effective_url(base, &decl.health_path);
    let health_resp = match get_no_cross_host_redirect(&agent, &health_url) {
        Ok(r) => r,
        Err(()) => return ProbeStatus::Unreachable,
    };
    let health_status = health_resp.status().as_u16();
    if !(200..300).contains(&health_status) {
        return ProbeStatus::HttpError {
            status: health_status,
        };
    }

    let models_url = effective_url(base, &decl.models_path);
    let mut models_resp = match get_no_cross_host_redirect(&agent, &models_url) {
        Ok(r) => r,
        Err(()) => return ProbeStatus::Unreachable,
    };
    let models_status = models_resp.status().as_u16();
    if !(200..300).contains(&models_status) {
        return ProbeStatus::HttpError {
            status: models_status,
        };
    }
    let body = match models_resp.body_mut().read_to_string() {
        Ok(s) => s,
        Err(_) => return ProbeStatus::Unreachable,
    };
    if !is_openai_models_shape(&body) {
        // Answering but not an OpenAI-compatible models payload is treated as
        // unreachable-for-our-purposes.
        return ProbeStatus::Unreachable;
    }
    let Some(models) = parse_model_ids(&body) else {
        return ProbeStatus::Unreachable;
    };
    ProbeStatus::Ok { models }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::Zone;

    fn decl(endpoint: &str) -> RuntimeDecl {
        RuntimeDecl {
            id: "t".to_string(),
            title: "T".to_string(),
            backend: "llama.cpp".to_string(),
            zone: Zone::Private,
            endpoint: endpoint.to_string(),
            models_path: "/v1/models".to_string(),
            health_path: "/health".to_string(),
            timeout_secs: 5,
            tools: false,
            output: "text".to_string(),
            note: String::new(),
            weights_id: None,
        }
    }

    #[test]
    fn same_host_accepts_relative_and_same_origin() {
        assert!(same_host("http://127.0.0.1:8080/health", "/v1/models"));
        assert!(same_host(
            "http://127.0.0.1:8080/health",
            "http://127.0.0.1:8080/other"
        ));
        assert!(!same_host(
            "http://127.0.0.1:8080/health",
            "http://127.0.0.1:9090/other"
        ));
        assert!(!same_host(
            "http://127.0.0.1:8080/health",
            "//127.0.0.1:9090/other"
        ));
    }

    #[test]
    fn same_host_rejects_scheme_downgrade() {
        assert!(!same_host(
            "https://127.0.0.1:8080/health",
            "http://127.0.0.1:8080/other"
        ));
        assert!(!same_host(
            "http://127.0.0.1:8080/health",
            "https://127.0.0.1:8080/other"
        ));
    }

    #[test]
    fn placeholder_is_undeclared_without_network() {
        let d = decl("to be declared");
        assert_eq!(probe(&d, Duration::from_secs(1)), ProbeStatus::Undeclared);
    }

    #[test]
    fn socket_with_no_listener_is_unreachable() {
        let d = decl("/nonexistent/cair.sock");
        assert_eq!(probe(&d, Duration::from_secs(1)), ProbeStatus::Unreachable);
    }

    #[test]
    fn parses_and_normalises_model_ids() {
        let body = r#"{"object":"list","data":[{"id":"m2","x":1},{"id":"m1"},{"id":"m1"}]}"#;
        assert!(is_openai_models_shape(body));
        assert_eq!(
            parse_model_ids(body).unwrap(),
            vec!["m1".to_string(), "m2".to_string()]
        );
    }

    #[test]
    fn rejects_non_openai_models_shape() {
        assert!(!is_openai_models_shape(r#"{"nope":true}"#));
        assert!(!is_openai_models_shape(r#"{"data":[{"noid":"x"}]}"#));
        assert!(!is_openai_models_shape("not json"));
    }
}
