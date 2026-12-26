#!/usr/bin/env bash
# The files of a cair release, made by the release run (`cidr release build`; the tests ran on the commit): each program of
# .ci/release.toml as one static x86_64 Linux executable (musl, linked by the toolchain's own rust-lld), named
# <program>-v<version>-x86_64-unknown-linux-musl; `cdcs` also for Windows (cdcs-v<version>-x86_64-pc-windows-gnullvm.exe,
# llvm-mingw, only Windows' own DLLs). `cair` runs on any x86-64 processor. `cdcs` has llama.cpp inside (feature
# gguf), compiled for x86-64-v3 (AVX2); it refuses an older processor with a line. This script obtains the pinned musl C
# and C++ compiler and, for cdcs, cmake and libclang (below; the same nixpkgs pin as ccid's runtime); the machine's glibc
# compiler cannot do it (its headers redirect strtol to a glibc-only symbol). The version and the output directory come
# from the release run; promotion adds SHA256SUMS.
set -euo pipefail
umask 022
: "${CIDR_RELEASE_DIR:?run by cidr release build}"
: "${CIDR_RELEASE_VERSION:?run by cidr release build}"
: "${CIDR_RELEASE_PROGRAM:?run by cidr release build}"
target=x86_64-unknown-linux-musl
# cidr hands one program per build (`CIDR_RELEASE_PROGRAM` is that program's name in .ci/release.toml); only it is built.
program=$CIDR_RELEASE_PROGRAM
case $program in
  cair) features=() ;;
  cdcs) features=(--features gguf) ;;
  *) echo "CIDR_RELEASE_PROGRAM=$program names no released program" >&2; exit 1 ;;
esac
root=$(git rev-parse --show-toplevel)
work=$(realpath "$(mktemp -d)")
trap 'rm -rf "$work"' EXIT
git -C "$root" archive HEAD | tar -x -C "$work"
cd "$work"
export CARGO_TARGET_DIR="$work/target"
# No compiler cache or wrapper of the job's environment may touch the release's bytes: the same commit must give the same file on any
# machine (a rebuild by a reviewer compares the checksum).
export RUSTC_WRAPPER='' RUSTC_WORKSPACE_WRAPPER='' CARGO_BUILD_RUSTC_WRAPPER='' CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER=''
# The runner slot's cache profile sets CARGO_INCREMENTAL=1, which lays the code out differently: the release is never incremental.
export CARGO_INCREMENTAL=0
# Either of these would make cargo ignore the flags of the target set below (static linking, path mapping).
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS

# The Windows file of cdcs is built when the release holds that platform: a patch release holds Linux alone.
wtarget=x86_64-pc-windows-gnullvm
windows=
if [ "$program" = cdcs ] && [[ " ${CIDR_RELEASE_PLATFORMS-} " == *" windows-x86_64 "* ]]; then windows=1; fi

# The locked sources are fetched first, so that every directory the build reads from exists when the path prefixes are listed below
# (a cargo home that has never built this tree holds none of them yet, and its paths would stay in the binary).
cargo fetch --locked --target "$target"
[ -z "$windows" ] || cargo fetch --locked --target "$wtarget"

sysroot=$(realpath "$(rustc --print sysroot)")
host=$(rustc -vV | sed -n 's/^host: //p')
cargo_home=$(realpath "${CARGO_HOME:-$HOME/.cargo}")
export CARGO_HOME=$cargo_home
# Build paths end up in panic messages and C objects: map every local prefix to a neutral one, so the binary names no machine.
remap=(--remap-path-prefix="$work=/src" --remap-path-prefix="$sysroot=/rustc")
for src in "$cargo_home"/registry/src/*/ "$cargo_home"/git/checkouts/; do
  [ -d "$src" ] && remap+=(--remap-path-prefix="${src%/}=/cargo")
done
# The paths that may be in no released file, searched for as they are written (grep -F).
private=(-e "$work" -e "$cargo_home" -e "$sysroot")
# HOME as it is given and by its real path.
if [ -n "${HOME-}" ]; then
  for home in "$HOME" "$(realpath -m "$HOME")"; do
    [ -z "${home%/}" ] || private+=(-e "${home%/}/")
  done
fi
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER="$sysroot/lib/rustlib/$host/bin/rust-lld"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS="-C linker-flavor=ld.lld -C target-feature=+crt-static -C strip=symbols ${remap[*]}"
# The musl C compiler is obtained here, pinned, instead of from the release run's [runtime] wrap: cidr 0.1.3, the release
# tool on the runners, builds bare (no runtime-run), so a compiler named only in [runtime] is missing there. The pin is the
# nixpkgs revision and NAR hash of ccid's job runtime (crates/ccidb/src/runtime.rs NIXPKGS_REVISION / NIXPKGS_NAR_HASH), so
# the compiler is the one [runtime] provides for verify; Nix checks the source against the NAR hash before it builds or
# substitutes anything.
musl_nixpkgs="github:NixOS/nixpkgs/b7c2ada94fe99c15b0dbcf4d11fd7850b957a436?narHash=sha256-IItrdb7Puk05RqOBWZYFC5X6Wl1sJmCfh5MWVHw5iMM="
# The store path of one output of the pinned nixpkgs.
pinned() {
  nix --extra-experimental-features 'nix-command flakes' build --no-link --print-out-paths "$musl_nixpkgs#$1" \
    || { echo "the pinned $1 could not be obtained" >&2; return 1; }
}
musl_cc=$(pinned 'pkgsCross.musl64.stdenv.cc^out')
musl_prefix=$musl_cc/bin/x86_64-unknown-linux-musl
[ -x "$musl_prefix-gcc" ] || { echo "no x86_64-unknown-linux-musl-gcc in $musl_cc" >&2; exit 1; }
export CC_x86_64_unknown_linux_musl="$musl_prefix-gcc"
export CXX_x86_64_unknown_linux_musl="$musl_prefix-g++"
export AR_x86_64_unknown_linux_musl="$musl_prefix-ar"
export CFLAGS_x86_64_unknown_linux_musl="-ffile-prefix-map=$work=/src -ffile-prefix-map=${cargo_home}=/cargo"
export CXXFLAGS_x86_64_unknown_linux_musl="$CFLAGS_x86_64_unknown_linux_musl"
# The version of the released package itself, as cargo reads it.
package_id=$(cargo pkgid --locked -p "$program")
[ "${package_id##*[#@]}" = "$CIDR_RELEASE_VERSION" ] || { echo "$program does not have version $CIDR_RELEASE_VERSION in its Cargo.toml" >&2; exit 1; }

# cdcs for Windows x86-64, cross-built with llvm-mingw.
windows_build() (
  mingw=$(nix --extra-experimental-features 'nix-command flakes' build --impure --no-link --print-out-paths \
    --expr "import $work/.ci/llvm-mingw.nix (builtins.getFlake \"$musl_nixpkgs\").legacyPackages.x86_64-linux")
  cmake=$(pinned 'cmake^out')
  libclang=$(pinned 'llvmPackages.libclang.lib')
  # Last on PATH: llvm-mingw's unprefixed clang and lld must not shadow the host's.
  export PATH="$cmake/bin:$PATH:$mingw/bin"
  export LIBCLANG_PATH="$libclang/lib"
  rustup target list --installed | grep -qx "$wtarget" || rustup target add "$wtarget" >&2
  # For MinGW, ggml names its archives ggml*.a without "lib", and llama-cpp-sys-2 looks for lib*.a only: it names libllama
  # alone. The linker adds ggml's three, from the one build of that crate in this fresh target directory, and advapi32
  # (ggml reads the processor's name from the registry).
  export WINDOWS_CLANG="$mingw/bin/x86_64-w64-mingw32-clang" WINDOWS_BUILD_DIR="$CARGO_TARGET_DIR/$wtarget/release/build"
  cat > "$work/windows-linker" <<'LINKER'
#!/usr/bin/env bash
set -euo pipefail
# In one order on every machine.
mapfile -d '' -t ggml < <(find "$WINDOWS_BUILD_DIR" -path '*llama-cpp-sys-2*/out/lib/ggml*.a' -print0 | LC_ALL=C sort -z)
exec "$WINDOWS_CLANG" "$@" "${ggml[@]}" -ladvapi32
LINKER
  chmod +x "$work/windows-linker"
  export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="$work/windows-linker"
  export CC_x86_64_pc_windows_gnullvm="$mingw/bin/x86_64-w64-mingw32-clang"
  export CXX_x86_64_pc_windows_gnullvm="$mingw/bin/x86_64-w64-mingw32-clang++"
  export AR_x86_64_pc_windows_gnullvm="$mingw/bin/llvm-ar"
  export CFLAGS_x86_64_pc_windows_gnullvm="-ffile-prefix-map=$work=/src -ffile-prefix-map=${cargo_home}=/cargo"
  export CXXFLAGS_x86_64_pc_windows_gnullvm="$CFLAGS_x86_64_pc_windows_gnullvm"
  BINDGEN_EXTRA_CLANG_ARGS="--target=x86_64-w64-mingw32"
  for d in "$libclang"/lib/clang/*/include; do BINDGEN_EXTRA_CLANG_ARGS+=" -isystem $d"; done
  export BINDGEN_EXTRA_CLANG_ARGS="$BINDGEN_EXTRA_CLANG_ARGS -isystem $mingw/generic-w64-mingw32/include"
  processor_level
  # llama-cpp-sys-2 names no C++ library for this target: libc++, static like the rest of the program.
  export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS="-C target-feature=+crt-static -C strip=symbols ${remap[*]} -L native=$mingw/x86_64-w64-mingw32/lib -l static=c++"
  # 8 MiB of stack, as on Linux (Windows would give 1 MiB); no link time in the file, so that a rebuild gives the same bytes.
  CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS+=" -C link-arg=-Wl,--stack,8388608 -C link-arg=-Wl,--no-insert-timestamp"
  cargo build --locked --release -p cdcs --bin cdcs "${features[@]}" --target "$wtarget"
  out="$CIDR_RELEASE_DIR/cdcs-v${CIDR_RELEASE_VERSION}-$wtarget.exe"
  install -m 0755 "$CARGO_TARGET_DIR/$wtarget/release/cdcs.exe" "$out"
  stack=$("$mingw/bin/llvm-readobj" --file-headers "$out" | awk '$1 == "SizeOfStackReserve:" { print $2 }')
  [ "$stack" = 8388608 ] || { echo "cdcs.exe: the stack reserve is '$stack', not 8388608" >&2; exit 1; }
  # No library beside those Windows itself has: any other import fails the release.
  table=$("$mingw/bin/llvm-readobj" --coff-imports "$out")
  imports=$(sed -n 's/^ *Name: //p' <<<"$table" | tr 'A-Z' 'a-z' | LC_ALL=C sort -u)
  [ -n "$imports" ] || { echo "no import table read from $out" >&2; exit 1; }
  foreign=$(grep -v -x -E 'kernel32\.dll|ntdll\.dll|advapi32\.dll|ws2_32\.dll|bcrypt\.dll|bcryptprimitives\.dll|userenv\.dll|shell32\.dll|ole32\.dll|crypt32\.dll|api-ms-win-(core|crt)-[a-z0-9-]+\.dll' <<<"$imports" || true)
  printf 'imports of %s:\n%s\n' "${out##*/}" "$imports" >&2
  [ -z "$foreign" ] || { echo "cdcs.exe needs libraries that are not Windows' own: $foreign" >&2; exit 1; }
  if grep -a -q -F "${private[@]}" "$out"; then echo "a build path is left in cdcs.exe" >&2; exit 1; fi
)

# llama.cpp for x86-64-v3, never for the processor of the build machine; the Rust code stays plain x86-64, so that the
# program can say on an older processor why it does not run (src/bin/cdcs.rs, check_processor).
processor_level() {
  export GGML_NATIVE=OFF GGML_SSE42=ON GGML_AVX=ON GGML_AVX2=ON GGML_BMI2=ON GGML_FMA=ON GGML_F16C=ON GGML_AVX512=OFF
  export CDCS_CPU_LEVEL=x86-64-v3
}

if [ -n "$windows" ]; then
  mkdir -p "$CIDR_RELEASE_DIR"
  windows_build
fi

if [ "$program" = cdcs ]; then
  cmake=$(pinned 'cmake^out')
  libclang=$(pinned 'llvmPackages.libclang.lib')
  export PATH="$cmake/bin:$PATH"
  export LIBCLANG_PATH="$libclang/lib"
  # bindgen's libclang is not the compiler wrapper: hand it musl's headers and clang's own.
  BINDGEN_EXTRA_CLANG_ARGS="--target=$target"
  for d in "$libclang"/lib/clang/*/include; do BINDGEN_EXTRA_CLANG_ARGS+=" -isystem $d"; done
  musl_libc_headers=$(cat "$musl_cc/nix-support/orig-libc-dev")/include
  export BINDGEN_EXTRA_CLANG_ARGS="$BINDGEN_EXTRA_CLANG_ARGS -isystem $musl_libc_headers"
  processor_level
  # llama-cpp-sys-2 names no OpenMP library for musl, and C++'s is asked for by name only: give the static ones.
  stdcxx=$("$musl_prefix-g++" -print-file-name=libstdc++.a)
  gomp=$("$musl_prefix-g++" -print-file-name=libgomp.a)
  libgcc=$("$musl_prefix-g++" -print-libgcc-file-name)
  CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS+=" -L native=$(dirname "$stdcxx") -L native=$(dirname "$gomp") -L native=$(dirname "$libgcc") -l static=gomp -C link-arg=-lgcc"
  # musl gives a new thread 128 KiB of stack unless PT_GNU_STACK says more; ggml's and libgomp's threads ask for none: 8 MiB, as under glibc.
  CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_RUSTFLAGS+=" -C link-arg=-zstack-size=8388608"
  readelf=$(pinned 'binutils-unwrapped^out')/bin/readelf
fi

rustc -vV >&2
cargo build --locked --release -p "$program" --bin "$program" "${features[@]}" --target "$target"

out="$CIDR_RELEASE_DIR/$program-v${CIDR_RELEASE_VERSION}-$target"
mkdir -p "$CIDR_RELEASE_DIR"
install -m 0755 "$CARGO_TARGET_DIR/$target/release/$program" "$out"
# The release file must be a static binary that runs anywhere, and it must answer with the released version.
file -b "$out" | grep -q 'static' || { echo "$program is not statically linked: $(file -b "$out")" >&2; exit 1; }
[ "$(env -i "$out" --version)" = "$program $CIDR_RELEASE_VERSION" ] || { echo "$program --version does not name $CIDR_RELEASE_VERSION" >&2; exit 1; }
if [ "$program" = cdcs ]; then
  stack=$("$readelf" -lW "$out" | awk '$1 == "GNU_STACK" { print $6 }')
  [ $((stack)) -eq $((0x800000)) ] || { echo "cdcs: GNU_STACK MemSiz is '$stack', not 0x800000" >&2; exit 1; }
fi
# A model that is not there is refused with its line and exit code 2; nothing is fetched.
if [ "$program" = cdcs ]; then
  code=0
  said=$(env -i "$out" --model t-decision-1-0.8b-q8 --models "$work/no-models" </dev/null 2>&1) || code=$?
  { [ "$code" = 2 ] && [[ $said == *"fetch it first"* ]]; } || { echo "cdcs without its model: exit $code, $said" >&2; exit 1; }
fi
if grep -a -q -F "${private[@]}" "$out"; then echo "a build path is left in $program" >&2; exit 1; fi
