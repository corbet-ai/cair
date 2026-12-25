//! Models that answer with an option letter, as GGUF files run by chws/cggf
//! (llama.cpp).
//!
//! [`open`] checks the model file against its checksum, the letters and the
//! chosen device against recorded numbers, and only then answers. Nothing is
//! fetched here: fetch a model's [`Model::pack`] with [`chws::Store::fetch`]
//! once, the one step that uses the network.

use crate::letter::{Format, LetterModel, PromptEncoder, letter_ids};
use crate::{Error, Question};
use cggf::{Cggf, GgufVocab};
use chws::conformance::{Case, Tolerance, check_session};
use chws::select::{SelectOptions, select_with};
use chws::{
    DeviceRequest, FileSpec, OpenOptions, Pack, Platform, Selection, Session, Store, Tensor,
};
use std::sync::Mutex;

pub use chws::device::AutoPolicy;

/// A model this crate knows how to run.
#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub id: &'static str,
    /// The revision the files are pinned to.
    pub revision: &'static str,
    /// How it is asked.
    pub format: Format,
    pub pack: Pack,
    /// The model file in the pack.
    pub file: &'static str,
    /// The longest prompt it has been run with.
    pub max_tokens: usize,
    /// The log-probabilities of `A` and `B` for [`CANARY`] on the processor.
    /// For T-Decision they are those of `llama-server`; it gives none for the
    /// other models (no completions), so theirs are this engine's, with a
    /// probability of yes that equals `llama-server`'s `/v1/systemone`.
    canary: [f32; 2],
}

/// The state and yes/no question every device is tried on.
pub const CANARY: [&str; 2] = [
    "The parcel arrived broken and I want my money back.",
    "Is this a complaint?",
];

/// The most a canary log-probability may differ from the recorded one: int8
/// kernels differ between processors.
const CANARY_BAR: f32 = 0.5;

/// t-tech/T-Decision-1-0.8B (Apache-2.0), int8 weights, 1.3 GB.
pub static T_DECISION_0_8B: Model = Model {
    id: "t-decision-1-0.8b-q8",
    revision: "03bbed48a65b0df9afcba4e767935ca888fa46e3",
    format: Format::TDecision,
    pack: Pack {
        id: "t-decision-1-0.8b-q8",
        base_url: "https://huggingface.co/t-tech/T-Decision-1-0.8B-GGUF/resolve/03bbed48a65b0df9afcba4e767935ca888fa46e3/",
        files: &[FileSpec {
            name: "T-Decision-1-0.8B-Q8_0.gguf",
            url_path: "T-Decision-1-0.8B-Q8_0.gguf",
            sha256: "dc36521c6b8964562f2f432dfa28b34717e78c63a647e784f518e35333ee4ebe",
            size: 1_320_400_576,
        }],
        licence: "Apache-2.0",
    },
    file: "T-Decision-1-0.8B-Q8_0.gguf",
    max_tokens: 4096,
    canary: [-10.020_563, -6.640_493],
};

/// h2oai/h2o-lightning-4b (Apache-2.0), int8 weights, 4.5 GB.
pub static H2O_LIGHTNING_4B: Model = Model {
    id: "h2o-lightning-4b-q8",
    revision: "7b02f9d44f34355cdcc7388704154f546aa5dedd",
    format: Format::H2oLightning,
    pack: Pack {
        id: "h2o-lightning-4b-q8",
        base_url: "https://huggingface.co/h2oai/h2o-lightning-4b-gguf/resolve/7b02f9d44f34355cdcc7388704154f546aa5dedd/",
        files: &[FileSpec {
            name: "h2o-lightning-4b-Q8_0.gguf",
            url_path: "h2o-lightning-4b-Q8_0.gguf",
            sha256: "0bca1f27fd7efd3b74f902d97bb50e3ccbf4e1a41df09a283a65abba4978df54",
            size: 4_482_407_744,
        }],
        licence: "Apache-2.0",
    },
    file: "h2o-lightning-4b-Q8_0.gguf",
    max_tokens: 8192,
    canary: [-2.813_706, -4.893_313],
};

/// nvidia's Nemotron 3.5 Decision 8B (OpenMDW-1.1), int8 weights, 9 GB, as
/// converted to GGUF by `dbirks` on Hugging Face, not by NVIDIA.
pub static NEMOTRON_3_5_DECISION_8B: Model = Model {
    id: "nemotron-3.5-decision-8b-q8",
    revision: "3a8af44e3716e3bf0ee0fc62e019b4cb4a4dab67",
    format: Format::Nemotron,
    pack: Pack {
        id: "nemotron-3.5-decision-8b-q8",
        base_url: "https://huggingface.co/dbirks/NVIDIA-Nemotron-3.5-Decision-8B-GGUF/resolve/3a8af44e3716e3bf0ee0fc62e019b4cb4a4dab67/",
        files: &[FileSpec {
            name: "NVIDIA-Nemotron-3.5-Decision-8B-Q8_0.gguf",
            url_path: "NVIDIA-Nemotron-3.5-Decision-8B-Q8_0.gguf",
            sha256: "fb6abf6cfa38b364c35c4ed1ef931d01cbc45c50d3c7823ac87d8d0fbfb6e4a7",
            size: 9_028_874_112,
        }],
        licence: "OpenMDW-1.1",
    },
    file: "NVIDIA-Nemotron-3.5-Decision-8B-Q8_0.gguf",
    max_tokens: 8192,
    canary: [-4.765_996_5, -1.286_004_4],
};

/// Every model of this module.
pub static MODELS: [&Model; 3] = [
    &T_DECISION_0_8B,
    &H2O_LIGHTNING_4B,
    &NEMOTRON_3_5_DECISION_8B,
];

/// The vocabulary of the model file.
struct Vocab(Mutex<GgufVocab>);

impl PromptEncoder for Vocab {
    fn encode(&self, text: &str, markers: bool) -> Vec<i64> {
        // Reading a vocabulary changes nothing, so a poisoned lock is usable.
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .encode(text, markers)
    }
}

/// How to open a model.
#[derive(Clone, Debug)]
pub struct Options {
    pub device: DeviceRequest,
    /// CPU threads of the runtime (0 lets it decide).
    pub threads: usize,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            device: DeviceRequest::Auto,
            threads: 0,
        }
    }
}

/// Open `model` from `store`. The second value says which device was chosen
/// and why the others were not.
///
/// `auto` tries the processor first; a GPU is used when named.
pub fn open(
    model: &Model,
    store: &Store,
    options: &Options,
) -> Result<(LetterModel, Selection), Error> {
    let fail = |e: chws::StoreError| Error::Backend(e.to_string());
    store.verify(&model.pack).map_err(fail)?;
    let file = store.locate(&model.pack).map_err(fail)?.join(model.file);
    let encoder = Vocab(Mutex::new(GgufVocab::open(&file).map_err(Error::Backend)?));
    let letters = letter_ids(&encoder)?;
    if model.format == Format::Nemotron && encoder.encode(crate::nemotron::ANSWER, true).len() != 1
    {
        return Err(Error::Backend(format!(
            "{} is not one token of this file",
            crate::nemotron::ANSWER
        )));
    }
    let ids = model
        .format
        .prompt(&encoder, CANARY[0], &Question::yes_no(CANARY[1]));
    let case = canary_case(model, ids, &letters[..2])?;
    let tolerance = Tolerance {
        min_cosine: 0.99,
        max_abs: Some(CANARY_BAR),
    };
    let verify = |s: &dyn Session| check_session(s, std::slice::from_ref(&case), tolerance);
    let (session, selection) = select_with(
        options.device,
        Platform::current(),
        &Cggf::new(),
        &file,
        &OpenOptions {
            threads: options.threads,
            profile: None,
        },
        &SelectOptions {
            auto: AutoPolicy::CpuFirst,
        },
        &verify,
    )
    .map_err(|s| Error::Backend(s.why()))?;
    let device = selection
        .chosen
        .map(|a| a.to_string())
        .ok_or_else(|| Error::Backend(selection.why()))?;
    let decider = LetterModel {
        format: model.format,
        session,
        encoder: Box::new(encoder),
        letters,
        max_tokens: model.max_tokens,
        model: model.id.into(),
        backend: "cggf".into(),
        device,
    };
    Ok((decider, selection))
}

/// The canary prompt in, the recorded scores out.
fn canary_case(model: &Model, ids: Vec<i64>, answers: &[i64]) -> Result<Case, Error> {
    let bad = |e: chws::tensor::ShapeError| Error::Backend(e.to_string());
    let shape = vec![1, ids.len()];
    Ok(Case {
        name: "canary".into(),
        inputs: vec![
            ("input_ids".into(), Tensor::i64(shape, ids).map_err(bad)?),
            (
                "answer_ids".into(),
                Tensor::i64(vec![answers.len()], answers.to_vec()).map_err(bad)?,
            ),
        ],
        outputs: vec!["answer_logprobs".into()],
        expected: vec![(
            "answer_logprobs".into(),
            Tensor::f32(vec![1, 2], model.canary.to_vec()).map_err(bad)?,
        )],
    })
}

#[cfg(test)]
mod tests;
