// SPDX-License-Identifier: LGPL-3.0-only WITH LGPL-3.0-linking-exception
// Copyright 2026 Julian Y. Richard Corbet

//! cstt-gguf: whole recordings to text, with the time of every word.
//!
//! `cstt-local` has small models for spoken commands and short utterances. The
//! models here are for what people say to each other: a talk, an interview, a
//! meeting, hours of it. They are GGUF files, run by transcribe.cpp on the
//! graphics card (feature `vulkan`) or on the processor. The engine cuts a long
//! recording at quiet places itself.
//!
//! ```no_run
//! use cstt::SpeechModel;
//! use cstt_gguf::{COHERE_TRANSCRIBE_2, Gguf, candidates, sound};
//!
//! let store = chws::Store::for_app("cstt", &["CSTT_CACHE"]);
//! let file = COHERE_TRANSCRIBE_2.file(&store)?; // fetched before: `store.fetch(..)`
//! let pcm = sound::read("talk.mp3".as_ref())?;
//! let device = &candidates(chws::DeviceRequest::Auto)?[0];
//! let model = Gguf::open(COHERE_TRANSCRIBE_2.id, &file, device, 0)?;
//! let heard = model.transcribe(&pcm, Some("de"))?;
//! println!("{}", cstt::web_vtt(&cstt::cues(&heard)));
//! # Ok::<(), cstt::Error>(())
//! ```
//!
//! The package also has the program `cstt`; its README describes both.

pub mod sound;

use chws::{DeviceRequest, FileSpec, Pack, Store};
use cstt::{Error, Result, Session, SpeechModel, Transcript, Word};
use std::path::{Path, PathBuf};
use transcribe_cpp as engine;

pub use transcribe_cpp::{Device, DeviceType};

/// A model whose file this package knows.
#[derive(Clone, Copy, Debug)]
pub struct Declared {
    pub id: &'static str,
    /// The revision the file is pinned to.
    pub revision: &'static str,
    /// One file.
    pub pack: Pack,
}

impl Declared {
    /// The model's file in `store`, if it was fetched.
    pub fn file(&self, store: &Store) -> Result<PathBuf> {
        let dir = store
            .locate(&self.pack)
            .map_err(|e| Error::NotCached(e.to_string()))?;
        Ok(dir.join(self.pack.files[0].name))
    }
}

/// CohereLabs' Transcribe 2.0 (Apache-2.0), int8 weights: 14 languages, among
/// them German, English, French and Italian. Of 100 German words read aloud it
/// gets about three wrong. It has to be told the language, or it guesses and
/// does not say what it took it for. It does not say how sure it is of a word.
pub static COHERE_TRANSCRIBE_2: Declared = Declared {
    id: "cohere-transcribe-2.0-q8",
    revision: "c5ee570b152bafdede71a08da15a10526d889209",
    pack: Pack {
        id: "cohere-transcribe-2.0-q8",
        base_url: "https://huggingface.co/handy-computer/cohere-transcribe-2.0-gguf/resolve/c5ee570b152bafdede71a08da15a10526d889209/",
        files: &[FileSpec {
            name: "cohere-transcribe-2.0-Q8_0.gguf",
            url_path: "cohere-transcribe-2.0-Q8_0.gguf",
            sha256: "5541edf296d1c2eac72aa299d653ad750dc1161c8986e1a3df560c3f1507d9ca",
            size: 2_352_361_856,
        }],
        licence: "Apache-2.0",
    },
};

/// Every model this package knows.
pub static MODELS: [&Declared; 1] = [&COHERE_TRANSCRIBE_2];

/// What a model needs on a graphics card besides its weights, with room to
/// spare: 0.3 GB were measured with [`COHERE_TRANSCRIBE_2`].
const WORKING_BYTES: u64 = 512 << 20;

/// The devices that may do the work, the best first. For `auto` and `gpu` the
/// processor comes last: it is slow, but it gets there.
pub fn candidates(request: DeviceRequest) -> Result<Vec<Device>> {
    let all = engine::devices();
    let kinds: Vec<_> = all
        .iter()
        .map(|d| (d.kind.as_str(), d.device_type))
        .collect();
    let order = ranked(request, &kinds);
    if order.is_empty() {
        let there: Vec<&str> = kinds.iter().map(|(kind, _)| *kind).collect();
        return Err(Error::Device(format!(
            "nothing here answers to {request}; there is {}",
            there.join(", ")
        )));
    }
    Ok(order.into_iter().map(|i| all[i].clone()).collect())
}

/// The places of the devices that fit the request, the best first.
fn ranked(request: DeviceRequest, all: &[(&str, DeviceType)]) -> Vec<usize> {
    let rank = |(kind, class): (&str, DeviceType)| match (request, class) {
        (DeviceRequest::Only(a), _) => (kind == a.name()).then_some(0),
        (_, DeviceType::Cpu) => Some(2),
        // The engine drives no NPU: who asks for one gets the processor.
        (DeviceRequest::Npu, _) => None,
        (_, DeviceType::Gpu) => Some(0),
        (_, DeviceType::Igpu) => Some(1),
        _ => None,
    };
    let ranks = all.iter().enumerate();
    let mut found: Vec<(u8, usize)> = ranks
        .filter_map(|(i, device)| Some((rank(*device)?, i)))
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, i)| i).collect()
}

/// A speech model, opened on one device. A clone is another handle to the same
/// weights.
#[derive(Clone)]
pub struct Gguf {
    id: String,
    model: engine::Model,
    languages: Vec<String>,
    timestamps: engine::TimestampKind,
    threads: i32,
}

impl Gguf {
    /// Open the model in `file` on `device`. `threads` are those of the
    /// processor; 0 leaves them to the engine, which takes at most eight. More
    /// wait for each other: on a busy machine with 32 cores eight wrote down a
    /// minute in 26 seconds, and 32 were not done after 100.
    /// [`Error::Device`] means that another device may still take it.
    pub fn open(id: &str, file: &Path, device: &Device, threads: usize) -> Result<Gguf> {
        let size = std::fs::metadata(file)
            .map_err(|e| Error::Model(format!("{}: {e}", file.display())))?
            .len();
        // A driver may well take more than is free and push out what other
        // programs have on the card, a game or the desktop itself.
        let free = device.memory_free;
        if device.device_type != DeviceType::Cpu && free > 0 && free < size + WORKING_BYTES {
            return Err(Error::Device(format!(
                "{} GB of its memory are free, and the model needs {}",
                gb(free),
                gb(size + WORKING_BYTES)
            )));
        }
        let options = engine::ModelOptions {
            device: Some(device.clone()),
            ..engine::ModelOptions::default()
        };
        let model = engine::Model::load_with(file, &options).map_err(error)?;
        let can = model.capabilities().map_err(error)?;
        Ok(Gguf {
            id: id.to_owned(),
            languages: can.languages,
            timestamps: match can.max_timestamp_kind {
                engine::TimestampKind::Token => engine::TimestampKind::Word,
                most => most,
            },
            threads: i32::try_from(threads).unwrap_or(i32::MAX),
            model,
        })
    }

    fn run(&self, pcm: &[f32], language: Option<&str>) -> Result<Transcript> {
        let language = known(language, &self.languages, &self.id)?;
        // Less than two hundredths of a second: the engine refuses it, and
        // nobody can have said anything in it.
        if pcm.len() < 320 {
            return Ok(Transcript::default());
        }
        let options = engine::SessionOptions {
            n_threads: self.threads,
            ..engine::SessionOptions::default()
        };
        let mut session = self.model.session_with(&options).map_err(error)?;
        let options = engine::RunOptions {
            language: language.clone(),
            timestamps: self.timestamps,
            ..engine::RunOptions::default()
        };
        let (heard, incomplete) = match session.run(pcm, &options) {
            Ok(heard) => (heard, false),
            // One piece of a long recording had no end, which music or noise
            // can do to a model. The engine went on with the other pieces.
            Err(
                engine::Error::OutputTruncated {
                    partial: Some(heard),
                    ..
                }
                | engine::Error::OutputRepetition {
                    partial: Some(heard),
                    ..
                },
            ) => (*heard, true),
            Err(e) => return Err(error(e)),
        };
        let ms = |t: i64| u64::try_from(t).unwrap_or(0);
        let words = heard.words.into_iter().map(|w| Word {
            text: w.text.trim().to_owned(),
            start_ms: ms(w.t0_ms),
            end_ms: ms(w.t1_ms),
        });
        Ok(Transcript {
            text: heard.text.trim().to_owned(),
            language: heard.language.or(language),
            words: words.collect(),
            incomplete,
            ..Transcript::default()
        })
    }
}

impl SpeechModel for Gguf {
    fn id(&self) -> &str {
        &self.id
    }

    fn languages(&self) -> &[String] {
        &self.languages
    }

    fn session(&self, language: Option<&str>) -> Result<Box<dyn Session>> {
        Ok(Box::new(Utterance {
            model: self.clone(),
            language: known(language, &self.languages, &self.id)?,
            pcm: Vec::new(),
        }))
    }

    /// Without the copy a session makes: a recording of hours is a gigabyte.
    fn transcribe(&self, pcm: &[f32], language: Option<&str>) -> Result<Transcript> {
        self.run(pcm, language)
    }
}

/// The engine wants all of the sound at once, so a session keeps it.
struct Utterance {
    model: Gguf,
    language: Option<String>,
    pcm: Vec<f32>,
}

impl Session for Utterance {
    fn accept(&mut self, pcm: &[f32]) -> Result<()> {
        self.pcm.extend_from_slice(pcm);
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<Transcript> {
        self.model.run(&self.pcm, self.language.as_deref())
    }
}

/// The language as the model names it. `de-CH` is German to it.
fn known(asked: Option<&str>, languages: &[String], id: &str) -> Result<Option<String>> {
    let Some(asked) = asked else { return Ok(None) };
    let short = asked.split(['-', '_']).next().unwrap_or(asked);
    let short = short.to_lowercase();
    if languages.is_empty() || languages.contains(&short) {
        return Ok(Some(short));
    }
    Err(Error::Model(format!(
        "{id} does not know the language {asked:?}, only {}",
        languages.join(", ")
    )))
}

/// Whether the device failed, so that the next one may do it, or the order is
/// one no device can do.
fn error(e: engine::Error) -> Error {
    use engine::Error as E;
    match e {
        E::OutOfMemory(_) | E::Backend(_) | E::Other(_) => Error::Device(e.to_string()),
        _ => Error::Model(e.to_string()),
    }
}

fn gb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1e9)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chws::Accelerator;

    #[test]
    fn a_card_goes_before_a_small_one_and_the_processor_comes_last() {
        let all = [
            ("cpu", DeviceType::Cpu),
            ("vulkan", DeviceType::Igpu),
            ("vulkan", DeviceType::Gpu),
            ("accel", DeviceType::Accel),
        ];
        assert_eq!(ranked(DeviceRequest::Auto, &all), [2, 1, 0]);
        assert_eq!(ranked(DeviceRequest::Gpu, &all), [2, 1, 0]);
        assert_eq!(ranked(DeviceRequest::Npu, &all), [0]);
        let only = |a| ranked(DeviceRequest::Only(a), &all);
        assert_eq!(only(Accelerator::Vulkan), [1, 2]);
        assert_eq!(only(Accelerator::Cpu), [0]);
        assert!(only(Accelerator::Cuda).is_empty());
    }

    #[test]
    fn a_language_of_a_country_is_the_language() {
        let two = ["de".to_owned(), "en".to_owned()];
        let known = |asked| known(asked, &two, "m");
        assert_eq!(known(Some("de-CH")), Ok(Some("de".to_owned())));
        assert_eq!(known(Some("EN")), Ok(Some("en".to_owned())));
        assert_eq!(known(None), Ok(None));
        let why = known(Some("gsw")).unwrap_err().to_string();
        assert!(why.contains("\"gsw\", only de, en"), "{why}");
    }

    #[test]
    fn every_model_has_one_file_from_a_pinned_place() {
        for m in MODELS {
            assert_eq!(m.pack.files.len(), 1, "{}", m.id);
            assert!(m.pack.base_url.contains(m.revision), "{}", m.id);
            assert_eq!(m.id, m.pack.id);
        }
    }

    #[test]
    fn a_model_that_was_not_fetched_is_named() {
        let store = Store::at("/nonexistent");
        let why = COHERE_TRANSCRIBE_2.file(&store).unwrap_err();
        assert!(matches!(why, Error::NotCached(_)), "{why}");
    }
}
