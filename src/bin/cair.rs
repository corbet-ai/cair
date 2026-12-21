use anyhow::{Context, Result, bail};
use cair::runtime::{is_declared, load_catalog, validate, validate_allowing_undeclared};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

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
    },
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
        }) => {
            let catalog =
                load_catalog(&dir).with_context(|| format!("checking `{}`", dir.display()))?;
            let mut failed = false;
            for d in &catalog.runtimes {
                if allow_undeclared {
                    validate_allowing_undeclared(d).with_context(|| {
                        format!("invalid runtime `{}` in `{}`", d.id, dir.display())
                    })?;
                } else {
                    validate(d).with_context(|| {
                        format!("invalid runtime `{}` in `{}`", d.id, dir.display())
                    })?;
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
