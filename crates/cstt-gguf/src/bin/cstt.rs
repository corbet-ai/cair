// SPDX-License-Identifier: LGPL-3.0-only WITH LGPL-3.0-linking-exception
// Copyright 2026 Julian Y. Richard Corbet

//! `cstt`: a recording in, what was said out: as text, as subtitles, or as JSON
//! with the time of every word. The package's README describes the forms.

use chws::{DeviceRequest, Store};
use cstt::{Error, SpeechModel, Transcript};
use cstt_gguf::{Declared, Gguf, MODELS, candidates, sound};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: cstt --list
       cstt --model ID [--models DIR] [--fetch] [--device auto] [--threads N]
            [--language de] [--to text|vtt|json] RECORDING
       cstt --help | --version | --licences";

/// The licences of what is compiled in, word for word, as they ask for.
const LICENCES: &str = include_str!("../../LICENCES-THIRD-PARTY.txt");

/// What to do.
enum Order {
    Print(String),
    Transcribe(Box<Job>),
}

struct Job {
    model: &'static Declared,
    store: Store,
    fetch: bool,
    device: DeviceRequest,
    threads: usize,
    language: Option<String>,
    form: Form,
    recording: PathBuf,
}

#[derive(Clone, Copy)]
enum Form {
    Text,
    Vtt,
    Json,
}

fn order(mut args: impl Iterator<Item = OsString>) -> Result<Order, String> {
    let (mut name, mut models, mut fetch, mut recording) = (None, None, false, None);
    let (mut device, mut threads, mut language) = (DeviceRequest::Auto, 0, None);
    let mut form = Form::Text;
    while let Some(arg) = args.next() {
        let flag = arg.to_string_lossy().into_owned();
        let mut value = || args.next().ok_or(format!("{flag} needs a value\n{USAGE}"));
        let mut text = || {
            value()?
                .into_string()
                .map_err(|_| format!("{flag}: not text"))
        };
        match flag.as_str() {
            "--help" | "-h" => return Ok(Order::Print(format!("{USAGE}\n"))),
            "--version" | "-V" => {
                let version = concat!("cstt ", env!("CARGO_PKG_VERSION"), "\n");
                return Ok(Order::Print(version.to_owned()));
            }
            "--licences" => return Ok(Order::Print(LICENCES.to_owned())),
            "--list" => {
                let line =
                    |m: &&Declared| format!("{}\t{} bytes\t{}\n", m.id, m.pack.size(), m.revision);
                return Ok(Order::Print(MODELS.iter().map(line).collect()));
            }
            "--model" => name = Some(text()?),
            "--models" => models = Some(value()?),
            "--fetch" => fetch = true,
            "--device" => device = text()?.parse().map_err(|e| format!("{e}"))?,
            "--threads" => threads = text()?.parse().map_err(|e| format!("--threads: {e}"))?,
            "--language" => language = Some(text()?),
            "--to" => {
                form = match text()?.as_str() {
                    "text" => Form::Text,
                    "vtt" => Form::Vtt,
                    "json" => Form::Json,
                    other => return Err(format!("--to knows text, vtt and json, not {other}")),
                }
            }
            _ if flag.starts_with('-') && flag.len() > 1 => {
                return Err(format!("unknown argument {flag}\n{USAGE}"));
            }
            _ if recording.is_some() => {
                return Err(format!("one recording at a time; {flag} is a second one"));
            }
            _ => recording = Some(PathBuf::from(arg)),
        }
    }
    let name = name.ok_or(format!("--model is needed\n{USAGE}"))?;
    let model = MODELS.into_iter().find(|m| m.id == name).ok_or_else(|| {
        let known: Vec<&str> = MODELS.iter().map(|m| m.id).collect();
        format!("no model {name:?}; this program has {}", known.join(", "))
    })?;
    let store = match models {
        Some(dir) => Store::at(dir),
        None => Store::for_app("cstt", &["CSTT_CACHE"]),
    };
    Ok(Order::Transcribe(Box::new(Job {
        model,
        store,
        fetch,
        device,
        threads,
        language,
        form,
        recording: recording.ok_or(format!("no recording is named\n{USAGE}"))?,
    })))
}

/// The transcript, and the name of the device that made it.
fn transcribe(job: &Job, file: &Path, pcm: &[f32]) -> Result<(Transcript, String), String> {
    let devices = candidates(job.device).map_err(|e| e.to_string())?;
    let mut failed = Vec::new();
    for device in devices {
        let model = Gguf::open(job.model.id, file, &device, job.threads);
        let name = device.description;
        match model.and_then(|m| m.transcribe(pcm, job.language.as_deref())) {
            Ok(heard) => return Ok((heard, name)),
            // The next one may have the room, or a driver that works.
            Err(Error::Device(why)) => {
                note(&format!("{name} cannot do it: {why}"));
                failed.push(name);
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Err(format!(
        "nothing is left to try after {}",
        failed.join(", ")
    ))
}

fn json(job: &Job, heard: &Transcript, device: &str, millis: u64) -> String {
    let words = heard
        .words
        .iter()
        .map(|w| serde_json::json!({"text": w.text, "start_ms": w.start_ms, "end_ms": w.end_ms}));
    let all = serde_json::json!({
        "schema": 1,
        "model": job.model.id,
        "revision": job.model.revision,
        "device": device,
        "language": heard.language,
        "duration_ms": millis,
        "incomplete": heard.incomplete,
        "text": heard.text,
        "words": words.collect::<Vec<_>>(),
    });
    format!("{all}\n")
}

fn say(line: &str) {
    eprintln!("cstt: {line}");
}

/// About a transcript that is there all the same. A caller finds these lines by their first word;
/// `cai job` hands them on to whoever ordered the transcript.
fn note(line: &str) {
    eprintln!("note: {line}");
}

/// What the engine reports goes to standard error, from a warning upwards.
struct Warnings;

impl log::Log for Warnings {
    fn enabled(&self, of: &log::Metadata) -> bool {
        of.level() <= log::Level::Warn
    }
    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            say(&record.args().to_string());
        }
    }
    fn flush(&self) {}
}

/// A release compiles the engine for x86-64-v3 and sets `CSTT_CPU_LEVEL` to say
/// so. An older processor is refused before any of that code runs.
fn check_processor() -> Result<(), String> {
    if option_env!("CSTT_CPU_LEVEL") == Some("x86-64-v3") {
        let missing = chws::probe::lacks_x86_64_v3();
        if !missing.is_empty() {
            return Err(format!(
                "this processor is too old: this build needs x86-64-v3, and it lacks {}",
                missing.join(", ")
            ));
        }
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let out = match order(std::env::args_os().skip(1))? {
        Order::Print(text) => text,
        Order::Transcribe(job) => {
            check_processor()?;
            if log::set_logger(&Warnings).is_ok() {
                log::set_max_level(log::LevelFilter::Warn);
                transcribe_cpp::init_logging();
            }
            if job.fetch {
                job.store
                    .fetch(&job.model.pack)
                    .map_err(|e| e.to_string())?;
            }
            // Both are looked at before the model is loaded, which takes a while.
            let file = job.model.file(&job.store).map_err(|e| e.to_string())?;
            let pcm = sound::read(&job.recording).map_err(|e| e.to_string())?;
            let millis = pcm.len() as u64 * 1_000 / u64::from(cstt::SAMPLE_RATE);
            let (heard, device) = transcribe(&job, &file, &pcm)?;
            if heard.incomplete {
                note("the model got lost in a part of the recording: the text may be wrong there");
            }
            match job.form {
                Form::Text => format!("{}\n", cstt::paragraphs(&heard)),
                Form::Vtt => cstt::web_vtt(&cstt::cues(&heard)),
                Form::Json => json(&job, &heard, &device, millis),
            }
        }
    };
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(out.as_bytes())
        .and_then(|()| stdout.flush())
        .map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            say(&why);
            ExitCode::from(2)
        }
    }
}
