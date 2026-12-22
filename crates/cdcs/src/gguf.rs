//! T-Decision models as GGUF files, run by chws/cggf (llama.cpp).
//!
//! [`open`] checks the model file against its checksum, the letters and the
//! chosen device against recorded numbers, and only then answers. Nothing is
//! fetched here: fetch a model's [`Model::pack`] with [`chws::Store::fetch`]
//! once, the one step that uses the network.

use crate::tdecision::{PromptEncoder, TDecision, letter_ids, prompt};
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
    pub pack: Pack,
    /// The model file in the pack.
    pub file: &'static str,
    /// The longest prompt it has been run with.
    pub max_tokens: usize,
    /// The log-probabilities of `A` and `B` for [`CANARY`] on the processor.
    canary: [f32; 2],
}

/// The state and yes/no question every device is tried on.
pub const CANARY: [&str; 2] = [
    "The parcel arrived broken and I want my money back.",
    "Is this a complaint?",
];

/// The most a canary log-probability may differ from `llama-server` of
/// llama.cpp b13558 on a processor: int8 kernels differ between processors.
const CANARY_BAR: f32 = 0.5;

/// t-tech/T-Decision-1-0.8B (Apache-2.0), int8 weights, 1.3 GB.
pub static T_DECISION_0_8B: Model = Model {
    id: "t-decision-1-0.8b-q8",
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
) -> Result<(TDecision, Selection), Error> {
    let fail = |e: chws::StoreError| Error::Backend(e.to_string());
    store.verify(&model.pack).map_err(fail)?;
    let file = store.locate(&model.pack).map_err(fail)?.join(model.file);
    let encoder = Vocab(Mutex::new(GgufVocab::open(&file).map_err(Error::Backend)?));
    let letters = letter_ids(&encoder)?;
    let ids = prompt(&encoder, CANARY[0], &Question::yes_no(CANARY[1]));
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
    let decider = TDecision {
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
