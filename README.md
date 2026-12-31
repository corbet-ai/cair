# cair

<!-- ccid:security:begin (rendered by ccid render; do not edit by hand) -->
**Security and dependencies:** watched by Renovate (with OSV vulnerability alerts); an update is merged only when its tests pass. See the [security policy](SECURITY.md).
<!-- ccid:security:end -->

`cair` is letter `r` (Runtimes) of `corbet-ai`, per the signed letter table
(decision `cai-letter-table-signed-off-sixth-draft`, owner 2026-12-20): `cai`
answers how and where to execute, and tools ask for a bucket (kind and tier),
never a model. This crate declares where a local or remote model runtime runs,
as data.

It declares runtimes as data and loads and validates those declarations.
It also offers a read-only health and models probe for a declared runtime.
It is not a runtime launcher: there is no serving, launching, chat, or
streaming.

## Packages

The libraries that run a model on the user's own machine are packages of this
repository. Their names are their own. `chws` is the base; `cmbd`, `cstt`,
`ctts` and `cdcs` stand on it.

| Package | What | `cargo build` without `-p` |
|---|---|---|
| `cair` | the runtime declarations and the probe, below | yes |
| [`cdcs`](crates/cdcs/README.md) | local decision models: a typed question about a text in, one probability per option out | yes |
| [`chws`](docs/chws/README.md) | hardware probing, device and format selection with fallback, model store | yes |
| `cnnx` | `chws` back end for ONNX (ONNX Runtime) | no: fetches ONNX Runtime |
| `cggf` | `chws` back end for GGUF (llama.cpp, behind `llama`) | yes, without llama.cpp |
| `cmlx` | `chws` back end for MLX: interface and platform rule only | yes |
| [`cmbd`](docs/cmbd/README.md) | embeddings: one trait, vectors that carry their provenance | yes |
| `cmbd-cloudflare` | `cmbd` on Cloudflare Workers AI | yes |
| `cmbd-tokens` | the tokenizer of the embedding model, to count tokens | yes |
| `cmbd-local` | `cmbd` on the user's own machine, on ONNX Runtime | no: fetches ONNX Runtime |
| `cmbd-conformance` | the suite every `cmbd` back end passes; its tests run the real model | no: fetches ONNX Runtime (WebGPU build) |
| [`cstt`](docs/cstt/README.md) | speech to text: interface, voice activity, spoken commands, resampling | yes |
| `cstt-local` | `cstt` models (Moonshine, Whisper, Silero) on ONNX Runtime | no: fetches ONNX Runtime |
| [`cstt-gguf`](crates/cstt-gguf/README.md) | whole recordings to text, on transcribe.cpp, and the program `cstt` | no: compiles transcribe.cpp |
| `cstt-mic` | the default microphone for `cstt` | no: needs the ALSA headers on Linux |
| `cstt-eval` | measurement tool, not shipped | no: ONNX Runtime and the ALSA headers |
| [`ctts`](docs/ctts/README.md) | text to speech: interface, English and German text normalisation, streaming, WAV | yes |
| `ctts-local` | `ctts` voices on ONNX Runtime | no: fetches ONNX Runtime |
| `ctts-lab` | measurement and listening page, not shipped | no: ONNX Runtime, compiles espeak-ng (GPL-3.0) |

The browser package of `cmbd` is in `packages/cmbd-web`. Third-party material
of the speech packages: [THIRD-PARTY.md](THIRD-PARTY.md).

## How to use it

Nothing is published to a registry: depend on the Git repository, at a release
tag (`cair-v<version>`; until the first one is cut, pin a commit with `rev`).
The libraries are built for Linux; for other systems see
[docs/BUILDS.md](docs/BUILDS.md).

**Decisions (`cdcs`).** Choose the back end with a feature; without one you get
the types and the interface only.

```toml
[dependencies]
cdcs = { git = "https://git.corbet.ch/corbet-ai/cair.git", tag = "cair-v0.2.0", features = ["gguf"] }
chws = { git = "https://git.corbet.ch/corbet-ai/cair.git", tag = "cair-v0.2.0" }

# Needed for `gguf`, and only then: a git dependency does not bring the patch.
[patch.crates-io]
llama-cpp-2 = { git = "https://github.com/utilityai/llama-cpp-rs.git", rev = "fb453e222eb4be31d09e9908af2e3124495bcc3e" }
```

| Feature | Runs | The build needs |
|---|---|---|
| `onnx` | an entailment model on ONNX Runtime | ONNX Runtime, fetched at build time |
| `gguf` | letter models on llama.cpp | cmake, a C++ compiler, libclang; the patch above |

Getting a model is one explicit call, `store.fetch(&model.pack)`, or `--fetch`
of the program; nothing else touches the network. Files are pinned to a
revision and checked against their SHA-256.

```sh
cargo run --release -p cdcs --features gguf -- --model t-decision-1-0.8b-q8 --fetch --threads 4 < questions.jsonl
```

The library calls, the models and what they were measured for:
[crates/cdcs/README.md](crates/cdcs/README.md).

**Embeddings (`cmbd`).**

```toml
[dependencies]
cmbd = { git = "https://git.corbet.ch/corbet-ai/cair.git", tag = "cair-v0.2.0" }
cmbd-local = { git = "https://git.corbet.ch/corbet-ai/cair.git", tag = "cair-v0.2.0" }
```

`cmbd-local` by default runs on the processor, with the model download
(`download`) and the prebuilt ONNX Runtime (`static-runtime`); GPU and NPU
providers are features (`webgpu`, `cuda`, `openvino`, ...), see
[docs/cmbd/accelerators.md](docs/cmbd/accelerators.md). The model is fetched by
the explicit call `LocalEmbedder::download(dir, Variant::Q4, threads)`;
`from_dir` only opens what is there. `cmbd` alone and `cmbd-cloudflare` need no
ONNX Runtime.

**Recordings (`cstt-gguf`).** The program `cstt` writes down a talk or a film of
any length, on the graphics card or the processor; it is a release of its own.

```sh
cstt --model cohere-transcribe-2.0-q8 --fetch --language de --to vtt talk.mp3 > talk.vtt
```

**Threads.** `--threads N` of `cdcs`, `Options::threads` of `cdcs` and
`cmbd-local`, and the `threads` argument of `LocalEmbedder` set the CPU threads
of the runtime. The default is `0`, which leaves it to the runtime: ONNX
Runtime then takes all processors at once. llama.cpp takes its own default (4
threads in the pinned version). On a machine that does other work, set a number.

## Runtimes

A runtime declaration is one `[[runtime]]` entry in a `.toml` file. A
directory of declaration files is a catalog; files load in sorted filename
order and duplicate ids are an error.

| Field | Meaning | Default |
|---|---|---|
| `id` | kebab-case identifier, unique in the catalog | — required |
| `title` | human-readable name | — required |
| `backend` | back end name as data, e.g. `llama.cpp`, `vllm` | — required |
| `zone` | `public`, `private` or `confidential`, the zone type of [`caiz`](https://git.corbet.ch/corbet-ai/caiz) | — required |
| `endpoint` | `http://`/`https://` base URL with a host, or an absolute unix-socket path | — required |
| `models_path` | models path under the endpoint | `"/v1/models"` |
| `health_path` | health path under the endpoint | `"/health"` |
| `timeout_secs` | timeout in seconds, must be > 0 | `600` |
| `tools` | whether the runtime offers tools | `false` |
| `output` | output kind | `"text"` |
| `note` | free-form note | `""` |
| `weights_id` | id of the [`caiw`](https://git.corbet.ch/corbet-ai/caiw) weight set this runtime serves, `[a-z0-9_-]+` | none |

Unknown fields are load errors. Endpoints are URLs or socket paths, never
keys or other secrets.

**Placeholder rule.** While a runtime is not wired up, its endpoint is the
placeholder `"to be declared"`. Such a declaration is listed as
`undeclared` and fails strict validation: a missing or undeclared runtime
is "unknown", never silently runnable. `cair check` therefore fails on a
catalog containing one unless `--allow-undeclared` is passed.

```sh
cair runtimes --dir examples            # id<TAB>backend<TAB>endpoint<TAB>declared|undeclared
cair runtimes --dir examples --json     # JSON array with declared flags
cair check --dir examples               # fails: local-llama-cpp is undeclared
cair check --dir examples --allow-undeclared   # ok: 2 runtime(s)
```

`examples/local-llama-cpp.toml` carries the placeholder endpoint from the
family data; `examples/local-declared.toml` is the same runtime with a
declared loopback endpoint, so a directory holding only it passes
`cair check` without the flag.

**Weight sets.** A declaration may name the weight set it serves in
`weights_id`. `cair check --store DIR` loads `DIR/<weights_id>/weights.toml`
by `caiw`'s own rules and fails if it is missing, invalid or declares another
id. It reads the manifest only; `caiw check --store DIR` verifies the payload
bytes. Without `--store` the reference is not looked up, and `check` says so on
stderr (`weights not checked (no --store): <runtime id>`).

## Probing

`cair probe` is a read-only health and models probe. It sends no
credential, follows no redirect to a different host, and never reports a
response body. For a declared `http(s)` runtime it issues at most two GETs
(`health_path`, then `models_path`) with `Accept: application/json`; it
reports status as a structured enum (`undeclared`, `unreachable`,
`http-<code>`, or `ok` with a sorted, deduplicated list of model ids
capped at 64). An unreachable or undeclared runtime is never reported as
available, and the command exits non-zero unless every probed runtime is
`ok`.

```sh
cair probe --dir examples                      # placeholder -> undeclared, exits non-zero
cair probe --dir examples --json               # JSON array of {id, status}
cair probe --dir DIR --runtime ID --timeout-secs N
```

A unix-socket endpoint is probed the same way over that socket, with the same
two requests. No proxy setting of the environment applies to it, and no
redirect leaves the socket.

### Not here

- no serving, launching or subprocesses
- no chat/completions calls and no streaming
- no auth and no credentials sent or stored: an endpoint with `user@` in it
  is refused
- no hardware detection or back-end selection in the `cair` program (that is
  the package `chws`)
- no wiring into `cai` yet

## Build and check

```sh
cargo build --locked
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --all-targets
cargo test --locked -p cnnx    # and so on for the packages outside the default members
cair --version   # cair 0.2.0
cair version     # cair 0.2.0
```

These cover the default members and run no model. `.ci/verify.sh` checks every
package, including tests that fetch and run real models; its job (`packages`)
is started by hand only (`.ci/ccid.toml` says why).

## Release

Three programs, each with its own tag, built under cidr's release flow
(`.ci/release.toml`): `cair` and `cdcs` as static x86_64 Linux binaries (`cdcs`
also for Windows x86-64) by `.ci/cair-release-build.sh`, `cstt` by
`.ci/cstt-release-build.sh`:

| File | Tag | Runs on |
|---|---|---|
| `cair-v<version>-x86_64-unknown-linux-musl` | `cair-v<version>` | any x86-64 processor |
| `cdcs-v<version>-x86_64-unknown-linux-musl` | `cdcs-v<version>` | x86-64-v3 (AVX2) and later; see [docs/BUILDS.md](docs/BUILDS.md) |
| `cdcs-v<version>-x86_64-pc-windows-gnullvm.exe` | `cdcs-v<version>` | Windows, x86-64-v3; not yet tried with a model, see [docs/BUILDS.md](docs/BUILDS.md) |
| `cstt-v<version>-x86_64-unknown-linux-gnu` | `cstt-v<version>` | x86-64-v3, with glibc 2.39 or later and the Vulkan loader; see [docs/BUILDS.md](docs/BUILDS.md) |

## Licence

LGPL-3.0-only WITH LGPL-3.0-linking-exception. See `LICENSE` and
`LICENSES/`.
