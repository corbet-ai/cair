# cair

<!-- ccid:security:begin (rendered by ccid render; do not edit by hand) -->
**Security and dependencies:** watched by Renovate (with OSV vulnerability alerts); an update is merged only when its tests pass. See the [security policy](SECURITY.md).
<!-- ccid:security:end -->

`cair` is letter `r` (Runtimes) of `corbet-ai`, per the signed letter table
(decision `cai-letter-table-signed-off-sixth-draft`, owner 2026-12-20): `cai`
answers how and where to execute, and tools ask for a bucket (kind and tier),
never a model. This crate declares where a local or remote model runtime runs,
as data.

It is not yet a runtime tool: there is no runtime probing, launching, or
serving. The first runtime capability arrives in a later slice; this slice
creates only the crate shell with CI and a release declaration.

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
