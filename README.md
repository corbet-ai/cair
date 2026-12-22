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

Libraries that run a model on the user's own machine are packages of this
repository.

| Package | What |
|---|---|
| `cair` | the runtime declarations and the probe, below |
| [`cdcs`](crates/cdcs/README.md) | local decision models: a typed question about a text in, one probability per option out |

A plain `cargo build`, `test` or `clippy` covers both.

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
  `chws`; `chws`, `cmbd` and `ctts` are to become packages of this repository
  and keep their names, and are not here yet)
- no wiring into `cai` yet

## Build and check

```sh
cargo build --locked
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked --all-targets
cair --version   # cair 0.1.0
cair version     # cair 0.1.0
```

## Release

The release artifact is `cair-v<version>-x86_64-unknown-linux-musl`
(for version 0.1.0: `cair-v0.1.0-x86_64-unknown-linux-musl`), a static
x86_64 Linux binary built by `.ci/cair-release-build.sh` under cidr's release
flow (see `.ci/release.toml`).

## Licence

LGPL-3.0-only WITH LGPL-3.0-linking-exception. See `LICENSE` and
`LICENSES/`.
