#!/usr/bin/env bash
# The checks of every package, for the job `packages`, which is started by hand. They compile ONNX Runtime users,
# llama.cpp and espeak-ng, and several of their tests fetch and run real models (see .ci/ccid.toml).
set -euo pipefail
exec 2>&1
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export CARGO_TERM_COLOR="${CARGO_TERM_COLOR:-always}"
# Model files are fetched once per runner, checked against their checksums, and reused.
export CHWS_MODELS="${CHWS_MODELS:-${XDG_CACHE_HOME:-$HOME/.cache}/chws}"
export CMBD_MODEL_CACHE="${CMBD_MODEL_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/cmbd}"
export CSTT_CACHE="${CSTT_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/cstt}"
export CTTS_MODEL_CACHE="${CTTS_MODEL_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/ctts}"

# bindgen runs libclang, which does not get the C library headers that the gcc
# wrapper of the check shell adds on its own: hand it the wrapper's include
# flags and clang's builtin headers.
if [ -z "${BINDGEN_EXTRA_CLANG_ARGS:-}" ] && [ -r "${NIX_CC:-/nonexistent}/nix-support/libc-cflags" ]; then
  BINDGEN_EXTRA_CLANG_ARGS="$(cat "$NIX_CC/nix-support/libc-cflags")"
  for d in "${LIBCLANG_PATH:-/nonexistent}"/clang/*/include; do
    if [ -d "$d" ]; then BINDGEN_EXTRA_CLANG_ARGS="$BINDGEN_EXTRA_CLANG_ARGS -isystem $d"; fi
  done
  export BINDGEN_EXTRA_CLANG_ARGS
fi

# espeak-ng is built from source by espeak-rs-sys, and its data directory path
# must fit the C library's buffer: `.cargo/config.toml` raises that size
# (N_PATH_HOME). cmake does not configure a build tree twice, so a tree that an
# earlier run configured without the flag keeps its old settings and the data
# tool fails again on a long target directory path: drop such a tree once.
target_dir="${CARGO_TARGET_DIR:-target}"
for cache in "$target_dir"/*/build/espeak-rs-sys/*/out/build/CMakeCache.txt; do
  if [ -e "$cache" ] && ! grep -q 'N_PATH_HOME' "$cache"; then
    cargo clean --locked -p espeak-rs-sys
    break
  fi
done

# Retain the exact committed graph used by all locked checks.
if [ -n "${ARTIFACT_ROOT:-}" ]; then
  cp Cargo.lock "$ARTIFACT_ROOT/Cargo.lock"
fi

rustc --version
cargo fmt --all --check
cargo metadata --locked --format-version 1 > dependency-metadata.json
# cmbd-conformance stands apart: its default features bring the WebGPU build of
# ONNX Runtime, which a workspace-wide build would give to every other package.
# The microphone of cstt needs the ALSA headers, which the check shell does not have.
sound=()
if ! pkg-config --exists alsa; then
  echo "the ALSA headers are not on this runner: cstt-mic and cstt-eval skipped"
  sound=(--exclude cstt-mic --exclude cstt-eval)
fi
cargo clippy --locked --workspace --exclude cmbd-conformance "${sound[@]}" --all-targets -- -D warnings
cargo test --locked --workspace --exclude cmbd-conformance "${sound[@]}"
cargo clippy --locked -p cmbd-conformance --all-targets -- -D warnings
cargo test --locked -p cmbd-conformance
# The browser package's vector arithmetic must match the Rust bytes.
(cd packages/cmbd-web && node --test test/vector.test.js)
# The selector has no heavy dependency and must stay buildable for the web.
if rustup target list --installed 2>/dev/null | grep -qx wasm32-unknown-unknown; then
  cargo build --locked -p chws --target wasm32-unknown-unknown
else
  echo "wasm32-unknown-unknown is not installed on this runner: wasm build skipped"
fi
# The platform rule of the MLX back end must keep compiling for Apple silicon.
if rustup target list --installed 2>/dev/null | grep -qx aarch64-apple-darwin; then
  cargo check --locked -p chws -p cmlx --target aarch64-apple-darwin
else
  echo "aarch64-apple-darwin is not installed on this runner: Apple check skipped"
fi
# The back ends behind features: ONNX Runtime, and llama.cpp compiled from
# source (cmake, a C++ compiler, libclang; all in .ci/check-shell.nix).
cargo clippy --locked -p cdcs --features onnx,gguf --all-targets -- -D warnings
cargo test --locked -p cdcs --features onnx,gguf
# The program of cstt-gguf (transcribe.cpp, processor only: no runner has the shader compiler). No model is run.
cargo clippy --locked -p cstt-gguf --features download --all-targets -- -D warnings
cargo test --locked -p cstt-gguf --features download
cargo clippy --locked -p cggf --features llama --all-targets -- -D warnings
cargo test --locked -p cggf --features llama
