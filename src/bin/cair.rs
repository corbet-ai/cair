use clap::{Parser, Subcommand};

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
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Version) => println!("cair {}", cair::VERSION),
        None => {
            // No subcommand yet: print help text to stderr is handled by clap for
            // bad usage; running bare prints the version line like --version.
            println!("cair {}", cair::VERSION);
        }
    }
}
