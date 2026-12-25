//! `cdcs`: questions as JSON lines in, probabilities as JSON lines out. The
//! package's README describes the format.

use cdcs::Decider;
use chws::{DeviceRequest, Pack, Store};
use std::process::ExitCode;

const USAGE: &str = "usage: cdcs --list
       cdcs --model ID [--models DIR] [--fetch] [--device auto] [--threads N] < in.jsonl > out.jsonl";

struct Settings {
    device: DeviceRequest,
    threads: usize,
}

type Open = Box<dyn Fn(&Store, &Settings) -> Result<Box<dyn Decider>, String>>;

/// A model the program can run.
struct Declared {
    id: &'static str,
    revision: &'static str,
    pack: &'static Pack,
    open: Open,
}

/// The models of the features this program was built with.
fn declared() -> Vec<Declared> {
    #[allow(unused_mut)]
    let mut all: Vec<Declared> = Vec::new();
    #[cfg(feature = "gguf")]
    for m in cdcs::gguf::MODELS {
        all.push(Declared {
            id: m.id,
            revision: m.revision,
            pack: &m.pack,
            open: Box::new(move |store, s| {
                let options = cdcs::gguf::Options {
                    device: s.device,
                    threads: s.threads,
                };
                let (d, _) = cdcs::gguf::open(m, store, &options).map_err(|e| e.to_string())?;
                Ok(Box::new(d))
            }),
        });
    }
    #[cfg(feature = "onnx")]
    for m in [
        &cdcs::onnx::HORIZON_SMALL_FP32,
        &cdcs::onnx::HORIZON_SMALL_Q8,
    ] {
        all.push(Declared {
            id: m.id,
            revision: m.revision,
            pack: &m.pack,
            open: Box::new(move |store, s| {
                let options = cdcs::onnx::Options {
                    device: s.device,
                    threads: s.threads,
                };
                let (d, _) = cdcs::onnx::open(m, store, &options).map_err(|e| e.to_string())?;
                Ok(Box::new(d))
            }),
        });
    }
    all
}

/// Whether every line was answered.
fn run() -> Result<bool, String> {
    let (mut name, mut dir, mut fetch, mut list) = (None, None, false, false);
    let mut settings = Settings {
        device: DeviceRequest::Auto,
        threads: 0,
    };
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        let a = a.to_string_lossy().into_owned();
        let mut value = || args.next().ok_or(format!("{a} needs a value\n{USAGE}"));
        let mut text = || value()?.into_string().map_err(|_| format!("{a}: not text"));
        match a.as_str() {
            "--model" => name = Some(text()?),
            "--models" => dir = Some(value()?),
            "--device" => settings.device = text()?.parse().map_err(|e| format!("{e}"))?,
            "--threads" => {
                settings.threads = text()?.parse().map_err(|e| format!("--threads: {e}"))?;
            }
            "--fetch" => fetch = true,
            "--list" => list = true,
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(true);
            }
            _ => return Err(format!("unknown argument {a}\n{USAGE}")),
        }
    }
    let mut models = declared();
    if list {
        for m in &models {
            println!("{}\t{} bytes\t{}", m.id, m.pack.size(), m.revision);
        }
        return Ok(true);
    }
    let name = name.ok_or(format!("--model is needed\n{USAGE}"))?;
    let i = models.iter().position(|m| m.id == name).ok_or_else(|| {
        let known: Vec<&str> = models.iter().map(|m| m.id).collect();
        format!("no model {name:?}; this program has {}", known.join(", "))
    })?;
    let model = models.swap_remove(i);
    let store = match dir {
        Some(dir) => Store::at(dir),
        None => Store::for_app("cdcs", &["CDCS_MODEL_CACHE"]),
    };
    if fetch {
        store.fetch(model.pack).map_err(|e| e.to_string())?;
    }
    let decider = (model.open)(&store, &settings)?;
    cdcs::lines::answer(
        decider.as_ref(),
        model.revision,
        std::io::stdin().lock(),
        std::io::stdout().lock(),
    )
    .map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(why) => {
            eprintln!("cdcs: {why}");
            ExitCode::from(2)
        }
    }
}
