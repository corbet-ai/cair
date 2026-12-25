//! Entailment models as ONNX files, run by chws/cnnx.
//!
//! [`open`] checks the model files against their checksums, the tokenizer and
//! the chosen device against recorded numbers, and only then answers. Nothing
//! is fetched here: fetch a model's [`Model::pack`] with
//! [`chws::Store::fetch`] once, the one step that uses the network.

use crate::Error;
use crate::nli::{Head, Nli, PairEncoder, hypothesis};
use chws::conformance::{Case, Tolerance, check_session};
use chws::select::{SelectOptions, select_with};
use chws::{
    DeviceRequest, FileSpec, OpenOptions, Pack, Platform, Selection, Session, Store, Tensor,
};
use std::path::Path;

pub use chws::device::AutoPolicy;

/// A model this crate knows how to run.
#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub id: &'static str,
    /// The revision the files are pinned to.
    pub revision: &'static str,
    pub pack: Pack,
    /// The model file in the pack.
    pub file: &'static str,
    pub head: Head,
    /// The longest pair, in tokens, the model was trained for.
    pub max_tokens: usize,
    /// The recorded answer to [`CANARY`] on the processor.
    canary: &'static Recorded,
}

/// Token ids and logits of the canary pairs.
#[derive(Debug)]
struct Recorded {
    ids: [&'static [i64]; 2],
    logits: [[f32; 2]; 2],
    /// The most a logit may differ.
    max_abs: f32,
}

const RECORDED_FP32: Recorded = Recorded {
    ids: [
        &[
            2, 714, 33802, 11987, 10127, 578, 590, 1938, 970, 3370, 1355, 235265, 1, 714, 3448,
            577, 573, 2872, 777, 2437, 736, 476, 19437, 18016, 603, 777, 3276, 6036, 1,
        ],
        &[
            2, 5991, 40008, 5104, 13246, 84153, 28457, 2918, 235265, 1, 714, 3448, 577, 573, 2872,
            777, 235325, 19408, 20559, 875, 18016, 603, 777, 4172, 70903, 6036, 1,
        ],
    ],
    logits: [[2.643_879, -1.156_896], [2.189_561, -0.492_130]],
    max_abs: 0.02,
};

/// int8 kernels differ between processors, so the bar is wider.
const RECORDED_Q8: Recorded = Recorded {
    ids: [
        &[
            2, 714, 33802, 11987, 10127, 578, 590, 1938, 970, 3370, 1355, 235265, 1, 714, 3448,
            577, 573, 2872, 777, 2437, 736, 476, 19437, 18016, 603, 777, 3276, 6036, 1,
        ],
        &[
            2, 5991, 40008, 5104, 13246, 84153, 28457, 2918, 235265, 1, 714, 3448, 577, 573, 2872,
            777, 235325, 19408, 20559, 875, 18016, 603, 777, 4172, 70903, 6036, 1,
        ],
    ],
    logits: [[2.643_273, -1.160_365], [2.197_758, -0.492_805]],
    max_abs: 0.5,
};

/// The pairs every device is tried on: state, question, meaning.
pub const CANARY: [[&str; 3]; 2] = [
    [
        "The parcel arrived broken and I want my money back.",
        "Is this a complaint?",
        "yes",
    ],
    [
        "Der Zug nach Bern fällt heute aus.",
        "Worum geht es?",
        "das Wetter",
    ],
];

const HORIZON_SMALL: &str = "https://huggingface.co/Horizon-Labs/multilingual-zeroshot-small/resolve/17af5f8a728d101ce33a9bffad227b0cd005e95e/";

const TOKENIZER: FileSpec = FileSpec {
    name: "tokenizer.json",
    url_path: "tokenizer.json",
    sha256: "aebee76d0312011b0d73b08a255d4d11d25c83e9639324870c7b916ea102e13e",
    size: 34_363_287,
};

/// Horizon-Labs/multilingual-zeroshot-small (Apache-2.0, a 151M ModernBERT
/// trained for this entailment form), full precision, 563 MB.
pub static HORIZON_SMALL_FP32: Model = Model {
    id: "horizon-multilingual-zeroshot-small-fp32",
    revision: "17af5f8a728d101ce33a9bffad227b0cd005e95e",
    pack: Pack {
        id: "horizon-multilingual-zeroshot-small-fp32",
        base_url: HORIZON_SMALL,
        files: &[
            TOKENIZER,
            FileSpec {
                name: "model.onnx",
                url_path: "onnx/model.onnx",
                sha256: "d1301300fb05eaf164805cccb846b9fe131637d9040e456bfc35e2babdb34b4e",
                size: 563_101_474,
            },
        ],
        licence: "Apache-2.0",
    },
    file: "model.onnx",
    head: Head {
        entailment: 1,
        labels: 2,
    },
    max_tokens: 1024,
    canary: &RECORDED_FP32,
};

/// The same model with int8 weights, 268 MB: smaller, and not the same numbers.
pub static HORIZON_SMALL_Q8: Model = Model {
    id: "horizon-multilingual-zeroshot-small-q8",
    revision: "17af5f8a728d101ce33a9bffad227b0cd005e95e",
    pack: Pack {
        id: "horizon-multilingual-zeroshot-small-q8",
        base_url: HORIZON_SMALL,
        files: &[
            TOKENIZER,
            FileSpec {
                name: "model_quantized.onnx",
                url_path: "onnx/model_quantized.onnx",
                sha256: "0ac394942a086fb1c02beb0fde0357bf7f3bd739ca07af7fa6c9fa11c9c05512",
                size: 268_409_234,
            },
        ],
        licence: "Apache-2.0",
    },
    file: "model_quantized.onnx",
    head: Head {
        entailment: 1,
        labels: 2,
    },
    max_tokens: 1024,
    canary: &RECORDED_Q8,
};

/// The Hugging Face tokenizer of a model, with its own cutting switched off.
pub struct HfEncoder {
    tokenizer: tokenizers::Tokenizer,
    pad_id: i64,
}

impl HfEncoder {
    pub fn from_file(path: &Path) -> Result<HfEncoder, String> {
        let fail = |e: tokenizers::Error| format!("{}: {e}", path.display());
        let mut tokenizer = tokenizers::Tokenizer::from_file(path).map_err(fail)?;
        // A tokenizer file may say how to cut a long input. Cutting here would
        // answer about part of the state, so it is switched off; the length is
        // checked by the caller.
        tokenizer.with_truncation(None).map_err(fail)?;
        tokenizer.with_padding(None);
        let pad_id = i64::from(tokenizer.token_to_id("<pad>").unwrap_or(0));
        Ok(HfEncoder { tokenizer, pad_id })
    }
}

impl PairEncoder for HfEncoder {
    fn encode(&self, premise: &str, hypothesis: &str) -> Result<Vec<i64>, String> {
        let e = self
            .tokenizer
            .encode((premise, hypothesis), true)
            .map_err(|e| e.to_string())?;
        if !e.get_overflowing().is_empty() {
            return Err("the tokenizer cut the input".into());
        }
        Ok(e.get_ids().iter().map(|&i| i64::from(i)).collect())
    }

    fn pad_id(&self) -> i64 {
        self.pad_id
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

/// The canary pairs as token ids, checked against the recorded ones.
fn canary_ids(model: &Model, encoder: &dyn PairEncoder) -> Result<Vec<Vec<i64>>, Error> {
    let mut rows = Vec::new();
    for ([state, question, meaning], want) in CANARY.iter().zip(model.canary.ids) {
        let ids = encoder
            .encode(state, &hypothesis(question, meaning))
            .map_err(Error::Backend)?;
        if ids != want {
            return Err(Error::Backend(format!(
                "{}: the tokenizer gives other ids than recorded for {state:?}: {ids:?}",
                model.id
            )));
        }
        rows.push(ids);
    }
    Ok(rows)
}

/// One case per canary pair: its ids in, the recorded logits out.
fn canary_cases(recorded: &Recorded, rows: &[Vec<i64>]) -> Result<Vec<Case>, Error> {
    let bad = |e: chws::tensor::ShapeError| Error::Backend(e.to_string());
    rows.iter()
        .zip(recorded.logits)
        .enumerate()
        .map(|(n, (ids, logits))| {
            let shape = vec![1, ids.len()];
            Ok(Case {
                name: format!("pair {n}"),
                inputs: vec![
                    (
                        "input_ids".into(),
                        Tensor::i64(shape.clone(), ids.clone()).map_err(bad)?,
                    ),
                    (
                        "attention_mask".into(),
                        Tensor::i64(shape, vec![1; ids.len()]).map_err(bad)?,
                    ),
                ],
                outputs: vec!["logits".into()],
                expected: vec![(
                    "logits".into(),
                    Tensor::f32(vec![1, 2], logits.to_vec()).map_err(bad)?,
                )],
            })
        })
        .collect()
}

/// Open `model` from `store`. The second value says which device was chosen
/// and why the others were not.
///
/// `auto` tries the processor first: these models are small.
pub fn open(model: &Model, store: &Store, options: &Options) -> Result<(Nli, Selection), Error> {
    let fail = |e: chws::StoreError| Error::Backend(e.to_string());
    store.verify(&model.pack).map_err(fail)?;
    let dir = store.locate(&model.pack).map_err(fail)?;
    let encoder = HfEncoder::from_file(&dir.join("tokenizer.json")).map_err(Error::Backend)?;
    let cases = canary_cases(model.canary, &canary_ids(model, &encoder)?)?;
    let tolerance = Tolerance {
        min_cosine: 0.99,
        max_abs: Some(model.canary.max_abs),
    };
    let verify = |s: &dyn Session| check_session(s, &cases, tolerance);
    let (session, selection) = select_with(
        options.device,
        Platform::current(),
        &cnnx::Cnnx::new(),
        &dir.join(model.file),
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
    let nli = Nli {
        session,
        encoder: Box::new(encoder),
        head: model.head,
        max_tokens: model.max_tokens,
        model: model.id.into(),
        backend: "cnnx".into(),
        device,
    };
    Ok((nli, selection))
}

#[cfg(test)]
mod tests;
