# Builds

## Released for Linux x86-64

| File | Contents | Processor |
|---|---|---|
| `cair-v<version>-x86_64-unknown-linux-musl` | `cair` | any x86-64 |
| `cdcs-v<version>-x86_64-unknown-linux-musl` | `cdcs` with feature `gguf`: llama.cpp, processor only | x86-64-v3; an older one is refused with a line and exit code 2 |
| `cstt-v<version>-x86_64-unknown-linux-gnu` | `cstt` with features `download` and `vulkan`: transcribe.cpp, graphics card or processor | the same |

`cair` and `cdcs` are static (musl): no shared libraries, no glibc version to meet. In
`cdcs`, llama.cpp and ggml are compiled for x86-64-v3, not for the processor of
the build machine (`GGML_NATIVE=OFF`); the Rust code is plain x86-64, so it can
check before llama.cpp runs. llama.cpp cannot choose faster code at run time
inside one file (its variants are separate libraries). AVX-512 is not used by
llama.cpp in this file.

Tried for `cdcs`: `--help`, `--version`, `--list`, the refusals of an unknown
model and of a model that is not there, and the refusal on an emulated
processor without AVX2 (qemu). The released 0.2.0 was run once
with a model on 2026-12-27 (`t-decision-1-0.8b-q8`, 1.3 GB, processor only):
three decisions, 11.8 s of processor time. Two were right (an English team
question with 99 %, a yes/no question with 98 %), a German one was wrong (51 %
against 34 %). An empty state is refused as `empty-state` with exit code 1.
That is a check that the file works, not a measurement: speed and thread use of
the static musl build are not measured, and the figures in
`crates/cdcs/README.md` come from other builds.

`cstt` cannot be static: the driver of a graphics card is a library of the system
that is loaded into the program. It takes from the system, and the release script
fails on any other:

| Library | Version | Where it is |
|---|---|---|
| glibc (`libc.so.6`, `libm.so.6`, the loader `/lib64/ld-linux-x86-64.so.2`) | 2.39 | Ubuntu 24.04, Debian 13, Fedora 40 and later |
| `libstdc++.so.6`, `libgcc_s.so.1` | GCC 12 (`GLIBCXX_3.4.30`) | the same |
| `libvulkan.so.1` | any 1.x | package `libvulkan1` or `vulkan-loader`; needed to start, with or without a card |

It is not patched for NixOS, which has no such loader: there it needs `nix-ld` or
`patchelf`. Tried with a model, on Arch Linux with a Radeon RX 6800: the
recording of `crates/cstt-gguf/README.md` in 16 seconds (34 while the machine was
busy), with the same words as
from a build made on that machine.

## Released for Windows x86-64 (from cdcs 0.3.0)

`cdcs-v<version>-x86_64-pc-windows-gnullvm.exe`: `cdcs` with feature `gguf`,
cross-built on Linux with llvm-mingw (`.ci/llvm-mingw.nix`), x86-64-v3 with the
same refusal as on Linux, 8 MiB of stack.

The release script fails on an imported library that is not in this list:
`kernel32`, `ntdll`, `advapi32`, `ws2_32`, `bcrypt`, `bcryptprimitives`,
`userenv`, `shell32`, `ole32`, `crypt32`, and the API sets `api-ms-win-core-*`
and `api-ms-win-crt-*`. The file of 0.3.0 imports, of these: `advapi32`,
`bcrypt`, `bcryptprimitives`, `kernel32`, `ntdll`, `ws2_32`,
`api-ms-win-core-synch-l1-2-0` and the Universal C Runtime's `api-ms-win-crt-*`.

It is built without OpenMP: ggml starts and joins its own threads for every step,
and `llama-cpp-2` offers no safe way to give it a thread pool to keep, so it may
be slower than a build with OpenMP.

The release script checks on every build: the imports, the stack reserve, that
no build path is left. Done by hand, once, on Linux: AVX2 in the code and no
AVX-512 registers (disassembly), two builds from different folders giving the
same bytes, and under Wine (not Windows) `--version`, `--help`, `--list` and
both refusals, from a folder with a space and an umlaut in its name. The
release's Windows leg (`.ci/cdcs-windows-leg.sh`, on our offline Windows runner)
is to try the same five calls there. **It has not run yet.** **Not tried:
loading a model on Windows** (so neither answers, speed, nor a model path with a
space or an umlaut), the refusal on an older processor, a download on Windows.
No Windows build of `cair`; Windows on ARM is not built.

## macOS on Apple silicon: not built, the steps and open points

Nothing is built or released for it, and no Apple silicon machine of ours can run
a build. To do, in this order:

1. A machine to run it on: without one, a file can be built but not tried.
2. A build route: on a Mac with Xcode's tools and cmake,
   `cargo build --release -p cdcs --features gguf --target aarch64-apple-darwin`.
   A cross build from Linux needs Apple's SDK, which we do not have there.
3. OpenMP: Apple's compiler has none, and `llama-cpp-sys-2` names no OpenMP
   library for Apple. Turn the feature off for macOS in `crates/cggf/Cargo.toml`,
   as for Windows.
4. Metal: `llama-cpp-sys-2` links it for Apple targets. Decide between a build
   for the processor only (`GGML_METAL=OFF`) and one with Metal, and check
   what `--device auto` then picks.
5. Processor level: the x86-64-v3 check does not apply; set ARM flags for a named
   chip, never for that of the build machine.
6. The model folder: `~/.cache/cdcs` today; decide whether that is wanted there.
7. Signing and notarization, without which a downloaded file is blocked.
8. The tests with models (`--ignored`): the recorded numbers come from x86-64.

## Checks for Windows with MSVC and for macOS

Checked from Linux with `cargo check --all-targets --target ...` (Rust 1.100),
against `chws` at commit `14fe95d`. A check type-checks; it links nothing and
runs nothing. These checks are older than the Windows release above and use
another toolchain (MSVC). Intel Macs are not a target.

Windows was checked with `cargo xwin check` (Microsoft's headers). For macOS
there was no SDK: the C parts of dependencies were not compiled (a stand-in
compiler was used), only the Rust code was checked.

| Crate | `x86_64-pc-windows-msvc` | `aarch64-apple-darwin` | What stops it or is still open |
|---|---|---|---|
| `cair` | **fails**, 6 errors | Rust checks | Windows: `src/socket.rs` and `tests/socket.rs` use unix sockets without a `cfg(unix)`. The probe needs that module put behind `cfg(unix)` and a unix-socket endpoint refused elsewhere. |
| `cdcs` | checks | Rust checks | nothing in the code |
| `cdcs`, feature `onnx` | checks | Rust checks | needs ONNX Runtime's prebuilt library for the target to link (fetched at build time); not linked here |
| `cdcs`, feature `gguf` | not checked | not checked | compiles llama.cpp with the target's own C++ tools |
| `chws`, feature `download` | checks | Rust checks | as checked then: the default model directory came from `XDG_CACHE_HOME` or `HOME` only, so on Windows models landed in `.<app>-cache` under the current directory (changed since) |
| `cnnx` | checks | Rust checks | as for `onnx`; the accelerators (DirectML, Core ML, WebGPU) were not built |

Still needed before anyone can say "it works there":

1. A build and the tests on each system, including
   `CDCS_MODELS=... cargo test -p cdcs --features onnx -- --ignored`, which
   shows whether the recorded numbers hold on that processor. The int8 bar is
   the one most likely to need a look on ARM.
2. The C dependencies compiled with the target's own tools (`aws-lc-sys` through
   `cair`'s TLS needs NASM or its prebuilt objects on Windows).
3. Runners for the two systems in CI, and release files for them.

To repeat: `cargo check --locked --all-targets --target <target> -p cair`, the
same with `-p cdcs --features onnx` (`chws` and `cnnx` were then in a
repository of their own; now `-p chws -p cnnx`).
