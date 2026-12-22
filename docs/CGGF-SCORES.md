# Scores of answer tokens in `cggf`: what is needed

Proposal, not built. `cggf` (in `chws`) reads embeddings only. A decision model
in GGUF form answers by which token it would write next: a letter or a word
per option. What `cdcs` needs from `cggf` is, for one prompt, the
log-probability of each of a few named tokens at the end of it. No text is
generated.

## API

No change to the `chws` interface. For a model without pooling (a language
model, not an embedding model) the `cggf` session has these tensors:

| input | type | shape | |
|---|---|---|---|
| `input_ids` | i64 | `[1, length]` | the prompt, ids of the file's vocabulary |
| `answer_ids` | i64 | `[answers]` | the tokens to score |

| output | type | shape | |
|---|---|---|---|
| `answer_logprobs` | f32 | `[1, answers]` | log-softmax over the whole vocabulary after the last prompt token, at `answer_ids` |

The softmax over the whole vocabulary keeps the number that says how likely the
model was to give any of the answers at all; `cdcs` then normalises over the
options. `inputs()` and `outputs()` say which kind of session it is.

`GgufSession` also needs a second tokenizing call that reads special tokens in
the text (chat markers), and the model's chat template, because `tokenize`
today treats them as plain text.

## Work in `cggf`

All calls exist in `llama-cpp-2` 0.1.161: a batch with logits asked for the last
token only, `decode`, `get_logits_ith`. About 100 to 150 lines and tests:

* a context without embeddings, `n_ctx` the prompt length;
* refuse a prompt longer than the trained context (ggml aborts the process
  there) and an id outside the vocabulary;
* log-softmax, pick the asked ids;
* a test with a small public language model on the processor: the scores of one
  prompt equal those of `llama.cpp`'s own server for the same tokens.

One prompt per call. Several questions about one long state could share the
state's part of the cache (`copy_kv_cache_seq`); not proposed for the start.

## Work in `cdcs`

One back end per prompt format: how the state, the question and the options are
written, which token stands for an option, and the model's own temperature
where it has one. At opening it checks that every answer is exactly one token.
Options in another order give another prompt, so the conformance check's order
limit will really be tested here; a model may need each question asked in more
than one order, at that many times the cost.

## Cost

| | |
|---|---|
| per question | one pass over the prompt; no decoding loop |
| time, recorded before with `llama.cpp` | a 0.8B Q4 decision model: about 0.5 s on 4 processor threads; 4B models: 0.35 to 1.5 s on a 16 GB GPU |
| memory, the same record | 0.8B Q4: 0.5 GB file, about 1 GB resident; 4B: 5 to 6 GB of video memory |
| build | the `llama` feature as today: cmake, a C++ compiler, libclang; llama.cpp compiles in about 75 s with 8 jobs. A binary with `cdcs`'s GGUF back end then needs libstdc++ and libgomp |
| GPU | every GPU path of `cggf` is still unverified (see `chws` `docs/BACKENDS.md`) |

The times come from a comparison run with other prompts and tools; they say the
order of size, not what `cggf` will do.

## Not covered

Models with their own decision head in the GGUF file, served by newer
`llama.cpp` through a separate endpoint, and answers longer than one token.
