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

## The program `cdcs`

One question per line in, one answer per line out.

```sh
cdcs --list                                    # the declared models
cdcs --help | --version
cdcs --model ID [--models DIR] [--fetch] [--device auto] [--threads N] < in.jsonl > out.jsonl
```

The program is built with the feature that gives its models (`gguf`, `onnx`
or both):

```sh
cargo build --release -p cdcs --features gguf,onnx
```

**Released:** `cdcs-v<version>-x86_64-unknown-linux-musl` (tag `cdcs-v<version>`),
with the GGUF models only (not `onnx`). One static file for Linux on x86-64:
no libraries are needed, and it does not depend on a glibc version. It needs a
processor of level x86-64-v3 (AVX, AVX2, BMI2, F16C, FMA: Intel from Haswell,
AMD from Excavator); on an older one it says so and exits with code 2. It runs
on the processor only, no GPU. `cdcs --version` gives the version. No model is
inside; `--fetch` gets one. What was not tried: see
[../../docs/BUILDS.md](../../docs/BUILDS.md).

**Windows** (from 0.3.0): `cdcs-v<version>-x86_64-pc-windows-gnullvm.exe`, x86-64,
the same processor level, processor only, no DLL beside those of Windows. The
model folder, unless named, is `%XDG_CACHE_HOME%\cdcs` where that is set, else
`%LOCALAPPDATA%\cdcs`. No model has been loaded on Windows.

`--model` is required; there is no default. `ID` is one of `--list`. `--models`
is the model directory (default: `CDCS_MODEL_CACHE`, else
`$XDG_CACHE_HOME/cdcs`, else on Windows `%LOCALAPPDATA%\cdcs`, else
`~/.cache/cdcs`); a model's files are in `DIR/ID/`. Without `--fetch` nothing
touches the network. With it, the missing files of that one model are fetched
from their pinned revision and checked against their SHA-256, and then the
input is read. Files that are there are checked against the SHA-256 too.

Input, one JSON object per line, UTF-8:

```json
{"id": "a1", "state": "text the question is about", "question": "Which team should read this?",
 "options": [{"name": "billing", "explanation": "invoices and payments"},
             {"name": "shipping", "explanation": "parcels and delivery"}]}
```

| Field | | |
|---|---|---|
| `state` | required | the text the question is about; whatever belongs to it goes into this one string |
| `question` | required | the question |
| `options` | optional | two or more, each `name` (the key of the answer) and `explanation` (one line, what choosing it means). Without `options` the question is answered `yes` or `no` |
| `id` | optional | any JSON value, given back unchanged |

An unknown field is an error, so that a misspelt `options` is not answered as
yes/no. Blank lines are skipped.

Output, one line per input line, in the same order, written as soon as it is
known. `line` is the number of the input line, from 1.

```json
{"line": 1, "id": "a1",
 "probabilities": [{"option": "billing", "probability": 0.98, "model_probability": 0.91},
                   {"option": "shipping", "probability": 0.02, "model_probability": 0.02}],
 "model": "ID", "revision": "03bbed48a65b0df9afcba4e767935ca888fa46e3", "backend": "cggf", "device": "cpu"}
```

`probabilities` are in the order of the options (`yes`, `no` for yes/no) and
sum to 1. `model_probability` is explained below; a back end without such a
number leaves it out. `revision` is the revision the model files are pinned to.

A line that cannot be answered gives this instead, and the next line is read:

```json
{"line": 2, "id": "a2", "error": {"kind": "state-too-long", "message": "state too long: ..."}}
```

| `error.kind` | |
|---|---|
| `bad-line` | not a JSON object of the fields above |
| `invalid-question` | for example one option only, two of the same name, more options than the model takes |
| `empty-state` | `state` is empty |
| `state-too-long` | it does not fit what the model reads at once; nothing was cut |
| `backend` | the model failed on this line |

| Exit code | |
|---|---|
| 0 | every line was answered |
| 1 | at least one line has an `error` |
| 2 | it could not start (arguments, unknown model, files missing or wrong, device) or could not read or write; the reason is on standard error |

## Parts

| Part | What | Needs |
|---|---|---|
| `Question`, `Decision`, `Decider` | the interface and types | nothing |
| `conformance::check` | what every back end must pass | nothing |
| `standin::StandIn` | a back end without a model, for tests; its answers mean nothing | nothing |
| `nli::Nli` | decisions with an entailment model behind a `chws::Session` | a session and a tokenizer |
| `onnx` (feature `onnx`) | the entailment model below on ONNX Runtime through `chws`/`cnnx` | ONNX Runtime (fetched at build time), the model files |
| `letter::LetterModel` | decisions with a model that answers with an option letter, behind a `chws::Session`; each model's prompt is in `tdecision`, `h2o` or `nemotron` | a session and the model's vocabulary |
| `lines::answer` | the line format of the program | a `Decider` |
| `gguf` (feature `gguf`) | the three letter models below on llama.cpp through `chws`/`cggf` | cmake, a C++ compiler, libclang (llama.cpp is compiled), the model file |

A state that does not fit what the model reads at once for the question is
`Error::StateTooLong`. An entailment model reads one option at a time, a
letter model all of them. Nothing is ever cut: the tokenizer file of the
entailment model says to cut at 1024 tokens, and that is switched off.

Each option of an answer has two numbers. `probability` compares the options
with each other: they sum to 1, so one of them is always the largest, also
when the model supports none. `model_probability` is what the model itself
gave that option before the comparison (entailment for `nli::Nli`, the
probability of the option's letter for `letter::LetterModel`), `None` where a
back end has no such number; when it is small for every option, the
largest `probability` means little. Neither is calibrated.

## What each model was measured for

| Model | Measured on | Not measured |
|---|---|---|
| `HORIZON_SMALL_FP32` / `Q8` (ONNX) | choosing one of N, an ordered level or yes/no about short CV and job-ad texts | whether cited text supports a statement |
| `T_DECISION_0_8B` (GGUF) | the same questions | whether cited text supports a statement |
| `H2O_LIGHTNING_4B`, `NEMOTRON_3_5_DECISION_8B` (GGUF) | no figures recorded here | accuracy, calibration, speed |

Do not take either as a judge of support (does this text say what a claim says
it does). A separate measurement of that task, on 217 cases and not repeated
here, found decision models of about 1 GB at best at 52 %, where answering
"supported" every time gives 42 %. A model that does well on the questions
above can be useless there: measure on your own task before you rely on it.

## The GGUF models

| Id | Constant in `gguf` | File | Longest prompt | Licence |
|---|---|---|---|---|
| `t-decision-1-0.8b-q8` | `T_DECISION_0_8B` | 1.3 GB | 4096 tokens | Apache-2.0 |
| `h2o-lightning-4b-q8` | `H2O_LIGHTNING_4B` | 4.5 GB | 8192 tokens | Apache-2.0 |
| `nemotron-3.5-decision-8b-q8` | `NEMOTRON_3_5_DECISION_8B` | 9.0 GB | 8192 tokens | OpenMDW-1.1 |

The files come from the model's maker on Hugging Face, except Nemotron's: it is
a GGUF conversion by `dbirks`, not by NVIDIA. No model takes the words given
for yes and no. All take at most 26 options.

### T-Decision

`t-tech/T-Decision-1-0.8B-GGUF` at revision `03bbed48` (Apache-2.0), int8
weights, 1.3 GB, `gguf::T_DECISION_0_8B`.

```rust,ignore
use cdcs::gguf::{Options, T_DECISION_0_8B, open};

let store = chws::Store::for_app("cdcs", &["CDCS_MODEL_CACHE"]);
store.fetch(&T_DECISION_0_8B.pack)?;               // the one network step
let (decider, selection) = open(&T_DECISION_0_8B, &store, &Options::default())?;
```

On the 242 and 30 questions of the table below, on 4 processor threads of a
busy machine:

| | 242 | 30 harder |
|---|---|---|
| correct | 89.3 % | 86.7 % |
| one of N / ordered levels / yes/no | 92.4 / 83.3 / 93.0 % | 75.0 / - / 94.4 % |
| Brier / calibration error | 0.148 / 0.066 | 0.189 / 0.079 |
| time per question, middle / 95th percentile | 0.6 / 1.9 s | 0.4 / 0.5 s |

The order of the options is part of the prompt, so it moves the numbers: by up
to 0.015 on the two questions of the test. Only the processor has been
run; `auto` tries the processor first and falls back to a GPU only if the
processor fails, so name a GPU to ask for one.

Building it needs `llama.cpp` newer than the last published `llama-cpp-2`
release. A workspace that turns the feature on repeats the
`[patch.crates-io]` entry at the end of this repository's `Cargo.toml`.

## The ONNX model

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
CDCS_MODELS=models cargo test -p cdcs --features gguf -- --include-ignored
```

Other systems than Linux: [../../docs/BUILDS.md](../../docs/BUILDS.md).
