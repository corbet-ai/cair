# Building for Windows x86-64 and macOS on Apple silicon

Checked from Linux with `cargo check --all-targets --target ...` (Rust 1.100),
against `chws` at commit `14fe95d`. A check type-checks; it links nothing and
runs nothing. Nothing here was built or run on Windows or a Mac, and CI builds
Linux only. Intel Macs are not a target.

Windows was checked with `cargo xwin check` (Microsoft's headers). For macOS
there was no SDK: the C parts of dependencies were not compiled (a stand-in
compiler was used), only the Rust code was checked.

| Crate | `x86_64-pc-windows-msvc` | `aarch64-apple-darwin` | What stops it or is still open |
|---|---|---|---|
| `cair` | **fails**, 6 errors | Rust checks | Windows: `src/socket.rs` and `tests/socket.rs` use unix sockets without a `cfg(unix)`. The probe needs that module put behind `cfg(unix)` and a unix-socket endpoint refused elsewhere. |
| `cdcs` | checks | Rust checks | nothing in the code |
| `cdcs`, feature `onnx` | checks | Rust checks | needs ONNX Runtime's prebuilt library for the target to link (fetched at build time); not linked here |
| `cdcs`, feature `gguf` | not checked | not checked | compiles llama.cpp with the target's own C++ tools |
| `chws`, feature `download` | checks | Rust checks | at run time on Windows: the default model directory comes from `XDG_CACHE_HOME` or `HOME`; Windows usually sets neither, so models land in `.<app>-cache` under the current directory. Name the directory until `chws` knows `LOCALAPPDATA`. |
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
