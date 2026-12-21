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
It is not a runtime tool: there is no runtime probing, launching, or
serving.

## Runtimes

A runtime declaration is one `[[runtime]]` entry in a `.toml` file. A
directory of declaration files is a catalog; files load in sorted filename
order and duplicate ids are an error.

| Field | Meaning | Default |
|---|---|---|
| `id` | kebab-case identifier, unique in the catalog | — required |
| `title` | human-readable name | — required |
| `backend` | back end name as data, e.g. `llama.cpp`, `vllm` | — required |
| `zone` | `public`, `private` or `confidential` | — required |
| `endpoint` | `http://`/`https://` base URL with a host, or an absolute unix-socket path | — required |
| `models_path` | models path under the endpoint | `"/v1/models"` |
| `health_path` | health path under the endpoint | `"/health"` |
| `timeout_secs` | timeout in seconds, must be > 0 | `600` |
| `tools` | whether the runtime offers tools | `false` |
| `output` | output kind | `"text"` |
| `note` | free-form note | `""` |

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

### Not here

- no probing of any live endpoint (no HTTP client in this crate)
- no serving, launching or subprocesses
- no model listing from a live runtime
- no hardware detection or back-end selection (that stays with `chws`;
  whether `chws`/`cmbd`/`ctts` sit beside `cair` is explicitly open)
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
