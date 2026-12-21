use anyhow::{Context, Result, bail};
use cair::probe::{ProbeStatus, probe};
use cair::runtime::{check_weights, is_declared, load_catalog, validate_allowing_undeclared};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "cair",
    version,
    about = "cair: runtimes — where a local or remote model runtime runs, declared as data"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Print the version.
    Version,
    /// List the runtime declarations in a directory (read-only).
    Runtimes {
        /// Directory holding runtime declaration files.
        #[arg(long)]
        dir: PathBuf,
        /// Print a JSON array instead of tab-separated lines.
        #[arg(long)]
        json: bool,
    },
    /// Validate the runtime declarations in a directory (read-only).
    ///
    /// Without --allow-undeclared, a declaration whose endpoint is still
    /// "to be declared" is reported as `undeclared: <id>` and the command
    /// exits non-zero. With --allow-undeclared such declarations pass.
    Check {
        /// Directory holding runtime declaration files.
        #[arg(long)]
        dir: PathBuf,
        /// Print a JSON object instead of the plain-text summary.
        #[arg(long)]
        json: bool,
        /// Accept declarations whose endpoint is not declared yet.
        #[arg(long)]
        allow_undeclared: bool,
        /// Weight store (as `caiw --store`) to check each `weights_id` against.
        #[arg(long)]
        store: Option<PathBuf>,
    },
    /// Probe declared runtimes for health and listed models (read-only).
    ///
    /// The probe is read-only, sends no credential, and an unreachable or
    /// undeclared runtime is never reported as available. Exit 0 only when
    /// every probed runtime answers OK.
    Probe {
        /// Directory holding runtime declaration files.
        #[arg(long)]
        dir: PathBuf,
        /// Probe only this runtime id (default: every runtime in the catalog).
        #[arg(long)]
        runtime: Option<String>,
        /// Request timeout in seconds (defaults to each declaration's timeout_secs).
        #[arg(long)]
        timeout_secs: Option<u64>,
        /// Print a JSON array instead of tab-separated lines.
        #[arg(long)]
        json: bool,
    },
}

fn probe_status_kind(status: &ProbeStatus) -> String {
    match status {
        ProbeStatus::Undeclared => "undeclared".to_string(),
        ProbeStatus::Unreachable => "unreachable".to_string(),
        ProbeStatus::HttpError { status } => format!("http-{status}"),
        ProbeStatus::Ok { models } => format!("ok: {} model(s)", models.len()),
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Version) => println!("cair {}", cair::VERSION),
        Some(Command::Runtimes { dir, json }) => {
            let catalog = load_catalog(&dir)?;
            if json {
                let items: Vec<serde_json::Value> = catalog
                    .runtimes
                    .iter()
                    .map(|d| {
                        serde_json::json!({
                            "id": d.id,
                            "backend": d.backend,
                            "zone": d.zone.as_str(),
                            "endpoint": d.endpoint,
                            "declared": is_declared(d),
                            "tools": d.tools,
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&items)?);
            } else {
                for d in &catalog.runtimes {
                    let state = if is_declared(d) {
                        "declared"
                    } else {
                        "undeclared"
                    };
                    println!("{}\t{}\t{}\t{}", d.id, d.backend, d.endpoint, state);
                }
            }
        }
        Some(Command::Check {
            dir,
            json,
            allow_undeclared,
            store,
        }) => {
            let catalog =
                load_catalog(&dir).with_context(|| format!("checking `{}`", dir.display()))?;
            let mut failed = false;
            for d in &catalog.runtimes {
                validate_allowing_undeclared(d).with_context(|| {
                    format!("invalid runtime `{}` in `{}`", d.id, dir.display())
                })?;
                match &store {
                    Some(store) => check_weights(d, store)?,
                    None if d.weights_id.is_some() => {
                        eprintln!("weights not checked (no --store): {}", d.id);
                    }
                    None => {}
                }
                if !is_declared(d) {
                    if allow_undeclared {
                        eprintln!("undeclared: {}", d.id);
                    } else {
                        println!("undeclared: {}", d.id);
                        failed = true;
                    }
                }
            }
            if failed {
                bail!("runtime declarations are undeclared; pass --allow-undeclared to accept");
            }
            if json {
                println!(
                    "{}",
                    serde_json::json!({ "runtimes": catalog.runtimes.len() })
                );
            } else {
                println!("ok: {} runtime(s)", catalog.runtimes.len());
            }
        }
        Some(Command::Probe {
            dir,
            runtime,
            timeout_secs,
            json,
        }) => {
            let catalog = load_catalog(&dir)?;
            let targets: Vec<_> = if let Some(ref id) = runtime {
                let Some(decl) = catalog.runtimes.iter().find(|d| d.id == *id) else {
                    bail!("unknown runtime id `{id}`");
                };
                vec![decl.clone()]
            } else {
                catalog.runtimes.clone()
            };

            let mut results: Vec<serde_json::Value> = Vec::new();
            let mut all_ok = true;
            for decl in &targets {
                let timeout = Duration::from_secs(timeout_secs.unwrap_or(decl.timeout_secs));
                let status = probe(decl, timeout);
                let ok = matches!(status, ProbeStatus::Ok { .. });
                if !ok {
                    all_ok = false;
                }
                if json {
                    results.push(serde_json::json!({
                        "id": decl.id,
                        "status": status,
                    }));
                } else {
                    println!("{}\t{}", decl.id, probe_status_kind(&status));
                }
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&results)?);
            }
            if !all_ok {
                bail!("one or more runtimes are not available");
            }
        }
        None => {
            // No subcommand: print the version line like `--version`.
            println!("cair {}", cair::VERSION);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}
