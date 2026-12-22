# cdcs

Local decision models, a package of `cair`. A state (text) and a typed
question go in: yes or no, or one of N named options, each with a line that
explains it. One probability per option comes out, with the model, the back end
and the device that answered. The kind of work is `closed-set-decision`.

No training, no text generation. The only network use is fetching the model
files, once, when you ask for it.

```rust,ignore
use cdcs::onnx::{HORIZON_SMALL_FP32, Options, open};
use cdcs::{Choice, Decider, Question};

let store = chws::Store::for_app("cdcs", &["CDCS_MODEL_CACHE"]);
store.fetch(&HORIZON_SMALL_FP32.pack)?;            // the one network step
let (decider, selection) = open(&HORIZON_SMALL_FP32, &store, &Options::default())?;

let question = Question::one_of(
    "Which team should read this?",
    vec![
        Choice::new("billing", "invoices, payments and amounts owed"),
        Choice::new("shipping", "parcels and delivery"),
    ],
);
let decision = decider.decide("Invoice 12 is still unpaid.", &question)?;
```

## Parts

| Part | What | Needs |
|---|---|---|
| `Question`, `Decision`, `Decider` | the interface and types | nothing |
| `conformance::check` | what every back end must pass | nothing |
| `standin::StandIn` | a back end without a model, for tests; its answers mean nothing | nothing |
| `nli::Nli` | decisions with an entailment model behind a `chws::Session` | a session and a tokenizer |
| `onnx` (feature `onnx`) | the model below on ONNX Runtime through `chws`/`cnnx` | ONNX Runtime (fetched at build time), the model files |

A state that does not fit what the model reads at once for the question is
`Error::StateTooLong`. An entailment model reads one option at a time. Nothing is ever cut: the tokenizer file of
the model below says to cut at 1024 tokens, and that is switched off.

Each option of an answer has two numbers. `probability` compares the options
with each other: they sum to 1, so one of them is always the largest, also
when the model supports none. `model_probability` is what the model itself
gave that option before the comparison (entailment for `nli::Nli`), `None`
where a back end has no such number; when it is small for every option, the
largest `probability` means little. Neither is calibrated.

## The model

`Horizon-Labs/multilingual-zeroshot-small` at revision `17af5f8a`
(Apache-2.0), 151M parameters. `HORIZON_SMALL_FP32` (563 MB) or
`HORIZON_SMALL_Q8` (int8 weights, 268 MB), with a 34 MB tokenizer.

Measured on 242 made-up German and English questions about CV and job-ad
texts, and 30 harder ones (counting, dates, arithmetic, negation), on a
processor with 4 threads:

| | full precision, PyTorch (recorded before) | `FP32` here | `Q8` here |
|---|---|---|---|
| all 242, correct | 59 % | 59.1 % | 59.5 % |
| English / German | 59 / 60 % | 58.7 / 59.5 % | 59.5 / 59.5 % |
| one of N (66) | 79 % | 78.8 % | 78.8 % |
| ordered levels (90) | 59 % | 58.9 % | 60.0 % |
| yes/no (86) | 44 % | 44.2 % | 44.2 % |
| 30 harder ones | 57 % | 56.7 % | 56.7 % |
| Brier / calibration error | 0.584 / 0.142 | 0.584 / 0.142 | 0.584 / 0.148 |
| largest difference of a probability from PyTorch | | 0.0000032 | 0.021 (one other top option) |

`FP32` gives the recorded numbers. Read the yes/no line before using this
model for yes/no: it is no better than guessing there. It was picked as the
best multilingual model under 1 GB of that comparison with a published ONNX
file; that does not make it a good judge. Time per question was about 50 to 100 ms in the middle and 100 to
200 ms at the 95th percentile, on a machine busy with other work.

To repeat this with your own cases:

```sh
cargo run --release -p cdcs --features onnx --example reproduce -- \
    --models models --fetch --model fp32 cases.jsonl
```

## Tests

```sh
cargo test -p cdcs                     # no model, no network
cargo test -p cdcs --features onnx     # also the tokenizer and canary checks
CDCS_MODELS=models cargo test -p cdcs --features onnx -- --ignored   # the real models
```

Other systems than Linux: [../../docs/BUILDS.md](../../docs/BUILDS.md). GGUF
decision models are not supported yet:
[../../docs/CGGF-SCORES.md](../../docs/CGGF-SCORES.md).
